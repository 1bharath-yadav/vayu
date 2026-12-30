#!/usr/bin/env bash
# Idempotent Linux installer & updater for Vayu CLI + vayu-ui Rune overlay.
# Prefers verified prebuilt release binaries (tar.gz / .deb / mise) over building from source.
set -euo pipefail

REPO="${VAYU_REPO:-1bharath-yadav/vayu}"
BIN_DIR="${VAYU_BIN_DIR:-$HOME/.local/bin}"
REQ_VER=""
CHECK_ONLY=0
FORCE_UPDATE=0
METHOD="auto"   # auto | tarball | deb | mise
INSTALL_DEPS=1
INSTALL_SERVICE=1
INSTALL_HYPRLAND=1

usage() {
  cat <<'EOF'
Usage: install-linux.sh [options]

Idempotent installer / updater for Vayu on Linux (x86_64, aarch64).
Installs both `vayu` CLI and `vayu-ui` overlay when using tarball or .deb.

Options:
  --check                         Compare installed version against target/latest release
  --update                        Force reinstall even if already at target version
  --version <semver>              Install a specific version (e.g. 0.5.2)
  --method <auto|tarball|deb|mise>
                                  Install method (default: auto)
  --bin-dir <dir>                 Install dir for tarball method (default: ~/.local/bin)
  --no-deps                       Skip automatic search-tool checks (fzf, rg, fd, jq)
  --no-service                    Do not enable/start the vayu user daemon
  --no-hyprland                   Do not write/source ~/.config/hypr/vayu.conf
  -h, --help                      Show this help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --check) CHECK_ONLY=1; shift ;;
    --update) FORCE_UPDATE=1; shift ;;
    --version) REQ_VER="${2:-}"; [[ -n "$REQ_VER" ]] || { echo "error: --version requires a value" >&2; exit 2; }; shift 2 ;;
    --version=*) REQ_VER="${1#*=}"; shift ;;
    --method) METHOD="${2:-}"; shift 2 ;;
    --method=*) METHOD="${1#*=}"; shift ;;
    --bin-dir) BIN_DIR="${2:-}"; shift 2 ;;
    --bin-dir=*) BIN_DIR="${1#*=}"; shift ;;
    --no-deps) INSTALL_DEPS=0; shift ;;
    --no-service) INSTALL_SERVICE=0; shift ;;
    --no-hyprland) INSTALL_HYPRLAND=0; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown option '$1' (see --help)" >&2; exit 2 ;;
  esac
done

case "$METHOD" in
  auto|tarball|deb|mise) ;;
  *) echo "error: invalid --method '$METHOD' (expected: auto, tarball, deb, mise)" >&2; exit 2 ;;
esac

case "$(uname -m)" in
  x86_64|amd64)   ARCH="x86_64";  DEB_ARCH="amd64" ;;
  aarch64|arm64)  ARCH="aarch64"; DEB_ARCH="arm64" ;;
  *)
    echo "error: unsupported Linux arch '$(uname -m)' (supported: x86_64, aarch64)" >&2
    exit 1
    ;;
esac
TARGET="${ARCH}-unknown-linux-gnu"

