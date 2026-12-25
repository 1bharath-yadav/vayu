#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BUILD_DIR="$SCRIPT_DIR/build"
CLASSES_DIR="$BUILD_DIR/classes"
DEX_DIR="$BUILD_DIR/dex"
BASE_APK="$BUILD_DIR/base.apk"
ALIGNED_APK="$BUILD_DIR/aligned.apk"
KEYSTORE="$BUILD_DIR/debug.keystore"
OUTPUT_APK="$BUILD_DIR/vayu-bubble.apk"

INSTALL=0
for arg in "$@"; do
    case "$arg" in
        --install) INSTALL=1 ;;
        -h|--help)
            echo "Usage: $0 [--install]"
            exit 0
            ;;
        *)
            echo "error: unknown argument: $arg" >&2
            echo "Usage: $0 [--install]" >&2
            exit 2
            ;;
    esac
done

SDK_ROOT="${ANDROID_HOME:-$HOME/.local/share/android-sdk}"
BUILD_TOOLS="$SDK_ROOT/build-tools/34.0.0"
PLATFORM_JAR="$SDK_ROOT/platforms/android-33/android.jar"

AAPT2="$BUILD_TOOLS/aapt2"
D8="$BUILD_TOOLS/d8"
APKSIGNER="$BUILD_TOOLS/apksigner"
ZIPALIGN="$BUILD_TOOLS/zipalign"

die() {
    echo "error: $*" >&2
    exit 1
}

for tool in "$AAPT2" "$D8" "$APKSIGNER" "$ZIPALIGN"; do
    [[ -x "$tool" ]] || die "missing Android SDK tool: $tool (SDK_ROOT=$SDK_ROOT)"
done
[[ -f "$PLATFORM_JAR" ]] || die "missing Android platform jar: $PLATFORM_JAR"

for cmd in kotlinc javac keytool; do
    command -v "$cmd" >/dev/null 2>&1 || die "missing required tool on PATH: $cmd"
done

find_kotlin_stdlib() {
    local candidates=()
    if [[ -n "${KOTLIN_HOME:-}" ]]; then
        candidates+=("$KOTLIN_HOME/lib/kotlin-stdlib.jar")
    fi
    local kotlinc_bin kotlinc_real
    kotlinc_bin="$(command -v kotlinc)"
    kotlinc_real="$(readlink -f "$kotlinc_bin")"
    candidates+=("$(dirname "$kotlinc_real")/../lib/kotlin-stdlib.jar")
    if [[ -f "$kotlinc_real" ]]; then
        local parsed_home
        parsed_home="$(grep -m1 '^KOTLIN_HOME=' "$kotlinc_real" 2>/dev/null | cut -d= -f2- | tr -d "\"'" || true)"
        if [[ -n "$parsed_home" ]]; then
            candidates+=("$parsed_home/lib/kotlin-stdlib.jar")
        fi
    fi
    candidates+=(
        "/usr/share/kotlin/lib/kotlin-stdlib.jar"
        "/usr/local/share/kotlin/lib/kotlin-stdlib.jar"
    )
    local path
    for path in "${candidates[@]}"; do
        if [[ -f "$path" ]]; then
            echo "$path"
            return 0
        fi
    done
    return 1
}

KOTLIN_STDLIB="$(find_kotlin_stdlib)" || die "could not locate kotlin-stdlib.jar"

if ! command -v zip >/dev/null 2>&1 && ! command -v python3 >/dev/null 2>&1; then
    die "missing zip and python3 (need one to package classes.dex)"
fi

rm -rf "$CLASSES_DIR" "$DEX_DIR" "$BASE_APK" "$ALIGNED_APK" "$OUTPUT_APK" "$OUTPUT_APK.idsig"
mkdir -p "$CLASSES_DIR" "$DEX_DIR"

echo "==> Compiling Kotlin sources"
kotlinc \
    -jvm-target 17 \
    -no-reflect \
    -cp "$PLATFORM_JAR" \
    -d "$CLASSES_DIR" \
    "$SCRIPT_DIR/MainActivity.kt" \
    "$SCRIPT_DIR/BubbleService.kt"

mapfile -t CLASS_FILES < <(find "$CLASSES_DIR" -type f -name '*.class' | sort)
(( ${#CLASS_FILES[@]} > 0 )) || die "kotlinc produced no .class files"

echo "==> Dexing with d8 (min-api 26)"
"$D8" \
    --min-api 26 \
    --lib "$PLATFORM_JAR" \
    --output "$DEX_DIR" \
    "${CLASS_FILES[@]}" \
    "$KOTLIN_STDLIB"

mapfile -t DEX_FILES < <(find "$DEX_DIR" -maxdepth 1 -type f -name 'classes*.dex' | sort)
(( ${#DEX_FILES[@]} > 0 )) || die "d8 produced no classes.dex"

echo "==> Linking AndroidManifest.xml with aapt2"
"$AAPT2" link \
    -o "$BASE_APK" \
    --manifest "$SCRIPT_DIR/AndroidManifest.xml" \
    -I "$PLATFORM_JAR"

echo "==> Packaging classes.dex"
if command -v zip >/dev/null 2>&1; then
    zip -uj "$BASE_APK" "${DEX_FILES[@]}" >/dev/null
else
    python3 - "$BASE_APK" "${DEX_FILES[@]}" <<'PY'
import os, sys, zipfile
apk = sys.argv[1]
with zipfile.ZipFile(apk, "a", compression=zipfile.ZIP_DEFLATED) as zf:
    for path in sys.argv[2:]:
        zf.write(path, arcname=os.path.basename(path))
PY
fi

echo "==> Aligning APK"
"$ZIPALIGN" -f -p 4 "$BASE_APK" "$ALIGNED_APK"

if [[ ! -f "$KEYSTORE" ]]; then
    echo "==> Generating debug keystore"
    keytool -genkeypair -v \
        -keystore "$KEYSTORE" \
        -storepass android \
        -keypass android \
        -alias androiddebugkey \
        -dname "CN=Android Debug,O=Android,C=US" \
        -keyalg RSA \
        -keysize 2048 \
        -validity 10000 >/dev/null 2>&1
fi

echo "==> Signing APK"
"$APKSIGNER" sign \
    --ks "$KEYSTORE" \
    --ks-pass pass:android \
    --key-pass pass:android \
    --ks-key-alias androiddebugkey \
    --out "$OUTPUT_APK" \
    "$ALIGNED_APK"

rm -f "$BASE_APK" "$ALIGNED_APK"
SIZE="$(du -h "$OUTPUT_APK" | cut -f1)"
echo "Built $OUTPUT_APK ($SIZE)"

if (( INSTALL == 1 )); then
    command -v adb >/dev/null 2>&1 || die "missing adb for --install"
    echo "==> Installing and launching dev.vayu.bubble"
    adb install -r "$OUTPUT_APK"
    adb shell appops set dev.vayu.bubble SYSTEM_ALERT_WINDOW allow
    adb shell am start -n dev.vayu.bubble/.MainActivity
fi
