#!/usr/bin/env bash
# Single-command release automation for Vayu (local or called by GitHub Actions).
# Usage:
#   ops/vayu-release.sh <patch|minor|major|X.Y.Z>
#   ops/vayu-release.sh --bump-only <patch|minor|major|X.Y.Z>
#   ops/vayu-release.sh --dry-run <patch|minor|major|X.Y.Z>
set -euo pipefail

BUMP_ONLY=0
DRY_RUN=0
SPEC=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --bump-only) BUMP_ONLY=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help)
      sed -n '2,6p' "$0"
      exit 0
      ;;
    *)
      if [[ -z "$SPEC" ]]; then
        SPEC="$1"; shift
      else
        echo "usage: $0 [--bump-only|--dry-run] <patch|minor|major|X.Y.Z>" >&2
        exit 2
      fi
      ;;
  esac
done

if [[ -z "$SPEC" ]]; then
  echo "usage: $0 [--bump-only|--dry-run] <patch|minor|major|X.Y.Z>" >&2
  exit 2
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ "$BUMP_ONLY" -eq 0 && "$DRY_RUN" -eq 0 ]]; then
  [[ -z "$(git status --porcelain)" ]] || { echo "error: git working tree dirty" >&2; exit 1; }
fi

NEW_VER="$(python3 - "$SPEC" <<'PY'
import json, re, sys
from pathlib import Path

spec = sys.argv[1].lstrip("v")
cargo_text = Path("Cargo.toml").read_text()
m = re.search(r'^version = "(\d+\.\d+\.\d+)"', cargo_text, flags=re.M)
if not m:
    sys.exit("error: could not parse version from Cargo.toml")
cur = m.group(1)
maj, minor, patch = map(int, cur.split("."))

if spec == "patch":
    nxt = f"{maj}.{minor}.{patch + 1}"
elif spec == "minor":
    nxt = f"{maj}.{minor + 1}.0"
elif spec == "major":
    nxt = f"{maj + 1}.0.0"
elif re.fullmatch(r"\d+\.\d+\.\d+([.-][0-9A-Za-z]+)*", spec):
    nxt = spec
else:
    sys.exit(f"error: invalid version or bump spec: {spec}")

def sub_file(path, fn):
    p = Path(path)
    if not p.exists():
        return
    old = p.read_text()
    new = fn(old)
    if new != old:
        p.write_text(new)

# Cargo manifests
for mf in ("Cargo.toml", "ui/Cargo.toml", "live/Cargo.toml"):
    sub_file(mf, lambda s: re.sub(r'^(version = )"[^"]+"', rf'\g<1>"{nxt}"', s, count=1, flags=re.M))

# Workspace crate versions inside lockfiles (no network needed)
for lf in ("Cargo.lock", "ui/Cargo.lock", "live/Cargo.lock"):
    sub_file(lf, lambda s: re.sub(r'(name = "vayu[^"]*"\nversion = )"[^"]+"', rf'\g<1>"{nxt}"', s))

# Android manifests (bump versionCode by 1 when version changes)
if nxt != cur:
    for am in ("mobile/AndroidManifest.rune.xml", "mobile/AndroidManifest.xml"):
        def bump_manifest(s):
            s = re.sub(
                r'(android:versionCode=")(\d+)(")',
                lambda mm: f'{mm.group(1)}{int(mm.group(2)) + 1}{mm.group(3)}',
                s,
                count=1,
            )
            return re.sub(r'(android:versionName=")[^"]+(")', rf'\g<1>{nxt}\g<2>', s, count=1)
        sub_file(am, bump_manifest)

# site/package.json
def bump_pkg_json(s):
    return re.sub(r'("version":\s*")[^"]+(")', rf'\g<1>{nxt}\g<2>', s, count=1)
sub_file("site/package.json", bump_pkg_json)

# Docs, README, issue template
doc_files = [
    "README.md",
    ".github/ISSUE_TEMPLATE/bug_report.yml",
    "site/src/content/docs/index.mdx",
    "site/src/content/docs/guides/android-termux.mdx",
    "site/src/content/docs/guides/packaging-releases.mdx",
    "site/src/content/docs/reference/platforms.mdx",
    "site/src/content/docs/start/install.mdx",
]
for df in doc_files:
    sub_file(df, lambda s: s.replace(cur, nxt))

# PKGBUILD pkgver (preserve inline # renovate comment; reset pkgrel=1)
def bump_pkgbuild(s):
    s = re.sub(r'^pkgver=\S+', f'pkgver={nxt}', s, count=1, flags=re.M)
    return re.sub(r'^pkgrel=.*', 'pkgrel=1', s, count=1, flags=re.M)
sub_file("packaging/vayu-bin/PKGBUILD", bump_pkgbuild)

print(nxt)
PY
)"

if [[ "$BUMP_ONLY" -eq 1 ]]; then
  echo "$NEW_VER"
  exit 0
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "Dry-run bumped to v${NEW_VER}:"
  git diff --stat
  exit 0
fi

bash -n ops/*.sh mobile/build.sh
cargo test --workspace
cargo run -q -p vayu-cli -- skill --check SKILL.md

git add -u
git commit -m "chore(release): bump version to ${NEW_VER}"
git tag -a "v${NEW_VER}" -m "v${NEW_VER}"
git push origin main "v${NEW_VER}"
echo "Pushed v${NEW_VER} (builds, GitHub Release, AUR publish, and PKGBUILD sync run in CI)."
echo "Watch with: gh run list --repo 1bharath-yadav/vayu --limit 5"
