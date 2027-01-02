#!/usr/bin/env bash
# Install, update or remove Vayu on Linux (x86_64 and aarch64).
#
# Safe to run again at any time. A downloaded release is installed only after its
# SHA-256 matches the release's checksum file and the new program starts, and the
# version it replaces is kept next to it as vayu.previous.
set -euo pipefail

REPO="${VAYU_REPO:-1bharath-yadav/vayu}"
RELEASE_BASE="${VAYU_RELEASE_BASE:-https://github.com/${REPO}/releases/download}"
RAW_BASE="${VAYU_RAW_ROOT:-https://raw.githubusercontent.com/${REPO}}"
BIN_DIR="${VAYU_BIN_DIR:-$HOME/.local/bin}"
CONFIG_ROOT="${XDG_CONFIG_HOME:-$HOME/.config}"
UNIT_FILE="${CONFIG_ROOT}/systemd/user/vayu.service"
PACKAGED_UNIT="${VAYU_PACKAGED_UNIT:-/usr/lib/systemd/user/vayu.service}"
MARKER="# added by the Vayu installer"

REQ_VER="" METHOD="auto" CHECK_ONLY=0 FORCE=0 UNINSTALL=0
DEPS=1 SERVICE=1 HYPRLAND=1 MODIFY_PATH=1 WORK_DIR=""

say()  { printf '%s\n' "$*"; }
warn() { printf 'warning: %s\n' "$*" >&2; }
die()  { printf 'error: %s\n' "$1" >&2; exit "${2:-1}"; }

usage() {
  cat <<'EOF'
Usage: install-linux.sh [options]

Installs the `vayu` command and the `vayu-ui` desktop app.

  --check               Show installed and latest versions, change nothing
  --update              Reinstall even if the version already matches
  --uninstall           Remove what this script installed (keeps your settings)
  --version <x.y.z>     Install a specific release
  --method <m>          auto (default), tarball, deb, mise
  --bin-dir <dir>       Where to put the programs (default ~/.local/bin)
  --no-service          Do not set up the background service
  --no-hyprland         Do not touch your Hyprland config
  --no-path             Do not edit your shell startup file
  --no-deps             Do not look for helper tools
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
      --no-service) SERVICE=0 ;;
      --no-hyprland) HYPRLAND=0 ;;
      --no-path) MODIFY_PATH=0 ;;
      --no-deps) DEPS=0 ;;
      -h|--help) usage; exit 0 ;;
      *) die "unknown option '$1' (see --help)" 2 ;;
    esac
    shift
  done
  case "$METHOD" in auto|tarball|deb|mise) ;; *) die "unknown --method '$METHOD'" 2 ;; esac
  REQ_VER="${REQ_VER#v}"
  [[ -z "$REQ_VER" || "$REQ_VER" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.]+)?$ ]] \
    || die "'$REQ_VER' does not look like a version number" 2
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

