# Cross-Platform Perception Refactor & Capture Contract

* **Author:** 1bharath-yadav
* **Status:** Draft — Step 5 (Detailed Implementation Plan pending review)
* **Date:** 2026-12-27

--------------------------------------------------------------------------------

## Overview

Vayu runs two perception paths across Linux (Hyprland, Wayland, X11), Windows, and Android (Termux):

1. **Live Reflex (`live-ws`):** Streams raw screen frames to `models/gemini-4-live` through `LiveFrameEncoder` (`resize <= 1024 px` → post-resize `16x16` tile diff → SIMD JPEG `q = 75`).
2. **Structured Grounding (`vayu observe`):** Uses an OS accessibility fast path on Windows and Android, short-circuits screenshot + OCR when the tree is dense, and falls back to screenshot + OCR/VLM + asymmetric AX/vision fusion (`perception/fusion.rs`). Linux keeps AT-SPI disabled and always uses vision/OCR.

This design fixes four verified cross-platform bugs found in the source audit, removes avoidable PNG/subprocess overhead where measurements support it, and evaluates unifying frame metadata (`CapturedFrame`) and overlay capture synchronization (`CaptureCoordinator`).

## The Problem

Code inspection and local measurements on this host (`eDP-1`, `1920x1080`, `scale = 1.25`) identified concrete defects and bottlenecks:

1. **Physical vs. logical mismatch on Hyprland (`platform/hyprland.rs:173`):** `parse_focused_monitor_json()` is documented as returning `(logical_w, logical_h, scale)` but actually returns raw physical `(mon.width, mon.height, mon.scale)` (`1920x1080` instead of `1536x864` at `scale = 1.25`). Any downstream caller mapping `[0, 1000]` coordinates against `display_size()` inherits a `1.25x` error on scaled displays. It also omits monitor `name`, `x`, `y`, and `transform`.
2. **Multi-monitor capture mismatch (`platform/linux.rs:65`):** `build_grim_args()` runs `grim -l 0 -` with no `-o <focused_output>`, capturing all outputs combined while `display_size()` reports only one monitor.
3. **Self-capture gap in `vayu observe` (`cli/main.rs:755`):** `Commands::Observe` calls `backend.capture_frame()` directly instead of the daemon's `suspend_overlay` / `resume_overlay` sync. Only `cli/live_runner.rs` currently suppresses `vayu-annotate` during capture.
4. **Android target cropping & misleading label (`platform/android.rs:414,452`):** `capture_frame()` ignores `CaptureTarget::Window` and `CaptureTarget::Region`, always returning full-screen `screencap -p`. `capture_method()` reports privilege transport (`self-adb`, `shizuku-rish`, `root-su`, `direct-sh`) instead of capture format/method.
5. **Windows DPI & PowerShell startup cost (`platform/windows.rs:292-310`):** `display_size()` uses `GetSystemMetrics(SM_CXSCREEN / SM_CYSCREEN)` without explicit `PER_MONITOR_AWARE_V2` DPI awareness, and `dump_accessibility_raw()` spawns PowerShell with `Add-Type` on every call.
6. **Stale comment (`perception/ocr.rs:2`):** Docstring still references an `oa` OpenVINO/OmniParser bridge that Vayu does not call.

### Stress-Test Notes on Proposed Optimizations

* **Linux `grim -t ppm` vs. `grim -l 0`:** Measured locally (5 runs, `eDP-1` `1920x1080`):
  * `grim -l 0 -`: avg `38.58 ms` (min `29.20`, max `50.91`), `6,231,956 B`
  * `grim -l 0 -o eDP-1 -`: avg `46.97 ms` (min `34.18`, max `59.89`), `6,231,956 B`
  * `grim -t ppm -o eDP-1 -`: avg `40.61 ms` (min `35.21`, max `53.65`), `6,220,817 B`
  * Note: PPM removes PNG CRC/decode CPU inside Rust (not the `~40 ms` `grim` subprocess/pipe time itself), **but** outputs 3-byte RGB instead of 4-byte RGBA. Adopting PPM requires either a 1-pass RGB→RGBA expand (adding ~1–2 ms + 8.3 MB copy) or changing `FrameRgba` / `LiveFrameEncoder` / `diff.rs` to accept 3-byte RGB.
