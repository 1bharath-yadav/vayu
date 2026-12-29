# Fast Reflex + Deep Delegation (Live Voice, Screen & Drawing Overlay)

* **Author:** Vayu maintainer (brainstormed via `/egm` → `egm-brainstorm`, Goldfish review skipped per user request)
* **Date:** 2026-12-27
* **Status:** Aligned — proceeding to `docs/designs/fast-reflex-live-overlay.md`

## Overview

Codex, Claude, `omp`, and `agy` are turn-based reasoning harnesses. Waiting for full STT → LLM → tool loop → TTS round-trips regularly takes 3–15+ seconds, which feels slow for voice, pointing, scrolling, or simple UI actions.

This proposal adds a **two-tier execution path** to Vayu:
1. **Zero-LLM Local Reflex Tier (`< 20 ms`):** Match deterministic voice/text commands (`stop`, `clear drawings`, `scroll down`, `click <n>`, `hide hud`) locally in Rust with zero network call.
2. **Live Multimodal WebSocket Tier (`~300–800 ms`):** Keep a persistent bidirectional WebSocket (starting with Gemini Live via `gemini-live`, with OpenAI Realtime / `oai-rt-rs` as an optional adapter) fed with 16 kHz PCM audio and dirty-gated, aspect-ratio-preserved JPEG frames. Expose instant local tools (cursor glide, click, draw/highlight/text overlay) plus one async tool (`delegate_to_agent`) that spawns existing `vayu` agent workers (`codex`, `claude`, `omp`, `agy`) and reports completion back into the live session.
3. **Cross-Platform Drawing & Pointing Overlay (`vayu-ui` / Rune):** Spawn a transparent, click-through overlay layer per display sharing reactive state (`annotations`, `pointer`, `caption`) so the live tier can draw boxes, arrows, circles, underlines, labels, and set-of-mark badges at 60 fps.

## Critique & Stress-Test Analysis

### 1. Real Environment & Crate Verification (What Exists Today)
- **API keys available locally:** `GEMINI_API_KEY` and `SARVAM_API_KEY` are set; `OPENAI_API_KEY` is unset. Starting with Gemini Live lets us test immediately without new credentials.
- **Crates verified on crates.io:**
  - `gemini-live = "0.1.9"` (Tokio client for Gemini Live WebSocket API)
  - `oai-rt-rs = "0.7.0"` (OpenAI Realtime / Live client)
  - `fast_image_resize = "6.2.0"` (pure-Rust SIMD resizer)
- **Reusable code already in Vayu:**
  - `perception/diff.rs` already provides FNV-1a `tile_hashes()`, `dirty_tiles()`, and `compute_dhash()`. Adding `xxhash` is unnecessary.
  - `ui/main.rs` already runs a single-process Rune app (`vayu-ui`) with `OverlaySpec`, `OverlayInput::Regions`, `WaylandLayer::Overlay`, `ExclusiveZone::None`, `StatusNotifierItem` close-to-tray, and `System`/`Black`/`White` themes.
  - `core/fsm.rs` already validates voice state transitions (`IDLE`, `LISTENING`, `RECORDING`, `PROCESSING`, `SPEAKING`, `ERROR`).
  - `cli/daemon.rs` already broadcasts `HudEvent` over `/run/user/1000/vayu.sock` and runs background agent turns with `AbortFlag`.

### 2. Gaps, Contradictions & Failure Modes in the Initial Proposal

