#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
BUILD_DIR="$SCRIPT_DIR/build"
CLASSES_DIR="$BUILD_DIR/classes"
DEX_DIR="$BUILD_DIR/dex"
APK_OUT="$BUILD_DIR/vayu-bubble.apk"
INSTALL=0
MODE="rune"
ABI="arm64-v8a"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --install) INSTALL=1; shift ;;
    --mode) MODE="${2:?missing value for --mode}"; shift 2 ;;
    --abi) ABI="${2:?missing value for --abi}"; shift 2 ;;
    *) echo "error: unknown flag '$1' (use --mode legacy|rune, --abi arm64-v8a|x86_64, --install)" >&2; exit 2 ;;
  esac
done

case "$MODE" in legacy|rune) ;; *) echo "error: invalid --mode '$MODE' (use legacy or rune)" >&2; exit 2 ;; esac
case "$ABI" in
  arm64-v8a) RUST_TARGET="aarch64-linux-android" ;;
  x86_64) RUST_TARGET="x86_64-linux-android" ;;
  *) echo "error: invalid --abi '$ABI' (use arm64-v8a or x86_64)" >&2; exit 2 ;;
esac

SDK_ROOT="${ANDROID_HOME:-$HOME/.local/share/android-sdk}"
BUILD_TOOLS="$SDK_ROOT/build-tools/34.0.0"
if [[ "$MODE" == "rune" && -f "$SDK_ROOT/platforms/android-34/android.jar" ]]; then
  PLATFORM_JAR="$SDK_ROOT/platforms/android-34/android.jar"
else
  PLATFORM_JAR="$SDK_ROOT/platforms/android-33/android.jar"
fi

for tool in "$BUILD_TOOLS/aapt2" "$BUILD_TOOLS/d8" "$BUILD_TOOLS/apksigner" "$BUILD_TOOLS/zipalign" kotlinc javac keytool python3; do
  if ! command -v "$tool" >/dev/null 2>&1 && [[ ! -x "$tool" ]]; then
    echo "error: required tool not found: $tool" >&2
    exit 1
  fi
done
[[ -f "$PLATFORM_JAR" ]] || { echo "error: missing $PLATFORM_JAR" >&2; exit 1; }

KOTLIN_STDLIB=""
for candidate in \
  "${KOTLIN_HOME:-}/lib/kotlin-stdlib.jar" \
  "/usr/share/kotlin/lib/kotlin-stdlib.jar" \
  "$(dirname "$(readlink -f "$(command -v kotlinc)")")/../lib/kotlin-stdlib.jar"; do
  if [[ -n "$candidate" && -f "$candidate" ]]; then
    KOTLIN_STDLIB="$candidate"
    break
  fi
done
[[ -n "$KOTLIN_STDLIB" ]] || { echo "error: could not locate kotlin-stdlib.jar" >&2; exit 1; }

rm -rf "$CLASSES_DIR" "$DEX_DIR" "$BUILD_DIR/base.apk" "$BUILD_DIR/aligned.apk" "$BUILD_DIR/res.zip" "$BUILD_DIR/jniLibs" "$APK_OUT"
mkdir -p "$CLASSES_DIR" "$DEX_DIR"

KT_SOURCES=()
MANIFEST="$SCRIPT_DIR/AndroidManifest.xml"
LAUNCH_ACTIVITY="dev.vayu.bubble/.MainActivity"