* **Android raw `screencap` header size:** Raw `screencap` does not use a universal 12-byte header. Android 11+ (including HyperOS / Android 17) commonly prepends a 16-byte header (`width`, `height`, `format`, `colorspace`). Hardcoding 12 bytes shifts every pixel by 1 RGBA pixel. Any raw parser must check `header_len = bytes.len() - w * h * 4` ∈ `{12, 16}` and `format == 1` (`RGBA_8888`), falling back to `screencap -p` otherwise.
* **Windows COM crate trade-off:** `platform/Cargo.toml` currently uses `windows-sys 0.61` with no COM dependency. Replacing PowerShell UIA with native Rust COM UIAutomation (`windows` or `uiautomation` crate) cuts cold AX latency significantly but increases cross-compile surface and build time.
* **Cross-check scope vs. repository rules:** Per `~/.agents/AGENTS.md`, keep changes modular and minimal, verify with unit tests before/after, and avoid premature shared abstractions.

## Goals

* Eliminate coordinate drift between captured pixel buffers and OS click/overlay coordinates on scaled, rotated, and multi-monitor displays (`physical_size`, `logical_size`, `origin`, `scale_factor`).
* Ensure `vayu observe` and `cli/live_runner.rs` both avoid capturing active `vayu-annotate` boxes on Wayland/Hyprland through one shared capture sync path.
* Fix Android `CaptureTarget::Region` / `Window` cropping and normalize `capture_method()` reporting semantics across Linux, Windows, and Android.
* Remove PNG encode/decode overhead on Android (`screencap`) and evaluate raw RGB/PPM on Linux (`grim`) and native COM UIA on Windows with verified latency measurements.

## Non-Goals

* Enabling Linux AT-SPI accessibility APIs (explicitly disabled by project and local host rules).
* Rewriting `vayu-ui` overlays, Gemini Live WebSocket logic, or `perception/fusion.rs` merge thresholds (`IoMin >= 0.75`, `IoU >= 0.50`).
* Implementing DXGI/WGC capture on Windows or in-process `wlr-screencopy` on Linux in the initial phases (deferred until subprocess baselines are measured after Phase 0/1).
* Adding `oa` delegation or any Python/OpenVINO dependency to `vayu-perception`.

## Resolved Decisions

* **Pixel format contract:** Use `PixelFormat { Rgb8, Rgba8 }` on `CapturedFrame` (avoids an 8.3 MB RGB→RGBA copy for Linux `grim -t ppm` while keeping Windows GDI and Android `RGBA_8888` zero-copy).
* **Windows UIA backend:** Defer native Rust COM UIAutomation (`windows` / `uiautomation` crate) to a follow-up PR; ship `PER_MONITOR_AWARE_V2` + `GetMonitorInfoW` on existing `windows-sys 0.61`.
* **Delivery scope:** Bundle Phase 0 bug/hygiene fixes + `grim -t ppm` + guarded `{12, 16}`-byte Android raw `screencap` + `CapturedFrame` / `CaptureCoordinator` into one pass so `linux.rs` and `android.rs` are modified once.
* **Hyprland rotation:** Swap `(logical_w, logical_h)` in `parse_focused_monitor_json()` when `transform % 2 == 1` (`90°`/`270°`).

## Critical User Journeys (CUJs)

### CUJ 1: Scaled Multi-Monitor Hyprland Click & Observe
* **Given**: Two monitors attached, focused monitor `eDP-1` at `1920x1080`, `scale = 1.25` (logical `1536x864`), with an active `vayu-annotate` box visible.
* **When**: An agent runs `vayu observe` or triggers a Live Reflex `inspect_screen` frame.
* **Then**: Capture targets only `eDP-1`, suspends `vayu-annotate` (`80 ms` fail-open, always resumed), returns `physical_size = (1920, 1080)` and `logical_size = (1536, 864)`, and maps `[0, 1000]` tool coordinates back to exact `1536x864` logical pixels.

### CUJ 2: Android Cropped Region Grounding
* **Given**: Android/Termux device with `self-adb` or `shizuku-rish` and `VayuAccessibilityService` unavailable or sparse.
* **When**: An agent runs `vayu observe --cell B3` or `window:<id>`.
* **Then**: `capture_frame()` returns only the requested region pixels (not the full display) with `origin` set to the region top-left, decoded without phone-side PNG compression when raw `RGBA_8888` header validation succeeds.

### CUJ 3: Windows High-DPI Grounding
* **Given**: Windows monitor at `125%` or `150%` display scaling.
* **When**: An agent runs `vayu observe` and clicks a returned element center.
* **Then**: Process startup configures `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`, `display_size()` / `CapturedFrame` reports consistent monitor bounds via `GetMonitorInfo`, and clicks land on the targeted element without DPI scaling offset.

## Technical Plan (Architecture)

