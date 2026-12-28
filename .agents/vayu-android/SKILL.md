---
name: vayu-android
description: Android / Termux-specific `vayu` capabilities — 80/20 Termux API → Intents → Fast AX priority, multilingual Unicode input (clipboard paste, deep links, ADBKeyboard), daily tasks (calls, WhatsApp, SMS/OTPs, YouTube, alarms, settings), Self-ADB (`127.0.0.1:5555`), Shizuku `rish`, benchmarks, and verified Termux gotchas.
---

# Vayu — Android / Termux Skill

Read root [`SKILL.md`](../../SKILL.md) first for cross-platform commands and contract. Load this skill when `platform` is `android`.

## 1. Core Universal Loop (Works in Every App)

Visual navigation is the **primary cross-platform workflow** whenever a shortcut isn't guaranteed:
1. Press **Home** (`press_key("home")` / `keyevent 3`).
2. Swipe/drag up (`drag(820, 500, 260, 500)`) to open the **app drawer / app center** and find apps visually (or scroll sideways across home pages).
3. Use `click_text` (Fast AX `127.0.0.1:7880/dump`, `19–46 ms`) → `zoom_region + click` / `drag` / `scroll` inside any app, game, or WebView.
4. `click` and `drag` verify frame freshness automatically — if `stale_frame: true` is returned, inspect the newly attached frame and retry.

### Fast Shortcuts (80/20 Layer on Top of Visual Navigation)
When a direct API/Intent is clearly faster and reliable, run it via `run_command` (bash):
1. **Termux API (`termux-*`)**: Works with screen off, clean JSON (battery, wifi, volume, torch, TTS, contacts, SMS, notifications).
2. **Android Intents (`am start`)**: Opens the exact screen directly (WhatsApp chat, YouTube search, alarms, timers, Settings).
3. **Fallback UI dump**: `tesseract` (`1.3–1.9 s`) via `vayu observe`; `uiautomator dump /sdcard/ui.xml` only as last resort when Fast AX is off (slow/empty on HyperOS).

### Live Agent Tools Available
- **Visual & input:** `inspect_screen`, `inspect_camera`, `zoom_region`, `click_text`, `click`, `drag`, `scroll`, `type_text`, `press_key`
- **Navigation & shell:** `open_app`, `run_command` (bash/Termux — `termux-battery-status`, `termux-wifi-connectioninfo`, and 0-arg `termux-volume` run immediately; mutating/privacy commands confirm first), `delegate_task`
- **Overlay:** `point_at`, `draw_annotation`, `clear_overlay`

## 2. Safety & Voice Feedback

- **Hard Confirmation Required**: NEVER execute UPI/bank payments, send SMS/messages, delete photos/contacts, uninstall apps, or factory reset without explicit user confirmation.
- **Voice Feedback**: When requested or when the user isn't looking at the screen:
  `termux-tts-speak "Calling Ravi now"`

## 3. Multilingual / Unicode Text Input Rule

`adb shell input text` **only supports US-ASCII** and drops/corrupts Telugu, Hindi, Tamil, and emojis. Always follow this order:
1. **URL-encoded deep links (best for WhatsApp & YouTube):**
   ```bash
   # WhatsApp pre-filled chat (country code, no + or spaces)
   MSG=$(python3 -c "import urllib.parse; print(urllib.parse.quote('భోజనం చేశారా?'))")
   adb -s 127.0.0.1:5555 shell am start -a android.intent.action.VIEW -d "https://wa.me/91XXXXXXXXXX?text=$MSG"

   # YouTube search in any language
   Q=$(python3 -c "import urllib.parse; print(urllib.parse.quote('తెలుగు పాత పాటలు'))")
   adb -s 127.0.0.1:5555 shell am start -a android.intent.action.VIEW -d "https://www.youtube.com/results?search_query=$Q"
   ```
2. **Focused text box (zero extra installs):**
   `vayu act type "<UTF8_TEXT>"` auto-detects non-ASCII and pastes via `termux-clipboard-set` + `KEYCODE_PASTE` (`279`), saving/restoring the previous clipboard. Manually:
   ```bash
   printf '%s' "నమస్కారం అమ్మ, ఎలా ఉన్నారు?" | termux-clipboard-set && adb -s 127.0.0.1:5555 shell input keyevent 279
   ```
3. **Apps blocking paste (optional `ADBKeyboard` fallback):**
   ```bash
   adb -s 127.0.0.1:5555 shell ime set com.android.adbkeyboard/.ADBKeyboardService
   adb -s 127.0.0.1:5555 shell am broadcast -a ADB_INPUT_TEXT --es msg "నమస్కారం"
   # Always restore Gboard afterward so normal typing still works:
   adb -s 127.0.0.1:5555 shell ime set com.google.android.inputmethod.latin/com.google.android.inputmethod.latin.LatinIME
   ```

