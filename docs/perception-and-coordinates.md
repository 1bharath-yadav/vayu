# Vayu — Perception & Precise Coordinate Strategy

*   **Status:** Implemented & verified (`vayu-bin 0.5.4-6`)
*   **Related Docs:** [architecture.md](architecture.md) · [platforms.md](platforms.md) · [fast-reflex-live-overlay.md](designs/fast-reflex-live-overlay.md)

This document explains how Vayu captures screens across DPI scales, grounds UI targets accurately, prevents misclicks in live voice sessions, and keeps model-facing coordinate overlays fast and zero-dependency.

---

## 1. Coordinate Spaces (Never Hardcode Scale)

A desktop monitor can run at `scale = 1.0`, `1.25`, `1.5`, `2.0`, rotated (`90°`/`270°`), or with a non-zero multi-monitor origin at any time — and users can switch scales live mid-session. Vayu keeps every coordinate transformation strictly derived from live frame metadata (`CapturedFrame`):

| Space | Units | Source | Used For |
| --- | --- | --- | --- |
| **Physical (`physical_size`)** | Hardware pixels (`1920×1080`) | `grim -t ppm`, Android `screencap`, GDI | Raw capture buffer, `crop_norm_rect()`, OCR bounding boxes |
| **Logical (`logical_size`)** | Compositor points (`1536×864` @ `1.25`) | `j/monitors` (`width / scale`, swap on `transform % 2 == 1`), `GetDpiForWindow` | `backend.click()`, `drag()`, `scroll()`, AX trees |
| **Origin (`origin`)** | Virtual desktop `(x, y)` | Focused monitor `(m.x, m.y)` | Multi-monitor offset (`origin + logical`) |
| **Encoded (`encoded_size`)** | Aspect-ratio-preserving (`<= 1024 px`) | `fit_within_max_edge()` | Outgoing live JPEG bytes (reduces token/encode cost) |
| **Normalized (`[0..1000]`)** | Full-screen y-first `[ymin, xmin, ymax, xmax]` or `[y, x]` | Gemini Live tool contract & `grid_overlay.rs` | Model inputs/outputs, border ruler labels, crosshair tags |

**Invariant:** raw `CapturedFrame` pixels are never modified by overlays. Overlays are burned only onto the outgoing copy **after** `tile_hashes()` so local OCR (`click_text` / `vayu observe`) stays clean and static grid lines never trigger false dirty frames.

---

## 2. End-to-End Flow

```mermaid
flowchart TD
    Cap["CaptureCoordinator (suspend active overlays -> capture raw CapturedFrame -> resume)"]
    Raw["Clean CapturedFrame (Rgb8 or Rgba8 + physical_size, logical_size, origin, scale_factor)"]
    Cap --> Raw

    Raw --> Local["Local Grounding Branch (click_text / vayu observe)"]
    Local --> AX["AX Tree first (Android XML / Win UIA)"]
    AX -->|miss| OCR["Word-level Tesseract (single word) / line OCR + RapidOCR fallback"]
    OCR --> Scale["phys_bbox_center_to_logical(bbox, phys, log, origin)"]
    AX --> Rank["rank_text_matches: exact (0) > word (1) > substring (2)"]
    Scale --> Rank
    Rank -->|">1 top match, no near_y/near_x"| Amb["Return ambiguous:true + candidates"]
    Rank -->|"unique or near_y/near_x"| Move["PlatformBackend::move_cursor + click"]

    Raw --> Live["Live Vision Branch (LiveFrameEncoder)"]
    Live --> Resize["Aspect-ratio downscale (<= max_frame_edge) OR crop_norm_rect()"]
    Resize --> Diff["tile_hashes() / dirty_tiles() (pre-overlay)"]
    Diff --> Grid["grid_overlay::draw_coordinate_grid() (4-border pills + optional crosshair)"]
    Grid --> JPEG["SIMD JPEG encode (q=75 full / q=85 zoom)"]
    JPEG --> Gem["Gemini Live (MEDIA_RESOLUTION_HIGH)"]
    Gem -->|"click_text"| Local
    Gem -->|"zoom_region"| Live
    Gem -->|"click / scroll"| Move

    Move --> Audit["audit.jsonl (tool_name, norm_y, norm_x, logical_x, logical_y, bounds_norm, zoom_bounds)"]
    Move --> Verify["Post-action delay (200 ms) -> forced verify_frame + magenta crosshair"]
    Verify --> Live
```

---

## 3. Root Causes Found & Exact Fixes

Every fix below corresponds to a real failure reproduced and verified on Linux (Hyprland `0.57.2`, `ydotool 1.0.4-3`, `eDP-1` switching between `scale = 1.0` and `1.25`):