```text
  ┌─────────────────────────┐          ┌──────────────────────────────┐
  │ Track 1: Live Reflex    │          │ Track 2: Structured Grounding│
  │ (cli/live_runner.rs)    │          │ (vayu observe / Codex / ...) │
  └────────────┬────────────┘          └──────────────┬───────────────┘
               │                                      │
               │                        [Win/Android: AX fast path ->
               │                         dense short-circuit?]
               │                                      │ (sparse / Linux)
               ▼                                      ▼
  ┌───────────────────────────────────────────────────────────────────┐
  │ CaptureCoordinator (cli/capture.rs)                               │
  │   - In-process daemon: with_overlay_suspended() (80 ms fail-open) │
  │   - CLI subprocess:    daemon RPC suspend_overlay / resume_overlay│
  │   - Daemon offline / non-Linux: direct capture (0 ms overhead)    │
  └──────────────────────────────┬────────────────────────────────────┘
                                 ▼
  ┌───────────────────────────────────────────────────────────────────┐
  │ PlatformBackend::capture_frame(target) -> CapturedFrame           │
  │   - Linux/Hyprland: grim -t ppm -o <focused_output> - (Rgb8)      │
  │                     fallback: grim -l 0 / scrot (Rgba8)           │
  │   - Windows:        PER_MONITOR_AWARE_V2 + GetMonitorInfoW        │
  │                     + GDI BitBlt (Rgba8)                          │
  │   - Android:        raw screencap ({12,16}-byte hdr, RGBA_8888)   │
  │                     fallback: screencap -p + crop_region()        │
  └──────────────────────────────┬────────────────────────────────────┘
                                 │
              ┌──────────────────┴──────────────────┐
              ▼                                     ▼
  LiveFrameEncoder (perception/live_frame.rs)   diff.rs / ocr.rs / fusion.rs
  - U8x3 (Rgb8) or U8x4 (Rgba8) resize          - stride = bytes_per_pixel()
  - post-resize 16x16 tile diff                 - PNG encode only if OCR/--save
  - SIMD JPEG q=75 (Rgb / Rgba direct)          - logical_size & origin preserved
```

### 1. Unified Frame Contract (`core/protocol.rs`)

Replace bare `FrameRgba` on `PlatformBackend::capture_frame()` with `CapturedFrame` (keeping `FrameRgba` as a lightweight compat wrapper or migrating call sites directly — prefer direct migration since only `platform`, `perception`, and `cli` construct/consume it):

* `PixelFormat`: `#[derive(Debug, Clone, Copy, PartialEq, Eq)]` enum `{ Rgb8, Rgba8 }` with `bytes_per_pixel(&self) -> usize` (`3` / `4`).
* `CapturedFrame`:
  * `format: PixelFormat`
  * `pixels: Vec<u8>`
  * `physical_size: (u32, u32)` — actual buffer `(width, height)` in pixels.
  * `logical_size: (u32, u32)` — OS coordinate space `(width, height)` for clicks, cell bounds, and overlays.
  * `origin: (i32, i32)` — top-left offset of the captured monitor or region in virtual desktop coordinates.
  * `scale_factor: f32` — active monitor DPI scale (`>= 0.1`).
* Helpers: `width()`, `height()`, `expected_len()`, `crop_region(x, y, w, h) -> Result<CapturedFrame>` (clamps to physical bounds, sets `origin` offset, updates `logical_size` proportionally via `scale_factor`).
* Coordinate note: `origin` + `logical_size` let callers map any local pixel `(px, py)` back to desktop logical coordinates via `(origin.0 + px / scale_factor, origin.1 + py / scale_factor)` without re-querying `display_size()`.

### 2. Hyprland Monitor Metadata & Rotation (`platform/hyprland.rs`)

Extend `HyprMonitor` deserialization with `name: String`, `x: i32`, `y: i32`, and `transform: u32` (default `0`). Introduce `HyprMonitorInfo`:

* `name: String` (e.g. `"eDP-1"`)
* `physical_size: (u32, u32)` (`mon.width`, `mon.height`)
* `logical_size: (u32, u32)`:
  * Base scaled size: `((mon.width as f32 / scale).round() as u32, (mon.height as f32 / scale).round() as u32)`
  * When `transform % 2 == 1` (`90°`/`270°` rotation), swap `(logical_w, logical_h)` (and note physical `grim` output buffer dimensions match the rotated monitor orientation).
* `origin: (i32, i32)` (`mon.x`, `mon.y`)
* `scale: f32` (`mon.scale.max(0.1)`)
* `transform: u32`

Keep `parse_focused_monitor_json()` delegating to the new `parse_focused_monitor_info()` (returning logical `(w, h, scale)`) so existing callers stop receiving physical dimensions on scaled displays.

### 3. Linux Capture (`platform/linux.rs`)

