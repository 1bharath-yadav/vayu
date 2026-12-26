# Platform Support & Feature Matrix

This page lists which `vayu` commands work natively on each platform, what requires extra permissions (like Shizuku or root on Android), and links to set them up.

## Feature Matrix

| Command / Feature | Linux (Hyprland) | Linux (Wayland/X11) | Windows | Android / Termux (unprivileged) | Android / Termux (Shizuku `rish` or root `su`) |
| --- | :---: | :---: | :---: | :---: | :---: |
| `vayu status` / `config` / `warm` / `stream status` | Yes | Yes | Yes | Yes | Yes |
| `vayu daemon start` (Unix socket + TCP) | Yes | Yes | TCP | Yes (`$TMPDIR/vayu.sock`) | Yes (`$TMPDIR/vayu.sock`) |
| `vayu ask` (`codex`, `omp`, `claude`, `opencode`) | Yes | Yes | Yes | Yes | Yes |
| `vayu daemon` `"prompt"` RPC (`--allow-prompt` / token) | Yes | Yes | Yes | Yes | Yes |
| `vayu observe` (`--raw`, `--dhash`, `--save`, `--cell`) | Yes (`grim`) | Yes (`grim`/`scrot`) | Yes (GDI) | No (OS blocked) | **Yes** (`screencap -p`) |
| `vayu observe --ascii` (OCR grounding) | Yes (`tesseract`) | Yes (`tesseract`) | Yes (`tesseract`) | No (OS blocked) | **Yes** (with `tesseract`) |
| `vayu act click/drag/scroll/type/press/combo` | Yes (`ydotool`/`wtype`) | Yes (`ydotool`/`xdotool`) | Yes (`SendInput`) | No (OS blocked) | **Yes** (`input` cmd) |
| `vayu act paste` (clipboard) | Yes (`wl-copy`) | Yes (`xclip`) | Partial | Yes (`termux-api`) | Yes (`termux-api`) |
| `vayu windows` / `workspace` / `window` | Yes (IPC) | Yes (`wmctrl`) | Yes (Win32) | No | No |
| `vayu swarm` (`herdr` / `tmux` + git worktrees) | Yes | Yes | No | Yes (`tmux`) | Yes (`tmux`) |
| `vayu voice` (Sarvam / Phonon / Termux:API) | Yes | Yes | Partial | Yes (`termux-api`/Sarvam) | Yes (`termux-api`/Sarvam) |
| `vayu safety` / `audit` / `skill` / `setup` | Yes | Yes | Yes | Yes | Yes |
| Desktop HUD (`vayu-ui`) | Yes (layer-shell) | Yes (X11) | Planned | Use Android APK | Use Android APK |
| Android Bubble & Chat APK (`dev.vayu.bubble`) | — | — | — | Yes | Yes |
| `vayu commands` / `run` / `annotate` / `--deep` | Yes (via `oa`) | — | — | — | — |

> **Note:** Android does not expose desktop window lists or workspace switching to Termux, even with Shizuku or root. Use `vayu observe` + `vayu act` instead of `vayu windows` on Android.

---

## Android / Termux Setup Links

### 1. Termux & Termux:API
- **Termux:** <https://github.com/termux/termux-app/releases> (use GitHub/F-Droid builds, not Play Store)
- **Termux:API:** <https://github.com/termux/termux-api/releases>
- Inside Termux:
  ```bash
  pkg install -y termux-api
  echo 'allow-external-apps=true' >> ~/.termux/termux.properties
  termux-reload-settings
  ```
- Optional Android 12+ background-kill fix (run from PC over ADB):
  ```bash
  adb shell settings put global max_phantom_processes 2147483647
  ```

### 2. Install / Update `vayu` (one-line idempotent installer)
- Releases include native bionic `vayu-<ver>-aarch64-linux-android.tar.gz` (no `glibc-runner` needed):
  ```bash
  # Install or update (curl or wget)
  curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash
  wget -qO- https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash

  # With optional Android helpers (termux-api + tesseract + uv)
  curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --with-api --with-tesseract --with-uv

  # Check version / force update
  curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --check
  curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --update
  ```
- Under the hood this clears stale `mise-versions.jdx.dev` cache, passes `MISE_USE_VERSIONS_HOST=0`, and falls back to a SHA256-verified GitHub tarball in `~/.local/bin`.

### 3. Enable `vayu observe` on Android (3 options)

**Option A — Built-in Android Screen Capture permission (`MediaProjection`, easiest, no root/Shizuku):**
1. Open the **Vayu** app → **Device** tab → tap **Allow Screen**.
2. Approve the standard Android screen-recording prompt (**Start now** / **Entire screen**).
3. `ScreenCaptureService` runs a loopback-only PNG server on `127.0.0.1:7879` — `vayu observe` reads it automatically (add `pkg install -y tesseract` for OCR labels).

**Option B — Shizuku (no root; also enables `vayu act` taps/swipes):**
- **Shizuku guide:** <https://shizuku.rikka.app/guide/setup/>
- **Shizuku releases:** <https://github.com/RikkaApps/Shizuku/releases>
- Steps:
  1. Install and start **Shizuku** (Wireless debugging on Android 11+, or `adb shell sh /sdcard/Android/data/moe.shizuku.privileged.api/start.sh`).
  2. In Shizuku app → **Use Shizuku in terminal apps** → export `rish` and `rish_shizuku.dex` into Termux (e.g. `$PREFIX/bin/rish`, `chmod +x`).
  3. Install Tesseract for OCR text grounding:
     ```bash
     pkg install -y tesseract
     ```
  4. Verify:
     ```bash
     rish -c "wm size"
     vayu observe --raw --dhash
     vayu observe --ascii
     ```
  - On rooted devices with `su` on `PATH`, `vayu` falls back to `su -c` automatically when `rish` is not present.