# The copy we manage first; otherwise whatever the shell would run.
installed_binary() {
  if [[ -x "${BIN_DIR}/vayu" ]]; then say "${BIN_DIR}/vayu"; else command -v vayu 2>/dev/null || true; fi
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

# Copy into place with a rename, so a running program is never half-written.
place_binary() { # source destination
  if [[ -f "$2" ]]; then cp -pf "$2" "$2.previous"; fi
  install -m 755 "$1" "$2.new"
  mv -f "$2.new" "$2"
}

install_tarball() {
  local dir="vayu-${VER}-${TARGET}" asset base
  asset="${dir}.tar.gz" base="${RELEASE_BASE}/v${VER}"
  say "Downloading ${asset}..."
  fetch "${base}/${asset}" "${WORK_DIR}/${asset}" || die "download failed: ${base}/${asset}"
  verify_checksum "${WORK_DIR}/${asset}" "$asset" "$base"
  tar -xzf "${WORK_DIR}/${asset}" -C "$WORK_DIR"
  [[ -f "${WORK_DIR}/${dir}/vayu" ]] || die "archive does not contain vayu"
  chmod 755 "${WORK_DIR}/${dir}/vayu"
  "${WORK_DIR}/${dir}/vayu" --version >/dev/null 2>&1 \
    || die "the downloaded program does not start on this system (often an older glibc); nothing was changed"
  mkdir -p "$BIN_DIR"
  place_binary "${WORK_DIR}/${dir}/vayu" "${BIN_DIR}/vayu"
  if [[ -f "${WORK_DIR}/${dir}/vayu-ui" ]]; then
    place_binary "${WORK_DIR}/${dir}/vayu-ui" "${BIN_DIR}/vayu-ui"
  fi
  say "Installed vayu ${VER} in ${BIN_DIR}"
}

as_root() { if [[ "$(id -u)" -eq 0 ]]; then "$@"; else sudo "$@"; fi; }

install_deb() {
  command -v dpkg >/dev/null 2>&1 || die "dpkg not found; use --method tarball"
  local asset="vayu_${VER}_${DEB_ARCH}.deb" base="${RELEASE_BASE}/v${VER}"
  say "Downloading ${asset}..."
  fetch "${base}/${asset}" "${WORK_DIR}/${asset}" || die "download failed: ${base}/${asset}"
  verify_checksum "${WORK_DIR}/${asset}" "$asset" "$base"
  if command -v apt-get >/dev/null 2>&1; then
    chmod 755 "$WORK_DIR"; chmod 644 "${WORK_DIR}/${asset}"
    as_root apt-get install -y "${WORK_DIR}/${asset}"
  else
    as_root dpkg -i "${WORK_DIR}/${asset}"
  fi
}

mise_manages_vayu() {
  command -v mise >/dev/null 2>&1 && [[ -n "$(mise ls "github:${REPO}" 2>/dev/null)" ]]
}

install_mise() {
  command -v mise >/dev/null 2>&1 || die "mise is not installed (see https://mise.jdx.dev), or use --method tarball"
  mise settings set minimum_release_age 0s >/dev/null 2>&1 || true
  MISE_USE_VERSIONS_HOST=0 MISE_MINIMUM_RELEASE_AGE=0s mise use -g \
    "github:${REPO}[asset_pattern=vayu-*-${TARGET}.tar.gz,bin=vayu]@${REQ_VER:-latest}"
}

ensure_path() {
  [[ "$MODIFY_PATH" -eq 1 ]] || return 0
  case ":${PATH}:" in *":${BIN_DIR}:"*) return 0 ;; esac
  local rc line
  case "$(basename "${SHELL:-bash}")" in
    fish) rc="${CONFIG_ROOT}/fish/config.fish"; line="fish_add_path -g \"${BIN_DIR}\" ${MARKER}" ;;
    zsh)  rc="${ZDOTDIR:-$HOME}/.zshrc"; line="export PATH=\"${BIN_DIR}:\$PATH\" ${MARKER}" ;;
    *)    rc="$HOME/.bashrc"; line="export PATH=\"${BIN_DIR}:\$PATH\" ${MARKER}" ;;
  esac
  mkdir -p "$(dirname "$rc")"
  if ! grep -qsF "$MARKER" "$rc"; then
    printf '\n%s\n' "$line" >>"$rc"
    say "Added ${BIN_DIR} to PATH in ${rc}. Open a new terminal."
  fi
  export PATH="${BIN_DIR}:${PATH}"
}

warn_shadowed_copies() {
  local all p
  all="$(type -aP vayu 2>/dev/null | awk '!seen[$0]++' || true)"
  [[ "$(printf '%s' "$all" | grep -c .)" -gt 1 ]] || return 0
  warn "more than one 'vayu' is on your PATH; the first one wins:"
  while read -r p; do printf '  %s (%s)\n' "$p" "$(version_of "$p" || echo '?')" >&2; done <<<"$all"
}

