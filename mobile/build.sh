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

rm -rf "$CLASSES_DIR" "$DEX_DIR" "$BUILD_DIR/base.apk" "$BUILD_DIR/aligned.apk" "$BUILD_DIR/res.zip" "$APK_OUT"
mkdir -p "$CLASSES_DIR" "$DEX_DIR"

mapfile -t KT_SOURCES < <(find "$SCRIPT_DIR/src" -name '*.kt' | sort)
if [[ ${#KT_SOURCES[@]} -eq 0 ]]; then
  echo "error: no Kotlin sources found under $SCRIPT_DIR/src" >&2
  exit 1
fi

echo "==> Compiling Android resources (ChakraCore icons)"
"$BUILD_TOOLS/aapt2" compile --dir "$SCRIPT_DIR/res" -o "$BUILD_DIR/res.zip"

echo "==> Compiling ${#KT_SOURCES[@]} Kotlin sources"
kotlinc -cp "$PLATFORM_JAR" -jvm-target 17 -no-reflect -d "$CLASSES_DIR" "${KT_SOURCES[@]}"

echo "==> Dexing with d8 (min-api 26)"
"$BUILD_TOOLS/d8" --min-api 26 --lib "$PLATFORM_JAR" --output "$DEX_DIR" \
  $(find "$CLASSES_DIR" -name '*.class') "$KOTLIN_STDLIB"

echo "==> Embedding ops/models.json offline catalog asset"
rm -rf "$BUILD_DIR/assets" && mkdir -p "$BUILD_DIR/assets"
cp "$SCRIPT_DIR/../ops/models.json" "$BUILD_DIR/assets/models.json"

echo "==> Linking AndroidManifest.xml + resources with aapt2"
"$BUILD_TOOLS/aapt2" link -o "$BUILD_DIR/base.apk" \
  --manifest "$SCRIPT_DIR/AndroidManifest.xml" \
  -I "$PLATFORM_JAR" \
  -A "$BUILD_DIR/assets" \
  "$BUILD_DIR/res.zip"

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

# Use a persistent non-debug keystore (keeps upgrades seamless & avoids CN=Android Debug Play Protect flags).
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

echo "Built $APK_OUT ($(du -h "$APK_OUT" | cut -f1))"

if [[ "$INSTALL" -eq 1 ]]; then
  echo "==> Installing and launching dev.vayu.bubble"
  if ! adb install -r "$APK_OUT"; then
    echo "==> Signature changed from old debug key; reinstalling cleanly"
    adb uninstall dev.vayu.bubble || true
    adb install "$APK_OUT"
  fi
  adb shell appops set dev.vayu.bubble SYSTEM_ALERT_WINDOW allow
  adb shell pm grant dev.vayu.bubble android.permission.RECORD_AUDIO >/dev/null 2>&1 || true
  adb shell am start -n dev.vayu.bubble/.MainActivity
fi
