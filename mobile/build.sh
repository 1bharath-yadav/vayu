#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BUILD_DIR="$SCRIPT_DIR/build"
CLASSES_DIR="$BUILD_DIR/classes"
DEX_DIR="$BUILD_DIR/dex"
APK_OUT="$BUILD_DIR/vayu-bubble.apk"
INSTALL=0

if [[ "${1:-}" == "--install" ]]; then
  INSTALL=1
fi

SDK_ROOT="${ANDROID_HOME:-$HOME/.local/share/android-sdk}"
BUILD_TOOLS="$SDK_ROOT/build-tools/34.0.0"
PLATFORM_JAR="$SDK_ROOT/platforms/android-33/android.jar"

for tool in "$BUILD_TOOLS/aapt2" "$BUILD_TOOLS/d8" "$BUILD_TOOLS/apksigner" "$BUILD_TOOLS/zipalign" kotlinc javac keytool python3; do
  if ! command -v "$tool" >/dev/null 2>&1 && [[ ! -x "$tool" ]]; then
    echo "error: required tool not found: $tool" >&2
    exit 1
  fi
done
[[ -f "$PLATFORM_JAR" ]] || { echo "error: missing $PLATFORM_JAR" >&2; exit 1; }

# Resolve kotlin-stdlib.jar cleanly (Arch Linux ships it under /usr/share/kotlin/lib).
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

rm -rf "$CLASSES_DIR" "$DEX_DIR" "$BUILD_DIR/base.apk" "$BUILD_DIR/aligned.apk" "$APK_OUT"
mkdir -p "$CLASSES_DIR" "$DEX_DIR"

mapfile -t KT_SOURCES < <(find "$SCRIPT_DIR/src" -name '*.kt' | sort)
if [[ ${#KT_SOURCES[@]} -eq 0 ]]; then
  echo "error: no Kotlin sources found under $SCRIPT_DIR/src" >&2
  exit 1
fi

echo "==> Compiling ${#KT_SOURCES[@]} Kotlin sources"
kotlinc -cp "$PLATFORM_JAR" -jvm-target 17 -no-reflect -d "$CLASSES_DIR" "${KT_SOURCES[@]}"

echo "==> Dexing with d8 (min-api 26)"
"$BUILD_TOOLS/d8" --min-api 26 --lib "$PLATFORM_JAR" --output "$DEX_DIR" \
  $(find "$CLASSES_DIR" -name '*.class') "$KOTLIN_STDLIB"

echo "==> Linking AndroidManifest.xml with aapt2"
"$BUILD_TOOLS/aapt2" link -o "$BUILD_DIR/base.apk" \
  --manifest "$SCRIPT_DIR/AndroidManifest.xml" \
  -I "$PLATFORM_JAR"

echo "==> Packaging classes*.dex"
python3 - "$BUILD_DIR/base.apk" "$DEX_DIR" <<'PY'
import pathlib, sys, zipfile
apk_path, dex_dir = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
with zipfile.ZipFile(apk_path, "a", compression=zipfile.ZIP_DEFLATED) as zf:
    for dex in sorted(dex_dir.glob("classes*.dex")):
        zf.write(dex, arcname=dex.name)
PY

echo "==> Aligning APK"
"$BUILD_TOOLS/zipalign" -f -p 4 "$BUILD_DIR/base.apk" "$BUILD_DIR/aligned.apk"

KEYSTORE="$BUILD_DIR/debug.keystore"
if [[ ! -f "$KEYSTORE" ]]; then
  echo "==> Generating debug keystore"
  keytool -genkeypair -keystore "$KEYSTORE" -storepass android -keypass android \
    -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Debug,O=Vayu,C=US" >/dev/null 2>&1
fi

echo "==> Signing APK"
"$BUILD_TOOLS/apksigner" sign --ks "$KEYSTORE" --ks-pass pass:android \
  --key-pass pass:android --out "$APK_OUT" "$BUILD_DIR/aligned.apk"

echo "Built $APK_OUT ($(du -h "$APK_OUT" | cut -f1))"

if [[ "$INSTALL" -eq 1 ]]; then
  echo "==> Installing and launching dev.vayu.bubble"
  adb install -r "$APK_OUT"
  adb shell appops set dev.vayu.bubble SYSTEM_ALERT_WINDOW allow
  adb shell am start -n dev.vayu.bubble/.MainActivity
fi
