# Vayu Mobile (Android)

Zero-Gradle Kotlin companion app (`dev.vayu.bubble`) with a draggable floating overlay bubble, live desktop daemon bridge, multi-agent runtime launcher (`omp`, `claude`, `codex`, `opencode`), and device GPU inference capability probe.

*Note: The `depth <= 3` repo rule is relaxed for `mobile/` only (`mobile/src/dev/vayu/bubble/*.kt`).*

## Build & Install (Waydroid / ADB)

```bash
bash mobile/build.sh --install
adb reverse tcp:7878 tcp:7878
vayu daemon start --tcp 127.0.0.1:7878
```

Requires `$ANDROID_HOME` (or `~/.local/share/android-sdk`) with `platforms/android-33` and `build-tools/34.0.0`, `kotlinc`, OpenJDK 21, and `python3`. Output APK is ~790 KB (no Gradle cache, no NDK bloat).

## Android GPU Inference Research Summary (2026)

| Stack | Model Format | GPU / NPU Backend | Best Fit |
| --- | --- | --- | --- |
| **LiteRT / LiteRT-LM** | `.tflite` / flatbuffer | OpenCL (primary), OpenGL fallback, TPU/NPU delegates | Widest Android support, Kotlin `CompiledModel.Options(GPU, CPU)` API (`litert:2.4.1`, `litert-gpu:2.4.1`). |
| **llama.cpp (GGML)** | `.gguf` | `GGML-Vulkan`, `GGML-OpenCL` | Cross-vendor local LLMs (Gemma/Qwen/Llama) in Termux or NDK (`-DGGML_VULKAN=ON`). |
| **ExecuTorch** | `.pte` | Vulkan, Qualcomm QNN delegate | PyTorch-exported edge models on flagship Android. |
| **Qualcomm QNN** | Compiled blobs | Hexagon NPU, Adreno GPU | Snapdragon 8 Gen 3 / 8 Elite (~3× decode speedup over mobile GPU). |

- **Prefill vs Decode:** Mobile GPUs shine in compute-bound **prefill**; **decode** is LPDDR5 memory-bandwidth-bound (where Hexagon/Tensor NPUs often pull ahead).
- **Waydroid note:** Waydroid runs `x86_64` over host Mesa/Vulkan; keep heavy inference on the host `vayu` / OpenVINO / Iris Xe daemon via RPC and use `DeviceGpuProbe` to recommend the right backend per device.

## Running Coding Agent Runtimes on Android

1. **Remote RPC Bridge (Recommended):** Run `vayu` daemon + `omp --mode rpc` / `opencode serve` / `claude` / `codex` on your desktop or VPS and control over `adb reverse tcp:7878 tcp:7878`, LAN, or Tailscale. Zero mobile RAM/battery melt.
2. **`omp` (Oh My Pi) local:** Native on ARM64 via Termux glibc (**no PRoot**):
   ```bash
   pkg update && pkg install -y glibc-runner git && npm i -g omp-termux
   ```
3. **`claude` (Claude Code) local:** Needs glibc userland — use `proot-distro` Ubuntu or Android 15+ AVF Debian VM:
   ```bash
   pkg install -y proot-distro && proot-distro install ubuntu
   proot-distro login ubuntu -- bash -c 'curl -fsSL https://claude.ai/install.sh | bash'
   ```
4. **`codex` (OpenAI Codex CLI) local:** Use bionic-compatible Termux fork (`@aryanxispe/codex-termux`) or `@openai/codex` inside `proot-distro debian`.
5. **Android 12+ anti-kill fix (prevents signal 9 kills of child processes):**
   ```bash
   adb shell settings put global max_phantom_processes 2147483647
   ```
