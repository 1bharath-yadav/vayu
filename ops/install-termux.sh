#!/usr/bin/env bash
# Idempotent Termux/Android bionic installer & updater for Vayu CLI (no glibc-runner, no /tmp).
set -euo pipefail

REPO="${VAYU_REPO:-1bharath-yadav/vayu}"
TARGET="aarch64-linux-android"
PREFIX_DIR="${PREFIX:-/data/data/com.termux/files/usr}"
BIN_DIR="${VAYU_BIN_DIR:-$HOME/.local/bin}"
TMP_BASE="${TMPDIR:-${PREFIX_DIR}/tmp}"
REQ_VER=""
CHECK_ONLY=0
FORCE_UPDATE=0
METHOD="auto"   # auto | mise | tarball
INSTALL_DEPS=1
WITH_UV=0
WITH_TESSERACT=0
WITH_API=0
INSTALL_SERVICE=1

usage() {
  cat <<'EOF'
Usage: install-termux.sh [options]

Idempotent installer / updater for Vayu on Termux (Android bionic aarch64).
Prefers prebuilt release binaries and bypasses stale mise-versions.jdx.dev cache.

Options:
  --check                  Compare installed version against target/latest release
  --update                 Force reinstall even if already at target version
  --version <semver>       Install a specific version (e.g. 0.5.2)
  --method <auto|mise|tarball>
                           Install method (default: auto = mise, fallback tarball)
  --bin-dir <dir>          Install dir for tarball fallback (default: ~/.local/bin)
  --no-deps                Skip automatic `pkg install` checks for mise/curl/tar
  --with-api               Also install `termux-api` package (idempotent)
  --with-tesseract         Also install `tesseract` package for OCR labels
  --with-uv                Also install `uv` (pkg -> pip --prefer-binary)
  --no-service             Skip installing/configuring `termux-services` (runit) daemon service
  -h, --help               Show this help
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
    --with-api) WITH_API=1; shift ;;
    --with-tesseract) WITH_TESSERACT=1; shift ;;
    --with-uv) WITH_UV=1; shift ;;
    --no-service) INSTALL_SERVICE=0; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown option '$1' (see --help)" >&2; exit 2 ;;
  esac
done

case "$METHOD" in
  auto|mise|tarball) ;;
  *) echo "error: invalid --method '$METHOD' (expected: auto, mise, tarball)" >&2; exit 2 ;;
esac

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
  elif [[ -x "${HOME}/.local/share/mise/shims/vayu" ]]; then
    "${HOME}/.local/share/mise/shims/vayu" --version 2>/dev/null | head -n1 | awk '{print $NF}' | tr -d 'v' || true
  elif [[ -x "${BIN_DIR}/vayu" ]]; then
    "${BIN_DIR}/vayu" --version 2>/dev/null | head -n1 | awk '{print $NF}' | tr -d 'v' || true
  fi
}

VER="${REQ_VER#v}"
if [[ -z "$VER" ]]; then
  VER="$(resolve_latest_version)"
fi
[[ -n "$VER" ]] || { echo "error: failed to resolve latest vayu release version from GitHub" >&2; exit 1; }

CUR="$(installed_version || true)"
if [[ "$CHECK_ONLY" -eq 1 ]]; then
  echo "platform: termux"
  echo "installed: ${CUR:-none}"
  echo "latest: ${VER}"
  if [[ "$CUR" == "$VER" ]]; then
    echo "status: up-to-date"
  else
    echo "status: update-available"
  fi
  exit 0
fi

