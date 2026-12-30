# Platform Support & Feature Matrix

This page lists which `vayu` commands work natively on each platform, what requires extra permissions (like Shizuku or root on Android), and links to set them up.

## Feature Matrix

| Command / Feature | Linux (Hyprland) | Linux (Wayland/X11) | Windows | Android / Termux (unprivileged) | Android / Termux (Self-ADB `:5555`, Shizuku `rish`, or root `su`) |
| --- | :---: | :---: | :---: | :---: | :---: |
| `vayu status` / `config` / `warm` / `stream status` | Yes | Yes | Yes | Yes | Yes |
| `vayu daemon start` (Unix socket + TCP) | Yes | Yes | TCP | Yes (`$TMPDIR/vayu.sock`) | Yes (`$TMPDIR/vayu.sock`) |
| `vayu ask` (`codex`, `claude`, `opencode`, `omp`, `agy`) | Yes | Yes | Yes | Yes (`omp` desktop-only) | Yes (`omp` desktop-only) |
| `vayu daemon` `"prompt"` RPC (`--allow-prompt` / token) | Yes | Yes | Yes | Yes | Yes |
| `vayu observe` (`--raw`, `--dhash`, `--save`, `--cell`) | Yes (`grim-ppm`, fallback `grim-png`) | Yes (`grim-ppm`/`scrot`) | Yes (`gdi`, `PER_MONITOR_AWARE_V2`) | No (OS blocked) | **Yes** (`screencap-raw`, fallback `screencap -p`; reports `capture_transport`) |
| `vayu observe --ascii` (AX + OCR hybrid) | Yes (`tesseract`, no AT-SPI) | Yes (`tesseract`, no AT-SPI) | **Yes** (`ax-win-uia` + `tesseract` hybrid) | **Yes** (Fast AX :7880 (bearer-auth)) | **Yes** (Fast AX :7880 (bearer-auth) + `tesseract` hybrid) |
| `vayu observe --deep` (VLM grounding fallback) | Yes (`oa-openvino` / `llama-mtmd-vlm`) | Yes (`llama-mtmd-vlm`) | Yes (`llama-mtmd-vlm`) | No (OS blocked) | **Yes** (`llama-mtmd-vlm`, semantic only on 500M) |
| `vayu act click / dblclick / drag` | Yes (`ydotool`/`wtype`) | Yes (`ydotool`/`xdotool`) | Yes (`SendInput`) | No (OS blocked) | **Yes** (`input tap/swipe`; right-click = long-press) |
| `vayu act scroll` (2D `dx`/`dy`) | Yes (`ydotool`) | Yes (`xdotool`) | Yes (`SendInput`) | No (OS blocked) | **Yes** (`input swipe` horizontal + vertical) |
| `vayu act type` (multi-line) | Yes (`wtype`/`ydotool`) | Yes (`xdotool`) | Yes (`SendInput`) | No (OS blocked) | **Yes** (`input text` + Enter `66` on `\n`) |
| `vayu act press / combo` | Yes (`ydotool`/`wtype`) | Yes (`xdotool`) | Yes (`SendInput`) | No (OS blocked) | **Yes** (`keyevent` + `keycombination`; `ctrl+c/v/x` native) |
| `vayu act paste` (clipboard save/restore) | Yes (`wl-copy`) | Yes (`xclip`) | Partial | Clipboard only (`termux-api`) | **Yes** (`termux-api` + `KEYCODE_PASTE` `279`) |
| `vayu act run` (JSON batch macros) | Yes | Yes | Yes | No (OS blocked) | **Yes** (same `act` primitives) |
| `vayu act click-text "<label>"` (1-turn find & click) | Yes (`ocr`) | Yes (`ocr`) | Yes (`ax-win-uia` + `ocr`) | Yes (Fast AX :7880 (bearer-auth)) | Yes (Fast AX :7880 (bearer-auth) + `ocr`) |
| `vayu windows` / `workspace` / `window` | Yes (IPC) | Yes (`wmctrl`) | Yes (Win32) | No | No |
| `vayu swarm` (`herdr` / `tmux` + git worktrees) | Yes | Yes | No | Yes (`tmux`) | Yes (`tmux`) |
| `vayu voice` (`sherpa-onnx` / `ollama` / Sarvam / Android native) | Yes | Yes | Yes | Yes (Android app/`sherpa-onnx`/Sarvam) | Yes (Android app/`sherpa-onnx`/Sarvam) |
| `vayu safety` / `audit` / `skill` / `setup` | Yes | Yes | Yes | Yes | Yes |
| Desktop App & Overlay (`vayu-ui`, Rune) | **Yes** (Full desktop app + `--hud-only`/`--with-hud`) | **Yes** (Full desktop app + X11 overlay) | **Yes** (Rune desktop app; TCP RPC + PowerShell pickers) | — | — |
| Android Bubble & Chat APK (`dev.vayu.bubble`) | — | — | — | Yes | Yes |

