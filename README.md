<p align="center">
  <img src="packaging/icons/vayu.svg" width="92" alt="Vayu logo">
</p>

<h1 align="center">Vayu</h1>

<p align="center">
  <em>Cross-platform desktop and mobile automation runtime, live voice/vision agent host, and Rune HUD written in pure Rust.</em>
</p>

<p align="center">
  <a href="https://github.com/1bharath-yadav/vayu/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/1bharath-yadav/vayu/ci.yml?style=flat-square&label=ci" alt="CI status"></a>
  <a href="https://github.com/1bharath-yadav/vayu/releases"><img src="https://img.shields.io/github/v/release/1bharath-yadav/vayu?style=flat-square" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/Rust-2024-orange?style=flat-square&logo=rust" alt="Rust 2024">
  <img src="https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20Android-2b2b2b?style=flat-square" alt="Platforms">
</p>

<p align="center">
  <a href="#features">Features</a> &bull;
  <a href="#quick-start">Quick Start</a> &bull;
  <a href="#cli-overview">CLI</a> &bull;
  <a href="#live-agent-context--artifacts">Artifacts</a> &bull;
  <a href="#model-stack">Models</a> &bull;
  <a href="#architecture">Architecture</a> &bull;
  <a href="#security-model">Security</a>
</p>

**Vayu** pairs a fast AXI/TOON Rust CLI and daemon with a shared GPU-rendered [anomalyco/rune](https://github.com/anomalyco/rune) interface on Linux and Android. It captures screens, grounds UI elements, executes Minimum Jerk pointer strokes, orchestrates multi-agent coding swarms, hosts bidirectional live voice/vision sessions (`gemini-4-live`), and runs shareable local tool artifacts.

> [!NOTE]
> Vayu stays standalone with zero external `oa` dependency. [omarchy-automation](https://github.com/1bharath-yadav/omarchy-automation) remains the primary Omarchy-native reference repo.

## Features

- **Cross-platform control:** Single `PlatformBackend` trait targeting Linux (Hyprland IPC fast-path + Wayland/X11), Windows (`windows-sys`), and Android/Termux (Self-ADB `127.0.0.1:5555`, Shizuku `rish`, `su`).
- **AXI-first output:** Compact TOON by default (or `--json`), explicit field projection, deterministic exit codes, and built-in next-step hints to minimize agent token overhead.
- **Perception & grounding:** Dirty-tile diffing, perceptual `dhash`, `A1..H8` ASCII layout maps, `tesseract` / `rapidocr-uv` / `llama-mtmd-vlm`, and hybrid AX fusion on Windows/Android (`Fast AX :7880` XML bridge; vision-only on Linux).
- **Cursor intelligence (zero Wayscriber):** Pure-Rust 5th-order Minimum Jerk trajectories, Bezier/arc/arrow vector shapes via `vayu act draw`, and click-through HUD annotations via `vayu draw`.
- **Realtime Live sessions (`--features live-ws`):** Bidirectional `gemini-4-live` WebSocket with speech-gated 1 FPS frames, `[0..1000]` border rulers, 15 lean tools, and hot-editable **Live Agent Context** isolated from CLI-agent skills.
- **Multi-agent swarms & Dots:** Atomic JSON fleet registry, `herdr` (protocol 22) / `tmux` + Git worktrees, persistent Dots memory (`firstmate` + specialists), and warm streaming (`codex app-server`, `omp acp`, `claude`, `opencode`, `agy`).
- **Shared Rune UI:** Same Rust UI powers `vayu-ui` (Linux desktop, close-to-tray, draggable layer-shell HUD, Bottom Live Dock, chat syntax highlighting) and the Gradle-free Android APK (`dev.vayu.bubble`).

## Quick Start

### Install / Update (Recommended)

```bash
# curl (auto-detects Termux, Linux, or Windows Git Bash)
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash

# wget
wget -qO- https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash

# Check for updates or force upgrade (bypasses stale mise CDN cache)
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --check
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --update

# Termux with optional helpers
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --with-api --with-tesseract --with-uv
```

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1 | iex
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1))) -Update
```

**Arch Linux (`packaging/vayu-bin`):**

Install from the bundled `packaging/vayu-bin/PKGBUILD`, which ships `/usr/bin/vayu`, `/usr/bin/vayu-ui`, `vayu.service`, desktop entry, and matching hicolor icons.

### Build From Source

```bash
# Run workspace and UI tests
cargo test --workspace --offline
cargo test --manifest-path ui/Cargo.toml --offline