resolve_latest_version() {
  local eff tag
  eff="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest" 2>/dev/null || true)"
  tag="${eff##*/}"
  if [[ "$tag" =~ ^v[0-9] ]]; then
    echo "${tag#v}"
    return
  fi
  curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" \
    | sed -n 's/.*"tag_name":[[:space:]]*"v\{0,1\}\([^"]*\)".*/\1/p' \
    | head -n1
}

installed_version() {
  if command -v vayu >/dev/null 2>&1; then
    vayu --version 2>/dev/null | head -n1 | awk '{print $NF}' | tr -d 'v' || true
  elif [[ -x "${BIN_DIR}/vayu" ]]; then
    "${BIN_DIR}/vayu" --version 2>/dev/null | head -n1 | awk '{print $NF}' | tr -d 'v' || true
  fi
}

verify_sha256() {
  local work="$1" asset="$2" base="$3" expected actual
  if curl -fsSL "${base}/SHA256SUMS.txt" -o "${work}/SHA256SUMS.txt" 2>/dev/null; then
    expected="$(awk -v f="$asset" '$2 == f || $2 == "*"f {print $1; exit}' "${work}/SHA256SUMS.txt")"
    if [[ -n "$expected" ]]; then
      actual="$(sha256sum "${work}/${asset}" | awk '{print $1}')"
      [[ "$actual" == "$expected" ]] || { echo "error: checksum mismatch for ${asset}" >&2; exit 1; }
      echo "SHA256 verified."
    fi
  fi
}

WORK_DIR=""
cleanup() {
  if [[ -n "$WORK_DIR" && -d "$WORK_DIR" ]]; then
    rm -rf "$WORK_DIR"
  fi
}
trap cleanup EXIT

install_via_tarball() {
  local asset="vayu-${VER}-${TARGET}.tar.gz"
  local base="https://github.com/${REPO}/releases/download/v${VER}"
  mkdir -p "$BIN_DIR"
  WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/vayu-linux.XXXXXX")"

  echo "Downloading ${asset}..."
  curl -fsSL "${base}/${asset}" -o "${WORK_DIR}/${asset}"
  verify_sha256 "$WORK_DIR" "$asset" "$base"
  tar -xzf "${WORK_DIR}/${asset}" -C "$WORK_DIR"
  install -m 755 "${WORK_DIR}/vayu-${VER}-${TARGET}/vayu" "${BIN_DIR}/vayu"
  if [[ -f "${WORK_DIR}/vayu-${VER}-${TARGET}/vayu-ui" ]]; then
    install -m 755 "${WORK_DIR}/vayu-${VER}-${TARGET}/vayu-ui" "${BIN_DIR}/vayu-ui"
  fi
  echo "Installed vayu ${VER} -> ${BIN_DIR}/"
  case ":${PATH}:" in
    *":${BIN_DIR}:"*) ;;
    *) echo "hint: add 'export PATH=\"${BIN_DIR}:\$PATH\"' to your shell profile" ;;
  esac
}

install_via_deb() {
  command -v dpkg >/dev/null 2>&1 || { echo "error: dpkg not found (use --method tarball)" >&2; exit 1; }
  local asset="vayu_${VER}_${DEB_ARCH}.deb"
  local base="https://github.com/${REPO}/releases/download/v${VER}"
  WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/vayu-deb.XXXXXX")"

  echo "Downloading ${asset}..."
  curl -fsSL "${base}/${asset}" -o "${WORK_DIR}/${asset}"
  verify_sha256 "$WORK_DIR" "$asset" "$base"
  if [[ "$(id -u)" -eq 0 ]]; then
    dpkg -i "${WORK_DIR}/${asset}"
  else
    sudo dpkg -i "${WORK_DIR}/${asset}"
  fi
}

ensure_mise_installed() {
  if command -v mise >/dev/null 2>&1 || [[ -x "${HOME}/.local/bin/mise" ]]; then
    return 0
  fi
  if command -v pacman >/dev/null 2>&1 && [[ "$(id -u)" -eq 0 ]]; then
    pacman -S --needed --noconfirm mise && return 0
  fi
  curl -fsSL https://mise.run | sh
}

