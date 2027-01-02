#!/usr/bin/env bash
# One installer command for every platform: works out whether this is Termux,
# Linux or Windows (Git Bash) and runs the matching script from ops/.
# Works from a checkout or as `curl ... | bash`.
set -euo pipefail

REPO="${VAYU_REPO:-1bharath-yadav/vayu}"
RAW_BASE="${VAYU_RAW_BASE:-https://raw.githubusercontent.com/${REPO}/main/ops}"

say() { printf '%s\n' "$*"; }
die() { printf 'error: %s\n' "$1" >&2; exit "${2:-1}"; }

usage() {
  cat <<'EOF'
Usage: install.sh [options]

Install, update or remove Vayu.

Common options (all platforms):
  --check                 Show installed and latest versions, change nothing
  --update                Reinstall even if already up to date
  --uninstall             Remove Vayu (your settings are kept)
  --version <x.y.z>       Install a specific release
  --dry-run               Show what would run, then stop
  --platform <p>          termux, linux or windows (normally detected)
  -h, --help              Show this help

Any other option is passed to the platform installer. To list them:
  bash install.sh --platform linux --platform-help
EOF
}

detect_platform() {
  if [[ -n "${TERMUX_VERSION:-}" || "$(uname -o 2>/dev/null || true)" == "Android" ]]; then say termux; return; fi
  case "$(uname -s 2>/dev/null || true)" in
    Linux) say linux ;;
    MINGW*|MSYS*|CYGWIN*) say windows ;;
    *) die "unsupported system '$(uname -s 2>/dev/null || echo unknown)'; Vayu runs on Linux, Windows and Android" ;;
  esac
}

# Translate --long-options into PowerShell parameters.
windows_args() {
  PS_ARGS=()
  while [[ $# -gt 0 ]]; do
    local name="$1" value="" has_value=0
    if [[ "$name" == *=* ]]; then value="${name#*=}"; name="${name%%=*}"; has_value=1; fi
    case "$name" in
      --check) PS_ARGS+=(-Check) ;;
      --update) PS_ARGS+=(-Update) ;;
      --uninstall) PS_ARGS+=(-Uninstall) ;;
      --no-path) PS_ARGS+=(-NoPath) ;;
      --autostart) PS_ARGS+=(-Autostart) ;;
      --with-tools) PS_ARGS+=(-WithTools) ;;
      --no-deps) PS_ARGS+=(-NoDeps) ;;
      --no-service) PS_ARGS+=(-NoService) ;;
      --version|--method|--prefix)
        if [[ "$has_value" -eq 0 ]]; then value="${2:-}"; shift; fi
        [[ -n "$value" && "$value" != --* ]] || die "$name needs a value" 2
        case "$name" in
          --version) PS_ARGS+=(-Version "$value") ;;
          --method) PS_ARGS+=(-Method "$value") ;;
          --prefix) PS_ARGS+=(-Prefix "$value") ;;
        esac ;;
      *) die "unknown Windows option '$name'" 2 ;;
    esac
    shift
  done
}

main() {
  local platform="" dry_run=0 pass=()
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --platform) [[ -n "${2:-}" ]] || die "--platform needs a value" 2; platform="$2"; shift ;;
      --platform=*) platform="${1#*=}" ;;
      --platform-help) pass+=(--help) ;;
      --dry-run) dry_run=1 ;;
      -h|--help) usage; return 0 ;;
      *) pass+=("$1") ;;
    esac
    shift
  done

  platform="${platform:-$(detect_platform)}"
  local file
  case "$platform" in
    termux) file="install-termux.sh" ;;
    linux) file="install-linux.sh" ;;
    windows) file="install-windows.ps1" ;;
    *) die "unknown platform '$platform' (termux, linux or windows)" 2 ;;
  esac

  PS_ARGS=()
  if [[ "$platform" == windows ]]; then windows_args ${pass[@]+"${pass[@]}"}; fi

  local here="" script=""
  if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"; fi
  if [[ -n "$here" && -f "$here/$file" ]]; then script="$here/$file"; fi

  if [[ "$dry_run" -eq 1 ]]; then
    say "platform=${platform}"
    say "source=${script:-${RAW_BASE}/${file}}"
    if [[ "$platform" == windows ]]; then say "arguments=${PS_ARGS[*]+${PS_ARGS[*]}}"
    else say "arguments=${pass[*]+${pass[*]}}"; fi
    return 0
  fi

  if [[ -z "$script" ]]; then
    command -v curl >/dev/null 2>&1 || die "curl is required"
    WORK_DIR="$(mktemp -d "${TMPDIR:-${PREFIX:+$PREFIX/tmp}}/vayu-boot.XXXXXX" 2>/dev/null || mktemp -d)"
    trap 'rm -rf "$WORK_DIR"' EXIT
    script="$WORK_DIR/$file"
    curl -fsSL --retry 3 --connect-timeout 20 "${RAW_BASE}/${file}" -o "$script" || die "could not download ${RAW_BASE}/${file}"
  fi

  if [[ "$platform" == windows ]]; then
    local ps
    ps="$(command -v pwsh || command -v powershell.exe || command -v powershell || true)"
    [[ -n "$ps" ]] || die "PowerShell not found; run ops/install-windows.ps1 yourself"
    "$ps" -NoProfile -ExecutionPolicy Bypass -File "$script" ${PS_ARGS[@]+"${PS_ARGS[@]}"}
  else
    bash "$script" ${pass[@]+"${pass[@]}"}
  fi
}

main "$@"
