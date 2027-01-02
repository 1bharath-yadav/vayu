#!/usr/bin/env bash
# Install, update or remove Vayu inside Termux on Android (64-bit ARM).
#
# Safe to run again at any time. A downloaded release is installed only after its
# SHA-256 matches the release's checksum file and the new program starts, and the
# version it replaces is kept next to it as vayu.previous.
set -euo pipefail

REPO="${VAYU_REPO:-1bharath-yadav/vayu}"
RELEASE_BASE="${VAYU_RELEASE_BASE:-https://github.com/${REPO}/releases/download}"
RAW_BASE="${VAYU_RAW_ROOT:-https://raw.githubusercontent.com/${REPO}}"
TARGET="aarch64-linux-android"
PREFIX_DIR="${PREFIX:-/data/data/com.termux/files/usr}"
BIN_DIR="${VAYU_BIN_DIR:-$HOME/.local/bin}"
PORT="${VAYU_TCP_PORT:-7878}"
MARKER="# added by the Vayu installer"
SVC_DIR="${PREFIX_DIR}/var/service/vayu"
LOG_DIR="${PREFIX_DIR}/var/log/sv/vayu"

REQ_VER="" METHOD="auto" CHECK_ONLY=0 FORCE=0 UNINSTALL=0 WORK_DIR=""
DEPS=1 WITH_API=0 FULL=0 SERVICE=1 EXTERNAL_APPS=1

say()  { printf '%s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die()  { printf 'error: %s\n' "$1" >&2; exit "${2:-1}"; }

usage() {
  cat <<'EOF'
Usage: install-termux.sh [options]

Installs the `vayu` command inside Termux and keeps it running in the background.

  --check               Show installed and latest versions, change nothing
  --update              Reinstall even if the version already matches
  --uninstall           Remove what this script installed (keeps your settings)
  --version <x.y.z>     Install a specific release
  --method <m>          auto (default), tarball, mise
  --bin-dir <dir>       Where to put the program (default ~/.local/bin)
  --with-api            Also install termux-api (clipboard, battery, torch)
  --full                Also install media and file tools (ffmpeg, yt-dlp, ssh, zip)
  --no-deps             Do not install any packages
  --no-service          Do not set up the background service
  --no-external-apps    Do not let the Vayu app run commands in Termux
  -h, --help            Show this help
EOF
}

need_value() { [[ -n "${2:-}" && "${2:-}" != --* ]] || die "$1 needs a value" 2; }

parse_args() {
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --check) CHECK_ONLY=1 ;;
      --update) FORCE=1 ;;
      --uninstall) UNINSTALL=1 ;;
      --version) need_value "$1" "${2:-}"; REQ_VER="$2"; shift ;;
      --version=*) REQ_VER="${1#*=}" ;;
      --method) need_value "$1" "${2:-}"; METHOD="$2"; shift ;;
      --method=*) METHOD="${1#*=}" ;;
      --bin-dir) need_value "$1" "${2:-}"; BIN_DIR="$2"; shift ;;
      --bin-dir=*) BIN_DIR="${1#*=}" ;;
      --with-api) WITH_API=1 ;;
      --full) FULL=1 ;;
      --no-deps) DEPS=0 ;;
      --no-service) SERVICE=0 ;;
      --no-external-apps) EXTERNAL_APPS=0 ;;
      -h|--help) usage; exit 0 ;;
      *) die "unknown option '$1' (see --help)" 2 ;;
    esac
    shift
  done
  case "$METHOD" in auto|tarball|mise) ;; *) die "unknown --method '$METHOD'" 2 ;; esac
  REQ_VER="${REQ_VER#v}"
  [[ -z "$REQ_VER" || "$REQ_VER" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.]+)?$ ]] \
    || die "'$REQ_VER' does not look like a version number" 2
  [[ "$PORT" =~ ^[0-9]{1,5}$ ]] || die "VAYU_TCP_PORT must be a number" 2
}

fetch() { curl -fsSL --retry 3 --retry-delay 2 --connect-timeout 20 "$1" -o "$2"; }

latest_version() {
  local url tag
  url="$(curl -fsSLI --connect-timeout 20 -o /dev/null -w '%{url_effective}' \
    "https://github.com/${REPO}/releases/latest" 2>/dev/null || true)"
  tag="${url##*/}"
  if [[ "$tag" =~ ^v[0-9] ]]; then say "${tag#v}"; return; fi
  curl -fsSL --connect-timeout 20 "https://api.github.com/repos/${REPO}/releases/latest" 2>/dev/null \
    | sed -n 's/.*"tag_name":[[:space:]]*"v\{0,1\}\([^"]*\)".*/\1/p' | head -n1 || true
}

