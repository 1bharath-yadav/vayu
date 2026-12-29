---
name: vayu-android
description: Android / Termux-specific `vayu` capabilities 
---


## 1. Core Universal Loop (Works in Every App)

Visual navigation is the **primary cross-platform workflow** whenever a shortcut isn't guaranteed:
1. Press **Home** (`press_key("home")` / `keyevent 3`).
2. Swipe/drag up (`drag(820, 500, 260, 500)`) to open the **app drawer / app center** and find apps visually (or scroll sideways across home pages).
3. Use `click_text` (Vayu Fast AX bridge when the Android app and accessibility service are available) → `zoom_region + click` / `drag` / `scroll` inside apps and WebViews.
4. `click` and `drag` verify frame freshness automatically — if `stale_frame: true` is returned, inspect the newly attached frame and retry.

### Fast Shortcuts (80/20 Layer on Top of Visual Navigation)
When a direct API/Intent is clearly faster and reliable, run it via `run_command` (bash):
1. **Termux API (`termux-*`)**: Works with screen off, clean JSON (battery, wifi, volume, torch, TTS, contacts, SMS, notifications).
2. **Android Intents (`am start`)**: Opens the exact screen directly (WhatsApp chat, YouTube search, alarms, timers, Settings).

### Live Agent Tools Available
- **Visual & input:** `inspect_screen`, `inspect_camera`, `zoom_region`, `click_text`, `click`, `drag`, `scroll`, `type_text`, `press_key`
- **Navigation & shell:** `open_app`, `run_command` (bash/Termux — `termux-battery-status`, `termux-wifi-connectioninfo`, and 0-arg `termux-volume` run immediately; mutating/privacy commands confirm first), `delegate_task`
- **Overlay:** `point_at`, `draw_annotation`, `clear_overlay`

## 2. Safety & Voice Feedback

- **Hard Confirmation Required**: NEVER execute UPI/bank payments, send SMS/messages, delete photos/contacts, uninstall apps, or factory reset without explicit user confirmation.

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

4. Termux's home directory is `$HOME` (normally `/data/data/com.termux/files/home`). For shared Android storage, run `termux-setup-storage` once and use `~/storage/shared` or `~/storage/downloads`; do not treat `/sdcard` as Termux's home directory.
## 4. Frequent Media Tools (`yt-dlp` & `ffmpeg`)

Both are installed automatically by `ops/install-termux.sh` (`yt-dlp` via `uv`, `ffmpeg` via `pkg`). Save downloads to `~/storage/downloads` after `termux-setup-storage` has enabled shared storage (otherwise use `~/Downloads`):
- **Download video (best quality):** `yt-dlp -f "bv*+ba/b" -P ~/storage/downloads "<URL>"`
- **Download audio only (M4A/MP3):** `yt-dlp -x --audio-format mp3 -P ~/storage/downloads "<URL>"`
- **Compress video for WhatsApp/sharing:** `ffmpeg -i input.mp4 -vf "scale='min(720,iw)':-2" -c:v libx264 -crf 28 -c:a aac -b:a 96k share.mp4`

## 5. Fuzzy & Regex Search Rule (Never Read Full Lists or Exact Names)

Never dump all contacts, all apps, all SMS, or all files, and never search with **exact/literal names** (casing, spelling, middle names, and package IDs vary). Always filter with fuzzy or case-insensitive regex tools (`fzf`, `rg`, `fd`, `jq` — installed by `ops/install-termux.sh`) and cap results:
- **Fuzzy match (partial/typo tolerant):** `... | fzf --filter="<query>" | head -n 20` *(always pass `--filter`; never run interactive `fzf`)*
- **Regex in text/lists:** `rg -i "<regex>"` | **Files:** `fd -i "<pattern>" ~/storage/shared | head -n 20` (after `termux-setup-storage`)
- **Regex in JSON:** `jq -r '.[] | select(.name | test("<regex>"; "i")) | ...' | head -n 20`

## 6. Daily Tasks (80% of Actions)

