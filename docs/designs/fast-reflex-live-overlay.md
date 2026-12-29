# Design Document: Fast Reflex + Deep Delegation (Live Voice, Screen & Drawing Overlay)

* **Author:** Vayu maintainer
* **Date:** 2026-12-27
* **Status:** Implemented (Slices 1–3 verified offline + live `models/gemini-4-live` tool-call handshake; audio I/O loop and Windows/Android cross-compiles noted below)
* **Predecessor Brief:** [concepts_brief.md](../maintainers/concepts_brief.md)

## 1. Overview & Goals

Turn-based agent harnesses (`codex`, `claude`, `omp`, `agy`) take 3–15+ seconds per voice turn because every prompt waits for STT, a full reasoning loop, tool execution, and TTS. This design splits Vayu into two paths:

1. **Fast Reflex path (`< 20 ms` local / `~300–800 ms` live WebSocket):** Handle deterministic commands (`stop`, `clear drawings`, `scroll up/down`, `click <n>`, `hide/show hud`) locally with zero network call. Route live conversational voice, screen reading, and immediate visual guidance through a persistent WebSocket (`models/gemini-4-live` default, behind a `RealtimeSession` trait so OpenAI Realtime can plug in later).
2. **Deep Delegation path (async background jobs):** Offload multi-file edits, builds, tests, and git operations to existing `vayu` CLI workers via an async `delegate_task` tool. The live model acknowledges immediately, continues listening, and injects finished results back into the live session when ready.
3. **Click-Through Drawing & Pointing Overlay (`vayu-ui`):** Attach a lazy, multi-display transparent overlay inside the existing single-process Rune app (`vayu-ui`), driven by new `HudEvent` messages over `/run/user/$UID/vayu.sock` (`box`, `circle`, `arrow`, `underline`, `text`, `badge`, `pointer`), with automatic TTL expiry so stale drawings clear even if the backend disconnects.

### Verified Baseline Facts (Checked Locally 2026-12-27)
- `GEMINI_API_KEY` and `SARVAM_API_KEY` are set; `OPENAI_API_KEY` is unset.
- Live Gemini API `/v1beta/models` reports `bidiGenerateContent` support on `models/gemini-4-live`, `models/gemini-3.8-live`, `models/gemini-3.8-live-extended-thinking`, `models/gemini-3.1-flash-live-preview`, and `models/gemini-3.5-transcribe-live`. `models/gemini-live-1` reports `[]` (no `bidiGenerateContent`) and is not used.
- Crates verified on crates.io: `gemini-live = "0.1.9"` (MIT, default features empty), `fast_image_resize = "6.2.0"`, `jpeg-encoder = "0.7.1"` (`simd` feature, pure Rust). Note: `zune-jpeg` is a decoder only and cannot encode JPEGs.
- Installed compositor: **Hyprland 0.57.2**. Verify exact `layerrule` syntax (`no_anim` / `noanim`) against `hyprctl` during Slice 1 rather than assuming older 0.46 rules.
- Rune `exclude_from_capture` (`rune-host/src/window/spec.rs:196`) applies to Windows, macOS, and Android only — not Wayland/`grim`.
- Existing reusable code: `perception/diff.rs` (`tile_hashes()`, `dirty_tiles()`, `compute_dhash()`), `core/safety.rs` (`SafetyPolicy`), `core/fsm.rs` (`VoiceFsm`), `cli/daemon.rs` (`HudEvent` broadcast bus, async job runner, `AbortFlag`), and `ui/main.rs` (single-process Rune host with `OverlaySpec`, tray, and `System`/`Black`/`White` themes).

## 2. System Architecture & Data Flow