version_of() { [[ -x "$1" ]] && "$1" --version 2>/dev/null | head -n1 | awk '{print $NF}' | sed 's/^v//'; }

mise_manages_vayu() {
  command -v mise >/dev/null 2>&1 && [[ -n "$(mise ls "github:${REPO}" 2>/dev/null)" ]]
}

pkg_install() {
  DEBIAN_FRONTEND=noninteractive pkg install -y \
    -o Dpkg::Options::="--force-confdef" -o Dpkg::Options::="--force-confold" "$@"
}

install_packages() {
  [[ "$DEPS" -eq 1 ]] || return 0
  command -v pkg >/dev/null 2>&1 || { warn "'pkg' not found; skipped packages"; return 0; }
  local want=(curl:curl tar:tar adb:android-tools jq:jq git:git tmux:tmux rg:ripgrep fd:fd fzf:fzf)
  if [[ "$FULL" -eq 1 ]]; then want+=(ffmpeg:ffmpeg wget:wget unzip:unzip zip:zip tree:tree ssh:openssh); fi
  if [[ "$WITH_API" -eq 1 ]]; then want+=(termux-clipboard-set:termux-api); fi
  if [[ "$SERVICE" -eq 1 ]]; then want+=(sv:termux-services); fi
  local pair missing=()
  for pair in "${want[@]}"; do
    command -v "${pair%%:*}" >/dev/null 2>&1 || missing+=("${pair##*:}")
  done
  if [[ ${#missing[@]} -gt 0 ]]; then
    say "Installing packages: ${missing[*]}"
    pkg update -y >/dev/null 2>&1 || warn "'pkg update' failed; trying the install anyway"
    pkg_install "${missing[@]}" || die "package install failed; run 'pkg update' and try again"
  fi
  if [[ "$FULL" -eq 1 ]]; then
    command -v uv >/dev/null 2>&1 || pkg_install uv || warn "could not install uv"
    if command -v uv >/dev/null 2>&1 && ! command -v yt-dlp >/dev/null 2>&1; then
      uv tool install yt-dlp || warn "could not install yt-dlp; run 'uv tool install yt-dlp' later"
    fi
  fi
}

verify_checksum() { # file asset-name base-url
  local sums="${WORK_DIR}/SHA256SUMS.txt" expected actual
  fetch "$3/SHA256SUMS.txt" "$sums" || die "could not download SHA256SUMS.txt; refusing to install an unverified file"
  expected="$(awk -v f="$2" '$2 == f || $2 == "*" f {print $1; exit}' "$sums")"
  [[ -n "$expected" ]] || die "SHA256SUMS.txt has no entry for $2; refusing to install"
  actual="$(sha256sum "$1" | awk '{print $1}')"
  [[ "$actual" == "$expected" ]] || die "checksum mismatch for $2 (download is damaged or altered)"
  say "Checksum verified."
}

install_tarball() {
  local dir="vayu-${VER}-${TARGET}" asset base dest="${BIN_DIR}/vayu"
  asset="${dir}.tar.gz" base="${RELEASE_BASE}/v${VER}"
  say "Downloading ${asset}..."
  fetch "${base}/${asset}" "${WORK_DIR}/${asset}" || die "download failed: ${base}/${asset}"
  verify_checksum "${WORK_DIR}/${asset}" "$asset" "$base"
  tar -xzf "${WORK_DIR}/${asset}" -C "$WORK_DIR"
  [[ -f "${WORK_DIR}/${dir}/vayu" ]] || die "archive does not contain vayu"
  chmod 755 "${WORK_DIR}/${dir}/vayu"
  "${WORK_DIR}/${dir}/vayu" --version >/dev/null 2>&1 \
    || die "the downloaded program does not start on this phone; nothing was changed"
  mkdir -p "$BIN_DIR"
  if [[ -f "$dest" ]]; then cp -pf "$dest" "${dest}.previous"; fi
  install -m 755 "${WORK_DIR}/${dir}/vayu" "${dest}.new"
  mv -f "${dest}.new" "$dest"
  say "Installed vayu ${VER} in ${BIN_DIR}"
}

install_mise() {
  command -v mise >/dev/null 2>&1 || { [[ "$DEPS" -eq 1 ]] && pkg_install mise; } || die "mise is not available; use --method tarball"
  mise settings set minimum_release_age 0s >/dev/null 2>&1 || true
  MISE_USE_VERSIONS_HOST=0 MISE_MINIMUM_RELEASE_AGE=0s mise use -g \
    "github:${REPO}[asset_pattern=vayu-*-${TARGET}.tar.gz,bin=vayu]@${REQ_VER:-latest}"
}

add_line() { # file line
  mkdir -p "$(dirname "$1")"
  if ! grep -qsF "$MARKER" "$1"; then printf '\n%s\n' "$2" >>"$1"; say "Added ${BIN_DIR} to PATH in $1"; fi
}

ensure_path() {
  case ":${PATH}:" in *":${BIN_DIR}:"*) return 0 ;; esac
  local posix="export PATH=\"${BIN_DIR}:\$PATH\" ${MARKER}"
  # Termux starts a login shell (reads .profile); tmux and new shells read .bashrc.
  add_line "$HOME/.profile" "$posix"
  add_line "$HOME/.bashrc" "$posix"
  if [[ -f "${ZDOTDIR:-$HOME}/.zshrc" ]]; then add_line "${ZDOTDIR:-$HOME}/.zshrc" "$posix"; fi
  if [[ -f "$HOME/.config/fish/config.fish" ]]; then
    add_line "$HOME/.config/fish/config.fish" "fish_add_path -g \"${BIN_DIR}\" ${MARKER}"
  fi
  export PATH="${BIN_DIR}:${PATH}"
}

# The Vayu app runs commands in Termux only if this setting is on.
allow_external_apps() {
  [[ "$EXTERNAL_APPS" -eq 1 ]] || return 0
  local prop="$HOME/.termux/termux.properties"
  mkdir -p "$HOME/.termux"
  if grep -qsE '^[[:space:]]*allow-external-apps[[:space:]]*=[[:space:]]*false' "$prop"; then
    warn "allow-external-apps is set to false in ${prop}; left as is (the Vayu app will not be able to run commands)"
    return 0
  fi
  grep -qsE '^[[:space:]]*allow-external-apps[[:space:]]*=[[:space:]]*true' "$prop" && return 0
  printf '\n%s\nallow-external-apps=true\n' "$MARKER" >>"$prop"
  say "Turned on allow-external-apps so the Vayu app can run commands in Termux."
  if command -v termux-reload-settings >/dev/null 2>&1; then termux-reload-settings || true; fi
}

install_skills() {
  local dir="${HOME}/.agents/skills" name src ref ok
  for name in vayu vayu-android; do
    src="SKILL.md"
    if [[ "$name" == "vayu-android" ]]; then src=".agents/vayu-android/SKILL.md"; fi
    ok=0
    for ref in "v${VER}" main; do
      if fetch "${RAW_BASE}/${ref}/${src}" "${WORK_DIR}/${name}.md" 2>/dev/null; then ok=1; break; fi
    done
    [[ "$ok" -eq 1 ]] || { warn "could not download the ${name} agent guide; kept the existing one"; continue; }
    mkdir -p "${dir}/${name}"
    sed -e 's|\.agents/vayu-android/SKILL\.md|../vayu-android/SKILL.md|g' -e 's|\.\./\.\./SKILL\.md|../vayu/SKILL.md|g' \
      "${WORK_DIR}/${name}.md" >"${dir}/${name}/SKILL.md"
  done
}

setup_service() {
  [[ "$SERVICE" -eq 1 ]] || return 0
  if ! command -v sv >/dev/null 2>&1; then
    warn "termux-services is not installed; start Vayu yourself with: vayu daemon start --tcp 127.0.0.1:${PORT} --allow-prompt"
    return 0
  fi
  mkdir -p "${SVC_DIR}/log" "$LOG_DIR"
  cat >"${SVC_DIR}/run.new" <<EOF
#!${PREFIX_DIR}/bin/sh
exec 2>&1
export PREFIX="${PREFIX_DIR}"
export HOME="${HOME}"
export TMPDIR="\${TMPDIR:-${PREFIX_DIR}/tmp}"
export PATH="${BIN_DIR}:\$HOME/.local/share/mise/shims:\$PREFIX/bin:\$PATH"
mkdir -p "\$TMPDIR"
command -v termux-wake-lock >/dev/null 2>&1 && termux-wake-lock || true
exec vayu daemon start --tcp 127.0.0.1:${PORT} --allow-prompt
EOF
  # Keep a copy of a run script you have edited.
  if [[ -f "${SVC_DIR}/run" ]] && ! cmp -s "${SVC_DIR}/run" "${SVC_DIR}/run.new"; then
    cp -pf "${SVC_DIR}/run" "${SVC_DIR}/run.previous"
  fi
  chmod 755 "${SVC_DIR}/run.new"
  mv -f "${SVC_DIR}/run.new" "${SVC_DIR}/run"
  printf '#!%s/bin/sh\nmkdir -p "%s"\nexec svlogd -tt "%s"\n' "$PREFIX_DIR" "$LOG_DIR" "$LOG_DIR" >"${SVC_DIR}/log/run"
  chmod 755 "${SVC_DIR}/log/run"
  rm -f "${SVC_DIR}/down"

  export SVDIR="${PREFIX_DIR}/var/service"
  if ! pgrep -x runsvdir >/dev/null 2>&1; then
    say "Service installed. Close Termux completely and open it again to start it."
    return 0
  fi
  sleep 1
  sv-enable vayu >/dev/null 2>&1 || true
  if sv restart vayu >/dev/null 2>&1; then
    say "Background service is running (port ${PORT}, logs in ${LOG_DIR})."
  else
    warn "the background service did not start. Check: sv status vayu; tail ${LOG_DIR}/current"
  fi
}

uninstall() {
  if [[ -d "$SVC_DIR" ]]; then
    SVDIR="${PREFIX_DIR}/var/service" sv down vayu >/dev/null 2>&1 || true
    rm -rf "$SVC_DIR" "$LOG_DIR"
  fi
  if mise_manages_vayu; then say "mise also has a copy. Remove it with: mise unuse -g github:${REPO}"; fi
  rm -f "${BIN_DIR}/vayu" "${BIN_DIR}/vayu.previous"
  rm -rf "${HOME}/.agents/skills/vayu" "${HOME}/.agents/skills/vayu-android"
  local f
  for f in "$HOME/.profile" "$HOME/.bashrc" "${ZDOTDIR:-$HOME}/.zshrc" "$HOME/.config/fish/config.fish"; do
    if [[ -f "$f" ]]; then sed -i -e "\|${MARKER}$|d" "$f"; fi
  done
  f="$HOME/.termux/termux.properties"
  if [[ -f "$f" ]]; then sed -i -e "\|^${MARKER}$|{N;/allow-external-apps/d;}" "$f"; fi
  say "Removed Vayu. Your settings (~/.config/vayu) and data (~/.local/state/vayu) were kept. Packages were left installed."
}

main() {
  parse_args "$@"
  if [[ -z "${TERMUX_VERSION:-}" && "${PREFIX:-}" != *com.termux* && -z "${VAYU_ALLOW_NON_TERMUX:-}" ]]; then
    die "this script is for Termux on Android; on a computer use install-linux.sh"
  fi
  if [[ "$UNINSTALL" -eq 1 ]]; then uninstall; return; fi
  [[ "$(uname -m)" == "aarch64" || -n "${VAYU_ALLOW_NON_TERMUX:-}" ]] \
    || die "unsupported processor '$(uname -m)': Vayu for Termux needs 64-bit ARM (aarch64)"
  command -v curl >/dev/null 2>&1 || die "curl is required: pkg install curl"

  VER="${REQ_VER:-$(latest_version)}"
  [[ -n "$VER" ]] || die "could not find the latest release on GitHub (offline, or rate limited?)"

  if [[ "$METHOD" == "auto" ]]; then
    if mise_manages_vayu; then METHOD="mise"; else METHOD="tarball"; fi
  fi
  local current bin="${BIN_DIR}/vayu"
  if [[ "$METHOD" == "mise" ]]; then bin="$(command -v vayu 2>/dev/null || true)"; fi
  current="$(version_of "${bin:-/nonexistent}" || true)"

  if [[ "$CHECK_ONLY" -eq 1 ]]; then
    say "platform: termux (${TARGET})"
    say "installed: ${current:-none}"
    say "latest: ${VER}"
    if [[ "$current" == "$VER" ]]; then say "status: up-to-date"; else say "status: update-available"; fi
    return
  fi

  WORK_DIR="$(mktemp -d "${TMPDIR:-${PREFIX_DIR}/tmp}/vayu-install.XXXXXX")"
  trap 'rm -rf "$WORK_DIR"' EXIT

  install_packages
  if [[ "$current" == "$VER" && "$FORCE" -eq 0 ]]; then
    say "vayu ${VER} is already installed (use --update to reinstall)."
  else
    case "$METHOD" in
      tarball) install_tarball ;;
      mise) install_mise ;;
    esac
  fi

  if [[ "$METHOD" == "tarball" ]]; then ensure_path; fi
  allow_external_apps
  install_skills
  setup_service
  say ""
  say "Done. Next steps:"
  say "  1. Install the Vayu app (APK) from the GitHub releases page."
  say "  2. In the app, pair Wireless debugging so Vayu can see and tap the screen."
  say "  3. Check with: vayu status"
}

main "$@"
