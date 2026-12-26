#!/usr/bin/env bash
# Cross-platform idempotent installer & updater wrapper for Vayu.
# Detects Termux/Android, Linux, or Windows (MSYS/Git Bash/Cygwin) and delegates
# to the platform script in ops/. Works locally or via `curl | bash`.
set -euo pipefail

REPO="${VAYU_REPO:-1bharath-yadav/vayu}"
RAW_BASE="${VAYU_RAW_BASE:-https://raw.githubusercontent.com/${REPO}/main/ops}"
SCRIPT_DIR=""
if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
  SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fi

PLATFORM=""
DRY_RUN=0
PASS_ARGS=()

usage() {
  cat <<'EOF'
Usage: install.sh [options] [platform-options...]

Cross-platform idempotent installer / updater for Vayu.

Options:
  --platform <termux|linux|windows>  Override OS auto-detection
  --check                            Compare installed version against latest release
  --update                           Force reinstall/update even if version matches
  --version <semver>                 Install a specific release (e.g. 0.5.2)
  --dry-run                          Print target platform and command without running
  -h, --help                         Show this help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --platform)
      PLATFORM="${2:-}"
      [[ -n "$PLATFORM" ]] || { echo "error: --platform requires a value" >&2; exit 2; }
      shift 2
      ;;
    --platform=*)
      PLATFORM="${1#*=}"
      shift
      ;;
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      PASS_ARGS+=("$1")
      shift
      ;;
  esac
done

detect_platform() {
  if [[ -n "${TERMUX_VERSION:-}" ]] || [[ "$(uname -o 2>/dev/null || true)" == "Android" ]]; then
    echo "termux"
    return
  fi
  case "$(uname -s 2>/dev/null || true)" in
    Linux) echo "linux" ;;
    MINGW*|MSYS*|CYGWIN*) echo "windows" ;;
    *)
      echo "error: unsupported platform '$(uname -s 2>/dev/null || echo unknown)' (use --platform termux|linux|windows)" >&2
      exit 1
      ;;
  esac
}

PLATFORM="${PLATFORM:-$(detect_platform)}"
case "$PLATFORM" in
  termux)  TARGET_FILE="install-termux.sh" ;;
  linux)   TARGET_FILE="install-linux.sh" ;;
  windows) TARGET_FILE="install-windows.ps1" ;;
  *)
    echo "error: invalid platform '$PLATFORM' (expected: termux, linux, windows)" >&2
    exit 2
    ;;
esac

TMP_ROOT="${TMPDIR:-${PREFIX:-/tmp}/tmp}"
TMP_SCRIPT=""
cleanup() {
  if [[ -n "$TMP_SCRIPT" && -f "$TMP_SCRIPT" ]]; then
    rm -f "$TMP_SCRIPT"
  fi
}
trap cleanup EXIT

resolve_script() {
  if [[ -n "$SCRIPT_DIR" && -f "${SCRIPT_DIR}/${TARGET_FILE}" ]]; then
    printf '%s\n' "${SCRIPT_DIR}/${TARGET_FILE}"
    return
  fi
  mkdir -p "$TMP_ROOT"
  TMP_SCRIPT="$(mktemp "${TMP_ROOT}/vayu-${TARGET_FILE}.XXXXXX")"
  curl -fsSL "${RAW_BASE}/${TARGET_FILE}" -o "$TMP_SCRIPT"
  chmod 755 "$TMP_SCRIPT"
  printf '%s\n' "$TMP_SCRIPT"
}

if [[ "$PLATFORM" == "windows" ]]; then
  PS_BIN="$(command -v pwsh || command -v powershell.exe || command -v powershell || true)"
  PS_ARGS=()
  i=0
  while [[ $i -lt ${#PASS_ARGS[@]} ]]; do
    arg="${PASS_ARGS[$i]}"
    case "$arg" in
      --check)   PS_ARGS+=("-Check") ;;
      --update)  PS_ARGS+=("-Update") ;;
      --version) i=$((i + 1)); PS_ARGS+=("-Version" "${PASS_ARGS[$i]:-}") ;;
      --version=*) PS_ARGS+=("-Version" "${arg#*=}") ;;
      *)         PS_ARGS+=("$arg") ;;
    esac
    i=$((i + 1))
  done
  SCRIPT_PATH="$(resolve_script)"
  if [[ "$DRY_RUN" -eq 1 ]]; then
    echo "platform=windows cmd=\"${PS_BIN:-pwsh}\" -NoProfile -ExecutionPolicy Bypass -File \"$SCRIPT_PATH\" ${PS_ARGS[*]}"
    exit 0
  fi
  [[ -n "$PS_BIN" ]] || { echo "error: pwsh/powershell not found; run ops/install-windows.ps1 directly" >&2; exit 1; }
  exec "$PS_BIN" -NoProfile -ExecutionPolicy Bypass -File "$SCRIPT_PATH" "${PS_ARGS[@]}"
fi

SCRIPT_PATH="$(resolve_script)"
if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "platform=${PLATFORM} cmd=bash \"${SCRIPT_PATH}\" ${PASS_ARGS[*]}"
  exit 0
fi
exec bash "$SCRIPT_PATH" "${PASS_ARGS[@]}"
