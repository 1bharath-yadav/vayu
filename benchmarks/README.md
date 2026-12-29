# Benchmarks

These runs measure Vayu commands on a specific device and configuration. They are not apples-to-apples performance rankings against other products: capture backends, models, hardware, and workloads differ. Compare only matching benchmark names and metadata, and inspect attempt/success counts as well as latency. Grounding accuracy is reported only when an explicit ground-truth input is supplied; timing data alone does not establish accuracy.

Reproducible cross-platform performance benchmarks for `vayu`, mirroring the disciplined style of `omarchy-automation/benchmarks` using **pure Python stdlib** (runs identically on Linux, Windows, and Android/Termux with zero extra dependencies and keeps all files within the repo's `depth <= 3` rule).

## Tiers

1. **`micro`**: CLI cold-start & hot paths (`--version`, `status`, `config show`, `voice filter`, `safety check`).
2. **`observe`**: Grounding latency by mode (`observe` default Fast AX/vision, `--raw --dhash`, `--no-ax` OCR fallback).
3. **`voice`**: `voice status` plus live `sherpa-onnx` TTS/STT round-trip when `sherpa-onnx-offline*` binaries are installed.
4. **`daemon`**: Loopback TCP RPC latency (`ping`, `state`, `get_history`).

## Commands

```sh
# Run full suite and save JSON
python3 benchmarks/bench.py --tier all --runs 10 --out /tmp/vayu-bench.json

# Run a single tier
python3 benchmarks/bench.py --tier observe --runs 5
python3 benchmarks/bench.py --tier voice

# Compare candidate run against a committed baseline (default: 15% p50 regression gate)
python3 benchmarks/compare.py benchmarks/results/android-termux-aarch64.json /tmp/vayu-bench.json
```

Committed hardware baselines live in `results/` (`linux-x86_64.json`, `android-termux-aarch64.json`). Raw/temporary runs go under `/tmp/` or `.artifacts/` (never commit scratch runs).

See [EXPERIMENTS.md](EXPERIMENTS.md) for the measured log of adopted vs. rejected approaches across platforms.