## 4. Frequent Media Tools (`yt-dlp` & `ffmpeg`)

Both are installed automatically by `ops/install-termux.sh` (`yt-dlp` via `uv`, `ffmpeg` via `pkg`). Save downloads to `~/storage/downloads` when shared storage is enabled (otherwise `~/Downloads`):
- **Download video (best quality):** `yt-dlp -f "bv*+ba/b" -P ~/storage/downloads "<URL>"`
- **Download audio only (M4A/MP3):** `yt-dlp -x --audio-format mp3 -P ~/storage/downloads "<URL>"`
- **List formats before picking:** `yt-dlp -F "<URL>"`
- **Convert / extract audio:** `ffmpeg -i input.mp4 -vn -c:a libmp3lame -q:a 2 output.mp3`
- **Trim clip without re-encoding:** `ffmpeg -ss 00:00:10 -to 00:00:40 -i input.mp4 -c copy clip.mp4`
- **Compress video for WhatsApp/sharing:** `ffmpeg -i input.mp4 -vf "scale='min(720,iw)':-2" -c:v libx264 -crf 28 -c:a aac -b:a 96k share.mp4`

## 5. Daily Tasks (80% of Actions)

### Calls & Contacts
- Find number: `termux-contact-list | jq -r '.[] | select(.name | test("NAME"; "i")) | "\(.name): \(.number)"'`
- Place call: `termux-telephony-call "+91XXXXXXXXXX"` *(fallback: `am start -a android.intent.action.CALL -d tel:+91XXXXXXXXXX`)*
- End call: `vayu act press 6` (`KEYCODE_ENDCALL`)

### WhatsApp
- Open chat with message: `https://wa.me/<cc><phone>?text=<urlenc>` (no `+` or spaces), then tap `content-desc="Send"` via Fast AX / `click_text`.
- Voice/Video call: open chat above, then tap `content-desc="Voice call"` or `content-desc="Video call"`.

### SMS, OTPs & Notifications
- Latest 5 SMS: `termux-sms-list -l 5`
- Active notifications: `termux-notification-list`
- Send SMS (confirm first): `termux-sms-send -n "+91XXXXXXXXXX" "Message text"`

### YouTube, Media & Camera
- Search/play: `https://www.youtube.com/results?search_query=<urlenc>`, then tap first result.
- Media controls: play/pause `85`, next `87`, prev `88`.
- Camera ready to shoot: `am start -a android.media.action.STILL_IMAGE_CAMERA`

### Alarms & Timers
- Alarm (skips UI): `am start -a android.intent.action.SET_ALARM --ei android.intent.extra.alarm.HOUR 6 --ei android.intent.extra.alarm.MINUTES 30 --es android.intent.extra.alarm.MESSAGE "Medicine" --ez android.intent.extra.alarm.SKIP_UI true`
- Timer (600 s): `am start -a android.intent.action.SET_TIMER --ei android.intent.extra.alarm.LENGTH 600 --ez android.intent.extra.alarm.SKIP_UI true`

### Device Controls
- Torch: `termux-torch on` / `termux-torch off`
- Volume (`music`, `ring`, `alarm`, `call`): `termux-volume` / `termux-volume music 12`
- Brightness (`0..255`): `settings put system screen_brightness_mode 0 && settings put system screen_brightness 200`
- Battery: `termux-battery-status`
- Wi-Fi / Mobile data: `svc wifi enable|disable`, `svc data enable|disable`

### App Discovery & Direct Settings Deep Links
- Find package: `pm list packages -3 | grep -i <keyword>`
- Launch app: `cmd package resolve-activity --brief <pkg>` → `am start --user 0 -n <component>` (or `monkey -p <pkg> -c android.intent.category.LAUNCHER 1`)
- Settings actions (`am start -a <ACTION>`):
  - Wi-Fi: `android.settings.WIFI_SETTINGS`
  - Bluetooth: `android.settings.BLUETOOTH_SETTINGS`
  - Display / Font size: `android.settings.DISPLAY_SETTINGS`
  - Sound / Ringtone: `android.settings.SOUND_SETTINGS`
  - Hotspot / Tethering: `android.settings.TETHER_SETTINGS`
  - Battery / Power: `android.intent.action.POWER_USAGE_SUMMARY`
  - App permissions: `android.settings.APPLICATION_SETTINGS`

## 6. Privilege & Transport Chain

