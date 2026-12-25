#!/usr/bin/env bash
# Frequently used developer check script: test, Windows cross-check, UI snap, depth check.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

echo "==> Checking max depth <= 3 (excluding mobile/)"
bad=$(find . -not -path './.git*' -not -path './target*' -not -path './ui/target*' -not -path './mobile*' -type f | awk -F/ 'NF>4{print}')
[[ -z "$bad" ]] || { echo "Too deep:\n$bad" >&2; exit 1; }

echo "==> Running Rust workspace tests"
cargo test --workspace

echo "==> Cross-checking Windows target"
cargo check --workspace --target x86_64-pc-windows-gnu

echo "==> Verifying SKILL.md sync"
cargo run -q -p vayu-cli -- skill --check SKILL.md

echo "==> Rendering headless Rune HUD snapshot"
cargo run --manifest-path ui/Cargo.toml -- --window overlay-0 --snap /tmp/vayu-hud.png --at 0.6 --size 1280x160
ls -lh /tmp/vayu-hud.png