ensure_mise_activated() {
  local mise_cmd="mise"
  [[ -x "${HOME}/.local/bin/mise" ]] && mise_cmd="${HOME}/.local/bin/mise"
  local mise_shims="${HOME}/.local/share/mise/shims"
  local dir rc marker line
  for dir in "$BIN_DIR" "$mise_shims"; do
    case ":${PATH}:" in
      *":${dir}:"*) ;;
      *) export PATH="${dir}:${PATH}" ;;
    esac
  done
  marker="# vayu-paths"
  line="case \":\$PATH:\" in *\":${BIN_DIR}:\"*) ;; *) export PATH=\"${BIN_DIR}:\$PATH\" ;; esac; case \":\$PATH:\" in *\":${mise_shims}:\"*) ;; *) export PATH=\"${mise_shims}:\$PATH\" ;; esac ${marker}"
  for rc in "${HOME}/.bashrc" "${HOME}/.profile" "${ZDOTDIR:-$HOME}/.zshrc"; do
    [[ -f "$rc" ]] || continue
    if ! grep -Fq "$marker" "$rc" 2>/dev/null && ! grep -Fq "$mise_shims" "$rc" 2>/dev/null; then
      printf '\n%s\n' "$line" >> "$rc"
    fi
  done
  if [[ -f "${HOME}/.bashrc" ]] && ! grep -qF "mise activate bash" "${HOME}/.bashrc" 2>/dev/null; then
    printf '\n# Activated by Vayu installer for `mise upgrade`\neval "$(%s activate bash)"\n' "$mise_cmd" >> "${HOME}/.bashrc"
  fi
  local zrc="${ZDOTDIR:-$HOME}/.zshrc"
  if [[ -f "$zrc" ]] && ! grep -qF "mise activate zsh" "$zrc" 2>/dev/null; then
    printf '\n# Activated by Vayu installer for `mise upgrade`\neval "$(%s activate zsh)"\n' "$mise_cmd" >> "$zrc"
  fi
  local frc="${HOME}/.config/fish/config.fish"
  if [[ -f "$frc" ]]; then
    if ! grep -Fq "$mise_shims" "$frc" 2>/dev/null; then
      printf '\nfish_add_path -g "%s" "%s" # vayu-paths\n' "$BIN_DIR" "$mise_shims" >> "$frc"
    fi
    if ! grep -qF "mise activate fish" "$frc" 2>/dev/null; then
      printf '\n# Activated by Vayu installer for `mise upgrade`\n%s activate fish | source\n' "$mise_cmd" >> "$frc"
    fi
  fi
}

