# Vayu — Cross-Platform Desktop & Mobile Automation Architecture

*   **Status:** Approved (EGM design review findings applied)
*   **License:** MIT
*   **Primary Reference:** `~/projects/omarchy-automation` (unchanged, Omarchy-native)
*   **Target Platforms:** Linux (Wayland + X11, optional Hyprland fast-path), Windows (Win32 + WGC), Android (floating bubble overlay tested on Waydroid `x86_64`, API 33)

---

## 1. Goals & Hard Constraints

1. **Single unified Rust backend** with thin, compile-time-gated platform adapters (`PlatformBackend` trait) — no Python runtime, no duplicate `windows` or `ashpd` dependency trees, pure MIT/Apache-2.0 crates.
2. **Different UI per surface:**
   - **Desktop (Linux / Windows):** GPU-rendered overlay via `anomalyco/rune` (pinned `dev` rev `fe9b5cfd5409a32d66958d3ecad4645197ae2c75`), transparent click-through always-on-top surface (`wlr-layer-shell` on Wayland, override-redirect on X11, `WS_EX_NOACTIVATE`/`WS_EX_TRANSPARENT` on Windows), headless `--snap` PNG verification.
   - **Android:** Shared Rune UI (`libvayu_ui.so` via `rune::android_main!` in `dev.rune.RuneActivity`) paired with thin Kotlin OS services (`VayuAndroidBridge.kt`, `BubbleService.kt`, `VoiceEngine.kt`, `QrScannerActivity.kt`, `WebViewActivity.kt`) connecting to the `vayu` daemon over fail-closed bearer-auth TCP/JSON-lines and optional Termux Self-ADB (`127.0.0.1:5555`).
3. **Strict `depth <= 3` from project root** for every tracked file. Standard `crates/<name>/src/lib.rs` is depth 4 and is forbidden. Instead, workspace members sit directly under repo root with flat `lib.rs` / `main.rs` entry points (`path = "lib.rs"`):
   ```text
   vayu/
   ├── Cargo.toml            # workspace root (resolver = "3", edition = "2024")
   ├── README.md
   ├── docs/architecture.md
   ├── core/                 # Cargo.toml, lib.rs, config.rs, protocol.rs, safety.rs, toon.rs, fsm.rs
   ├── platform/             # Cargo.toml, lib.rs, linux.rs, hyprland.rs, windows.rs, android.rs
   ├── perception/           # Cargo.toml, lib.rs, diff.rs, layout.rs, ocr.rs
   ├── voice/                # Cargo.toml, lib.rs, adapters.rs, filter.rs, providers.rs, sarvam.rs
   ├── swarm/                # Cargo.toml, lib.rs, registry.rs, herdr.rs, tmux.rs, worktree.rs
   ├── cli/                  # Cargo.toml, main.rs, daemon.rs, commands.rs
   ├── ui/                   # Cargo.toml, main.rs, hud.rs, swarm_view.rs (anomalyco/rune)
   └── mobile/               # Android Rune-primary APK (build.sh, AndroidManifest.rune.xml, res/, src/dev/vayu/bubble/*.kt)
   ```
   Max depth is `3` (e.g., `core/config.rs` is depth 2, `mobile/BubbleService.kt` is depth 2). Zero `src/` or `mobile/res/` subdirectories; Android views/strings/colors are constructed programmatically in Kotlin so `aapt2` compiles cleanly without depth-4 XML. Every member crate specifies explicit `[lib] path = "lib.rs"` or `[[bin]] path = "main.rs"`.
4. **Disk discipline (~18 GB free on host):**
   - `[profile.dev]` and `[profile.test]`: `debug = "line-tables-only"`, `incremental = false`. `[profile.release]`: `lto = "thin"`, `strip = true`, `opt-level = "z"`.
   - Keep `ui/` outside root `Cargo.toml` workspace members so backend builds/tests stay fast and lean.
   - Cherry-pick `tokio` features (`rt`, `rt-multi-thread`, `net`, `io-util`, `time`, `process`, `macros`, `sync`, `signal`) — never `"full"`.
   - Disable heavy `rune` default features and drop `desktop-shell`; use `["full-runtime", "text-full", "icons", "svg", "x11", "headless", "cpu-boot", "retained-paint", "png", "embedded-fonts"]` plus `tooling` for `--snap`.