| Area | Issue / Risk | Concrete Fix |
| --- | --- | --- |
| **Wayland self-capture** | Rune's pinned `exclude_from_capture` explicitly supports only Windows, macOS, and Android (`rune-host/src/window/spec.rs:196`). On Hyprland, `grim` captures `Layer::Overlay` drawings, so the live model will see and react to its own boxes/arrows. | Hide the annotation overlay for one frame during `grim` capture (or only grab when unchanged/needed), and add Hyprland `layerrule` (`no_anim`, `no_blur`, `no_shadow`) for the overlay namespace. Keep `exclude_from_capture(true)` on Windows/macOS/Android. |
| **Cross-compilation (`turbojpeg` / TLS)** | `turbojpeg` needs native C `libturbojpeg`, which complicates `aarch64-linux-android` bionic and `x86_64-pc-windows-gnu` builds. `gemini-live` / `oai-rt-rs` also add async TLS + WebSocket deps to `vayu` (~40 MB currently). | Use pure-Rust `jpeg-encoder` (or `image` JPEG) instead of `turbojpeg`. Gate live WebSocket code in a separate feature or crate (`live/` or `voice` feature `live-ws`) so minimal/offline builds stay lean and cross-compile cleanly. |
| **Coordinate distortion** | Stretching a `1920×1080` (`16:9`) screen into `768×768` (`1:1`) warps aspect ratio and breaks click/box alignment. | Preserve aspect ratio (e.g., max-edge `1024` → `1024×576` for `16:9`, JPEG quality ~70, ~40–80 KB), and map normalized `[0..1000]` coordinates against the active display's logical bounds from `Display`. |
| **Cost & privacy of 1 FPS streaming** | Continuously streaming 1 FPS screen + mic audio over a cloud WebSocket sends private screen contents and burns tokens even when idle. | Require an explicit active-session toggle (hotkey / HUD click / Voice button). Gate video frames on **both** `dirty_tiles` pixel change (max 1 FPS) **and** active voice/task state (or VAD speech-start + tool-requested snapshot). Offer a local-only fallback (`sherpa-onnx` / `ollama`). |
| **Safety bypass on fast tool calls** | Letting a remote live model call `click`, `type`, or `press` directly bypasses `vayu_core::SafetyPolicy` and confirmation gates. | Route every live instant action through the existing `SafetyPolicy` gate. Read-only visuals (`draw_annotation`, `highlight_box`, `point_cursor`, `show_caption`) run immediately; destructive/input actions obey `[gate]` rules and global `stop` / `Escape` abort. |
| **Feedback loop / stale state** | Drawing annotations directly via a separate `rune::run_windows` process splits ownership from `vayu-ui`'s existing tray, HUD, and socket listener. | Attach the full-display annotation overlay directly inside the existing single-process `vayu-ui` Rune `App` (driven by new `HudEvent::Draw` / `HudEvent::ClearDraw` / `HudEvent::Pointer` events over `vayu.sock`) instead of spawning a second GUI process. |
| **Stale model IDs** | Model names (`gemini-4-live`, `gemini-3.8-live`, `gpt-live-1.1`, `gpt-realtime-2.1-mini`) change frequently; hardcoding them breaks on API updates. | Make the live model ID configurable in `config.toml` (`[live] model = "..."`) and verify supported models against the live API before coding. |
| **Multi-turn context drift** | Delegated Codex/Claude tasks run in parallel while live voice conversation continues; unanchored results can speak out of turn or interrupt the user. | Track every delegation with a `job_id` and `summary`. Inject finished/failed results back into the live session as passive context (speaking briefly when idle or waiting for a pause). |

### 3. Secondary Trade-offs
- **Single-process `vayu-ui` vs separate overlay binary:** Keeping the annotation overlay inside `vayu-ui` saves RAM and shares `vayu.sock`, tray icon, and HUD state, at the cost of keeping drawing logic cleanly modularized in a new `ui/annotate.rs` file (`< 300` lines).
- **Direct `BidiGenerateContent` WebSocket vs `gemini-live` crate:** Using `gemini-live` (`0.1.9`) reduces boilerplate for audio buffers and `GoAway` reconnection, but it is an early `0.1.x` community crate — we should inspect its exact Cargo deps, TLS backend, and live model compatibility during `/egm-draft` before locking in.

## Goals vs. Non-Goals

* **In-Scope Goals:**
  * Zero-LLM local reflex matcher for deterministic commands (`stop`, `clear drawings`, `scroll up/down`, `click <n>`, `hide/show hud`).
  * Live multimodal WebSocket client (Gemini Live first, optional OpenAI Realtime adapter later behind a clean `LiveProvider` trait) with pre-warmed session on wake, `GoAway` reconnect, and configurable model ID.
  * Dirty-tile + aspect-ratio-preserving JPEG frame sender reusing `perception/diff.rs` + `fast_image_resize` + pure-Rust JPEG encoding.
  * Two-tier tool surface: instant safe local tools (draw/highlight/caption/pointer/click/scroll via `SafetyPolicy`) + async `delegate_to_agent(task_spec, agent)` spawning existing `vayu` daemon jobs and injecting completion updates back.
  * Click-through, multi-display annotation overlay attached inside `vayu-ui` (boxes, circles, underlines, arrows, text labels, pulsing pointer ring) synced over `HudEvent` on `vayu.sock`.
  * Hide-during-capture hook on Wayland/Hyprland so `grim` never captures Vayu's own drawings; `exclude_from_capture(true)` on Windows/macOS/Android.