> **Note:** `vayu` is **standalone** (zero `oa` delegation). Android does not expose desktop window lists or workspace switching; use `vayu observe` + `vayu act` (including `click-text`, `click`, `dblclick`, right-click long-press, `drag`, 2D `scroll`, multi-line `type`, `press`, `combo`, `paste`, and `run` batch macros) instead.

---

## App Surfaces, Artifacts & Workspace Matrix

Every daemon shares the local RPC surface over a permission-restricted Unix socket. TCP RPC requires a bearer token and allows only the remote-safe method set; desktop window and raw input methods are rejected. UI surfaces differ by platform. See [artifacts.md](artifacts.md) for artifact serving details.

| Feature / Subsystem | Linux (CLI + `vayu-ui`) | Windows (CLI) | Android / Termux (CLI + APK `dev.vayu.bubble`) |
| --- | :---: | :---: | :---: |
| **Sessions & Chat History** (RPC + persistent store) | **Full UI** (`vayu-ui` Rune sidebar, search, switch, delete) | **Full UI** (`vayu-ui` Rune) | **Full UI** (sidebar drawer, search, switch, delete) |
| **Projects** (`cwd`, instructions, default agent) | **Full UI** (`vayu-ui` Rune create/delete/open chat + `zenity`/`kdialog`) | **Full UI** (`vayu-ui` Rune + PowerShell picker) | **Full UI** (create/edit/delete, project-scoped sessions) |
| **Skills & Plugins** (primary + on-demand, local/remote) | **Full UI** (`vayu-ui` toggle/delete/import) + `.agents/vayu-linux/` | **Full UI** (`vayu-ui`) + `.agents/vayu-windows/` | **Full UI** (toggle, delete, `skills.sh` search/install, file/folder import) + `.agents/vayu-android/` |
| **Agent Config** (`codex`, `claude`, `opencode`, `omp`, `agy`) | **Full UI** (`vayu-ui` Settings → Agents) | **Full UI** (`vayu-ui` Settings → Agents) | **Full UI** (per-agent settings, `omp` unavailable on ARM64) |
| **Swarm Visualization & Config** (Firstmate-style crew) | **Full UI** (`vayu-ui` Chat/Swarm toggle + HUD overlay pulses) | **UI** (`vayu-ui` constellation; backend swarm TBD) | **Full UI** (Chat/Swarm toggle, interactive orbit, click-to-open session, config tab) |
| **Artifacts Backend** (Concept Schema v2, custom presets, `jobs.json` persistence, storage cleanup) | **Yes** (CLI / RPC) | **Yes** (CLI / RPC) | **Yes** (CLI / RPC + Full UI) |
| **Loopback HTTP + SSE Server** (`127.0.0.1:7881`, 128-bit boot token, multi-asset, CSP) | **Yes** (Chrome `--app=` launcher) | **Yes** (system browser launcher) | **Yes** (System WebView **and** Chrome fallback) |
| **Artifacts Runner UI** (Showcase → Runner, concept drawer `◫`, Preview/Run/Automate, saved presets, animations) | **Full UI** (`vayu-ui` Rune + browser for HTML artifacts) | **Full UI** (`vayu-ui` Rune + browser for HTML artifacts) | **Full UI** (shared Rune `ui/artifacts_view.rs` + `WebViewActivity.kt`) |
| **Direct Output Folder & Rename Templates** (`output_dir` on single & batch jobs, no hidden `/tmp` when chosen) | **Full UI** (`~/Downloads/Vayu` default + `zenity`/`kdialog` picker) | **Full UI** (`%USERPROFILE%\Downloads\Vayu` + PowerShell picker) | **Full UI** (persisted default `/storage/emulated/0/Download/Vayu`, `Folder` picker, `{stem}_{preset}.{ext}`) |
| **Built-in Artifact `ffmpeg-studio`** (6 concepts, `share_accept: video/*, audio/*`) | Yes (`ffmpeg`) | Yes (`ffmpeg`) | **Yes** (`pkg install ffmpeg`) |
| **Built-in Artifact `audio-cleaner`** (GTCRN `sherpa-onnx-offline-denoiser` v1.13.8 + `ffmpeg`, `share_accept: audio/*`) | Yes (if bins present) | Partial (see dep install note) | **Yes** (prebuilt Termux binary + 536 KB `gtcrn_simple.onnx`) |
| **Built-in Artifact `yt-dlp-grab`** (`bv*+ba/b`, `download-audio` M4A, live `list-formats`, auto JS runtime, `share_accept: text/plain`) | Yes (`yt-dlp`, `ffmpeg`, `python3`) | Yes (`yt-dlp`, `ffmpeg`, `python3`) | **Yes** (`node`/`bun` auto-detected, real `%(title).80s.%(ext)s` in `Download/Vayu`) |
| **Built-in Artifact `pocket-projects`** (`git` status/log/diff, `cargo` check/test) | Yes | Yes | **Yes** |
| **Built-in Artifact `termux-home`** (HTML dashboard: real `uname -r` kernel, RAM/disk, IPs, ports, stack, explicit pkg filter, `runit` services, storage cleanup, **Backup & Restore**) | Partial (no `pkg`/`sv`/wakelock; generic probe works) | Partial (no `pkg`/`sv`/wakelock) | **Full** (`light`/`home`/`full` `.tar.gz` → `/storage/emulated/0/Download/Vayu/backups/`, Wiki copy-only restore cmd, share/delete) |
| **Artifact Dep One-Tap Install** (`install_artifact_dep`, manifest-declared `install_cmds`) | Yes (`sh -c`) | **Unsupported** (no POSIX `sh` on stock Windows) | **Yes** (`pkg`/`curl`/`pip` in Termux daemon) |
| **Android Share Target** (`ACTION_SEND` / `ACTION_SEND_MULTIPLE`, dynamic `share_accept`, lazy staging) | — | — | **Yes** (URL shares ignore Chrome stray preview PNG; files stage to `/storage/emulated/0/Download/Vayu/shared/` only after picking target) |
| **Voice Duplex + STT** (3s debounce, wave UI, bubble sync) | CLI / daemon | CLI / daemon | **Full UI** (chat composer + floating bubble using configured STT/TTS) |
| **Self-ADB Wireless Pair** (6-digit notification code, `tcpip 5555`) | — | — | **Yes** (Device tab, no PC needed) |
| **Platform Skills** | `.agents/vayu-linux/SKILL.md` | `.agents/vayu-windows/SKILL.md` | `.agents/vayu-android/SKILL.md` |