---

## 2. Inconsistencies Fixed From `omarchy-automation`

| Issue in `omarchy-automation` | Fix in `vayu` |
| --- | --- |
| Python + C + QML split runtime with ad-hoc `scripts/` naming | Single Rust workspace with named domain crates (`core`, `platform`, `perception`, `voice`, `swarm`, `cli`, `ui`). |
| GPL `hyprland` crate risk if ported | Pure `UnixStream` + `serde_json` Hyprland IPC (~60 LOC), keeping MIT/Apache-2.0. |
| Duplicate `windows` (`0.61` vs `0.101`) / `ashpd` (`0.12` vs `0.14`) from `xcap` + `enigo` | Thin native adapters: `windows-sys` (`0.101`) on Windows, `ashpd` (`0.14`, `tokio`) + `grim`/`ydotool`/`wtype` or `zbus` on Linux. |
| `aws-lc-rs` CMake/NASM build requirement in default HTTP crates | Zero C TLS crates: local Phonon TTS uses stdlib `TcpStream` HTTP/1.1; Sarvam HTTPS REST/stream uses plain `curl` (no `ring`/`aws-lc-rs`/`mingw-w64-gcc` build dep). |
| Hard-coded `omarchy-automation` paths & Python venv | XDG-standard `~/.config/vayu/config.toml` and `~/.local/share/vayu/` (with optional model lookup fallback to `~/.local/share/omarchy-automation/models/`). |
| Separate `hud.sock` vs `omarchy-automation.sock` vs `voice.sock` fragmentation | Unified NDJSON RPC + pub/sub event bus over `$XDG_RUNTIME_DIR/vayu.sock` (`0600`). Optional TCP listener defaults to `127.0.0.1:7878` via `adb reverse tcp:7878 tcp:7878`, supports bearer token auth (`0600` file, constant-time verify), and restricts TCP strictly to an allowlisted bubble surface (`state`, `swarm`, `listen`, `stop`, `hide` — never desktop input injection). |

---

## 3. Core Architecture & Contracts

### 3.1 Single Backend Trait (`platform/lib.rs`)
```rust
pub trait PlatformBackend: Send + Sync {
    fn name(&self) -> &'static str;
    fn list_windows(&self) -> Result<Vec<WindowInfo>>;
    fn active_workspace(&self) -> Result<Option<String>>;
    fn focus_window(&self, id: &str) -> Result<()>;
    fn switch_workspace(&self, target: &str) -> Result<()>;
    fn capture_frame(&self, target: CaptureTarget) -> Result<FrameRgba>;
    fn click(&self, x: i32, y: i32, button: MouseButton) -> Result<()>;
    fn move_cursor(&self, x: i32, y: i32) -> Result<()>;
    fn type_text(&self, text: &str) -> Result<()>;
    fn press_key(&self, chord: &str) -> Result<()>;
}
```
- **Linux (`platform/linux.rs` + `platform/hyprland.rs`):** Auto-detects `HYPRLAND_INSTANCE_SIGNATURE` → fast-path `UnixStream` IPC (`j/clients`, `dispatch focuswindow`, `dispatch workspace`, `grim` / `ydotool` / `wtype`); falls back cleanly to generic Wayland/X11 (`ashpd` / `wtype` / `xdotool` / `scrot`) and reports clear structured errors when tools are unavailable.
- **Windows (`platform/windows.rs`):** Uses `windows-sys` (`0.101`) under `[target.'cfg(target_os = "windows")'.dependencies]` (`EnumWindows`, `SetForegroundWindow`, `SendInput`, `BitBlt` screen capture) behind `#[cfg(target_os = "windows")]`, while Linux-only deps live under `[target.'cfg(target_os = "linux")'.dependencies]` — passes `cargo check --target x86_64-pc-windows-gnu` cleanly on Linux without `windows 0.61` duplication.
- **Android (`platform/android.rs`):** Native Termux adapter routing capture/input through Termux Self-ADB (`127.0.0.1:5555`), Shizuku (`rish`), or `su -c` with zero `MediaProjection` permission layer.