* `build_grim_args(output: Option<&str>, region: Option<(i32, i32, u32, u32)>, format: GrimFormat)`:
  * Default `GrimFormat::Ppm`: emits `["-t", "ppm", ...]` (with `-o <name>` when `region.is_none()` and focused monitor name is known, or `-g "x,y wxh"` for regions).
  * Fallback `GrimFormat::Png`: emits `["-l", "0", ...]` if `grim` rejects `-t ppm` (e.g., older version) or PPM parse fails.
* Pure-Rust `parse_ppm_p6(bytes: &[u8]) -> Result<CapturedFrame>`:
  * Validates `"P6"` magic, skips whitespace and `# ...` comment lines, parses `width`, `height`, and `maxval == 255`, checks `pixels.len() == width * height * 3`, returns `PixelFormat::Rgb8` directly with zero pixel copying.
* `scrot` fallback remains `Rgba8` via `decode_png_rgba()` with `scale_factor = 1.0`.
* `capture_method()`: reports `"grim-ppm"` (or `"grim-png"` / `"scrot"` / `"unavailable"`).

### 4. Android Capture & Transport Reporting (`platform/android.rs`)

* Pure-Rust `parse_raw_screencap(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)>`:
  * Requires at least 16 bytes; reads little-endian `w`, `h`, `format`.
  * Validates `format == 1` (`PIXEL_FORMAT_RGBA_8888`) and `w > 0 && h > 0`.
  * Computes `pixel_len = w * h * 4` and `header_len = bytes.len().checked_sub(pixel_len)`.
  * Accepts ONLY `header_len == 12` or `header_len == 16` (covering pre-Android-11 and Android 11+/HyperOS/Android-17 headers). Rejects any mismatch so the caller falls back cleanly to `screencap -p`.
* `capture_frame(target)`:
  * Tries `screencap` (raw) first, falling back to `screencap -p` (PNG) if raw fails or header/format check fails.
  * For `CaptureTarget::Window(id)`, resolves bounds from `list_windows()` (returning `NotFound` if missing).
  * For `CaptureTarget::Region { x, y, w, h }` or `Window`, crops the decoded `CapturedFrame` via `crop_region()`.
* Reporting split:
  * `capture_method()` returns `"screencap-raw"` / `"screencap-png"` / `"unavailable"`.
  * Add `capture_transport(&self) -> Option<&'static str>` on `PlatformBackend` (default `None`); Android returns `Some("self-adb" | "shizuku-rish" | "root-su" | "direct-sh")`. `vayu observe` emits `capture_transport` when `Some`.

### 5. Windows DPI Awareness & Monitor Bounds (`platform/windows.rs`)

* Call `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)` once via `std::sync::Once` at backend init / capture (ignoring already-set errors if the host already configured DPI awareness; requires adding `Win32_UI_HiDpi` feature to `windows-sys` in `platform/Cargo.toml` — verify feature name exists in `windows-sys 0.61` before implementation).
* Query the focused/foreground monitor via `MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST)` + `GetMonitorInfoW` for `origin`, `physical_size`, and `scale_factor` (via `GetDpiForMonitor` or `GetDpiForWindow` / `96.0`), falling back to `GetSystemMetrics(SM_CXSCREEN / SM_CYSCREEN)` when unavailable.
* Keep `dump_accessibility_raw()` on PowerShell UIA in this pass (native COM UIA deferred).

### 6. Shared `CaptureCoordinator` (`cli/capture.rs`)

Consolidate overlay capture suppression so `Commands::Observe` and `cli/live_runner.rs` share one path:

* `capture_with_daemon_state(state: &Arc<Mutex<DaemonState>>, target: CaptureTarget) -> Result<CapturedFrame>`:
  * Used by `cli/live_runner.rs`. On Linux, wraps `backend.capture_frame(target)` in `daemon::with_overlay_suspended()` (`80 ms` fail-open, always emits `ResumeOverlay`). On non-Linux (`exclude_from_capture: true`), calls `capture_frame` directly.
* `capture_from_cli(backend: &dyn PlatformBackend, target: CaptureTarget, auth_token: Option<&str>) -> Result<CapturedFrame>`:
  * Used by `Commands::Observe`. On Linux, if `vayu.sock` is reachable, sends `suspend_overlay` (short-circuits at `0 ms` if no annotations active, `80 ms` fail-open otherwise), calls `backend.capture_frame(target)`, and unconditionally sends `resume_overlay` via a `Drop` guard whenever `suspended == true` (even on capture error). If the daemon is stopped/unreachable, captures directly without failing.

### 7. Stride-Aware `perception/` (`diff.rs`, `live_frame.rs`, `ocr.rs`)

