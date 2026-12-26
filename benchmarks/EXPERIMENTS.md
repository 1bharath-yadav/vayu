# Vayu Experiments Log

Measured record of tested grounding, voice, and runtime approaches across **Android/Termux** (`23122PCD1I`, Snapdragon `aarch64`, 7.1 GB RAM, Android 17 / HyperOS) and **Linux** (`i5-13500H` + Intel Iris Xe, Arch / Hyprland `1920×1080`) so rejected ideas are not re-tested.

## Summary: Adopted vs. Rejected

| Experiment | Platform | Verdict | Measured Result | Why |
| --- | :---: | :---: | --- | --- |
| **Linux `grim -l 0` + skip `encode_png` on `--raw` + `NoCompression` temp PNG** | Linux | **Adopted** | `observe.raw_dhash`: **`1,985.8 → 78.7 ms`** (**25.2×**); `observe.default`: **`5,137.8 → 2,627.6 ms`** (**1.96×**); `observe.no_ax_ocr`: **`5,434.5 → 2,602.3 ms`** (**2.09×**) | Eliminated default zlib re-encoding on 8.3 MB RGBA frames and `grim` zlib compression |
| **Warm `oa` daemon on `vayu observe --deep`** | Linux | **Adopted** | `4,542–4,835 ms` (`--no-daemon`) → **`779.4 ms`** warm (**6.2×**) | Removed hardcoded `--no-daemon` in `build_oa_deep_args()`; cold run 1 is `4.39 s` |
| **`OMP_THREAD_LIMIT=1` on `tesseract`** | Cross-platform | **Adopted** | Standalone `1920×1080`: `4.01 s` (16t, `sys 2.60 s`) → **`2.24 s`** (1t, `sys 0.12 s`, **1.8×**) | Eliminates OpenMP thread contention / 22× less kernel sys time |
| **In-process `VayuAccessibilityService` (`127.0.0.1:7880/dump`)** | Android | **Adopted** | `/dump`: **`18.7–46.5 ms`**; `vayu observe`: **`p50 = 110.1 ms`** (`0` bytes PNG) | **24.7× faster** than `--no-ax` Tesseract (`2,725.2 ms`), exact pixel bounds on Views + Jetpack Compose |
| **Root-bounds dimension inference (`[0,0][W,H]`)** | Android | **Adopted** | `vayu observe`: **`276.8 → 58.0 ms`** (**4.77×**) | Skips spawning `adb exec-out wm size` subprocess on Fast AX fast path |
| **`uiautomator dump /dev/tty` subprocess** | Android | **Rejected** | **`2,530 ms`**, `33` bytes (empty/suppressed on HyperOS) | Slow subprocess spawn and unreliable across OEM ROMs; replaced by Fast AX `:7880` |
| **Tesseract OCR (`eng` TSV)** | Android | **Adopted (fallback)** | `1,320–1,887.8 ms` (`1220×2712`), noisy status-bar glyphs, misses icons | Useful only as sparse/WebView/canvas fallback via `--no-ax` or hybrid merge |
| **`SmolVLM2-500M-Q8_0` (`llama-mtmd-cli`, `--image-max-tokens 64`)** | Android | **Semantic-only** | `19–29 s`; loops `{"x":100,"y":100}` for bboxes | Reads screen text semantically; cannot ground coordinates |
| **`MediaProjection` `:7879` capture bridge** | Android | **Rejected** | Required per-session screen-record prompt + Android 17 IPv6 loopback trap | Replaced by Termux Self-ADB (`127.0.0.1:5555`) + Fast AX (`127.0.0.1:7880`) |
| **`OmniParser Icons` UI toggle (`KEY_VISION_LAYERS`)** | Android | **Rejected (removed)** | No model or runner on Android/Windows; toggle had zero effect | Cosmetic-only outside Linux `oa-openvino`; replaced with honest Observe Pipeline status |
| **`sherpa-onnx` v1.13.8 (Piper int8 + Whisper tiny int8)** | Cross-platform | **Adopted (pinned)** | TTS: `2.08–3.79 s` (RTF `0.56`); STT: **`2.07–2.60 s`** (verbatim) | Zero Python, zero daemon; **must pin v1.13.8** on Termux (`v2.0+` removed built-in `espeak-ng`) |
| **`silero_vad.onnx` via `sherpa-onnx-vad`** | Cross-platform | **Adopted** | `< 1 s` (`2.1 MB`) | Requires 16 kHz mono WAV input |
| **`hex` as cross-platform default** | Cross-platform | **Rejected (removed)** | Linux-desktop-only & heavy | Replaced with `sherpa-onnx` + `openai-http` + `sarvam` + `termux-api` |
| **`omp` on native Android Termux** | Android | **Rejected** | Fails (`Unsupported platform: android-arm64`), `glibc-runner` absent | Use `codex` (`pkg install -y codex`) or `claude` (`claude-code-termux`) |
| **Linux AT-SPI accessibility** | Linux | **Forbidden** | — | Omarchy rule: Linux strictly uses `grim` + OpenVINO + RapidOCR (`oa`) |

## Recommended Stack by Platform (from Measured Data)

| Platform | Observer (Speed / Accuracy) | OCR / Vision Models | Voice Stack | Agent CLI |
| --- | --- | --- | --- | --- |
| **Linux (`i5-13500H` + Iris Xe)** | `grim -l 0` (`84.4 ms` `--raw --dhash`); `oa-openvino` (`--deep`) | OpenVINO `ch_PP-OCRv4` + YOLOv9-E (`oa`); fallback `tesseract-tsv` (`2.44 s`) | `sherpa-onnx` v1.13.8 + `silero-vad` (or `sarvam` for Indic) | `omp`, `codex`, `claude`, `opencode` |
| **Android / Termux (`aarch64`)** | **`Fast AX :7880`** (`110.1 ms` p50, `0` bytes PNG, default) | `tesseract` (`2.73 s`, sparse/WebView fallback only); `SmolVLM2-500M` semantic-only (`19–29 s`) | `sherpa-onnx` v1.13.8 (`piper-en-int8` `4.30 s`, `whisper-tiny-int8` `1.92 s`) + `silero-vad` + `sarvam` | `codex`, `claude` (`omp` unsupported) |
| **Windows (`x86_64`, pending live run)** | `ax-win-uia` (cached foreground UIA) + GDI `BitBlt` | `tesseract` / `rapidocr-uv` (DirectML/CPU) / `llama-mtmd-vlm` | `sherpa-onnx` + `silero-vad` + `sarvam` | `codex`, `claude`, `opencode`, `omp` |
