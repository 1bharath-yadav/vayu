# Architecture

How Vayu is put together, for people changing the code. The source code is the final authority; if this page disagrees with it, the page is wrong.

## The shape

```text
 vayu (command)   vayu-ui (desktop)   Android app   MCP clients
        \                |                |             /
         \------- background service (one daemon) ------/
                 /            |             \
        platform + perception  agents    voice + live        swarm
        (screen and input)     (CLIs)    (speech, models)    (tmux/herdr + worktrees)
```

- Commands such as `observe` and `act` run directly in the `vayu` process.
- The background service owns everything long-lived: approvals, agent sessions, the floating button, live mode and connections from other devices.
- Clients talk to it with one JSON message per line, over a local socket (`0600`) or, if enabled, a network address with a token.

## Folders

| Folder | Contents |
| --- | --- |
| `core/` | Settings, safety rules, output formats, message types, voice state machine, cursor paths, secret removal |
| `platform/` | One `PlatformBackend` trait with Linux, Windows and Android versions |
| `perception/` | Change detection, screen maps, coordinate overlay, text recognition adapters |
| `voice/` | Speech to text and text to speech providers |
| `live/` | Gemini Live, OpenAI Realtime and Ollama clients |
| `swarm/` | Worker list, `herdr` and `tmux` backends, Git worktrees |
| `cli/` | The `vayu` program and the service |
| `ui/` | The interface, built as `vayu-ui` and as `libvayu_ui.so` for Android |
| `mobile/` | The Android app shell (Kotlin) |
| `ops/`, `packaging/` | Installers, packages, service file |

No file may sit deeper than three folders from the top (`mobile/` and `site/` are exempt). That is why crates use `lib.rs` directly instead of `src/lib.rs`.

## Platform backends

Each backend can list and focus windows, capture the screen, move and click the pointer, type text and press keys.

- **Linux:** on Hyprland it talks to the compositor directly through its socket. Elsewhere it uses `grim`/`scrot`, `ydotool`/`xdotool`, `wtype` and `wmctrl`, and says clearly when one is missing.
- **Windows:** the Windows API for windows and input, GDI for screen capture.
- **Android:** commands sent through Wireless debugging on `127.0.0.1:5555`, Shizuku, or `su`.

## Settings and output

`core/config.rs` reads `config.toml`. Environment variables beginning with `VAYU_` override the file, which overrides the built-in defaults.

Commands print a compact text format called TOON (`core/toon.rs`), or JSON with `--json`. Exit codes are `0` (success), `1` (failed) and `2` (wrong usage).

## Voice

A small state machine (`core/fsm.rs`) has six states: `IDLE`, `LISTENING`, `RECORDING`, `PROCESSING`, `SPEAKING`, `ERROR`. It rejects impossible jumps, so the interface cannot show a state that never happened. Providers are in `voice/`: `sherpa-onnx` (default), Ollama, Sarvam and `whisper-cli`. Text is cleaned of formatting before it is spoken, without damaging Indic or other non-Latin scripts.

## Agents

`cli/agent_pool.rs` keeps agent processes running so that replies start quickly, following the `[warm]` settings, and falls back to a one-off run. Adapters (`agent_acp.rs`, `agent_codex.rs` and the Claude adapter) turn each agent's output into the same events: text, thinking, tool use, usage and approval requests. Approvals all go through one broker, so the first answer wins and unanswered requests expire.

Dots and their notes are in `cli/dots.rs` and `cli/dot_memory.rs`.

## Interface

`ui/` uses [anomalyco/rune](https://github.com/anomalyco/rune), pinned to a fixed revision. It can render a screen to a PNG without a display (`--snap`), which is how interface changes are checked. On Android the same code runs inside a small Kotlin app that supplies speech, the floating button, the camera, a web view and screen access.

## Build choices

- `ui/` and `live/` are not part of the main Cargo workspace, so `cargo test --workspace` stays quick and needs no graphics libraries.
- `tokio` features are listed one by one.
- `voice/` has no TLS library: local servers are reached with plain HTTP and Sarvam through `curl`. `live/` uses `rustls`.
- Hyprland is reached with a small amount of our own code, which keeps the project MIT licensed.

## Checks

1. `cargo test --workspace`, plus the `ui/` and `live/` manifests.
2. A Windows compile check: `cargo check --workspace --target x86_64-pc-windows-gnu`.
3. `vayu skill --check SKILL.md`.
4. An Android build with `mobile/build.sh`.