* `perception/diff.rs`:
  * `tile_hashes(frame, tile)` and `compute_dhash(frame)` compute `bpp = frame.format.bytes_per_pixel()` and `stride = width * bpp` (supporting both `Rgb8` and `Rgba8` with zero pixel conversion).
  * `encode_png(frame)` passes `png::ColorType::Rgb` for `Rgb8` and `png::ColorType::Rgba` for `Rgba8`.
* `perception/live_frame.rs`:
  * `LiveFrameEncoder::encode_if_dirty(src: &CapturedFrame, force: bool)`:
    * Removes the separate `logical_size: (u32, u32)` parameter — reads `src.logical_size`, `src.origin`, and `src.scale_factor` directly from `CapturedFrame`.
    * Resizes with `PixelType::U8x3` (`Rgb8`) or `PixelType::U8x4` (`Rgba8`).
    * Runs `tile_hashes()` on the resized buffer.
    * Encodes via `jpeg_encoder::ColorType::Rgb` (`Rgb8`) or `ColorType::Rgba` (`Rgba8`).
  * `LiveFrame` gains `origin: (i32, i32)` and `scale_factor: f32` alongside `logical_size`, `encoded_size`, `dirty_count`, `forced`, and `jpeg`.
* `perception/ocr.rs`:
  * Update the stale line 2 doc comment to match standalone `llama-mtmd-vlm` / `tesseract` / `rapidocr-uv`.

### Risk & Edge-Case Matrix

| Risk | Mitigation |
| --- | --- |
| Older `grim` binary rejects `-t ppm` | Fall back to `grim -l 0` PNG path and parse as `Rgba8`. |
| Android device emits non-`RGBA_8888` raw `screencap` or unusual header size | Strict check `format == 1 && (header_len == 12 || header_len == 16)`; any mismatch falls back to `screencap -p`. |
| `vayu observe` errors mid-capture after `suspend_overlay` | Rust `Drop` guard fires `resume_overlay` before returning the error. |
| `vayu-ui` hangs on `SuspendOverlay` | Existing `80 ms` fail-open timeout + `ResumeOverlay` emit. |
| `windows-sys 0.61` feature name mismatch for HiDPI | Verify exact feature flags in `~/.cargo/registry/src` before editing `platform/Cargo.toml`. |
| Hyprland rotated monitor (`transform = 1` or `3`) | Swap `(logical_w, logical_h)` in `parse_focused_monitor_info()` and verify with unit test. |

## Alternatives Considered

### Alternative A: Normalize All Frames to `Rgba8` (Expand Linux `grim -t ppm` 3-Byte RGB)

* **Pros:** Keeps `FrameRgba`, `diff.rs`, and `LiveFrameEncoder` single-format with slightly simpler matching logic.
* **Cons:** Forces a per-frame CPU loop and `~8.3 MB` buffer allocation (`1920x1080x4`) on every Linux capture solely to pad an unused alpha byte before `fast_image_resize` and `jpeg-encoder` strip or ignore it anyway.
* **Reason for Rejection:** Rejected by author — both `fast_image_resize` (`U8x3`/`U8x4`) and `jpeg-encoder` (`ColorType::Rgb`/`Rgba`) support 3-byte RGB and 4-byte RGBA natively, and `diff.rs` only needs `stride = bytes_per_pixel()`.

### Alternative B: Replace Windows PowerShell UIA with Native Rust COM UIAutomation in This Pass

* **Pros:** Eliminates cold PowerShell + `Add-Type` startup overhead (`~400–900 ms`) in favor of in-process COM calls.
* **Cons:** Requires replacing or supplementing lightweight `windows-sys 0.61` with `windows` or `uiautomation` COM crates, expanding compile time, binary size, and Windows cross-compile risk (no MinGW/Windows SDK on this Linux host to compile-check COM bindings directly).
* **Reason for Rejection:** Rejected by author — deferred to a follow-up PR so `PER_MONITOR_AWARE_V2` + `GetMonitorInfoW` ship cleanly on existing `windows-sys 0.61`.

### Alternative C: Ship Phase 0 Only First (Defer Raw Capture to a Separate Pass)

* **Pros:** Smaller initial diff touching only bug fixes and comments.
* **Cons:** Modifies `platform/linux.rs`, `platform/android.rs`, and `perception/live_frame.rs` twice in quick succession once `CapturedFrame` and raw capture land.
* **Reason for Rejection:** Rejected by author — bundling Phase 0 fixes with `grim -t ppm`, guarded `{12, 16}`-byte Android raw `screencap`, `CapturedFrame`, and `CaptureCoordinator` touches each file once.

### Alternative D: Replace `grim` Subprocess with In-Process `wlr-screencopy` Immediately