### Calls & Contacts
- Find number (fuzzy): `termux-contact-list | jq -r '.[] | "\(.name): \(.number)"' | fzf --filter="<query>" | head -n 10`
- Find number (regex): `termux-contact-list | jq -r '.[] | select(.name | test("<regex>"; "i")) | "\(.name): \(.number)"' | head -n 10`
- Place call: `termux-telephony-call "+91XXXXXXXXXX"` *(fallback: `am start -a android.intent.action.CALL -d tel:+91XXXXXXXXXX`)*

### WhatsApp
- Open chat with message: `https://wa.me/<cc><phone>?text=<urlenc>` (no `+` or spaces), then tap `content-desc="Send"` via Fast AX / `click_text`.
- Voice/Video call: open chat above, then tap `content-desc="Voice call"` or `content-desc="Video call"`.

### SMS, OTPs & Notifications
- Search SMS (regex/fuzzy): `termux-sms-list -l 30 | jq -r '.[] | "\(.address): \(.body)"' | rg -i "<regex>" | head -n 10`
- Latest 5 SMS: `termux-sms-list -l 5`
- Search notifications: `termux-notification-list | jq -r '.[] | "\(.packageName): \(.title) — \(.content)"' | fzf --filter="<query>" | head -n 10`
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
- Find package (fuzzy): `pm list packages -3 | sed 's/^package://' | fzf --filter="<query>" | head -n 10`
- Find package (regex): `pm list packages | sed 's/^package://' | rg -i "<regex>" | head -n 10`
- Launch app: `cmd package resolve-activity --brief <pkg>` → `am start --user 0 -n <component>` (or `monkey -p <pkg> -c android.intent.category.LAUNCHER 1`)
- Settings actions (`am start -a <ACTION>`):
  - Wi-Fi: `android.settings.WIFI_SETTINGS`
  - Bluetooth: `android.settings.BLUETOOTH_SETTINGS`
  - Display / Font size: `android.settings.DISPLAY_SETTINGS`
  - Sound / Ringtone: `android.settings.SOUND_SETTINGS`
  - Hotspot / Tethering: `android.settings.TETHER_SETTINGS`
  - Battery / Power: `android.intent.action.POWER_USAGE_SUMMARY`
  - App permissions: `android.settings.APPLICATION_SETTINGS`

## 7. Privilege & Transport Chain

`vayu` automatically tries, in order. `capture_method` reports the capture implementation; `capture_transport` reports the selected Android route:
1. **`self-adb`** — Termux Self-ADB pinned on `127.0.0.1:5555` (`adb -s 127.0.0.1:5555 exec-out ...`, recommended).
2. **`shizuku-rish`** — Shizuku `rish` with `RISH_APPLICATION_ID=com.termux`.
3. **`root-su`** — `su -c` (skips Termux's fake `su` stub).
4. **`direct-sh`** — Direct `sh -c` (works only inside `adb shell`).

Pair Self-ADB from the **Vayu** Android app: **Settings → Setup → Perception** (`Start` + **Dev Options**) → **Wireless debugging → Pair device with pairing code** → enter the 6-digit code in the notification shade. On **Xiaomi / HyperOS**, also enable **USB debugging (Security settings)** for `vayu act` taps.

## 8. Wired `vayu act` Commands & Keyevents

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

## 10. Termux-Specific Gotchas

- **Socket path:** `$TMPDIR/vayu.sock` (not `/data/local/tmp`). If running on port `7878` locally, clear any PC `adb reverse --remove tcp:7878` first.
- **`uv` on Termux:** Installed automatically by `ops/install-termux.sh`; isolate Python packages in `~/.local/share/vayu/venv`.
- **`mise` stale CDN:** Pass `MISE_USE_VERSIONS_HOST=0` and clear `~/.cache/mise/github*vayu*` when upgrading `vayu` via `mise`.
- **Phantom process handling (Android 12+):** after Self-ADB pairing, Vayu attempts to disable `settings_enable_monitor_phantom_procs` and whitelist `com.termux` through the pinned ADB connection. The pairing script ignores failures, so verify device behavior; it does not set `max_phantom_processes`.
- **Dynamic model catalog:** `ops/models.json` is auto-synced by the Android app; never assume hardcoded model lists.