# Build release daemon with Gemini Live WebSocket support
cargo build --release -p vayu-cli --features live-ws --offline

# Build Rune desktop app and overlay HUD
cargo build --release --manifest-path ui/Cargo.toml --offline

# Verify Windows cross-compilation
cargo check --workspace --target x86_64-pc-windows-gnu

# Build and install the Gradle-free Android APK (arm64-v8a)
bash mobile/build.sh --mode rune --abi arm64-v8a --install
```

> [!TIP]
> For remote or mobile pairing, run `vayu pair --remote` to print a single-use 6-digit pairing code and link.

## CLI Overview

```bash
# Compact live status dashboard
vayu status

# Windows and workspace control
vayu windows --fields id,app,title,ws
vayu workspace switch 2
vayu window focus <id>

# Perception and direct-canvas Minimum Jerk strokes
vayu observe --ascii --find "Save"
vayu act draw rect --x 200 --y 200 --w 180 --h 120 --speed balanced
vayu act draw arrow --x 120 --y 240 --x2 420 --y2 180

# Agent turn, swarm orchestration, and Dots memory
vayu ask "Summarize this repo" --agent codex
vayu swarm ls
vayu swarm spawn w1 --task "Add unit tests" --agent omp --repo .
vayu dot ls

# Voice and Live sessions
vayu voice status
vayu live start
vayu hud toggle