clear_mise_cache() {
  rm -rf "$HOME/.cache/mise/github-${REPO//\//-}" "$HOME/.cache/mise/github"/*vayu* 2>/dev/null || true
}

install_via_mise() {
  if ! command -v mise >/dev/null 2>&1; then
    [[ "$INSTALL_DEPS" -eq 1 ]] && command -v pkg >/dev/null 2>&1 || return 1
    pkg install -y mise
  fi
  clear_mise_cache
  MISE_USE_VERSIONS_HOST=0 mise use -g "github:${REPO}[asset_pattern=vayu-*-${TARGET}.tar.gz,bin=vayu]@${VER}"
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
  local expected actual
  mkdir -p "$TMP_BASE" "$BIN_DIR"
  WORK_DIR="$(mktemp -d "${TMP_BASE}/vayu-install.XXXXXX")"

  echo "Downloading ${asset}..."
  curl -fsSL "${base}/${asset}" -o "${WORK_DIR}/${asset}"
  if curl -fsSL "${base}/SHA256SUMS.txt" -o "${WORK_DIR}/SHA256SUMS.txt" 2>/dev/null; then
    expected="$(awk -v f="$asset" '$2 == f || $2 == "*"f {print $1; exit}' "${WORK_DIR}/SHA256SUMS.txt")"
    if [[ -n "$expected" ]]; then
      actual="$(sha256sum "${WORK_DIR}/${asset}" | awk '{print $1}')"
      [[ "$actual" == "$expected" ]] || { echo "error: checksum mismatch for ${asset}" >&2; exit 1; }
      echo "SHA256 verified."
    fi
  fi

  tar -xzf "${WORK_DIR}/${asset}" -C "$WORK_DIR"
  install -m 755 "${WORK_DIR}/vayu-${VER}-${TARGET}/vayu" "${BIN_DIR}/vayu"
  echo "Installed vayu ${VER} -> ${BIN_DIR}/vayu"
  case ":${PATH}:" in
    *":${BIN_DIR}:"*) ;;
    *) echo "hint: add 'export PATH=\"${BIN_DIR}:\$PATH\"' to ~/.bashrc" ;;
  esac
}

if [[ "$CUR" == "$VER" && "$FORCE_UPDATE" -eq 0 ]]; then
  echo "vayu ${VER} is already installed (use --update to reinstall)."
else
  if [[ "$INSTALL_DEPS" -eq 1 && "$METHOD" != "mise" ]] && command -v pkg >/dev/null 2>&1; then
    for tool in curl tar; do
      command -v "$tool" >/dev/null 2>&1 || pkg install -y "$tool"
    done
  fi
  case "$METHOD" in
    mise)    install_via_mise ;;
    tarball) install_via_tarball ;;
    auto)
      if install_via_mise; then
        :
      else
        echo "mise unavailable or failed; falling back to verified GitHub tarball..."
        install_via_tarball
      fi
      ;;
  esac
fi

install_optional_pkgs() {
  if [[ "$WITH_API" -eq 1 ]] && ! command -v termux-clipboard-set >/dev/null 2>&1; then
    pkg install -y termux-api
  fi
  if [[ "$WITH_TESSERACT" -eq 1 ]] && ! command -v tesseract >/dev/null 2>&1; then
    pkg install -y tesseract
  fi
  if [[ "$WITH_UV" -eq 1 ]] && ! command -v uv >/dev/null 2>&1; then
    if ! pkg install -y uv >/dev/null 2>&1; then
      if command -v pip >/dev/null 2>&1; then
        pip install --prefer-binary uv
      else
        echo "hint: install uv with 'pkg install -y python && pip install --prefer-binary uv'" >&2
      fi
    fi
  fi
}

if [[ "$WITH_API" -eq 1 || "$WITH_TESSERACT" -eq 1 || "$WITH_UV" -eq 1 ]]; then
  if command -v pkg >/dev/null 2>&1; then
    install_optional_pkgs
  else
    echo "hint: Termux 'pkg' not found; skipped optional packages." >&2
  fi
fi

# Enable Termux external app execution automatically so the Vayu Android app can run installs directly.
TERMUX_PROP="${HOME}/.termux/termux.properties"
if [[ -n "${TERMUX_VERSION:-}" ]] || [[ "$(uname -o 2>/dev/null || true)" == "Android" ]]; then
  mkdir -p "${HOME}/.termux"
  if ! grep -qE '^allow-external-apps[[:space:]]*=[[:space:]]*true' "$TERMUX_PROP" 2>/dev/null; then
    echo 'allow-external-apps=true' >> "$TERMUX_PROP"
    command -v termux-reload-settings >/dev/null 2>&1 && termux-reload-settings || true
  fi
fi

install_platform_skills() {
  local raw_base="https://raw.githubusercontent.com/${REPO}/main"
  local skills_dir="${HOME}/.agents/skills"
  mkdir -p "${skills_dir}/vayu" "${skills_dir}/vayu-android"
  curl -fsSL "${raw_base}/SKILL.md" 2>/dev/null \
    | sed 's|\.agents/vayu-android/SKILL\.md|../vayu-android/SKILL.md|g' \
    > "${skills_dir}/vayu/SKILL.md" || { rm -f "${skills_dir}/vayu/SKILL.md"; return 0; }
  curl -fsSL "${raw_base}/.agents/vayu-android/SKILL.md" 2>/dev/null \
    | sed 's|\.\./\.\./SKILL\.md|../vayu/SKILL.md|g' \
    > "${skills_dir}/vayu-android/SKILL.md" || { rm -f "${skills_dir}/vayu-android/SKILL.md"; return 0; }
  echo "skills: vayu, vayu-android (${skills_dir})"
}

install_platform_skills

setup_runit_service() {
  [[ "$INSTALL_SERVICE" -eq 1 ]] || return 0
  if [[ -z "${TERMUX_VERSION:-}" ]] && [[ "$(uname -o 2>/dev/null || true)" != "Android" ]]; then
    return 0
  fi
  if ! command -v sv >/dev/null 2>&1 || ! command -v runsvdir >/dev/null 2>&1; then
    if command -v pkg >/dev/null 2>&1; then
      pkg install -y termux-services
    else
      echo "hint: install termux-services manually for runit supervision" >&2
      return 0
    fi
  fi

  local port="${VAYU_TCP_PORT:-7878}"
  local svc_dir="${PREFIX_DIR}/var/service/vayu"
  local log_dir="${PREFIX_DIR}/var/log/sv/vayu"
  mkdir -p "${svc_dir}/log" "${log_dir}"

  cat > "${svc_dir}/run" <<EOF
#!${PREFIX_DIR}/bin/sh
exec 2>&1
export PREFIX="${PREFIX_DIR}"
export HOME="${HOME}"
export TMPDIR="\${TMPDIR:-${PREFIX_DIR}/tmp}"
export PATH="\$HOME/.local/bin:\$HOME/.local/share/mise/shims:\$PREFIX/bin:\$PATH"
mkdir -p "\$TMPDIR"
command -v termux-wake-lock >/dev/null 2>&1 && termux-wake-lock || true
exec vayu daemon start --tcp 127.0.0.1:${port} --allow-prompt
EOF
  chmod 755 "${svc_dir}/run"

  cat > "${svc_dir}/log/run" <<EOF
#!${PREFIX_DIR}/bin/sh
mkdir -p "${log_dir}"
exec svlogd -tt "${log_dir}"
EOF
  chmod 755 "${svc_dir}/log/run"
  rm -f "${svc_dir}/down"

  if ! pgrep -x runsvdir >/dev/null 2>&1 && command -v runsvdir >/dev/null 2>&1; then
    setsid runsvdir -P "${PREFIX_DIR}/var/service" >/dev/null 2>&1 < /dev/null &
    sleep 1
  fi
  if pgrep -x runsvdir >/dev/null 2>&1; then
    SVDIR="${PREFIX_DIR}/var/service" sv-enable vayu >/dev/null 2>&1 || true
    SVDIR="${PREFIX_DIR}/var/service" sv up vayu >/dev/null 2>&1 || true
    SVDIR="${PREFIX_DIR}/var/service" sv restart vayu >/dev/null 2>&1 || true
    echo "service: vayu (runit enabled and started; port ${port}, logs ${log_dir})"
  else
    if ! pgrep -f "vayu daemon start" >/dev/null 2>&1; then
      setsid vayu daemon start --tcp "127.0.0.1:${port}" --allow-prompt >/dev/null 2>&1 < /dev/null &
      echo "service: vayu daemon started directly (port ${port}; runsvdir unavailable)"
    else
      echo "service: vayu configured at ${svc_dir} (daemon already running)"
    fi
  fi
}

setup_runit_service

FINAL="$(installed_version || echo "$VER")"
echo "status: ok"
echo "vayu: ${FINAL}"
echo "next: sv status vayu       # check runit service (requires new Termux session or runsvdir)"
echo "next: vayu observe --raw   # requires Self-ADB (Vayu Device tab) or Shizuku rish"
echo "next: vayu setup --models  # inspect perception & voice adapter readiness"