* **Pros:** Removes the `~40 ms` `grim` process fork and pipe transfer on Hyprland/Wayland by reusing a persistent `wl_shm` buffer.
* **Cons:** Adds Wayland client protocol plumbing and compositor lifecycle handling (`zwlr_screencopy_manager_v1`) before Phase 1 raw-buffer baselines exist.
* **Reason for Rejection:** Deferred to a later phase once `grim -t ppm` and `CapturedFrame` are benchmarked end-to-end.

### Alternative E: Hardcode a 12-Byte Android Raw `screencap` Header

* **Pros:** Fewer lines in `parse_raw_screencap()`.
* **Cons:** Fails silently with shifted/corrupted RGBA pixels on Android 11+ devices (including HyperOS / Android 17) that emit a 16-byte header including `colorspace`.
* **Reason for Rejection:** Rejected — strict validation of `header_len == 12 || header_len == 16` plus `format == 1` (`RGBA_8888`) with `screencap -p` fallback prevents silent corruption.

### Alternative F: Set `no_screen_share = true` on Hyprland Layer Rules

* **Pros:** Requires no `SuspendOverlay` / `ResumeOverlay` IPC round-trip.
* **Cons:** Hyprland draws an opaque black rectangle in `grim` captures over any `no_screen_share` layer surface.
* **Reason for Rejection:** Rejected during Slice 1 — capture hiding stays on `SuspendOverlay` → `overlay_suspended` (`80 ms` fail-open) → `ResumeOverlay`.

## Non-Functional Requirements

* **Performance & Latency:** Eliminating phone-side PNG compression on Android (`screencap` raw) and Rust-side PNG decode on Linux (`grim -t ppm`) reduces per-frame CPU overhead without adding native C dependencies or an 8.3 MB RGB→RGBA copy. Live Reflex target stays `<= 15 ms` resize+diff+JPEG on `1024x576` (`opt-level = 3` already set on `fast_image_resize`, `jpeg-encoder`, and `vayu-perception`).
* **Cross-Platform Safety:** All new capture paths keep deterministic fallbacks (`grim -t ppm` → `grim -l 0` PNG; Android raw `{12, 16}`-byte `RGBA_8888` → `screencap -p` PNG; Windows `GetMonitorInfoW` → `GetSystemMetrics`). No unsafe code is added outside existing `#[cfg(target_os = "windows")]` Win32 FFI blocks.
* **Rollback & Compatibility:** Existing `vayu observe --json` fields (`width`, `height`, `bytes`, `platform`, `capture_method`) remain intact; new fields (`logical_width`, `logical_height`, `origin`, `scale_factor`, optional `capture_transport`) are additive.

### Future Improvements

* **Native Rust COM UIAutomation (Windows):** Replace PowerShell + `Add-Type` subprocess dumps in a follow-up PR with in-process COM UIA (`windows` or `uiautomation` crate) once `PER_MONITOR_AWARE_V2` + `GetMonitorInfoW` are verified on Windows.
* **In-Process `wlr-screencopy` (Linux/Hyprland):** Replace the `~40 ms` `grim` fork/pipe with persistent `wl_shm` buffers via `zwlr_screencopy_manager_v1` if Live Reflex profiling shows capture latency matters.
* **`zoom_region` Tool (`live-ws`):** Crop a native `1:1` sub-rect from `CapturedFrame` when `models/gemini-4-live` needs to inspect tiny `12–16 px` toolbar icons.

## Detailed Implementation Plan

### Target Files to Create/Modify

#### 1. [`core/protocol.rs`](../../core/protocol.rs) & [`core/lib.rs`](../../core/lib.rs) (Modify)
* **Scope:** Core frame contract shared across `platform`, `perception`, and `cli`.
* **Changes:** Add `PixelFormat { Rgb8, Rgba8 }` (`bytes_per_pixel()`) and `CapturedFrame { format, pixels, physical_size, logical_size, origin, scale_factor }` with `width()`, `height()`, `expected_len()`, and `crop_region(x, y, w, h) -> Result<CapturedFrame>`. Keep `FrameRgba` removed in favor of `CapturedFrame` (or alias only if external tests need it; internal grep shows zero external callers). Re-export `CapturedFrame` and `PixelFormat` from `core/lib.rs`. Add unit tests for `crop_region()` bounds clamping, `origin` offset, `logical_size` scaling, and `Rgb8` vs `Rgba8` length checks.

#### 2. [`platform/Cargo.toml`](../../platform/Cargo.toml) (Modify)
* **Scope:** Windows HiDPI feature flag.
* **Changes:** Add `"Win32_UI_HiDpi"` to `windows-sys` `0.61` features (verified present in `windows-sys-0.61/Cargo.toml`).