* **Out-of-Scope Non-Goals:**
  * Streaming 24/7 ambient screen video when no live session is active.
  * Replacing `codex`, `claude`, `omp`, or `agy` for multi-file code editing, tests, or git workflows.
  * Building a second standalone GUI process separate from `vayu-ui`.
  * Embedding `libturbojpeg` C dependencies (must stay pure Rust / cross-compilable).
  * Replacing existing offline `sherpa-onnx` / `ollama` / `sarvam` voice modes (live WS is an opt-in fast mode).

## Alternatives Weighed

* **Separate `overlay` binary using its own `rune::run_windows`:** Rejected — duplicates `vayu.sock` listener, tray icon, and display tracking already running in `vayu-ui`.
* **`turbojpeg` + `xxhash`:** Rejected — `turbojpeg` requires C `libturbojpeg` (hurts Windows/Android cross-builds); `perception/diff.rs` already implements fast pure-Rust FNV-1a tile hashing.
* **Always-on 1 FPS full-resolution screenshot streaming:** Rejected — wastes bandwidth and tokens, sends private screen content when idle, and distorts coordinates if stretched to `768×768`.
* **Running Goldfish subagent reviews on this brief:** Skipped per explicit user instruction to reduce token usage.

## Key Decisions & Staging for Next Steps

1. **First live provider:** Gemini Live (`GEMINI_API_KEY` is already configured locally; `OPENAI_API_KEY` is unset). Keep behind a small `LiveProvider` trait so OpenAI Realtime can plug in later.
2. **Protocol extension:** Add `HudEvent::Draw`, `HudEvent::ClearDraw`, and `HudEvent::Pointer` to `core/protocol.rs` so both live tools and CLI (`vayu draw ...` / `vayu point ...`) drive the exact same Rune overlay.
3. **Architecture staging for `/egm-draft`:**
   - **Slice 1 (Zero-network foundation):** `HudEvent` overlay protocol + `ui/annotate.rs` click-through annotation/pointer overlay + Hyprland hide-during-`grim`-capture + zero-LLM reflex command matcher (verifiable offline via `--snap`).
   - **Slice 2 (Frame pipeline):** Aspect-ratio-preserving `fast_image_resize` + pure-Rust JPEG encoder gated by existing `perception/diff.rs` `dirty_tiles`.
   - **Slice 3 (Live WebSocket + delegation):** Feature-gated `live/` crate (`gemini-live` or minimal `tokio-tungstenite` client — verify exact API/deps in draft) wired into `cli/daemon.rs` with `SafetyPolicy`-checked instant tools and async `delegate_to_agent`.
4. **Resolved decisions (locked for `egm-draft`):**
   - **Frame streaming trigger:** Speech-gated full-display dirty frames (max 1 FPS strictly during active speech `ActivityStart` → `ActivityEnd`), plus 1 post-action verification frame (150–250 ms after click/type/press) and an on-demand `inspect_screen` tool. Optional Watch Mode (`proactive_video = true`) only when explicitly requested.
   - **JPEG encoder correction:** Use `jpeg-encoder = "0.7.1"` (`simd` feature, pure Rust) rather than `zune-jpeg` (decoder only) or `turbojpeg` (C dependency).
   - **Verified live model IDs (checked against `GEMINI_API_KEY`):** `models/gemini-4-live` and `models/gemini-3.8-live` support `bidiGenerateContent`. `models/gemini-live-1` reports empty `supportedGenerationMethods` (`[]`) and must not be used as default.
   - **Coordinate mapping:** Scale uniformly by `min(1.0, 1024.0 / max(w, h))` (`fast_image_resize`), run `perception/diff.rs::tile_hashes()` on the downscaled buffer (ignoring `<= 2` caret-blink tiles), and map Gemini's native `[0, 1000]` coordinates directly to active display logical dimensions.
   - **Wayland self-capture sync:** Send `SuspendOverlay { ack_id }` → wait for `OverlaySuspended { ack_id }` (skipped if `annotations.is_empty()`), run `grim -o <focused_output>`, then `ResumeOverlay`. Keep `exclude_from_capture = true` on Windows/macOS/Android.