if [[ "$MODE" == "rune" ]]; then
  MANIFEST="$SCRIPT_DIR/AndroidManifest.rune.xml"
  LAUNCH_ACTIVITY="dev.vayu.bubble/dev.rune.RuneActivity"
  command -v cargo-ndk >/dev/null 2>&1 || { echo "error: cargo-ndk not found (cargo install cargo-ndk --locked)" >&2; exit 1; }
  NDK_DIR="${ANDROID_NDK_HOME:-$(ls -d "$SDK_ROOT"/ndk/* 2>/dev/null | sort -V | tail -n 1 || true)}"
  [[ -n "$NDK_DIR" && -d "$NDK_DIR" ]] || { echo "error: Android NDK not found under $SDK_ROOT/ndk/" >&2; exit 1; }
  export ANDROID_NDK_HOME="$NDK_DIR"
  echo "==> Using NDK: $ANDROID_NDK_HOME (ABI: $ABI / $RUST_TARGET)"

  echo "==> Building libvayu_ui.so via cargo-ndk (release, compact)"
  cargo ndk -t "$ABI" -o "$BUILD_DIR/jniLibs" build --release --manifest-path "$REPO_ROOT/ui/Cargo.toml" --lib
  SO_PATH="$BUILD_DIR/jniLibs/$ABI/libvayu_ui.so"
  [[ -f "$SO_PATH" ]] || { echo "error: missing $SO_PATH after cargo-ndk build" >&2; exit 1; }

  STRIP_BIN="$(find "$NDK_DIR/toolchains/llvm/prebuilt" -name llvm-strip -type f 2>/dev/null | head -n 1 || true)"
  if [[ -n "$STRIP_BIN" && -x "$STRIP_BIN" ]]; then
    "$STRIP_BIN" --strip-unneeded "$SO_PATH" || true
  fi
  echo "==> Staged libvayu_ui.so ($(du -h "$SO_PATH" | cut -f1))"

  RUNE_ANDROID_DIR="$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/git/checkouts/rune-*/fe9b5cf/crates/rune/android/src/main/java/dev/rune 2>/dev/null | head -n 1 || true)"
  [[ -n "$RUNE_ANDROID_DIR" && -d "$RUNE_ANDROID_DIR" ]] || { echo "error: pinned Rune Android host not found in Cargo cache" >&2; exit 1; }
  while IFS= read -r src; do
    if grep -q '^import androidx\.' "$src"; then
      echo "error: unexpected androidx import in $(basename "$src") (needs jar on classpath)" >&2
      exit 1
    fi
    KT_SOURCES+=("$src")
  done < <(find "$RUNE_ANDROID_DIR" -maxdepth 1 -name '*.kt' | sort)
  while IFS= read -r src; do
    KT_SOURCES+=("$src")
  done < <(find "$SCRIPT_DIR/src" -name '*.kt' | sort)
else
  while IFS= read -r src; do
    base="$(basename "$src")"
    case "$base" in
      VayuAndroidBridge.kt|VayuApplication.kt|GpuHealthGuard.kt|AdbPairService.kt|WebViewActivity.kt|QrScannerActivity.kt) continue ;;
    esac
    KT_SOURCES+=("$src")
  done < <(find "$SCRIPT_DIR/src" -name '*.kt' | sort)
fi