```text
Mic (16 kHz s16 PCM) ──► Zero-LLM Reflex Matcher ──(hit)──► Local Action / Overlay (< 20 ms)
        │
        └──(miss)──► Live Session (RealtimeSession trait, default: Gemini Live WS)
                           ▲                     │
                           │ JPEG (max 1024px)   │ tool calls
                           │ speech-gated ≤1 FPS │
                     Capture Pipeline            ▼
                     (grim + suspend ack   Tool Dispatcher
                      + fast_image_resize  ├─ Tier 1 (Auto-allow): draw_annotation,
                      + diff.rs 16x16        point_at, clear_overlay, inspect_screen,
                      + jpeg-encoder q75)    delegate_task (async Codex/Claude/omp/agy)
                                           └─ Tier 2/3 (SafetyPolicy::evaluate):
                                             click, type_text, key_press, scroll
                                             (blocks on HUD approval if GateAction::Ask)
                                                 │
                                                 ▼ HudEvent over vayu.sock
                                           vayu-ui (Rune single process)
                                           └─ Lazy Overlay Window (ui/annotate.rs)
                                              • Auto-expires by ttl_ms
                                              • Ack-synced hide during grim on Wayland
```

### Frame Trigger Policy (Hybrid Event-Driven)
1. **Speech onset (`ActivityStart` / VAD):** Capture focused full display (`grim -o <output>`), downscale uniformly by `min(1.0, 1024.0 / max(w, h))` (`1920×1080 → 1024×576`), diff 16×16 tiles on the downscaled buffer via `perception/diff.rs`, skip if `dirty_tiles.len() <= 2` (caret blink) unless first frame of session, encode JPEG quality 75, and push while user is still speaking.
2. **During active speech (`ActivityStart` → `ActivityEnd`):** At most 1 FPS, only when `dirty_tiles.len() > 2`.
3. **Post-action verification:** Push 1 fresh frame `150–250 ms` after any `click`, `type_text`, or `key_press` tool completes.
4. **On-demand tool (`inspect_screen`):** Bypass dirty filter and send 1 fresh frame immediately.
5. **Opt-in Watch Mode (`proactive_video = true`):** Only enabled when explicitly requested ("watch my screen"). Off by default.

## 3. Contracts & Schemas

### 3.1 `core/config.rs` — New `[live]` Section
- `enabled: bool` (default `false` — opt-in alongside existing `sherpa-onnx` / `ollama` / `sarvam` modes)
- `provider: String` (`"gemini"` default; `"openai"` reserved)
- `model: String` (default `"gemini-4-live"`)
- `thinking_level: String` (default `"minimal"`)
- `max_frame_edge: u32` (default `1024`)
- `jpeg_quality: u8` (default `75`)
- `default_ttl_ms: u64` (default `5000`)
- `post_action_delay_ms: u64` (default `200`)
- `proactive_video: bool` (default `false`)
- API key resolved strictly from environment (`GEMINI_API_KEY` / `VAYU_LIVE_API_KEY`), never logged or written to disk.

### 3.2 `core/protocol.rs` — New `HudEvent` & Ack Variants
- `DrawOverlay { id: String, kind: String, x: f32, y: f32, w: f32, h: f32, label: String, color: String, ttl_ms: u64 }` — coordinates normalized `[0.0, 1000.0]` relative to the active display's logical bounds. `kind` ∈ `{ "box", "circle", "arrow", "underline", "text", "badge", "pointer" }`.
- `ClearOverlay { id: Option<String> }` — clears one annotation by `id`, or all when `None`.
- `SuspendOverlay { ack_id: u64 }` — requests `vayu-ui` to hide active annotations and commit an empty frame before `grim` captures.
- `ResumeOverlay` — restores non-expired annotations after capture finishes.
- `ConfirmRequest { req_id: String, summary: String, reason: String }` — shown on HUD when `SafetyPolicy::evaluate()` returns `GateAction::Ask`.
- RPC methods (Unix socket only by default; `draw`/`clear_overlay` allowed on CLI `vayu draw`):
  - `overlay_suspended { ack_id }` — sent by `vayu-ui` after hiding and committing 1 frame (timeout `80 ms`, fail-open so capture never hangs).
  - `confirm_reply { req_id, approved: bool }` — resolves pending Tier 2/3 tool call.
  - `live_start` / `live_stop` / `live_status` — controls the live WebSocket session.

### 3.3 `live/` Workspace Crate (Feature-Gated `live-ws`)
- Kept outside default minimal cross-compilation targets behind a Cargo feature flag `live-ws` on `vayu-cli` so offline Linux, Windows, and Android Termux builds do not pull WebSocket/TLS deps unless requested.
- Trait `RealtimeSession`:
  - `send_audio(pcm_16k_s16: &[u8]) -> Result<()>`
  - `send_frame(jpeg: &[u8]) -> Result<()>`
  - `send_tool_response(call_id: &str, payload: Value) -> Result<()>`
  - `send_context(text: &str) -> Result<()>` (used for async `delegate_task` completion notifications)
  - `recv_event() -> Result<LiveEvent>` (`AudioOut`, `Transcript`, `ToolCall`, `ActivityStart`, `ActivityEnd`, `GoAway`, `Closed`)