`vayu` automatically tries, in order, and reports the active route in `capture_method`:
1. **`self-adb`** — Termux Self-ADB pinned on `127.0.0.1:5555` (`adb -s 127.0.0.1:5555 exec-out ...`, recommended).
2. **`shizuku-rish`** — Shizuku `rish` with `RISH_APPLICATION_ID=com.termux`.
3. **`root-su`** — `su -c` (skips Termux's fake `su` stub).
4. **`direct-sh`** — Direct `sh -c` (works only inside `adb shell`).

Pair Self-ADB from the **Vayu** Android app: **Settings → Setup → Perception** (`Start` + **Dev Options**) → **Wireless debugging → Pair device with pairing code** → enter the 6-digit code in the notification shade. On **Xiaomi / HyperOS**, also enable **USB debugging (Security settings)** for `vayu act` taps.

## 7. Wired `vayu act` Commands & Keyevents

| `vayu` command | Android command sent |
| --- | --- |
| `vayu act click <x> <y>` / `dblclick` | `input tap <x> <y>` (repeated for dblclick) |
| `vayu act click <x> <y> --button right` | `input swipe <x> <y> <x> <y> 600` (long-press context menu) |
| `vayu act drag <x1> <y1> <x2> <y2>` | `input swipe <x1> <y1> <x2> <y2> 300` |
| `vayu act scroll <x> <y> --dx X --dy Y` | `input swipe <x> <y> <x+X*40> <y+Y*40> 200` (2D horizontal + vertical) |
| `vayu act type "<text>"` | ASCII → `input text` (+ `66` for `\n`); non-ASCII → `termux-clipboard-set` + `keyevent 279` (saves/restores clipboard) |
| `vayu act press <key>` | `input keyevent <code>` (see table below) |
| `vayu act combo ctrl+c / ctrl+v / ctrl+x` | Native `input keyevent 278` / `279` / `277` (Android 7–17) |
| `vayu act combo <mod+key>` | `input keycombination <mod_codes...> <key_code>` (Android 12+, e.g. `ctrl+l`, `ctrl+t`, `ctrl+a`, `alt+tab`) |
| `vayu act paste "<text>"` | `termux-clipboard-get/set` save/restore + `KEYCODE_PASTE` (`279`) |
| `vayu act run --file macro.json` | Runs any sequence of the above |

**Keyevent cheat sheet:** Home `3`, Back `4`, End Call `6`, Vol Up/Down `24`/`25`, Tab `61`, Enter `66`, Backspace `67`, Search `84`, Play/Pause `85`, Next `87`, Prev `88`, Mute `164`, Recents `187`, Sleep `223`, Wake `224`, Cut `277`, Copy `278`, Paste `279`. Notifications shade: `cmd statusbar expand-notifications` / `collapse`.

## 8. Not Available on Android / Termux

- **No OpenVINO** (Intel-only; never try to install it).
- **No `omp`** (`Unsupported platform: android-arm64`). Use **`codex`** (`pkg install -y codex`) or **`claude`**.
- **No `vayu windows` / `workspace` / `window`** (Android does not expose desktop window APIs).
- **No `oa` commands** (`commands`, `run`, `annotate`, `handwrite`, `math`, `draw`).
- **No `vayu-ui`** desktop overlay (use the `dev.vayu.bubble` APK).

## 9. Perception & Voice Benchmarks (Verified Live, `aarch64`)

- **Hybrid Accessibility + Vision (default on `vayu observe`):** Fast AX (`127.0.0.1:7880/dump`, **`18.7–46.5 ms`** warm) first; `tesseract` (`1.89 s`) fallback fused via `IoMin >= 0.75` + `IoU >= 0.50` (`hybrid(ax-android+tesseract-tsv)`). Pass `--no-ax` to force pure vision.
- **OCR (`tesseract`, `~3 MB`):** **`1.32 s`** on `1220×2712` with exact pixel bboxes (`90–93%` conf).
- **VLM (`llama-mtmd-cli` + `SmolVLM2-500M-Q8_0`):** **`19–29 s`** (`--image-max-tokens 64`). Semantics only — **cannot ground coordinates**.
- **TTS / STT (`sherpa-onnx` v1.13.8):** Piper INT8 **RTF 0.56** (pin `v1.13.8` — `v2.0+` dropped built-in `espeak-ng`); `whisper-tiny` int8 **`2.55–2.74 s`**; `silero_vad.onnx` `< 1 s` (16 kHz mono WAV).
- **Cloud Indic/codemix:** `sarvam` (`saaras:v4` + `bulbul:v4-flash`) for Telugu + English with zero mobile RAM.

## 10. Termux-Specific Gotchas

- **Socket path:** `$TMPDIR/vayu.sock` (not `/data/local/tmp`). If running on port `7878` locally, clear any PC `adb reverse --remove tcp:7878` first.
- **`uv` on Termux:** Installed automatically by `ops/install-termux.sh`; isolate Python packages in `~/.local/share/vayu/venv`.
- **`mise` stale CDN:** Pass `MISE_USE_VERSIONS_HOST=0` and clear `~/.cache/mise/github*vayu*` when upgrading `vayu` via `mise`.
- **Phantom Process Killer (Android 12+):** `adb shell settings put global max_phantom_processes 2147483647` (done automatically after Self-ADB pairing).
- **Dynamic model catalog:** `ops/models.json` is auto-synced by the Android app; never assume hardcoded model lists.