---

## Installers & Daemon Supervision

| Capability | Linux (`ops/install-linux.sh`) | Windows (`ops/install-windows.ps1`) | Android / Termux (`ops/install-termux.sh`) |
| --- | :---: | :---: | :---: |
| **Wrapper entry** (`ops/install.sh`) | Yes | Run `.ps1` directly | Yes |
| **Prebuilt release binary** | `tar.gz`, `.deb`, `mise` (`auto`) | `zip` (`x86_64-pc-windows-msvc`) | Native bionic `tar.gz`, `mise` (`auto`) |
| **SHA256 verification** | Yes | Yes | Yes |
| **Optional helpers** | Standard system pkg | Manual (`winget`/`choco`/etc.) | `--with-api`, `--with-tesseract`, `--with-uv` |
| **Daemon supervision** | **`vayu.service`** (`/usr/lib/systemd/user/`, packaged in AUR & `.deb`) | Manual / Task Scheduler | **`termux-services` (`runit` / `sv`)** auto-configured (`--no-service` skips) |
| **GUI app distribution** | `vayu-ui` binary | Planned | Signed Rune APK (`dev.vayu.bubble`, `25M` `arm64-v8a`, `libvayu_ui.so`) |

---

## Current Platform Gaps (Verified)
- **Desktop (Linux / Windows) embedded HTML WebView:** `vayu-ui` covers the full native Rune app (Chat, Swarm, Projects, Plugins, Artifacts Runner, Inference Artifacts, Settings with `System`/`Black`/`White` themes, live dBFS mic capture, close-to-tray Chakra indicator, and edge-hugging draggable HUD), launching HTML artifacts like `termux-home` via Chrome `--app=` / system browser instead of an embedded `webkit2gtk` view.
- **Windows `vayu swarm`:** not yet supported (no `tmux`/`herdr` adapter).
- **Windows `install_artifact_dep`:** manifest install scripts invoke POSIX `sh`; returns unsupported on stock Windows.
- **Android `omp` agent:** unsupported on native `android-arm64` (use `codex`, `claude`, `opencode`, or `agy`).
- **Android window/workspace management:** OS-restricted; `vayu windows` / `workspace` / `window` remain desktop-only.
- **Linux AT-SPI:** intentionally omitted; uses OCR + `oa-openvino` / `llama-mtmd-vlm`.
- **Backup `light` scope size (Android):** `~/.cargo`, `~/.rustup`, and `~/.local` aren't excluded yet, so `light` archives run ~200–240 MB on dev devices.
- **Cryptographic artifact signing & OS sandboxing of `scopes.roots`:** deferred (see [artifacts.md](artifacts.md)).

