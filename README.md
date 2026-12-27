# Vayu

Cross-platform desktop and mobile automation runtime written in pure Rust — inspired by [omarchy-automation](https://github.com/1bharath-yadav/omarchy-automation) (kept as the primary Omarchy-native repo) and [Firstmate](https://github.com/kunchenguid/firstmate).

## Architecture (`depth <= 3`)

Every source file sits at most **3 levels deep** from the repository root (flat workspace crates with `path = "lib.rs"` / `main.rs`, no `crates/*/src/` nesting):

| Crate / Dir | Responsibility |
| --- | --- |
| `core/` | Unified config (`config.toml`), TOON/JSON AXI formatter, safety gate policy, strict 6-state voice FSM, NDJSON RPC/event protocol |
| `platform/` | Single `PlatformBackend` trait with adapters for Linux (Hyprland fast-path + generic Wayland/X11), Windows (`windows-sys`), and Android bridge |
| `perception/` | Pure-Rust screen diff (`tile_hashes`, `dirty_tiles`), perceptual `dhash`, `A1..H8` ASCII layout map, neighbor enrichment |
| `voice/` | Cross-platform voice adapters (`sherpa-onnx` primary, native `ollama` via `/api/show` + `/v1/audio/{transcriptions,speech}`, `sarvam` Telugu codemix, optional `whisper-cli`; Android uses native STT/TTS), Unicode/Indic TTS filter |
| `swarm/` | Atomic JSON fleet registry, `herdr` (protocol 22 workspace + AF_UNIX push events) / `tmux` backends, `treehouse` / `git worktree` isolation |
| `cli/` | Unified `vayu` binary: AXI commands + NDJSON Unix/TCP daemon hub (serving both desktop UI and Android bubble) |
| `ui/` | Standalone `anomalyco/rune` desktop app & edge-hugging draggable overlay HUD (`System`/`Black`/`White` themes, live dBFS waveform, close-to-tray Chakra indicator, headless `--snap` verifiable) |
| `mobile/` | Zero-Gradle Kotlin floating bubble APK (`dev.vayu.bubble`) using `SYSTEM_ALERT_WINDOW`, verified on Waydroid |

## Quick Start

### Install / Update (any platform, idempotent)

```bash
# curl (auto-detects Termux / Linux / Windows Git Bash)
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash

# wget
wget -qO- https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash

# Check for updates or force update (bypasses stale mise CDN cache)
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --check
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --update

# Termux with optional helpers (termux-api + tesseract OCR + uv)
curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash -s -- --with-api --with-tesseract --with-uv

# Windows PowerShell (install / update)
irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1 | iex
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1))) -Update
```

Platform scripts: [ops/install-termux.sh](./ops/install-termux.sh), [ops/install-linux.sh](./ops/install-linux.sh), [ops/install-windows.ps1](./ops/install-windows.ps1).

### Build From Source

```bash
# Build & test the Rust backend workspace
cargo test --workspace

# Check Windows cross-compilation target across the whole workspace
cargo check --workspace --target x86_64-pc-windows-gnu

# Start the unified daemon (Unix socket + allowlisted loopback TCP for Android/Waydroid bubble)
# Pass --allow-prompt (or set VAYU_DAEMON_TOKEN) so mobile Chat can execute real agent turns.
adb reverse tcp:7878 tcp:7878
cargo run -p vayu-cli -- daemon start --tcp 127.0.0.1:7878 --allow-prompt

# Run a direct headless agent turn (`codex`, `omp`, `claude`, or `opencode`)
cargo run -p vayu-cli -- ask "Summarize this repo" --agent codex

# Inspect windows / swarm / voice / safety rules in compact TOON format
cargo run -p vayu-cli -- windows
cargo run -p vayu-cli -- swarm ls
cargo run -p vayu-cli -- voice status
cargo run -p vayu-cli -- safety rules

# Render the standalone Rune desktop overlay headlessly
cargo run --manifest-path ui/Cargo.toml -- --window overlay-0 --snap /tmp/vayu-hud.png --at 0.6

# Build & install the Android floating bubble APK on Waydroid / adb
bash mobile/build.sh --install
```

## Security Model

- Local desktop RPC & event pub/sub run over `$XDG_RUNTIME_DIR/vayu.sock` (`0600`).
- Optional TCP listener (`--tcp 127.0.0.1:7878`) is strictly restricted to the allowlisted bubble surface (`state`, `swarm`, `listen`, `stop`, `hide`, `show`, `ping`) — desktop input and window manipulation return `forbidden_tcp`.
- Agent turns over TCP (`"prompt"` RPC) are disabled by default and enabled only with `--allow-prompt` (`[daemon].allow_tcp_prompt = true`) or a configured bearer token (`VAYU_DAEMON_TOKEN` / `[daemon].auth_token`).
- Set `VAYU_DAEMON_TOKEN` or `[daemon].auth_token` in `~/.config/vayu/config.toml` to enforce constant-time bearer token authentication.

See [docs/architecture.md](./docs/architecture.md) for design decisions and [docs/platforms.md](./docs/platforms.md) for the full cross-platform feature matrix and Shizuku/Termux setup links.

## Acknowledgements

- **[omarchy-automation](https://github.com/1bharath-yadav/omarchy-automation)** — primary Omarchy-native reference contracts and safety rules.
- **[Firstmate](https://github.com/kunchenguid/firstmate)** — inspiration for `herdr`/`tmux` + isolated Git worktree swarm orchestration.
- **[anomalyco/rune](https://github.com/anomalyco/rune)** — GPU-rendered Rust UI framework for the desktop overlay.

## License

MIT