#### 3. [`platform/lib.rs`](../../platform/lib.rs) (Modify)
* **Scope:** `PlatformBackend` trait contract and `MockBackend` / `UnsupportedBackend`.
* **Changes:** Update `capture_frame(&self, target: CaptureTarget) -> Result<CapturedFrame>` and add optional `fn capture_transport(&self) -> Option<&'static str> { None }`. Update `MockBackend` to return a `CapturedFrame` with explicit `Rgba8`, `logical_size`, `origin: (0, 0)`, `scale_factor: 1.0`.

#### 4. [`platform/hyprland.rs`](../../platform/hyprland.rs) (Modify)
* **Scope:** Hyprland monitor metadata, DPI scaling, and rotation handling.
* **Changes:** Extend `HyprMonitor` with `name`, `x`, `y`, and `transform` (default `0`). Add `HyprMonitorInfo` and `parse_focused_monitor_info(raw) -> Result<Option<HyprMonitorInfo>>` computing logical size by dividing physical dimensions by `scale.max(0.1)` and swapping `(logical_w, logical_h)` when `transform % 2 == 1` (`90°`/`270°`). Update `parse_focused_monitor_json()` to return logical `(w, h, scale)` from the same helper. Add unit tests for `scale = 1.25` (`1920x1080 → 1536x864`), `transform = 1` rotation swap, and multi-monitor focused selection.

#### 5. [`platform/linux.rs`](../../platform/linux.rs) (Modify)
* **Scope:** Focused-monitor `grim -t ppm` raw RGB capture with PNG fallback.
* **Changes:** Add `GrimFormat { Ppm, Png }`, update `build_grim_args(output: Option<&str>, region: Option<(i32, i32, u32, u32)>, format: GrimFormat)` to pass `-o <focused_output>` when capturing full screen, and add pure-Rust `parse_ppm_p6(bytes, logical_size, origin, scale) -> Result<CapturedFrame>` (skipping comments, requiring `maxval == 255`, exact `w*h*3` length). Fall back to `grim -l 0` PNG (`Rgba8`) if `-t ppm` fails. Populate `origin`, `logical_size`, and `scale_factor` from `hyprland::parse_focused_monitor_info()`. Update `capture_method()` to return `"grim-ppm"` / `"grim-png"` / `"scrot"`. Add unit tests for `parse_ppm_p6()` (including `#` comment lines, bad magic, truncated buffer) and `build_grim_args()`.

#### 6. [`platform/android.rs`](../../platform/android.rs) (Modify)
* **Scope:** Guarded raw `screencap`, `Region`/`Window` cropping, and transport split.
* **Changes:** Add `parse_raw_screencap(bytes) -> Result<(u32, u32, Vec<u8>)>` verifying `format == 1` (`RGBA_8888`) and `header_len ∈ {12, 16}` (falling back to `screencap -p` otherwise). Wire the existing `crop_frame()` helper (line 391, currently unused) into `capture_frame()` for `CaptureTarget::Region` and `CaptureTarget::Window` (resolving window bounds via `list_windows()`). Update `capture_method()` to report `"screencap-raw"` / `"screencap-png"` / `"unavailable"` and implement `capture_transport()` returning `Some("self-adb" | "shizuku-rish" | "root-su" | "direct-sh")`. Add unit tests for 12-byte header, 16-byte header, wrong pixel format, truncated payload, and `Region` cropping.

#### 7. [`platform/windows.rs`](../../platform/windows.rs) (Modify)
* **Scope:** Per-monitor DPI awareness and active monitor bounds.
* **Changes:** Initialize `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)` once via `std::sync::Once`. Use `MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST)` + `GetMonitorInfoW` (+ `GetDpiForMonitor` or `GetDpiForWindow` / `96.0`) to populate `CapturedFrame` `physical_size`, `logical_size`, `origin`, and `scale_factor` (`Rgba8`), falling back to `GetSystemMetrics`. Keep PowerShell UIA unchanged for this pass.

