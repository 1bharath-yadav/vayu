#!/usr/bin/env bash
# Android / Waydroid companion workflow helper.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CMD="${1:-connect}"

case "$CMD" in
  build)
    bash "$ROOT/mobile/build.sh"
    ;;
  install)
    bash "$ROOT/mobile/build.sh" --install
    adb reverse tcp:7878 tcp:7878
    ;;
  connect)
    adb reverse tcp:7878 tcp:7878
    adb shell am start -n dev.vayu.bubble/.MainActivity
    ;;
  shot)
    OUT="${2:-/tmp/waydroid-vayu.png}"
    adb exec-out screencap -p > "$OUT"
    ls -lh "$OUT"
    ;;
  *)
    echo "usage: $0 {build|install|connect|shot [out.png]}" >&2
    exit 2
    ;;
esac