# Daemon hub (Unix socket + optional allowlisted loopback TCP)
vayu daemon start --tcp 127.0.0.1:7878
```

## Live Agent Context & Artifacts

Vayu ships shareable, sandboxed local tool artifacts served on loopback (`127.0.0.1:7881`) with parameterized `argv[]` execution (never `sh -c`):

| Artifact | Purpose | Platforms |
| --- | --- | --- |
| **Live Agent Context** (`live-agent-studio`) | Edit `prompt.md`, `shortcuts.md`, and Live-only skill packs with live `~tokens` preview and mid-session push | Linux, Windows, Android |
| **Termux Home** (`termux-home`) | Stack health, memory/disk gauges, installed CLI tools, and Termux backups | Android |
| **FFmpeg Media Studio** (`ffmpeg-studio`) | Concept menus, presets, filters, trim/remux, audio extraction, and GIF/frames | Linux, Windows, Android |
| **Audio Cleaner** (`audio-cleaner`) | Local speech denoising via `sherpa-onnx` GTCRN | Linux, Windows, Android |
| **Media Grabber** (`yt-dlp-grab`) | Live format inspection and direct-to-folder `yt-dlp` downloads | Linux, Windows, Android |
| **Pocket Projects** (`pocket-projects`) | Project builds and tasks | Linux, Windows, Android |
| **Inference Studios** | Dedicated config and model import UIs for `sherpa-onnx`, `ollama`, and `whisper.cpp` | Platform-scoped |

> [!IMPORTANT]
> Installing or toggling skills under **Plugins → Skills** applies **only to CLI coding agents** (`omp`, `codex`, `claude`, `opencode`, `agy`). Gemini Live reads exclusively from `~/.local/state/vayu/live-context/`, managed inside the **Live Agent Context** artifact.

## Model Stack

`ops/models.json` (Schema v3) curates three compact cross-platform models so every device stays near or under `1 GB` per artifact (custom models can still be imported inside the Inference Studio artifacts):

| Slot | Model | Runtime | Disk Size |
| --- | --- | --- | --- |
| **STT** | `parakeet-tdt-0.6b-v3` (INT8) | `sherpa-onnx` | `~640 MB` |
| **TTS** | `kokoro-82m-int8` | `sherpa-onnx` | `~92 MB` |
| **Omni (STT + TTS)** | `lfm3-omni-2b-q4_0` (+ `mmproj`) | `llama.cpp` | `~1.05 GB` |

## Architecture

Every source file sits at most **3 levels deep** from the repo root (flat crates, no `crates/*/src/` nesting, strict `< 700`-line module cap):

| Directory | Responsibility |
| --- | --- |
| `core/` | Unified `config.toml`, TOON/JSON AXI formatter, safety policy, 6-state voice FSM, NDJSON RPC protocol, pure-Rust `cursor_geom` (Minimum Jerk + Bezier) |
| `platform/` | `PlatformBackend` trait with Linux (Hyprland IPC / Wayland / X11), Windows (`windows-sys`), and Android (`self-adb` / `rish` / `su`) adapters |
| `perception/` | Dirty-tile diff, `dhash`, `A1..H8` ASCII layout, OCR/VLM adapters, `[0..1000]` ruler overlays, hybrid AX fusion |
| `voice/` | `sherpa-onnx` v1.13.8, native `ollama` (`/api/show` + `/v1/audio/*`), `sarvam` Indic/codemix, Unicode/Indic TTS filter |
| `live/` | Isolated `gemini-live` WebSocket client (`--features live-ws`, rustls/ring) |
| `swarm/` | Atomic JSON fleet registry, `herdr` / `tmux` backends, Git worktree isolation |
| `cli/` | Unified `vayu` binary: AXI commands, daemon hub, Dots memory, warm ACP/Codex streaming, artifacts HTTP/SSE (`:7881`), `live-agent-studio` context store |
| `ui/` | Shared `anomalyco/rune` library powering desktop `vayu-ui` (tray, overlay HUD, Live Dock, syntax highlighting) and Android `cdylib` |
| `mobile/` | Gradle-free Kotlin wrapper (`dev.vayu.bubble`) hosting Rune UI, floating voice bubble, and Fast AX / audio loopback (`:7880`) |
| `benchmarks/` | Cross-platform latency, perception, and voice benchmark logs and rules |

## Security Model

- **Fail-closed auth:** Local desktop RPC runs over `$XDG_RUNTIME_DIR/vayu.sock` (`0600`). Remote/TCP access enforces constant-time bearer token verification (`VAYU_DAEMON_TOKEN` / `[daemon].auth_token`) with single-use 6-digit pairing (`vayu pair --remote`).
- **Allowlisted TCP surface:** `--tcp 127.0.0.1:7878` permits only the mobile/bubble RPC allowlist; desktop input and window calls return `forbidden_tcp`.
- **Tokenized artifact server:** Loopback `127.0.0.1:7881` enforces same-origin + constant-time session token checks and executes actions strictly via parameterized `argv[]`.
- **Zero-shell Live `run_command`:** Auto-allow runs only vetted read-only argv (rejecting shell metacharacters, `..` traversal, secret paths, and stdin-hanging calls); everything else routes through `SafetyPolicy` + HUD confirmation.

See [docs/architecture.md](./docs/architecture.md), [docs/platforms.md](./docs/platforms.md), [docs/perception-and-coordinates.md](./docs/perception-and-coordinates.md), and [docs/artifacts.md](./docs/artifacts.md) for deeper references.

## Acknowledgements

- **[omarchy-automation](https://github.com/1bharath-yadav/omarchy-automation)** — Omarchy-native reference contracts, cursor intelligence, and safety rules.
- **[Firstmate](https://github.com/kunchenguid/firstmate)** — inspiration for `herdr`/`tmux` + isolated Git worktree swarm orchestration and Dots.
- **[anomalyco/rune](https://github.com/anomalyco/rune)** — GPU-rendered Rust UI framework for desktop and Android.