#### 8. [`perception/diff.rs`](../../perception/diff.rs), [`perception/live_frame.rs`](../../perception/live_frame.rs), [`perception/ocr.rs`](../../perception/ocr.rs), [`perception/adapters.rs`](../../perception/adapters.rs), [`perception/lib.rs`](../../perception/lib.rs) (Modify)
* **Scope:** Stride-aware `Rgb8` / `Rgba8` diffing, PNG encoding, resizing, JPEG encoding, and stale comment cleanup.
* **Changes:**
  * `diff.rs`: Update `tile_hashes()`, `compute_dhash()`, and `encode_png()` to accept `&CapturedFrame` using `frame.format.bytes_per_pixel()` (`3` for `Rgb8`, `4` for `Rgba8`). Update `decode_png()` to return `CapturedFrame` (`Rgba8`). Add `Rgb8` parity tests alongside existing `Rgba8` tests.
  * `live_frame.rs`: Change `LiveFrameEncoder::encode_if_dirty(src: &CapturedFrame, force: bool)` to read `logical_size`, `origin`, and `scale_factor` straight from `src`, resize via `PixelType::U8x3` / `U8x4`, run `tile_hashes()` post-resize, and encode via `jpeg_encoder::ColorType::Rgb` / `Rgba`. Add `origin` and `scale_factor` to `LiveFrame`. Extend unit tests + bench to cover `Rgb8` (`1920x1080 → 1024x576`).
  * `ocr.rs`: Remove stale `oa` OpenVINO/OmniParser bridge reference on line 2.
  * `adapters.rs`: Replace `FrameRgba` mention on line 149 with `CapturedFrame`.

#### 9. [`cli/capture.rs`](../../cli/capture.rs) (Create)
* **Scope:** Single `CaptureCoordinator` shared by `Commands::Observe` and `cli/live_runner.rs`.
* **Changes:** Implement `capture_with_daemon_state(state, target) -> Result<CapturedFrame>` (in-process `with_overlay_suspended()` on Linux, direct otherwise) and `capture_from_cli(backend, target, auth_token) -> Result<CapturedFrame>` (Linux checks `vayu.sock`, sends `suspend_overlay`, captures, unconditionally sends `resume_overlay` via a `Drop` guard when `suspended == true`; falls back to direct capture when daemon is offline). Include a small unit test for the `Drop` guard / offline fallback.

#### 10. [`cli/main.rs`](../../cli/main.rs) & [`cli/live_runner.rs`](../../cli/live_runner.rs) (Modify)
* **Scope:** Route both perception tracks through `CaptureCoordinator` and expose additive `observe` metadata.
* **Changes:** Register `mod capture;` in `cli/main.rs`. Update `Commands::Observe` to call `capture::capture_from_cli()` and emit `logical_width`, `logical_height`, `origin`, `scale_factor`, and optional `capture_transport` in JSON/TOON output (keeping `width`, `height`, `bytes`, `capture_method` intact). Update `cli/live_runner.rs::capture_live_frame()` to call `capture::capture_with_daemon_state()` and pass `&CapturedFrame` into `encoder.encode_if_dirty(&frame, force)`.

#### 11. [`.agents/vayu-linux/SKILL.md`](../../.agents/vayu-linux/SKILL.md) & [`docs/platforms.md`](../platforms.md) (Modify)
* **Scope:** Document updated `grim -t ppm -o <focused_output>`, `CapturedFrame`, and `capture_method` vs `capture_transport` semantics after tests pass.

### Verification Plan

* **Compilation & Feature Matrix:**
  * `cargo check --workspace --offline` (default, 0 warnings)
  * `cargo check -p vayu-cli --features live-ws --offline` (0 warnings)
  * `cargo check --manifest-path ui/Cargo.toml --offline` (0 warnings)
* **Unit Tests:**
  * `cargo test --workspace --offline` (covers Hyprland `scale = 1.25` + `transform` swap, `parse_ppm_p6`, Android `{12, 16}`-byte raw `screencap` + `crop_region`, `Rgb8`/`Rgba8` `diff.rs` & `live_frame.rs`, and `CaptureCoordinator` `Drop` guard)
  * `cargo test -p vayu-cli --features live-ws --offline`
* **Latency Benchmark (Local Host `eDP-1` `1920x1080` `scale = 1.25`):**
  * `cargo test --release -p vayu-perception --offline bench_live_frame_pipeline -- --nocapture` (verify `Rgb8` `1920x1080 → 1024x576` total `<= 15 ms` per frame)
* **Live Integration Check (Linux/Hyprland):**
  * Run `vayu observe --raw --json` and verify `width = 1920`, `height = 1080`, `logical_width = 1536`, `logical_height = 864`, `scale_factor = 1.25`, `capture_method = "grim-ppm"`.
  * Verify `vayu draw` + `vayu observe` suspends and resumes `vayu-annotate` cleanly without capturing the annotation box.
* **Cross-Platform Caveat:** Windows DPI/GDI and Android raw `screencap` changes are verified via pure-Rust unit tests on this Linux host (no MinGW/Windows SDK or live Android Termux execution unless attached).

--------------------------------------------------------------------------------

<!-- Provenance: Indicates initial structural drafting via EGM. -->

*Drafted with EGM*
