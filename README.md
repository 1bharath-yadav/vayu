<p align="center">
  <img src="packaging/icons/vayu.svg" width="84" alt="Vayu">
</p>

<h1 align="center">Vayu</h1>

<p align="center">
  Cross-platform Rust CLI, daemon, and Rune UI for Linux, Windows, and Android.
</p>

<p align="center">
  <a href="https://github.com/1bharath-yadav/vayu/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/1bharath-yadav/vayu/ci.yml?style=flat-square&label=ci" alt="CI"></a>
  <a href="https://github.com/1bharath-yadav/vayu/releases"><img src="https://img.shields.io/github/v/release/1bharath-yadav/vayu?style=flat-square" alt="Release"></a>
  <img src="https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20Android-2b2b2b?style=flat-square" alt="Platforms">
  <img src="https://img.shields.io/badge/license-MIT-2b2b2b?style=flat-square" alt="MIT">
</p>

<p align="center">
  <a href="https://1bharath-yadav.github.io/vayu/">Docs</a> &bull;
  <a href="#install">Install</a> &bull;
  <a href="#cli">CLI</a> &bull;
  <a href="#build-from-source">Build</a> &bull;
  <a href="#layout">Layout</a> &bull;
  <a href="#security">Security</a>
</p>

Vayu controls Linux, Windows, and Android screens from one Rust binary and daemon, paired with a shared [Rune](https://github.com/anomalyco/rune) UI on desktop (`vayu-ui`) and Android (`dev.vayu.bubble`). It captures screens, grounds UI elements via accessibility trees and OCR, drives mouse/keyboard input, runs coding agent swarms in Git worktrees, routes live agent approvals to the chat dock and floating HUD, and hosts offline voice or Gemini Live WebSocket sessions.

CLI output defaults to compact TOON text (pass `--json` for JSON).

## Quick start

After [installing Vayu](#install), check readiness, inspect the current screen, and ask an installed coding agent a question:

```bash
vayu status
vayu observe --ascii --limit 40
vayu ask "Summarize this repository" --agent codex
```

See the [task guide map](#documentation) for platform setup, approvals, voice, swarms, and reference material.

## Install

```bash
# Auto-detect Termux, Linux, or Windows Git Bash
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash

# Check or update
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --check
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --update

# Termux (adds ~/.local/bin, fzf/rg/fd/jq, tesseract, uv, runit service, and termux-api)
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --with-api
```

Windows PowerShell (`vayu.exe` CLI/daemon):

```powershell
irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1 | iex
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1))) -Update
```

Arch Linux (`packaging/vayu-bin/PKGBUILD` installs `/usr/bin/vayu`, `/usr/bin/vayu-ui`, `vayu.service`, desktop entry, and icons):

```bash
cd packaging/vayu-bin && makepkg -si
```

Debian/Ubuntu `.deb` files, Termux bionic tarballs, Windows `.zip`, the Android APK (`vayu-0.5.10-android.apk`), and `SHA256SUMS.txt` / `B2SUMS.txt` are on [GitHub Releases](https://github.com/1bharath-yadav/vayu/releases/latest).

## CLI

```bash
vayu                                    # Compact live status dashboard
vayu status
vayu setup --models                     # Probe installed perception & voice runtimes

vayu observe --ascii --find "Save"
vayu act click-text "Save"
vayu act draw rect --x 200 --y 200 --w 180 --h 120
vayu windows --fields id,app,title,ws

vayu ask "Summarize this repo" --agent codex
vayu swarm spawn w1 --task "Add unit tests" --agent codex --repo .
vayu swarm ls
vayu dot ls

vayu voice status
vayu live start
vayu hud toggle

vayu daemon start --tcp 127.0.0.1:7878
vayu pair --remote
```

Full subcommand reference: [CLI reference](site/src/content/docs/reference/cli.mdx) · [Config reference](site/src/content/docs/reference/config.mdx).

## Agents & live permissions

Vayu connects directly over native stdio to `codex`, `claude`, `opencode`, `omp`, and `agy`. Installed agents are detected automatically from `PATH`; live models populate via `list_agent_models`.

Command approvals and multi-choice questions appear in the chat permission dock (**Deny**, **Allow always**, **Allow once**) and on the floating HUD. Choosing **Allow always** appends a glob rule to `~/.local/state/vayu/permission_rules.json` (editable in **Settings → Safety → Saved permission rules**).

## Default models

`ops/models.json` lists the runtimes and three default speech models (import additional models from the Inference artifacts):

| Slot | Model | Runtime | Size |
| --- | --- | --- | --- |
| STT | `parakeet-tdt-0.6b-v3` (int8) | `sherpa-onnx` | ~640 MB |
| TTS | `kokoro-82m-int8` | `sherpa-onnx` | 92 MB |
| Omni (STT + TTS) | `lfm3-omni:latest` | `ollama` | ~1.4 GB |

## Build from source

```bash
cargo test --workspace
cargo test --manifest-path ui/Cargo.toml

# Daemon and CLI (add --features live-ws for Gemini Live WebSocket sessions)
cargo build --release -p vayu-cli --features live-ws

# Desktop UI and overlay HUD (Linux)
cargo build --release --manifest-path ui/Cargo.toml

# Windows cross-check
cargo check --workspace --target x86_64-pc-windows-gnu

# Android APK (zero-Gradle, arm64-v8a)
bash mobile/build.sh --mode rune --abi arm64-v8a --install

# Docs site preview / build
cd site && npm ci && npm run build
```

## Layout

| Path | Contents |
| --- | --- |
| `core/` | Config, TOON/JSON formatting, safety rules, voice FSM, RPC protocol, cursor geometry |
| `platform/` | Linux (Hyprland IPC, Wayland, X11), Windows (`windows-sys`), and Android (ADB, Shizuku `rish`, `su`) adapters |
| `perception/` | Tile diffing, dHash, `A1..H8` ASCII maps, `0..1000` grid overlay, OCR/VLM adapters, AX fusion |
| `voice/` | `sherpa-onnx`, Ollama audio, Sarvam REST (`curl`), Indic/Unicode TTS filtering |
| `live/` | Gemini Live WebSocket client behind `--features live-ws` |
| `swarm/` | Atomic registry, `herdr` and `tmux` backends, Git worktrees |
| `cli/` | `vayu` binary, daemon hub, `ConfirmBroker`, permission rules, model discovery, Dots, artifact HTTP+SSE |
| `ui/` | Shared Rune UI for desktop `vayu-ui` and Android `libvayu_ui.so` |
| `mobile/` | Kotlin host APK (`dev.vayu.bubble`) for Rune UI, voice bubble, and fast AX bridge |
| `ops/` | Platform install/update scripts and `models.json` |
| `packaging/` | AUR `vayu-bin`, systemd user unit, desktop entry, icons |
| `site/` | Astro Starlight documentation site deployed via `.github/workflows/docs.yml` |
| `benchmarks/` | Latency, perception, and voice benchmarks |

## Security

The local Unix socket is permission-restricted (`0600` on Unix). TCP requests are authenticated and expose only the remote-safe RPC method set; desktop window and raw input methods are rejected. Requests require a bearer token, except `pair_exchange`, which requires a short-lived, single-use pairing code. Keep both credentials private and bind only to interfaces you intend to expose.

Live `run_command` auto-runs only vetted read-only commands without shell expansion and checks file reads against credential paths. Artifacts launch actions using parameterized `argv[]`.

Read the [security reporting policy](SECURITY.md) and [privacy/data-flow notes](PRIVACY.md) before enabling cloud voice or live vision providers.

## Documentation

- [Quick start](#quick-start): first readiness, screen, and agent commands.
- [Android & Termux](site/src/content/docs/guides/android-termux.mdx): APK, bridge, Self-ADB, and permissions.
- [Desktop app & HUD](site/src/content/docs/guides/desktop-app.mdx): Rune UI and overlay.
- [Agents & live permissions](site/src/content/docs/guides/agents-permissions.mdx): approvals and saved rules.
- [Voice & Live Reflex](site/src/content/docs/guides/voice-live.mdx): local speech, Sarvam, and Gemini Live data flows.
- [Swarm & Dots](site/src/content/docs/guides/swarm-dots.mdx): isolated worker worktrees and memory.
- [CLI reference](site/src/content/docs/reference/cli.mdx) · [Configuration](site/src/content/docs/reference/config.mdx) · [RPC](site/src/content/docs/reference/rpc.mdx)
- [Architecture](docs/architecture.md)
- [Platform support matrix](docs/platforms.md)
- [Perception & coordinates](docs/perception-and-coordinates.md)
- [Building artifacts](docs/artifacts.md)
- [Agent bridge gap analysis](docs/agent-bridge.md)
- [Security policy](SECURITY.md) · [Privacy and data flows](PRIVACY.md)
- Companion agent skills: [SKILL.md](SKILL.md), [.agents/vayu-linux](.agents/vayu-linux/SKILL.md), [.agents/vayu-windows](.agents/vayu-windows/SKILL.md), [.agents/vayu-android](.agents/vayu-android/SKILL.md)

## Credits

- [Firstmate](https://github.com/kunchenguid/firstmate) for swarm and Git worktree workflow patterns.
- [anomalyco/rune](https://github.com/anomalyco/rune) for the UI framework on desktop and Android.
