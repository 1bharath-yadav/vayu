---
name: vayu-android
description: Android / Termux-specific `vayu` capabilities — Self-ADB (`127.0.0.1:5555`), Shizuku `rish`, `input` actions (long-press, 2D scroll, `keycombination`, `KEYCODE_PASTE`), `tesseract` + `llama-mtmd-vlm` limits, `sherpa-onnx` v1.13.8, `uv`, and verified Termux gotchas.
---

# Vayu — Android / Termux Skill

Read root [`SKILL.md`](../../SKILL.md) first for cross-platform commands and contract. Load this skill when `platform` is `android`.

## Privilege & Transport Chain

`vayu` automatically tries, in order, and reports the active route in `capture_method`:
1. **`self-adb`** — Termux Self-ADB pinned on `127.0.0.1:5555` (`adb -s 127.0.0.1:5555 exec-out ...`, recommended, zero extra apps).
2. **`shizuku-rish`** — Shizuku `rish` with `RISH_APPLICATION_ID=com.termux`.
3. **`root-su`** — `su -c` (skips Termux's fake `su` stub).
4. **`direct-sh`** — Direct `sh -c` (works only inside `adb shell`).

Pair Self-ADB from the **Vayu** Android app: **Device** tab → **Setup** (`Listening…` + **Dev Options**) → **Wireless debugging → Pair device with pairing code** → enter the 6-digit code in the notification shade. On **Xiaomi / HyperOS**, also enable **USB debugging (Security settings)** for `vayu act` taps.

## Wired `vayu act` Commands (over ADB / `rish` / `su`)

| `vayu` command | Android command sent |
| --- | --- |
| `vayu act click <x> <y>` / `dblclick` | `input tap <x> <y>` (repeated for dblclick) |
| `vayu act click <x> <y> --button right` | `input swipe <x> <y> <x> <y> 600` (long-press context menu) |
| `vayu act drag <x1> <y1> <x2> <y2>` | `input swipe <x1> <y1> <x2> <y2> 300` |
| `vayu act scroll <x> <y> --dx X --dy Y` | `input swipe <x> <y> <x+X*40> <y+Y*40> 200` (2D horizontal + vertical) |
| `vayu act type "a\nb"` | `input text 'a'` + `input keyevent 66` + `input text 'b'` |
| `vayu act press <key>` | `input keyevent <code>`: `enter`, `esc`, `back`, `home`, `recents`, `menu`, `search`, `tab`, `space`, `backspace`, `delete`, `up/down/left/right`, `page_up/down`, `move_home/end`, `power`, `vol_up/down`, `mute`, `play_pause`, `copy/paste/cut`, `f1..f12`, `a..z`, `0..9`, or raw keycode |
| `vayu act combo ctrl+c / ctrl+v / ctrl+x` | Native `input keyevent 278` / `279` / `277` (works on Android 7–17) |
| `vayu act combo <mod+key>` | `input keycombination <mod_codes...> <key_code>` (Android 12+, e.g. `ctrl+l`, `ctrl+t`, `ctrl+a`, `alt+tab`) |
| `vayu act paste "<text>"` | `termux-clipboard-get/set` save/restore + `KEYCODE_PASTE` (`279`) |
| `vayu act run --file macro.json` | Runs any sequence of the above |

## Android Shortcuts (Prefer Over Clicking)

- **System:** `vayu act press home`, `back`, `recents`, `search`, `vol_up`/`vol_down`.
- **Editing / Browser (Android 12+):** `ctrl+a`, `ctrl+c`, `ctrl+v`, `ctrl+x`, `ctrl+l`, `ctrl+t`, `ctrl+w`, `ctrl+f`, `alt+tab`.

## Not Available on Android / Termux

- **No OpenVINO** (Intel-only; never try to install it).
- **No `omp`** (`Unsupported platform: android-arm64`). Use **`codex`** (`pkg install -y codex`) or **`claude`** (`gtbuchanan/claude-code-termux`).
- **No `vayu windows` / `workspace` / `window`** (Android does not expose desktop window APIs).
- **No `oa` commands** (`commands`, `run`, `annotate`, `handwrite`, `math`, `draw`).
- **No `vayu-ui`** desktop overlay (use the Kotlin `dev.vayu.bubble` APK).

## Perception & Voice Benchmarks (Verified Live, `aarch64`)

- **Hybrid Accessibility + Vision (default on `vayu observe`):**
  1. First tries the in-process **Vayu AccessibilityService** loopback bridge (`127.0.0.1:7880/dump`, **`18.7–46.5 ms`** warm — enable **Fast AX** in Vayu Device tab; `uiautomator dump` removed after benchmarking `2,530 ms`/empty on HyperOS). When dense (native apps), skips `screencap -p` and OCR completely.
  2. When Fast AX is off, sparse (WebViews, games, canvases), or any clickable node lacks a label, runs `tesseract` (`1.89 s`) and fuses via asymmetric containment (`IoMin >= 0.75`) + `IoU >= 0.50` merge (`hybrid(ax-android+tesseract-tsv)`). Pass `--no-ax` to force pure vision.
- **OCR (`tesseract`, `~3 MB`):** **`1.32 s`** on `1220×2712` with exact pixel bboxes (`90–93%` conf).
- **VLM (`llama-mtmd-cli` + `SmolVLM2-500M-Q8_0` + `mmproj`):** **`19–29 s`** (`--image-max-tokens 64`). Reads screen semantics well, **cannot ground coordinates** (loops `{"x":100,"y":100}`). Use `tesseract` for text coords.
- **TTS (`sherpa-onnx` v1.13.8 + `vits-piper-en_US-lessac-medium-int8`):** **`2.08 s`** for `3.73 s` audio (**RTF 0.56**). **Pin `v1.13.8` on Termux** — `v2.0+` dropped built-in `espeak-ng` (`--vits-data-dir`).
- **STT (`sherpa-onnx` v1.13.8 + `whisper-tiny` int8):** **`2.55–2.74 s`** total, zero Python, zero daemon.
- **VAD (`silero_vad.onnx`):** `< 1 s` (requires **16 kHz mono** WAV input).
- **Cloud Indic/codemix:** `sarvam` (`saaras:v4` + `bulbul:v4-flash`) for Telugu + English with zero mobile RAM.
- **Default voice:** Native Android `SpeechRecognizer` / `TextToSpeech` inside the app (and `termux-api` clipboard for `paste`).

## Termux-Specific Gotchas

- **Socket path:** `vayu` uses `$TMPDIR/vayu.sock` (not `/data/local/tmp`). If running on port `7878` locally, clear any PC `adb reverse --remove tcp:7878` first.
- **`uv` on Termux:** Not in default `pkg` repo and the glibc `curl | sh` installer fails. Use `pkg install -y uv` → `pip install --prefer-binary uv` → `cargo install uv`; always isolate Python packages in `~/.local/share/vayu/venv`.
- **`mise` stale CDN:** Always pass `MISE_USE_VERSIONS_HOST=0` and clear `~/.cache/mise/github*vayu*` when upgrading `vayu` via `mise` (or run `ops/install.sh`).
- **Phantom Process Killer (Android 12+):** `adb shell settings put global max_phantom_processes 2147483647` (done automatically after Self-ADB pairing).
- **Dynamic model catalog:** `ops/models.json` is auto-synced by the Android app; never assume hardcoded model lists.