---

## Per-Platform Setup & Settings

Full Starlight guides live under `site/src/content/docs/guides/`:
- `linux-hyprland.mdx` — Linux, Hyprland `vayu.conf`, `systemd --user`, and `ui.json`
- `windows.mdx` — Windows `install-windows.ps1`, TCP daemon auth, Win32 backends, and `%APPDATA%\vayu\config.toml`
- `android-termux.mdx` — Termux bionic CLI, `dev.vayu.bubble` APK, `runit`, and Self-ADB

### Linux / Hyprland Setup & Settings

When `~/.config/hypr/hyprland.conf` exists, `ops/install-linux.sh` creates `~/.config/hypr/vayu.conf` (if missing) and appends `source = ~/.config/hypr/vayu.conf` idempotently. Pass `--no-hyprland` to skip.

- **Keybindings & overlay rules:** live in `~/.config/hypr/vayu.conf` (`SUPER+H` / `SUPER+SHIFT+H` toggle HUD, `SUPER+ALT+H` toggle live listening, `SUPER+SHIFT+Escape` abort). Clicking the **Vayu HUD** orb toggles Live Speech; dragging `>= 6 px` moves it and saves `(hud_x, hud_y)` in `~/.config/vayu/ui.json`.
- **Hyprland 0.57+ / Omarchy Lua (`hyprland.lua`):** if only `hyprland.lua` exists, the installer skips `hyprland.conf`; put Lua `hl.bind(...)` / `hl.layer_rule(...)` rules in `~/.config/hypr/vayu.lua` and add `require("hypr.vayu")` to `hyprland.lua`.
- **Config / socket / env:** `~/.config/vayu/config.toml` (`$XDG_CONFIG_HOME`), `$XDG_RUNTIME_DIR/vayu.sock`, optional `~/.config/vayu/env` for API keys, `systemd --user vayu.service`.
- **Input / capture:** `grim` + `ydotool` / `wtype` + `wl-copy` on Wayland (`scrot` + `xdotool` + `xclip` + `wmctrl` on X11); AT-SPI is intentionally omitted.

### Windows Setup & Settings