install_via_mise() {
  ensure_mise_installed || return 1
  local mise_bin
  mise_bin="$(command -v mise 2>/dev/null || echo "${HOME}/.local/bin/mise")"
  [[ -x "$mise_bin" ]] || return 1
  ensure_mise_activated
  rm -rf "$HOME/.cache/mise/github-${REPO//\//-}" "$HOME/.cache/mise/github"/*vayu* 2>/dev/null || true
  local spec_ver="${REQ_VER#v}"
  [[ -n "$spec_ver" ]] || spec_ver="latest"
  MISE_USE_VERSIONS_HOST=0 "$mise_bin" use -g "github:${REPO}[asset_pattern=vayu-*-${TARGET}.tar.gz,bin=vayu]@${spec_ver}"
}

VER="${REQ_VER#v}"
if [[ -z "$VER" ]]; then
  VER="$(resolve_latest_version)"
fi
[[ -n "$VER" ]] || { echo "error: failed to resolve latest vayu release version from GitHub" >&2; exit 1; }

CUR="$(installed_version || true)"
if [[ "$CHECK_ONLY" -eq 1 ]]; then
  echo "platform: linux (${TARGET})"
  echo "installed: ${CUR:-none}"
  echo "latest: ${VER}"
  if [[ "$CUR" == "$VER" ]]; then
    echo "status: up-to-date"
  else
    echo "status: update-available"
  fi
  exit 0
fi

install_search_tools() {
  [[ "$INSTALL_DEPS" -eq 1 ]] || return 0
  local missing=()
  local pair bin tool
  for pair in "fzf:fzf" "rg:ripgrep" "fd:fd" "jq:jq"; do
    bin="${pair%%:*}"
    tool="${pair##*:}"
    command -v "$bin" >/dev/null 2>&1 || missing+=("$tool")
  done
  [[ ${#missing[@]} -gt 0 ]] || return 0

  local mise_bin
  mise_bin="$(command -v mise 2>/dev/null || echo "${HOME}/.local/bin/mise")"
  if [[ -x "$mise_bin" ]]; then
    echo "deps: installing ${missing[*]} via mise"
    "$mise_bin" use -g "${missing[@]}" || echo "hint: install manually: ${missing[*]}" >&2
    return 0
  fi
  echo "hint: missing search tools (${missing[*]}). Install via your package manager (pacman -S / apt install / dnf install)." >&2
}

install_platform_skills() {
  local raw_base="https://raw.githubusercontent.com/${REPO}/main"
  local skills_dir="${HOME}/.agents/skills"
  mkdir -p "${skills_dir}/vayu" "${skills_dir}/vayu-linux"
  curl -fsSL "${raw_base}/SKILL.md" 2>/dev/null \
    | sed 's|\.agents/vayu-linux/SKILL\.md|../vayu-linux/SKILL.md|g' \
    > "${skills_dir}/vayu/SKILL.md" || { rm -f "${skills_dir}/vayu/SKILL.md"; return 0; }
  curl -fsSL "${raw_base}/.agents/vayu-linux/SKILL.md" 2>/dev/null \
    | sed 's|\.\./\.\./SKILL\.md|../vayu/SKILL.md|g' \
    > "${skills_dir}/vayu-linux/SKILL.md" || { rm -f "${skills_dir}/vayu-linux/SKILL.md"; return 0; }
  echo "skills: vayu, vayu-linux (${skills_dir})"
}

install_hyprland_config() {
  [[ "$INSTALL_HYPRLAND" -eq 1 ]] || return 0
  local cfg_root="${XDG_CONFIG_HOME:-$HOME/.config}"
  local hypr_dir="${cfg_root}/hypr"
  local hypr_conf="${hypr_dir}/hyprland.conf"
  local hypr_lua="${hypr_dir}/hyprland.lua"
  local vayu_conf="${hypr_dir}/vayu.conf"
  local source_ref="~/.config/hypr/vayu.conf"
  if [[ -n "${XDG_CONFIG_HOME:-}" && "$XDG_CONFIG_HOME" != "$HOME/.config" ]]; then
    source_ref="${vayu_conf}"
  fi

  if [[ -f "$hypr_conf" ]]; then
    if [[ ! -f "$vayu_conf" ]]; then
      cat > "$vayu_conf" <<'EOF'
# Vayu keybindings and Hyprland overlay settings.
# Loaded from hyprland.conf via: source = ~/.config/hypr/vayu.conf
# Edit freely — the installer will not overwrite an existing vayu.conf.

bind = SUPER, H, exec, vayu hud toggle
bind = SUPER SHIFT, H, exec, vayu hud toggle
bind = SUPER ALT, H, exec, sh -c 'vayu hud status | grep -q "voice: LISTENING" && vayu hud stop || vayu hud listen'
bind = SUPER SHIFT, Escape, exec, vayu daemon abort

# Optional: launch the floating HUD overlay at login (or rely on tray/autostart).
# exec-once = vayu-ui --hud-only

# Optional: disable animations on Vayu overlays (Hyprland >= 0.53 match:namespace syntax;
# older versions use: layerrule = noanim, vayu-annotate).
# layerrule = no_anim on, match:namespace ^(Vayu HUD|vayu-annotate)$
EOF
      echo "hyprland: wrote ${vayu_conf}"
    fi
    if ! grep -Eq '^[[:space:]]*source[[:space:]]*=.*vayu\.conf' "$hypr_conf"; then
      printf '\n# Vayu keybindings and overlay settings\nsource = %s\n' "$source_ref" >> "$hypr_conf"
      echo "hyprland: added 'source = ${source_ref}' to ${hypr_conf}"
    else
      echo "hyprland: already sourced in ${hypr_conf}"
    fi
  elif [[ -f "$hypr_lua" ]]; then
    echo "hyprland: detected Lua config (${hypr_lua}); skipped hyprland.conf."
    echo "hyprland: see https://1bharath-yadav.github.io/vayu/guides/linux-hyprland/ for Lua require(\"hypr.vayu\") setup."
  fi
}

start_user_service() {
  [[ "$INSTALL_SERVICE" -eq 1 ]] || return 0
  local bin_path
  bin_path="$(command -v vayu 2>/dev/null || echo "${BIN_DIR}/vayu")"
  [[ -x "$bin_path" ]] || return 0

  # Prefer system-packaged unit when present (.deb / pacman); otherwise install user unit.
  if [[ ! -f /usr/lib/systemd/user/vayu.service ]]; then
    local unit_dir="${HOME}/.config/systemd/user"
    mkdir -p "$unit_dir"
    cat > "${unit_dir}/vayu.service" <<EOF
[Unit]
Description=Vayu Cross-Platform Automation Daemon
After=graphical-session.target pipewire.service
PartOf=graphical-session.target
Wants=pipewire.service

[Service]
Type=simple
PassEnvironment=WAYLAND_DISPLAY DISPLAY XDG_RUNTIME_DIR XDG_CURRENT_DESKTOP XDG_SESSION_TYPE DBUS_SESSION_BUS_ADDRESS HYPRLAND_INSTANCE_SIGNATURE
ExecStart=${bin_path} daemon start
Restart=on-failure
RestartSec=2

[Install]
WantedBy=default.target
EOF
  fi

  if command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1; then
    systemctl --user import-environment WAYLAND_DISPLAY DISPLAY XDG_RUNTIME_DIR XDG_CURRENT_DESKTOP XDG_SESSION_TYPE HYPRLAND_INSTANCE_SIGNATURE >/dev/null 2>&1 || true
    systemctl --user daemon-reload >/dev/null 2>&1 || true
    systemctl --user enable --now vayu.service >/dev/null 2>&1 || true
    systemctl --user try-restart vayu.service >/dev/null 2>&1 || true
    echo "service: vayu.service enabled and started"
  else
    if ! pgrep -f "${bin_path} daemon start" >/dev/null 2>&1; then
      nohup "$bin_path" daemon start >/dev/null 2>&1 &
      echo "service: vayu daemon started (no systemd user bus detected)"
    fi
  fi
}

if [[ "$CUR" == "$VER" && "$FORCE_UPDATE" -eq 0 ]]; then
  echo "vayu ${VER} is already installed (use --update to reinstall)."
  install_search_tools
  install_platform_skills
  install_hyprland_config
  start_user_service
  exit 0
fi

if [[ "$METHOD" == "auto" ]]; then
  EXISTING_PATH="$(command -v vayu 2>/dev/null || true)"
  if command -v pacman >/dev/null 2>&1 && pacman -Q vayu-bin >/dev/null 2>&1; then
    echo "vayu-bin is managed by pacman (installed: ${CUR:-unknown}, latest: ${VER})."
    echo "Update via AUR/pacman, or pass --method tarball to install into ${BIN_DIR}."
    install_platform_skills
    exit 0
  else
    METHOD="mise"
  fi
fi

case "$METHOD" in
  tarball) install_via_tarball ;;
  deb)     install_via_deb ;;
  mise)
    if ! install_via_mise; then
      echo "mise unavailable or failed; falling back to verified GitHub tarball..."
      install_via_tarball
    fi
    ;;
esac

install_search_tools
install_platform_skills
install_hyprland_config
start_user_service

FINAL="$(installed_version || echo "$VER")"
echo "status: ok"
echo "vayu: ${FINAL}"
echo "next: mise upgrade         # update vayu in place later (no need to re-run this script)"
echo "next: vayu setup --models"
