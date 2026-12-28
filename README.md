<p align="center">
  <img src="packaging/icons/vayu.svg" width="88" alt="Vayu">
</p>

<h1 align="center">Vayu</h1>

<p align="center">
  Cross-platform desktop and mobile automation CLI, daemon, and voice/vision UI written in Rust.
</p>

<p align="center">
  <a href="https://github.com/1bharath-yadav/vayu/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/1bharath-yadav/vayu/ci.yml?style=flat-square&label=ci" alt="CI"></a>
  <a href="https://github.com/1bharath-yadav/vayu/releases"><img src="https://img.shields.io/github/v/release/1bharath-yadav/vayu?style=flat-square" alt="Release"></a>
  <img src="https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20Android-2b2b2b?style=flat-square" alt="Platforms">
</p>

<p align="center">
  <a href="#install">Install</a> &bull;
  <a href="#build-from-source">Build</a> &bull;
  <a href="#cli">CLI</a> &bull;
  <a href="#models">Models</a> &bull;
  <a href="#project-layout">Layout</a> &bull;
  <a href="#security">Security</a>
</p>

Vayu controls Linux, Windows, and Android screens from a single Rust CLI and daemon, with a shared [Rune](https://github.com/anomalyco/rune) UI on desktop and Android. It captures frames, finds UI elements, drives mouse and keyboard input, runs coding agent swarms (`herdr` or `tmux` with Git worktrees), and hosts realtime Gemini Live voice/vision sessions.

CLI output defaults to compact TOON text (pass `--json` for JSON) so scripts and coding agents spend fewer tokens parsing responses.

Measured idle memory on Linux `x86_64`: ~10 MB RSS for the `vayu` daemon and ~41 MB RSS for `vayu-ui`.

## Install

```bash
# Auto-detect Termux, Linux, or Windows Git Bash
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash

# Update or check for a newer release
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --check
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --update

# Termux (adds ~/.local/bin to PATH and installs tesseract + uv automatically)
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --with-api
```

Windows PowerShell:

```powershell
irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1 | iex
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1))) -Update
```

On Arch Linux, `packaging/vayu-bin/PKGBUILD` installs `/usr/bin/vayu`, `/usr/bin/vayu-ui`, the `vayu.service` user unit, desktop entry, and icons.

## Build from source

```bash
cargo test --workspace
cargo test --manifest-path ui/Cargo.toml

# Daemon and CLI (add --features live-ws for Gemini Live sessions)
cargo build --release -p vayu-cli --features live-ws

# Desktop UI and overlay HUD
cargo build --release --manifest-path ui/Cargo.toml

# Windows cross-check
cargo check --workspace --target x86_64-pc-windows-gnu

# Android APK (arm64-v8a)
bash mobile/build.sh --mode rune --abi arm64-v8a --install
```

Run `vayu pair --remote` to print a single-use 6-digit pairing code when connecting from a phone or remote client.

## CLI

```bash
vayu status
vayu windows --fields id,app,title,ws
vayu workspace switch 2
vayu window focus <id>

vayu observe --ascii --find "Save"
vayu act draw rect --x 200 --y 200 --w 180 --h 120
vayu act draw arrow --x 120 --y 240 --x2 420 --y2 180

vayu ask "Summarize this repo" --agent codex
vayu swarm ls
vayu swarm spawn w1 --task "Add unit tests" --agent omp --repo .
vayu dot ls

vayu voice status
vayu live start
vayu hud toggle

vayu daemon start --tcp 127.0.0.1:7878
```

## Models

`ops/models.json` lists three default speech models (you can import other local models from the UI):

| Slot | Model | Runtime | Size |
| --- | --- | --- | --- |
| STT | `parakeet-tdt-0.6b-v3` (int8) | `sherpa-onnx` | ~640 MB |
| TTS | `kokoro-82m-int8` | `sherpa-onnx` | ~92 MB |
| Omni (STT + TTS) | `lfm3-omni-2b-q4_0` (+ `mmproj`) | `llama.cpp` | ~1.05 GB |

## Project layout

| Path | What it holds |
| --- | --- |
| `core/` | Config, TOON/JSON output, safety rules, voice state machine, RPC protocol, cursor geometry |
| `platform/` | Adapters for Linux (Hyprland IPC, Wayland, X11), Windows (`windows-sys`), and Android (ADB, Shizuku `rish`, `su`) |
| `perception/` | Tile diffing, perceptual hashing, ASCII layout maps, OCR/VLM adapters, accessibility fusion |
| `voice/` | `sherpa-onnx`, Ollama audio, Sarvam, and Unicode/Indic TTS text filtering |
| `live/` | Gemini Live WebSocket client behind `--features live-ws` |
| `swarm/` | Fleet registry, `herdr` and `tmux` backends, Git worktrees |
| `cli/` | `vayu` binary, daemon hub, Dots memory, agent streaming, Live context store |
| `ui/` | Shared Rune UI for desktop `vayu-ui` and the Android library |
| `mobile/` | Kotlin host APK (`dev.vayu.bubble`) for the Rune UI, floating voice bubble, and local bridge |
| `benchmarks/` | Latency, perception, and voice benchmarks |

## Security

Local desktop RPC uses `$XDG_RUNTIME_DIR/vayu.sock` (`0600`). TCP access (`--tcp 127.0.0.1:7878`) is limited to the mobile/bubble RPC allowlist, rejects window and input calls with `forbidden_tcp`, and requires a bearer token (`VAYU_DAEMON_TOKEN` or `[daemon].auth_token`).

The Live `run_command` tool only auto-runs vetted read-only commands without a shell and blocks traversal and credential paths. Everything else waits for confirmation in the HUD.

More detail is in [docs/architecture.md](./docs/architecture.md), [docs/platforms.md](./docs/platforms.md), and [docs/perception-and-coordinates.md](./docs/perception-and-coordinates.md).

## Credits

- [Firstmate](https://github.com/kunchenguid/firstmate) for swarm and Git worktree workflow inspiration.
- [anomalyco/rune](https://github.com/anomalyco/rune) for the UI framework on desktop and Android.
