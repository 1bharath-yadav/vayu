# Screen positions: how Vayu reads the screen and clicks accurately

For people working on capture, text finding or live mode. Related: [architecture.md](architecture.md), [platforms.md](platforms.md).

## Five kinds of position

Screens are scaled (100%, 125%, 150%, 200%), rotated, and placed side by side, and these can change while Vayu is running. So Vayu never assumes a scale. It reads all sizes from the system with each capture (`CapturedFrame`).

| Name | Meaning | Example | Used for |
| --- | --- | --- | --- |
| Physical | Real pixels in the picture | 1920×1080 | Text recognition, cropping |
| Logical | What the pointer uses | 1536×864 at 125% | Click, drag, scroll, accessibility |
| Origin | Where this monitor starts on the whole desktop | (1920, 0) | Added to logical positions with several monitors |
| Encoded | Size of the picture sent to a model, at most 1024 wide | 1024×576 | Live mode |
| Normalized | 0 to 1000 across the screen, written `y, x` | `500, 500` is the centre | What the live model answers with |

**Rule:** the captured pixels are never drawn on. Rulers and marks are drawn only on the copy sent to the model, and only after change detection, so text recognition stays clean and the lines never look like a change.

## Flow

```mermaid
flowchart TD
    Cap[Hide Vayu overlays, capture, show them again] --> Raw[Clean frame with sizes]
    Raw --> Local[Find by label]
    Local --> AX[Accessibility items: Android, Windows]
    AX -->|not found| OCR[Read text from the picture]
    OCR --> Scale[Convert to logical position]
    AX --> Rank[Rank: exact, then whole word, then part]
    Scale --> Rank
    Rank -->|two equal matches| Amb[Report both, do not guess]
    Rank -->|one best match| Click[Move and click]

    Raw --> Live[Live mode]
    Live --> Small[Shrink, or crop for zoom]
    Small --> Diff[Check what changed]
    Diff --> Grid[Draw rulers]
    Grid --> Model[Send to model]
    Model -->|label| Local
    Model -->|zoom| Live
    Model -->|position| Click
    Click --> Log[Write to audit.jsonl]
    Click --> Verify[Wait 200 ms, capture with a mark, send back]
```

## Problems found, and their fixes

Found on Hyprland 0.57.2 with `ydotool` 1.0.4, switching a laptop screen between 100% and 125%.

| What went wrong | Why | Fix |
| --- | --- | --- |
| Clicks beyond the centre all landed in the bottom-right corner | `ydotool mousemove --absolute` is affected by pointer acceleration | Move the pointer through Hyprland itself; `ydotool` only when Hyprland is absent |
| Negative scroll amounts could be read as options | Argument order | Put `--` before the numbers |
| A drag could leave the button held down | An error between press and release | Always send the release |
| `click-text` was off by 25% at 125% scale | Picture positions used as pointer positions | Convert using the logical and physical sizes, plus the monitor origin |
| `click-text "Tools"` hit the wrong row | First line containing the word won | Match single words, rank matches, report ties |
| The live model missed small buttons | Low default image resolution | Ask for high resolution |
| The model acted before seeing any picture | No frame was sent at the start | Send one at session start and at the start of each of your turns |
| After zooming, the model guessed positions | No rulers and no feedback | Draw full-screen rulers, including on zoomed pictures, and mark each click |
| Could not tell a bad guess from a bad conversion | No record | Log both positions for each action |

## Code map

| File | What it does |
| --- | --- |
| [platform/hyprland.rs](../platform/hyprland.rs) | Monitor sizes and pointer movement on Hyprland |
| [platform/linux.rs](../platform/linux.rs) | Screen capture, safe drag, scroll arguments |
| [perception/live_frame.rs](../perception/live_frame.rs) | Conversions between the position kinds, cropping, encoding |
| [perception/grid_overlay.rs](../perception/grid_overlay.rs) | Draws rulers and the click mark, with no outside libraries |
| [cli/capture.rs](../cli/capture.rs) | Hides overlays, runs Tesseract, ranks matches |
| [cli/live_runner.rs](../cli/live_runner.rs) | Sends frames and runs the model's actions |
| [live/gemini.rs](../live/gemini.rs) | Gemini connection settings |

## Rulers and click mark

- Thin cyan lines at main steps only, so small text stays readable.
- Labels sit on all four edges, never in the middle, and are kept inside the picture even on tight zooms.
- The step depends on how much of the screen is shown: 10, 20, 25, 50 or 100.
- Labels on a zoomed picture still give **full-screen** values, so the model can click with them directly.
- The click mark is a magenta cross with a hollow centre, so the clicked pixel stays visible.

## How the model is told to aim

1. For anything with text, click by label. If two match, choose one using the reported positions.
2. For small icons, zoom first, read the rulers, then click the centre of the icon.
3. Check the returned picture. After a miss, zoom again; do not nudge the same number.
4. Long raw lists of screen elements are not added to the model's context: in a benchmark by Opensky, Gemini Live scored 24 out of 25 without them and 7 out of 25 with them.

## Settings

```toml
[live]
coordinate_grid = true        # also a switch in Settings → Live
max_frame_edge = 1024
jpeg_quality = 75
post_action_delay_ms = 200
proactive_video = false       # true sends changed frames while idle
```

## Debugging

```bash
vayu observe --raw --json                  # sizes and capture method
vayu live status --json                    # live settings
grep '"live_' ~/.local/state/vayu/audit.jsonl | tail -n 20   # recent live actions
vayu act scroll 768 432 --dx 0 --dy 0 && hyprctl cursorpos   # pointer accuracy
cargo test -p vayu-perception --offline render_live_grid_samples -- --ignored --nocapture   # sample pictures in /tmp
```