- **Install:** `irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1 | iex` (CLI/daemon zip `vayu-*-x86_64-pc-windows-msvc.zip`).
- **Config / daemon:** `%APPDATA%\vayu\config.toml`; run `vayu daemon start --tcp 127.0.0.1:7878` with bearer token (`daemon.auth_token` / `VAYU_DAEMON_TOKEN`; `daemon.allow_tcp_prompt = false` by default).
- **Backends:** Win32 GDI (`PER_MONITOR_AWARE_V2`), `ax-win-uia` + `tesseract` hybrid, `SendInput`, PowerShell pickers.

### Android / Termux Key Settings

- **Config / socket:** `~/.config/vayu/config.toml`, `$TMPDIR/vayu.sock`, `runit` (`sv status vayu`).
- **Defaults:** `[voice].default_backend = "codex"`, `sherpa-onnx` pinned at `v1.13.8` (or `sarvam`), `allow-external-apps=true` in `~/.termux/termux.properties`.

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

**Option A — Termux Self-ADB (`127.0.0.1:5555`, recommended, zero extra apps):**
1. Open the **Vayu** app → **Device** tab → tap **Setup** (switches to **Listening…** + **Dev Options** button).
2. Tap **Dev Options** → **Wireless debugging → Pair device with pairing code** and enter **only the 6-digit code** in the notification shade.
3. Vayu pairs, connects, pins `adb tcpip 5555`, and disables the Phantom Process Killer automatically (**Connected**; `vayu observe` + `vayu act` both work until reboot).
4. **Xiaomi / HyperOS:** enable **USB debugging (Security settings)** in Developer Options for `vayu act` taps.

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
- **Oh My Pi (`omp`):** Desktop-only (`omp` is unsupported on native `android-arm64`; use `codex`, `claude`, `opencode`, or `agy` in Termux).
- **Antigravity CLI (`agy`):** Supported across `SUPPORTED_AGENTS` and configurable in the app's **Agents** tab.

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
| **`sherpa-onnx`** (Parakeet, Whisper int8, Kokoro-82M, Piper `te_IN`, Silero) | **Yes** (primary) | **Yes** (primary) | **Yes** (`termux-shared` / `uv`) | **Primary** single-runtime STT + TTS + VAD (zero daemon, no `hex` needed). |
| **`sherpa-onnx-offline-denoiser`** (GTCRN `gtcrn_simple.onnx`) | Optional | Optional | **Yes** (v1.13.8 prebuilt, 536 KB model) | Speech denoiser used by `audio-cleaner` (replaced DeepFilterNet); auto-resamples to 16 kHz. |
| **`ollama`** (`/api/show` + `/v1/audio/{transcriptions,speech}`) | **Yes** (local/LAN) | **Yes** (local/LAN) | Optional (LAN) | Auto-discovers `"audio"` (STT, e.g. `gemma4:e2b`, `lfm3-omni`) & `"speech"` + `voices[]` (TTS, e.g. 39 voices on `lfm3-omni`), patches streaming WAV headers. |
| **`silero-vad`** (`silero_vad.onnx`) | Yes | Yes | Yes | Detected in `~/.local/share/vayu/models/` or `omarchy-automation/models/`. |
| **`moonshine`** (`useful-moonshine-onnx`) | Yes (`uv` venv) | Yes (`uv` venv) | Yes (`uv` venv) | Ultra-light offline English STT. |
| **`whisper-cli`** (`whisper.cpp`, `ggml-*.bin`) | Optional | Optional | Optional (CMake/Vulkan) | STT-only fallback (`--provider whisper`); prefer `sherpa-onnx` to avoid redundant runtimes. |
| **`sarvam`** (`saaras:v4` / `bulbul:v4-flash`) | Yes | Yes | **Yes** | Best Telugu + English codemix with zero mobile RAM use. |