### 3.2 Unified Config (`core/config.rs`) & TOON Output (`core/toon.rs`)
- Preserves `[gate]`, `[execution]`, `[observe]`, `[warm]`, `[swarm]`, `[lease]`, `[voice]`, `[tts]`, and `[apps.<name>]` from `omarchy-automation` with env-var precedence (`VAYU_*` > `config.toml` > defaults).
- Implements the exact **TOON** compact serializer (`key: val`, `key[N]{f1,f2}: ...`, `help[N]: ...`) with `--json` opt-in and AXI exit codes (`0` ok, `1` runtime, `2` usage).

### 3.3 Unified Voice FSM (`core/fsm.rs` + `voice/`)
- Strict 6-state validated FSM (`IDLE`, `LISTENING`, `RECORDING`, `PROCESSING`, `SPEAKING`, `ERROR`) with `phase`, `ducked`, `turn_id`, monotonic `seq`, and explicit `transition()` error rejection on illegal jumps (fixing `omarchy-automation`'s ad-hoc state writes structurally at the type level).
- Providers: `sherpa-onnx` (primary cross-platform STT + TTS + VAD: Parakeet/Whisper int8, Kokoro-82M 54 voices, Piper/VITS), native `ollama` (`GET /api/tags` + `POST /api/show` capability discovery, `/v1/audio/{transcriptions,speech}` with streaming WAV header patching), `sarvam` (Telugu + English codemix cloud), and optional `whisper-cli`, plus Unicode/Indic-safe `strip_markdown_for_tts()` & `is_speakable_text()`. Android uses native `SpeechRecognizer` / `TextToSpeech` by default (`termux-api` STT/TTS and `hex` removed).
- Runtime flags, voices, presets, and model imports (`.tar.bz2`/`.onnx`, `.gguf`/`safetensors`/`Modelfile`, GGML `.bin`) live inside dedicated Inference Artifacts (`sherpa-onnx-studio`, `ollama-studio`, `whisper-cpp-studio`).

### 3.4 Perception (`perception/`)
- Pure-Rust fast CPU primitives: `tile_hashes()` (SHA-free fast FNV-1a 32×32 tiles), `dirty_tiles()`, `compute_dhash()`, `render_ascii_map()` (`A1..H8` grid cells), and neighbor enrichment.
- Optional feature-gated ONNX hook (`ort` with OpenVINO EP) reading existing models in `~/.local/share/omarchy-automation/models/` without copying weights.

### 3.5 Multi-Agent Swarm (`swarm/`)
- Firstmate-inspired atomic JSON worker registry (`~/.local/state/vayu/swarm.json`), `SwarmBackend` trait with **Herdr** (protocol 22 `herdr.sock` liveness check, dedicated `vayu-swarm` workspace, `events.subscribe` AF_UNIX push wait, `agent.view.set/clear`) and **tmux** fallback, plus **worktree** helper (`treehouse` when `treehouse.toml` present, else `git worktree`).
- Tracks `last_status`, `status_since`, `last_transition`, and `stalled` (`>= 300s`).

### 3.6 Rune Desktop App & Overlay HUD (`ui/`)
- Shared `anomalyco/rune` UI library (`ui/lib.rs`, pinned `dev` rev `fe9b5cfd5409a32d66958d3ecad4645197ae2c75`) compiled as both desktop `vayu-ui` (with `dbus` for native `StatusNotifierItem` close-to-tray using a transparent 64×64 Chakra `IconPixmap`) and Android `cdylib` `libvayu_ui.so`.
- Includes OpenCode-inspired streaming activity animations (`ui/opencode_anim.rs`: 5×5 Soft Radar spinner, indeterminate sweep bar, shimmer status label, blinking streaming cursor) driven by typed daemon events (`chunk`, `thought`, `tool_call`, `usage`).
- Live **System / Black / White** theming (`ui/theme.rs`, persisted in `UiPrefs.theme`, following `cx.system_dark()` when set to `system`).
- Edge-hugging draggable floating HUD (`OverlayInput::Regions`, tight `76×76` idle orb box that snaps/moves to any edge or corner and persists `(hud_x, hud_y)`), with quadrant-aware text pill placement (top-center → below, top-right → down-left, bottom-left → up-right), symmetrical swarm wings with lightning link pulses, and live mic RMS dBFS capsule waveforms (`HudEvent::Level`).
- Headless self-verification via Rune's built-in `--snap <out.png>` (supports `--tab` and `--theme white|black|system`).

### 3.7 Android Rune App & Floating Bubble (`mobile/`)
- Zero-Gradle APK (`dev.vayu.bubble`, `25M` `arm64-v8a` with `libvayu_ui.so`) built directly with `cargo-ndk` + `kotlinc` + `aapt2` + `d8` + `apksigner` (`./mobile/build.sh --mode rune`).
- Primary UI runs in `dev.rune.RuneActivity` using the exact same Rust `ui/` crate as desktop (Chat, Projects, Artifacts, Plugins, Settings, bottom mobile navigation, predictive Back handling, OpenUI rendering, and OpenCode-style streaming animations).
- Thin Kotlin OS bridge (`VayuAndroidBridge.kt`) drives continuous `SpeechRecognizer` STT / `TextToSpeech` (staying open across silence until explicitly stopped, pausing during `speech_send` TTS playback), QR scanning (`QrScannerActivity.kt`), HTML artifact WebView (`WebViewActivity.kt`), and persistent floating bubble (`BubbleService.kt` + `BubbleVoice.kt`).
- Connects to the `vayu` daemon over fail-closed bearer-auth TCP (`0.0.0.0:7878` / LAN / `adb reverse tcp:7878 tcp:7878`) with allowlisted methods and 6-digit pairing exchange.

### 3.8 Warm Agent Pool & Typed Streaming (`cli/agent_*.rs`)
- Persistent stdio session pool (`cli/agent_pool.rs`) keyed by `(agent, cwd)` honoring `[warm]` (`warm`, `lazy`, `off`) with transparent fallback to cold one-shot execution in `cli/agent.rs`.
- Native ACP v1 client (`cli/agent_acp.rs`: `omp acp`, `agy acp`, `opencode acp`) and `codex app-server` client (`cli/agent_codex.rs`) emit typed NDJSON events (`chunk`, `thought`, `tool_call`, `usage`) defined in `cli/agent_stream.rs` and flushed line-by-line by `cli/daemon_server.rs`.
- Dots & append-only redacted memory live in `cli/dots.rs`, `cli/dot_memory.rs`, `cli/dot_cmd.rs`, and `core/scrub.rs`.

---

## 4. Verification Plan
1. **Depth check:** Assert every file in `vayu/` (excluding `.git/`, `target/`, `build/`) has `depth <= 3`.
2. **Rust unit & integration tests:** `cargo test --workspace` covering `core` (TOON, config, safety, FSM illegal-transition rejection), `platform` (Hyprland JSON parsing + mock backend), `perception` (tile hashing, diff, ASCII map), `voice` (Unicode TTS filter, FSM), and `swarm` (atomic registry, Herdr socket events, tmux/worktree args).
3. **Windows cross-typecheck:** `cargo check -p vayu-platform -p vayu-core --target x86_64-pc-windows-gnu`.
4. **Rune headless render:** `cargo run -p vayu-ui -- --snap /tmp/vayu-hud.png` (confirm non-empty PNG).
5. **Android live test:** Build `vayu-bubble.apk` (`./mobile/build.sh --mode rune --abi arm64-v8a --install`), grant `SYSTEM_ALERT_WINDOW` via `appops`, launch `dev.vayu.bubble/dev.rune.RuneActivity`, verify running UI/bubble via `adb exec-out screencap -p`.
6. **Live Linux CLI smoke:** `vayu --help`, `vayu swarm ls`, `vayu observe` / `vayu daemon status`.