| Failure Observed | Root Cause | Fix |
| --- | --- | --- |
| Every click past screen center clamped to the bottom-right corner (`1534, 862`) | `ydotool mousemove --absolute` passes through `libinput` pointer acceleration (~`2.0×` scaling on this laptop) | Added `hyprland::move_cursor(x, y)` using Lua IPC `hl.dsp.cursor.move({x=X, y=Y})` (fallback: legacy `movecursor X Y`), bypassing pointer acceleration with **0 px error** across all quadrants. Kept `ydotool mousemove --absolute` only when Hyprland IPC is absent. |
| Negative scroll deltas risked flag parsing issues | `ydotool mousemove --wheel -x ... -y ...` | Added `build_ydotool_wheel_args()` with `--` separator (`["mousemove", "--wheel", "--", dx, dy]`). |
| Drag could leave left button stuck down on move error | Unprotected `0x40` down / `0x80` up sequence | `LinuxBackend::drag()` always emits `0x80` button-up even if the second `move_cursor()` returns `Err`. |
| `vayu act click-text` drifted `+25%` at `scale = 1.25` | OCR ran on physical pixels (`1920×1080`) and passed raw bbox centers directly to `backend.click()` (`1536×864` logical) | Added dynamic `phys_bbox_center_to_logical()` using `logical_size / physical_size + origin` and shared `capture::locate_text_element()`. |
| `click_text("Tools")` hit the wrong row (`y = 204`) or center of a grouped tab row | First-hit `.contains(&needle)` matched on full line-grouped OCR elements | Single-word queries match word-level Tesseract boxes (`level == 5`); ranked `exact (0) > whole-word (1) > substring (2)`; ambiguous top-tier hits return `ambiguous: true` + `candidates` instead of guessing when `near_y`/`near_x` is omitted. |
| Small buttons missed at default Live resolution | `gemini-live 0.1.9` `GenerationConfig::media_resolution` defaulted to `None` | Set `media_resolution: Some(MediaResolution::MediaResolutionHigh)` in `live/gemini.rs`. |
| Gemini received zero frames before its first tool call | `gemini-live 0.1.9` `ServerEvent` has no `ActivityStart`/`ActivityEnd` variant, and `proactive_video` defaults to `false` | Send a forced full-screen frame immediately on live session start and a fresh frame on the first `InputTranscription` of each user turn (`turn_frame_sent` resets on `finished`, `Interrupted`, and `TurnComplete`). |
| Gemini clicked blind after `zoom_region` ("within the zoomed view") and froze `norm_y` while drifting `norm_x` | Full-screen frames and zoomed crops carried no coordinate rulers; no visual feedback showed where the last click landed | Built zero-dep `perception/grid_overlay.rs`: faint `1 px` cyan hairlines, 4-border clamped `5×7` bitmap pill labels in **true full-screen `[0..1000]` coordinates** (even on `zoom_region` crops), adaptive zoom steps (`10/20/25/50/100`), and a hollow-center magenta crosshair on post-action `verify_frame`. |
| Couldn't diagnose model guess vs mapping bug after a miss | Live tool calls were not logged | Every `zoom_region`, `click`, `click_text`, and `scroll` logs `tool_name`, `norm_y`, `norm_x`, `logical_x`, `logical_y`, `bounds_norm`, and `zoom_bounds` to `~/.local/state/vayu/audit.jsonl`. |

---

## 4. Module Map

| File | Responsibility |
| --- | --- |
| [platform/hyprland.rs](../platform/hyprland.rs) | `parse_focused_monitor_info()` (dynamic `logical_size`, `origin`, `scale`, rotation swap), `cursor_move_cmd()`, `move_cursor()` (Lua `hl.dsp.cursor.move` + legacy fallback). |
| [platform/linux.rs](../platform/linux.rs) | `grim -t ppm` raw `Rgb8` capture (`-l 0` PNG fallback), `LinuxBackend::move_cursor()`, drag release safety, `build_ydotool_wheel_args()`. |
| [perception/live_frame.rs](../perception/live_frame.rs) | `norm_to_logical()`, `logical_to_norm()`, `phys_bbox_center_to_logical()`, `crop_norm_rect()`, `encode_frame_jpeg_with_overlay()`, `LiveFrameEncoder::encode_with_overlay()` (post-resize `tile_hashes()` before overlay). |
| [perception/grid_overlay.rs](../perception/grid_overlay.rs) | Pure-Rust zero-dependency `5×7` bitmap renderer for `Rgb8` and `Rgba8`: `GridOverlaySpec`, `pick_grid_step()`, `draw_coordinate_grid()`. |
| [live/gemini.rs](../live/gemini.rs) | `GeminiLiveSession::connect()` sets `MediaResolution::MediaResolutionHigh` and `thinking_level`. |
| [cli/capture.rs](../cli/capture.rs) | `CaptureCoordinator` (overlay suspend/resume guard), `run_tesseract_words()`, `rank_text_matches()`, `locate_text_candidates()`, `locate_text_element()`. |
| [cli/live_runner.rs](../cli/live_runner.rs) | Live session frame delivery, `zoom_region`, ranked/disambiguated `click_text`, y-first `click`/`scroll`, post-action crosshair `verify_frame`, `audit.jsonl` logging, concise `system_instruction`. |
| [core/config.rs](../core/config.rs) | `LiveConfig` (`coordinate_grid: bool` default `true`, `max_frame_edge: 1024`, `jpeg_quality: 75`, `post_action_delay_ms: 200`, `proactive_video: false`). |
| [ui/settings_live.rs](../ui/settings_live.rs) | **Coordinate grid overlay (0–1000)** toggle in Settings → Live Providers. |