- Initial adapter: `live/gemini.rs` wrapping `gemini-live` (`0.1.9`) with automatic `GoAway` session resumption and `thinking_level = "minimal"`.

### 3.4 Zero-LLM Reflex Tier (`cli/reflex.rs`)
Matches trimmed, lowercased text before hitting the live model or CLI agent:
- `"stop"` / `"cancel"` / `"abort"` → `AbortFlag` + clear audio playback
- `"clear"` / `"clear drawings"` / `"clear screen"` → `HudEvent::ClearOverlay { id: None }`
- `"hide hud"` / `"show hud"` → toggle `hud_hidden`
- `"scroll down"` / `"scroll up"` → `act scroll` on pointer/center
- `"click <id>"` → click cached Set-of-Mark element `<id>` (only when `SafetyPolicy` allows)
Any ambiguous phrasing falls through immediately to the live WebSocket model.

### 3.5 Wayland Self-Capture Sync
- On **Windows, macOS, Android:** `OverlayOptions { exclude_from_capture: true, ..Default::default() }`. Zero hide/resume traffic.
- On **Wayland/Hyprland:**
  - If `vayu-ui` reports no active annotations (tracked in daemon state whenever `DrawOverlay` / `ClearOverlay` / TTL expiry changes), skip `SuspendOverlay` completely (`0 ms` overhead).
  - Otherwise send `SuspendOverlay { ack_id }`, wait up to `80 ms` for `overlay_suspended { ack_id }`, run `grim -o <focused_output>`, then immediately send `ResumeOverlay`.
  - Document the verified Hyprland `0.57.2` `layerrule` snippet for disabling animation/blur/shadow on the annotation overlay namespace.

### 3.6 SafetyPolicy & Confirmation Bridge
- **Tier 1 (auto-allow):** `draw_annotation`, `point_at`, `clear_overlay`, `inspect_screen`, `delegate_task`.
- **Tier 2/3 (`SafetyPolicy::evaluate`):** `click`, `type_text`, `key_press`, `scroll`.
  - `GateAction::Allow` → execute immediately, wait `post_action_delay_ms`, send verification frame, return tool result.
  - `GateAction::Ask` → emit `HudEvent::ConfirmRequest`, block the single tool-call task (up to 30 s) until `confirm_reply`, never stall incoming audio or `stop`/`abort`.
  - `GateAction::Deny` → return structured error to the live model immediately without executing.

## 4. Alternatives Considered

* **Continuous 1 FPS dirty streaming during full session:** Rejected by author — costs ~$0.09–$0.12/hr, floods the 131K context window with idle cursor-blink frames, and adds continuous `grim` + JPEG encode load on i5-13500H.
* **Active window only capture:** Rejected by author — misses top bars, notifications, popups, and floating dialogs outside the window, and forces per-window offset math on every overlay and click coordinate.
* **`zune-jpeg` / `turbojpeg` for JPEG encoding:** Rejected — `zune-jpeg` is a decoder only (cannot encode); `turbojpeg` pulls native C `libturbojpeg`, complicating ARM64 Android and Windows cross-builds. Use pure-Rust `jpeg-encoder = "0.7.1"` (`simd` feature) with `[profile.dev.package.jpeg-encoder] opt-level = 3` and `[profile.dev.package.fast_image_resize] opt-level = 3`.
* **Second standalone `rune::run_windows` overlay binary:** Rejected — duplicates `vayu.sock` listener, tray icon, and display state already inside `vayu-ui`.
* **Goldfish subagent review before implementation:** Skipped per explicit author instruction to reduce token usage.

## 5. Detailed Implementation Plan (3 Verifiable Slices)

