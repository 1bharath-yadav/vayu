# Vayu Benchmarks — Agent Operating Rules

## Purpose
Benchmarks drive every stack choice in `vayu`. Do not guess which model, ONNX runtime, observer, or tool is best — measure it on real hardware and act on the numbers.

## Rules

1. **Recommend per platform from measured data:**
   - After benchmarking a platform, explicitly recommend the winning **models, ONNX/GGUF runtimes, observers, and CLI tools** for that platform across **speed (p50/p95 ms), accuracy, and reliability**.
   - Keep recommendations synced with `docs/platforms.md` and `.agents/vayu-<platform>/SKILL.md`.
   - Never assume a winner on one platform (e.g., Linux Intel Iris Xe OpenVINO) applies to another (e.g., Android/Termux ARM64 or Windows DirectML).

2. **Eliminate proven bottlenecks:**
   - When benchmarks expose a severe bottleneck or dead/flaky fallback (e.g., Android `uiautomator dump` at `2,530 ms`/empty vs. Fast AX at `19–58 ms`, or unoptimized `wm size` subprocess spawns), **fix or remove it** instead of leaving slow paths in the hot loop.
   - Record every rejected approach in `EXPERIMENTS.md` with its exact numbers so future agents never re-introduce or re-test it.

3. **Disciplined measurement loop:**
   - Always run release binaries (`target/release/vayu` or `~/.local/bin/vayu`) via `python3 benchmarks/bench.py --tier <tier> --runs N --out <tmp.json>`.
   - Report **p50**, **p95**, success rate, and payload/element counts — never cite a single unrepeated timing.
   - Gate regressions with `python3 benchmarks/compare.py benchmarks/results/<baseline>.json <tmp.json>` (default: **15% p50 slowdown**).
   - Commit clean hardware baselines under `benchmarks/results/` (keep files at `depth <= 3`); send scratch runs to `/tmp/` or `.artifacts/`.

4. **Platform guardrails:**
   - **Linux:** never use AT-SPI; benchmark `grim` + `oa-openvino` / `rapidocr-uv` / `tesseract`.
   - **Android/Termux:** test Fast AX (`127.0.0.1:7880`), Self-ADB (`127.0.0.1:5555`), `--no-ax` OCR, and pinned `sherpa-onnx` v1.13.8.
   - **Windows:** test Win32 UIA (`ax-win-uia`), GDI `BitBlt`, and DirectML/Vulkan adapters.