---

## 5. Coordinate Overlay Design Details

Built without `imageproc` or external font crates (`< 0.5 ms` overhead, ~90 KB JPEG at `1024×576`, `q=75`):

- **Hairlines:** `1 px` cyan (`[0, 220, 255]`, `alpha = 0.28`) only at major steps — keeps 12 px text and small toggles unobstructed.
- **Border ticks:** `4 px` half-step edge ticks (`alpha = 0.55`) strictly on the border; interior intersections carry **no text labels**.
- **4-border pills:** `5×7` bitmap digits on dark pills (`[10, 14, 20]`, `alpha = 0.86`) along **top (`X`)**, **bottom (`X`)**, **left (`Y`)**, and **right (`Y`)** edges, plus a `Y/X` corner pill. All pill coordinates are clamped inside `[1..w-1, 1..h-1]` so edge-hugging zoom crops never clip digits off-canvas.
- **Adaptive zoom step (`pick_grid_step`):**
  - Span `<= 80`: step `10`
  - Span `<= 180`: step `20`
  - Span `<= 260`: step `25`
  - Span `<= 520`: step `50`
  - Span `> 520`: step `100`
  - Every label on a `zoom_region` crop is rendered in **true full-screen `[0..1000]` coordinates**, matching `click` directly.
- **Post-click crosshair:** `1 px` black outer halo + magenta arms (`[255, 64, 160]`) + hollow `5×5` ring (leaves the exact clicked pixel unobscured) + clamped `y,x` pill badge.

---

## 6. Two-Stage Targeting Policy (Model Contract)

1. **Labeled UI controls (buttons, tabs, toggles, menus):** always call `click_text(label)` first.
   - Single exact match → snaps deterministically to the word/AX center regardless of display scale.
   - Multiple top-tier matches → returns `ambiguous: true` with normalized candidates so the model re-calls `click_text(label, near_y, near_x)`.
2. **Unlabeled or tiny icons:** call `zoom_region(ymin, xmin, ymax, xmax)` first, read the burned-in full-screen `[0..1000]` border labels, and call `click` with y-first box center (`ymin/xmin/ymax/xmax` or `y/x`).
3. **Post-action verification:** after a `200 ms` settle delay, Vayu captures a forced frame with the magenta crosshair at the exact click point and sends it **before** returning the tool response. After any miss, zoom rather than nudging the same `Y` coordinate.
4. **No raw AX button-name dumps:** per Opensky's Gemini Live benchmark (24/25 without raw name lists vs 7/25 with them), raw AX element lists are never injected into the live context.

---

## 7. Configuration (`~/.config/vayu/config.toml`)

```toml
[live]
provider = "gemini"
model = "gemini-4-live"
thinking_level = "minimal"
coordinate_grid = true       # toggleable in Settings → Live Providers
max_frame_edge = 1024
jpeg_quality = 75
post_action_delay_ms = 200
proactive_video = false      # true = idle dirty-gated 1 FPS
duplex_mode = "half_duplex"
```

---

## 8. Quick Verification & Debugging Commands

```bash
# Check live monitor physical vs logical dimensions and scale
vayu observe --raw --json

# Check live config status (confirm coordinate_grid & feature_live_ws)
vayu live status --json

# Inspect recent live targeting decisions (model guess vs logical click)
grep '"live_' ~/.local/state/vayu/audit.jsonl | tail -n 20

# Verify 1:1 cursor positioning on Hyprland
vayu act scroll 768 432 --dx 0 --dy 0 && hyprctl cursorpos

# Render real 1024x576 q=75 JPEG + zoom PNG samples to /tmp/
cargo test -p vayu-perception --offline render_live_grid_samples -- --ignored --nocapture
```
