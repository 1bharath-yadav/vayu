#!/usr/bin/env bash
# Print next release commands or verify tag readiness before cutting a GitHub release + AUR bump.
set -euo pipefail
VER="${1:-}"
if [[ -z "$VER" ]]; then
  echo "usage: $0 <semver> (e.g. 0.2.0)" >&2
  exit 2
fi
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

[[ -z "$(git status --porcelain)" ]] || { echo "error: git working tree dirty" >&2; exit 1; }
cargo test --workspace
cargo run -q -p vayu-cli -- skill --check SKILL.md
git tag -a "v${VER}" -m "v${VER}"
git push origin main "v${VER}"
echo "Pushed tag v${VER}. Watch CI/Release with: gh-axi run list -R 1bharath-yadav/vayu"