[[ ${#KT_SOURCES[@]} -gt 0 ]] || { echo "error: no Kotlin sources found" >&2; exit 1; }

echo "==> Compiling Android resources (ChakraCore icons)"
"$BUILD_TOOLS/aapt2" compile --dir "$SCRIPT_DIR/res" -o "$BUILD_DIR/res.zip"

echo "==> Compiling ${#KT_SOURCES[@]} Kotlin sources (mode=$MODE)"
kotlinc -cp "$PLATFORM_JAR" -jvm-target 17 -no-reflect -d "$CLASSES_DIR" "${KT_SOURCES[@]}"

echo "==> Dexing with d8 (min-api 26)"
"$BUILD_TOOLS/d8" --min-api 26 --lib "$PLATFORM_JAR" --output "$DEX_DIR" \
  $(find "$CLASSES_DIR" -name '*.class') "$KOTLIN_STDLIB"

echo "==> Embedding ops/models.json offline catalog asset"
rm -rf "$BUILD_DIR/assets" && mkdir -p "$BUILD_DIR/assets"
cp "$SCRIPT_DIR/../ops/models.json" "$BUILD_DIR/assets/models.json"

echo "==> Linking $(basename "$MANIFEST") + resources with aapt2"
"$BUILD_TOOLS/aapt2" link -o "$BUILD_DIR/base.apk" \
  --manifest "$MANIFEST" \
  -I "$PLATFORM_JAR" \
  -A "$BUILD_DIR/assets" \
  "$BUILD_DIR/res.zip"

echo "==> Packaging classes*.dex$( [[ "$MODE" == "rune" ]] && echo " + deflated lib/$ABI/libvayu_ui.so" )"
python3 - "$BUILD_DIR/base.apk" "$DEX_DIR" "$BUILD_DIR/jniLibs" "$MODE" <<'PY'
import pathlib, sys, zipfile
apk_path, dex_dir, jni_dir, mode = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]), sys.argv[4]
with zipfile.ZipFile(apk_path, "a", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
    for dex in sorted(dex_dir.glob("classes*.dex")):
        zf.write(dex, arcname=dex.name)
    if mode == "rune" and jni_dir.is_dir():
        for so in sorted(jni_dir.rglob("*.so")):
            rel = so.relative_to(jni_dir)
            zf.write(so, arcname=f"lib/{rel.as_posix()}", compress_type=zipfile.ZIP_DEFLATED)
PY

if "$BUILD_TOOLS/zipalign" 2>&1 | grep -q -- '-P <pagesize_kb>'; then
  echo "==> Aligning APK (16 KiB page alignment)"
  "$BUILD_TOOLS/zipalign" -f -P 16 4 "$BUILD_DIR/base.apk" "$BUILD_DIR/aligned.apk"
else
  echo "==> Aligning APK (page-aligned -p 4)"
  "$BUILD_TOOLS/zipalign" -f -p 4 "$BUILD_DIR/base.apk" "$BUILD_DIR/aligned.apk"
fi

KEYSTORE="${VAYU_ANDROID_KEYSTORE:-$HOME/.config/vayu/vayu-release.keystore}"
KS_PASS="${VAYU_KEYSTORE_PASS:-vayu-release-key}"
KEY_ALIAS="${VAYU_KEY_ALIAS:-vayu-release}"
if [[ ! -f "$KEYSTORE" ]]; then
  echo "==> Generating persistent release keystore at $KEYSTORE"
  mkdir -p "$(dirname "$KEYSTORE")"
  keytool -genkeypair -keystore "$KEYSTORE" -storepass "$KS_PASS" -keypass "$KS_PASS" \
    -alias "$KEY_ALIAS" -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Vayu,OU=Desktop Automation,O=1bharath-yadav,C=IN" >/dev/null 2>&1
  chmod 600 "$KEYSTORE"
fi

echo "==> Signing APK (v1+v2+v3)"
"$BUILD_TOOLS/apksigner" sign \
  --ks "$KEYSTORE" \
  --ks-pass "pass:$KS_PASS" \
  --key-pass "pass:$KS_PASS" \
  --ks-key-alias "$KEY_ALIAS" \
  --v1-signing-enabled true \
  --v2-signing-enabled true \
  --v3-signing-enabled true \
  --out "$APK_OUT" \
  "$BUILD_DIR/aligned.apk"

echo "Built $APK_OUT ($(du -h "$APK_OUT" | cut -f1), mode=$MODE, abi=$ABI)"

if [[ "$INSTALL" -eq 1 ]]; then
  echo "==> Installing and launching $LAUNCH_ACTIVITY"
  if ! adb install -r "$APK_OUT"; then
    adb uninstall dev.vayu.bubble || true
    adb install "$APK_OUT"
  fi
  adb shell appops set dev.vayu.bubble SYSTEM_ALERT_WINDOW allow
  adb shell pm grant dev.vayu.bubble android.permission.RECORD_AUDIO >/dev/null 2>&1 || true
  adb shell am start -n "$LAUNCH_ACTIVITY"
fi