report_missing_tools() {
  [[ "$DEPS" -eq 1 ]] || return 0
  local want=() missing=() tool
  if [[ -n "${WAYLAND_DISPLAY:-}" || "${XDG_SESSION_TYPE:-}" == "wayland" ]]; then
    want=(grim wtype ydotool wl-copy)
  elif [[ -n "${DISPLAY:-}" ]]; then
    want=(scrot xdotool wmctrl xclip)
  else
    return 0
  fi
  for tool in "${want[@]}"; do command -v "$tool" >/dev/null 2>&1 || missing+=("$tool"); done
  [[ ${#missing[@]} -gt 0 ]] || return 0
  local pkgs="${missing[*]}"
  pkgs="${pkgs/wl-copy/wl-clipboard}"
  warn "Vayu needs these to see and control your screen: ${missing[*]}"
  if command -v pacman >/dev/null 2>&1; then say "  sudo pacman -S --needed ${pkgs}"
  elif command -v apt-get >/dev/null 2>&1; then say "  sudo apt install ${pkgs}"
  elif command -v dnf >/dev/null 2>&1; then say "  sudo dnf install ${pkgs}"
  fi
}

install_skills() {
  local dir="${HOME}/.agents/skills" name src ref ok
  for name in vayu vayu-linux; do
    src="SKILL.md"
    if [[ "$name" == "vayu-linux" ]]; then src=".agents/vayu-linux/SKILL.md"; fi
    ok=0
    for ref in "v${VER}" main; do
      if fetch "${RAW_BASE}/${ref}/${src}" "${WORK_DIR}/${name}.md" 2>/dev/null; then ok=1; break; fi
    done
    [[ "$ok" -eq 1 ]] || { warn "could not download the ${name} agent guide; kept the existing one"; continue; }
    mkdir -p "${dir}/${name}"
    sed -e 's|\.agents/vayu-linux/SKILL\.md|../vayu-linux/SKILL.md|g' -e 's|\.\./\.\./SKILL\.md|../vayu/SKILL.md|g' \
      "${WORK_DIR}/${name}.md" >"${dir}/${name}/SKILL.md"
  done
}

setup_hyprland() {
  [[ "$HYPRLAND" -eq 1 ]] || return 0
  local dir="${CONFIG_ROOT}/hypr"
  local main="${dir}/hyprland.conf" mine="${dir}/vayu.conf"
  # shellcheck disable=SC2088  # Hyprland expands "~" itself.
  local ref="~/.config/hypr/vayu.conf"
  [[ "$CONFIG_ROOT" == "$HOME/.config" ]] || ref="$mine"
  if [[ ! -f "$main" ]]; then
    if [[ -f "${dir}/hyprland.lua" ]]; then
      say "Hyprland uses a Lua config here, so it was left alone. Shortcuts: https://1bharath-yadav.github.io/vayu/guides/linux-hyprland/"
    fi
    return 0
  fi
  if [[ ! -f "$mine" ]]; then
    cat >"$mine" <<'EOF'
# Vayu shortcuts. Edit freely: the installer never overwrites this file.
bind = SUPER, H, exec, vayu hud toggle
bind = SUPER ALT, H, exec, sh -c 'vayu hud status | grep -q "voice: LISTENING" && vayu hud stop || vayu hud listen'
bind = SUPER SHIFT, Escape, exec, vayu daemon abort
# exec-once = vayu-ui --hud-only
EOF
    say "Wrote ${mine}"
  fi
  if ! grep -Eq '^[[:space:]]*source[[:space:]]*=.*vayu\.conf' "$main"; then
    cp -pf "$main" "${main}.before-vayu"
    printf '\n%s\nsource = %s\n' "$MARKER" "$ref" >>"$main"
    say "Added Vayu shortcuts to ${main} (backup: ${main}.before-vayu)"
  fi
}

user_systemd() { command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; }

setup_service() {
  [[ "$SERVICE" -eq 1 ]] || return 0
  local bin; bin="$(installed_binary)"
  [[ -x "$bin" ]] || return 0
  if ! user_systemd; then
    say "No systemd user session found. Start Vayu yourself with: ${bin} daemon start"
    return 0
  fi
  if [[ ! -f "$PACKAGED_UNIT" && ! -f "$UNIT_FILE" ]]; then
    mkdir -p "$(dirname "$UNIT_FILE")"
    cat >"$UNIT_FILE" <<EOF
[Unit]
Description=Vayu background service
After=graphical-session.target pipewire.service
PartOf=graphical-session.target
Wants=pipewire.service

[Service]
Type=simple
PassEnvironment=WAYLAND_DISPLAY DISPLAY XDG_RUNTIME_DIR XDG_CURRENT_DESKTOP XDG_SESSION_TYPE DBUS_SESSION_BUS_ADDRESS HYPRLAND_INSTANCE_SIGNATURE
ExecStart=${bin} daemon start
Restart=on-failure
RestartSec=2

[Install]
WantedBy=default.target
EOF
  fi
  systemctl --user import-environment WAYLAND_DISPLAY DISPLAY XDG_CURRENT_DESKTOP XDG_SESSION_TYPE HYPRLAND_INSTANCE_SIGNATURE >/dev/null 2>&1 || true
  systemctl --user daemon-reload >/dev/null 2>&1 || true
  systemctl --user enable vayu.service >/dev/null 2>&1 || true
  systemctl --user restart vayu.service >/dev/null 2>&1 || true
  local runs; runs="$(systemctl --user show vayu.service -p ExecStart 2>/dev/null || true)"
  if [[ -n "$runs" && "$runs" != *"$bin"* ]]; then
    warn "the service runs a different vayu than the one just installed (${bin})."
    say  "  Point it here with 'systemctl --user edit vayu.service' and add:"
    say  "  [Service]"; say "  ExecStart="; say "  ExecStart=${bin} daemon start"
  fi
  if systemctl --user is-active --quiet vayu.service; then
    say "Background service is running."
  else
    warn "the background service did not start. Look at: journalctl --user -u vayu.service -n 50"
  fi
}

uninstall() {
  if command -v pacman >/dev/null 2>&1 && pacman -Q vayu-bin >/dev/null 2>&1; then
    say "The system package vayu-bin is managed by pacman. Remove it with: sudo pacman -R vayu-bin"
  elif command -v dpkg >/dev/null 2>&1 && dpkg -s vayu >/dev/null 2>&1; then
    say "The .deb package is still installed. Remove it with: sudo apt remove vayu"
  fi
  if mise_manages_vayu; then say "mise also has a copy. Remove it with: mise unuse -g github:${REPO}"; fi
  if user_systemd && [[ -f "$UNIT_FILE" ]]; then
    systemctl --user disable --now vayu.service >/dev/null 2>&1 || true
  fi
  rm -f "$UNIT_FILE" "${BIN_DIR}/vayu" "${BIN_DIR}/vayu.previous" "${BIN_DIR}/vayu-ui" "${BIN_DIR}/vayu-ui.previous"
  if user_systemd; then systemctl --user daemon-reload >/dev/null 2>&1 || true; fi
  rm -rf "${HOME}/.agents/skills/vayu" "${HOME}/.agents/skills/vayu-linux"
  local f
  f="${CONFIG_ROOT}/hypr/hyprland.conf"
  if [[ -f "$f" ]]; then
    sed -i -e "\|^${MARKER}$|d" -e '\|^# Vayu keybindings and overlay settings$|d' \
      -e '/^[[:space:]]*source[[:space:]]*=.*vayu\.conf/d' "$f"
  fi
  for f in "$HOME/.bashrc" "${ZDOTDIR:-$HOME}/.zshrc" "${CONFIG_ROOT}/fish/config.fish"; do
    if [[ -f "$f" ]]; then sed -i -e "\|${MARKER}$|d" "$f"; fi
  done
  say "Removed Vayu. Your settings (${CONFIG_ROOT}/vayu, ${CONFIG_ROOT}/hypr/vayu.conf) and data (~/.local/state/vayu) were kept."
}

main() {
  parse_args "$@"
  if [[ "$UNINSTALL" -eq 1 ]]; then uninstall; return; fi

  case "$(uname -m)" in
    x86_64|amd64)  ARCH="x86_64";  DEB_ARCH="amd64" ;;
    aarch64|arm64) ARCH="aarch64"; DEB_ARCH="arm64" ;;
    *) die "unsupported processor '$(uname -m)' (x86_64 and aarch64 only)" ;;
  esac
  TARGET="${ARCH}-unknown-linux-gnu"
  command -v curl >/dev/null 2>&1 || die "curl is required"
  if [[ "$(id -u)" -eq 0 ]]; then warn "running as root installs into root's home; run as your normal user instead"; fi

  VER="${REQ_VER:-$(latest_version)}"
  [[ -n "$VER" ]] || die "could not find the latest release on GitHub (offline, or rate limited?)"
  local current bin
  bin="$(installed_binary)"
  # Asking for a tarball means "put a copy in BIN_DIR", so compare with that copy only.
  if [[ "$METHOD" == "tarball" ]]; then bin="${BIN_DIR}/vayu"; fi
  current="$(version_of "${bin:-/nonexistent}" || true)"

  if [[ "$CHECK_ONLY" -eq 1 ]]; then
    say "platform: linux (${TARGET})"
    say "installed: ${current:-none}"
    say "latest: ${VER}"
    if [[ "$current" == "$VER" ]]; then say "status: up-to-date"; else say "status: update-available"; fi
    return
  fi

  if [[ "$METHOD" == "auto" ]]; then
    if command -v pacman >/dev/null 2>&1 && pacman -Q vayu-bin >/dev/null 2>&1; then
      say "Vayu is installed as the system package vayu-bin (${current:-?}); update it with your AUR helper."
      say "To keep a separate copy in ${BIN_DIR} instead, run again with --method tarball."
      return
    elif mise_manages_vayu; then METHOD="mise"
    else METHOD="tarball"
    fi
  fi

  WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/vayu-install.XXXXXX")"
  trap 'rm -rf "$WORK_DIR"' EXIT

  if [[ "$current" == "$VER" && "$FORCE" -eq 0 ]]; then
    say "vayu ${VER} is already installed (use --update to reinstall)."
  else
    case "$METHOD" in
      tarball) install_tarball ;;
      deb) install_deb ;;
      mise) install_mise ;;
    esac
  fi

  if [[ "$METHOD" == "tarball" ]]; then ensure_path; fi
  install_skills
  setup_hyprland
  setup_service
  warn_shadowed_copies
  report_missing_tools
  say ""
  say "Done. Next: 'vayu status' to check, 'vayu-ui' to open the app."
}

main "$@"