### 4. Agent CLIs in Termux
- **Codex:** `pkg install -y codex` (fallback: `npm i -g @aryanxispe/codex-termux`)
- **Claude Code:** <https://github.com/gtbuchanan/claude-code-termux>
  ```bash
  curl -fsSL https://raw.githubusercontent.com/gtbuchanan/claude-code-termux/main/install.sh | bash
  ```
- **Oh My Pi (`omp`):**
  ```bash
  pkg install -y glibc-repo && pkg update -y && pkg install -y glibc-runner nodejs-lts git && npm i -g omp-termux
  ```

### 5. Desktop Daemon vs. Local Termux Daemon (Port `7878`)
Pick **one** per port so they don't collide:

- **Option A — Run daemon on your PC, connect phone over USB:**
  ```bash
  # On PC
  adb reverse tcp:7878 tcp:7878
  vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt
  ```
- **Option B — Run daemon directly inside Termux on your phone:**
  ```bash
  # Remove any active adb reverse holding port 7878 on the phone (from PC if needed):
  adb reverse --remove tcp:7878

  # In Termux (v0.5.0 workaround: pass XDG_RUNTIME_DIR="$TMPDIR"; fixed natively on main / v0.5.1+)
  XDG_RUNTIME_DIR="$TMPDIR" vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt
  ```
  (Or bind another port like `--tcp 127.0.0.1:7879` and update the endpoint in the app's **Device** tab.)

---

## Perception & Voice Model Adapters (by Platform)

Inspect live adapter readiness anytime with:
```bash
vayu setup --models
vayu voice status
```

| Adapter / Model | Linux (Intel Iris Xe / CPU) | Windows (DirectML / CPU) | Android / Termux (ARM64) | Notes |
| --- | :---: | :---: | :---: | --- |
| **`oa-openvino`** (`icon_detect_v3`, `omniparser_v2_icon`, `siglip2_icon`) | **Yes** (`--deep`) | — | — | Linux desktop `oa` bridge only; not available on Android/Windows. |
| **`llama-mtmd-vlm`** (`llama-mtmd-cli` + `mmproj*.gguf`) | Yes (`Vulkan/CPU`) | Yes (`Vulkan/DirectML/CPU`) | **Yes** (`Vulkan/OpenCL/NEON`) | Local VLM UI grounding fallback for `--deep` (e.g. `Qwen2.5-VL-3B` or `SmolVLM2-500M` GGUF + `mmproj`). |
| **`rapidocr-uv`** (`rapidocr-onnxruntime`) | Yes (`uv` venv) | Yes (`uv` venv) | Experimental | Runs from `~/.local/share/vayu/venv` via `uv`. Better UI text than Tesseract. |
| **`tesseract`** | Yes | Yes | **Yes** (`pkg install tesseract`) | Zero-ML default TSV OCR fallback. |
| **`raw-grid`** (`dhash`, `A1..H8`, `dirty_tiles`) | Yes | Yes | **Yes** | Pure Rust, zero external tools. |
| **`whisper-cli`** (`whisper.cpp`, `ggml-*.bin`) | Yes | Yes | **Yes** (CMake/Vulkan) | Wired via `vayu voice stt file.wav --provider whisper`. |
| **`sherpa-onnx`** (Moonshine, Whisper, Piper, Silero) | Yes (`uv` venv) | Yes (`uv` venv) | Yes (`termux-shared` / `uv`) | Best cross-platform offline speech toolkit. |
| **`silero-vad`** (`silero_vad.onnx`) | Yes | Yes | Yes | Detected in `~/.local/share/vayu/models/` or `omarchy-automation/models/`. |
| **`sarvam`** (`saaras:v4` / `bulbul:v4-flash`) | Yes | Yes | **Yes** | Best Telugu + English codemix with zero mobile RAM use. |

### Local VLM Grounding on Android (`llama.cpp` — no OpenVINO needed)
OpenVINO does **not** ship for Android/ARM64 Termux. Instead, `vayu observe --deep` falls back automatically to **`llama-mtmd-cli`** when you place a multimodal GGUF pair in `~/.local/share/vayu/models/`:
```bash
pkg install -y llama-cpp
pkg install -y llama-cpp-backend-vulkan || true   # optional GPU offload
mkdir -p ~/.local/share/vayu/models
# Place a quantized VLM + matching mmproj file there, e.g.:
#   SmolVLM2-500M-Instruct-Q4_K_M.gguf + mmproj-SmolVLM2-500M-f16.gguf   (low RAM)
#   Qwen2.5-VL-3B-Instruct-Q4_K_M.gguf + mmproj-Qwen2.5-VL-3B-f16.gguf   (best grounding)
vayu setup --models     # confirms llama-mtmd-vlm: available = true
vayu observe --deep --ascii
```

### `uv` on Termux (important caveat)
`uv` is not in Termux's default `pkg` repo and the standard `curl | sh` installer targets glibc Linux. The **Setup** tab installs `uv` cleanly using `pkg` → `pip` → `cargo install uv`, and always isolates Python packages (`sherpa-onnx`, `moonshine-tiny`, `rapidocr-onnxruntime`) inside `~/.local/share/vayu/venv` using `uv venv` / `uv pip install` (falling back to `python3 -m venv` when `uv` is not yet installed).