### Slice 1 — Zero-Network Overlay, Reflex Tier & Capture Sync
No WebSocket or API calls required; verifiable offline via `--snap` and unit tests.
1. `core/protocol.rs` — add `DrawOverlay`, `ClearOverlay`, `SuspendOverlay`, `ResumeOverlay`, `ConfirmRequest` variants to `HudEvent` with unit serialization tests.
2. `core/config.rs` — add `[live]` `LiveConfig` struct with defaults above and env override helper.
3. `cli/reflex.rs` (new) — deterministic zero-LLM reflex matcher (`match_reflex(text)`) with unit tests covering stop, clear, hud toggle, scroll, and click-id fallthrough.
4. `cli/daemon.rs` — add `overlay_suspended`, `confirm_reply`, and `draw`/`clear_overlay` RPC handlers plus pending ack channel (`80 ms` timeout) and live annotation counter.
5. `cli/main.rs` — add `vayu draw` and `vayu draw --clear` CLI helpers for deterministic testing and agent use.
6. `ui/annotate.rs` (new, `< 300` lines) — lazy full-display click-through overlay renderer (`box`, `circle`, `arrow`, `underline`, `text`, `badge`, `pointer` with TTL expiry and `OverlayInput::None`). Add `exclude_from_capture: true` on non-Linux hosts.
7. `ui/main.rs` — listen for new `HudEvent` variants, mount/park `ui/annotate.rs` lazily, handle `SuspendOverlay` → hide + 1-frame commit + `overlay_suspended` ack, and display compact `ConfirmRequest` approval buttons on HUD when triggered. Add `--tab annotate-demo` / `--annotate-snap` headless visual test.
8. Verify Hyprland `0.57.2` `layerrule` syntax (`hyprctl` test) and document in `.agents/vayu-linux/SKILL.md`.

### Slice 2 — Aspect-Ratio Frame Pipeline (Pure Rust)
1. `perception/Cargo.toml` — add optional/workspace deps `fast_image_resize = "6.2.0"` and `jpeg-encoder = { version = "0.7.1", features = ["simd"] }`.
2. `Cargo.toml` — add `[profile.dev.package.jpeg-encoder] opt-level = 3` and `[profile.dev.package.fast_image_resize] opt-level = 3`.
3. `perception/live_frame.rs` (new) — uniform aspect-ratio downscaler (`max_edge = 1024`), `tile_hashes()`/`dirty_tiles()` reuse on downscaled buffer (`16×16` tiles, ignore `<= 2` dirty tiles), pure-Rust JPEG encoding (`q = 75`), and `[0..1000]` ↔ display logical pixel mapping helpers with unit tests.

### Slice 3 — Live WebSocket Session (`live/` Crate) & Tool Delegation
1. `live/Cargo.toml` & `live/lib.rs` (new, `depth <= 2`) — `RealtimeSession` trait, `LiveEvent`, `LiveToolSpec`, and `gemini.rs` adapter (`gemini-live = "0.1.9"`).
2. `Cargo.toml` & `cli/Cargo.toml` — wire `live/` behind `live-ws` feature flag (verify `cargo check --workspace` without `live-ws` stays clean and fast).
3. `cli/live_runner.rs` (new) — connects `RealtimeSession`, speech-gated frame trigger (`ActivityStart` → `ActivityEnd` ≤ 1 FPS + post-action verification + `inspect_screen`), Tier 1/2/3 tool dispatcher through `SafetyPolicy::evaluate()`, and async `delegate_task` spawning existing `vayu` agent turns with completion context injection.
4. `cli/daemon.rs` & `cli/main.rs` — wire `live_start` / `live_stop` / `live_status` RPC and `vayu live start|stop|status`.
5. `ui/settings_voice.rs` — add a compact pointer/toggle for Live Reflex mode (`model`, `proactive_video` toggle) while keeping offline engines untouched.
6. Docs — update `docs/architecture.md`, `docs/platforms.md`, and `SKILL.md` after live verification.

## 6. Open Verification Check Before Slice 3
- Confirm exact `gemini-live 0.1.9` TLS backend and whether `cargo build --release -p vayu-cli --features live-ws` cross-compiles cleanly to `x86_64-pc-windows-gnu` and `aarch64-linux-android`.
- Verify live `models/gemini-4-live` tool-call + `thinking_level = "minimal"` schema against `GEMINI_API_KEY` before finalizing `live/gemini.rs`.