### Why not `hex`, Ollama audio, or `LFM2.5/3-Audio` as the default?
- **`hex`:** Linux-desktop-only and heavy — removed from `vayu` so the voice stack stays uniform across Linux, Windows, and Android.
- **Ollama audio (`phonon`):** Requires a background server + GBs of weights, is macOS-first for native audio, and lacks Telugu TTS.
- **Liquid `LFM2.5-Audio` / `LFM3-Audio-2B`:** Strong unified speech-to-speech research models, but ~1.5–2.5 GB GGUF + `mmproj` + vocoder puts heavy RAM pressure on Termux / Iris Xe shared memory and lacks Telugu coverage.
- For **Ollama audio/speech** on Linux or Windows, select **`ollama`** directly in Settings → Voice & Audio and tune model, voice, format, or import `.gguf`/`safetensors`/`Modelfile` inside **`ollama-studio`**.

### Verified Live Benchmarks on Android/Termux (`aarch64`, 7.1 GB RAM, CPU NEON)
| Stack | Footprint | Measured Speed | Notes |
| --- | :---: | :---: | --- |
| **`tesseract`** (`eng` TSV OCR) | `~3 MB` pkg | **`1.32 s`** / full `1220×2712` screen | Fastest default OCR (`Chat Voice Agents Device Setup Vayu Status Swarm Listen GPU`). |
| **`sherpa-onnx` v1.13.8 TTS** (`vits-piper-en_US-lessac-medium-int8`) | `16 MB` bin + `20 MB` voice | **`2.08 s`** for `3.73 s` audio (**RTF 0.56**) | Pin **v1.13.8** on Termux — `v2.0+` dropped built-in `espeak-ng` (`--vits-data-dir`). |
| **`sherpa-onnx` v1.13.8 STT** (`whisper-tiny` int8) | `111 MB` model | **`2.55–2.74 s`** total (`1.2–1.4 s` load) | Zero Python, zero daemon; clean round-trip on Piper WAV. |
| **`silero_vad.onnx`** (`sherpa-onnx-vad`) | `2.1 MB` model | **`< 1 s`** | Requires 16 kHz mono input (`0.350 -- 6.592` speech span detected). |
| **`llama-mtmd-cli`** (`SmolVLM2-500M-Video-Instruct-Q8_0` + `mmproj`) | `417 + 104 MB` | **`19–29 s`** (`--image-max-tokens 64`) | Reads text semantically (`"Vayu, Status, Swarm."`), **cannot ground coordinates** (loops `{"x":100,"y":100}`). Use **`tesseract`** for text bboxes (`90–93%` conf) and **YOLOv8n `icon_detect` ONNX/ncnn** (~6–10 MB, 20–50 ms) for unlabeled icons, or **Qwen2.5-VL-3B / UI-TARS-2B** on desktop/LAN. |
| **`sherpa-onnx-offline-denoiser`** (`gtcrn_simple.onnx`) | `536 KB` model | **RTF `0.123` (16 kHz) / `0.129` (48 kHz)** | Clean real-time speech denoising inside `audio-cleaner` without Rust/Python compile overhead. |

### Local VLM Grounding on Android (`llama.cpp` — no OpenVINO needed)
OpenVINO does **not** ship for Android/ARM64 Termux. Instead, `vayu observe --deep` falls back automatically to **`llama-mtmd-cli`** when you place a multimodal GGUF pair in `~/.local/share/vayu/models/`:
```bash
pkg install -y llama-cpp
pkg install -y llama-cpp-backend-vulkan || true   # optional GPU offload
mkdir -p ~/.local/share/vayu/models
# Verified compact pair: ggml-org/SmolVLM2-500M-Video-Instruct-GGUF (Q8_0 + mmproj Q8_0)
# Higher accuracy (desktop / 8GB+ RAM): Qwen2.5-VL-3B-Instruct Q4_K_M + mmproj
vayu setup --models     # confirms llama-mtmd-vlm: available = true
vayu observe --deep --ascii
```

### `uv` on Termux (important caveat)
`uv` is not in Termux's default `pkg` repo and the standard `curl | sh` installer targets glibc Linux. The **Setup** tab installs `uv` cleanly using `pkg` → `pip` → `cargo install uv`, and always isolates Python packages (`sherpa-onnx`, `moonshine-tiny`, `rapidocr-onnxruntime`) inside `~/.local/share/vayu/venv` using `uv venv` / `uv pip install` (falling back to `python3 -m venv` when `uv` is not yet installed).
