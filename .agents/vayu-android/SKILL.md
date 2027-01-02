---
name: vayu-android
description: Android / Termux routes — wireless debugging ADB (`127.0.0.1:5555`), fuzzy/regex lookup, unique Termux:API actions, URIs, and intents.
---

# Vayu — Android

No `focus_window` or `switch_workspace`. One best route per job — do not duplicate what Vayu already handles (screen capture, taps, typing, TTS, mic). Try Fast AX `click_text` (`127.0.0.1:7880`, bearer auth: `GET /dump`, `POST /gesture`) before tapping `[0..1000]` grid coords; `zoom_region` + `click` for unlabeled icons.

For screen actions, emit the tool call immediately — no filler ("opening", "tapping", "still working", "almost there"), never repeat the same sentence twice, and never claim done or "system error" without a real tool result or fresh frame.

## Wireless Debugging (`adb`)
Shell prefix: `adb -s 127.0.0.1:5555 shell`. Check `adb devices` if calls fail.

## Fuzzy & Regex First (never dump full lists or guess exact names)
Use `fzf --filter="<q>"` (partial/typos, non-interactive) or `rg -i` / `fd -i` (regex), capped with `head`:
- **App package:** `adb -s 127.0.0.1:5555 shell cmd package list packages -3 | sed 's/^package://' | fzf --filter="<name>" | head -n 10`
- **Contacts:** `termux-contact-list | jq -r '.[]|"\(.name): \(.number)"' | fzf --filter="<name>" | head -n 10`
- **SMS:** `termux-sms-list -l 50 | jq -r '.[]|"\(.number): \(.body)"' | rg -i -m 10 "<pat>"`
- **Call log:** `termux-call-log -l 50 | jq -r '.[]|"\(.name // "?") (\(.phone_number)) \(.type)"' | fzf --filter="<name>" | head -n 10`
- **Notifications:** `termux-notification-list | jq -r '.[]|"\(.packageName): \(.title) — \(.content)"' | rg -i -m 10 "<pat>"`
- **Files:** `fd -i "<pat>" /sdcard/Download | head -n 15` (`~/storage/*` appears only after `termux-setup-storage`)
- **Settings key:** `adb -s 127.0.0.1:5555 shell settings list <system|global|secure> | rg -i "<key>" | head -n 15`

## Keys, Media & Window Queries
- `press_key`: `home` | `back` | `recents` | `Enter`. `open_app` launches by name/package; swipe up (`drag`) only if that fails.
- Keyevents (`adb -s 127.0.0.1:5555 shell input keyevent <N>`): home `3`, back `4`, recents `187`, enter `66`, paste `279`, vol+ `24`, vol- `25`, mute `164`. Paste: `input keyevent 279`.
- Media (no `media` binary on Android 17): `adb -s 127.0.0.1:5555 shell cmd media_session dispatch play-pause|next|previous`.
- Focused app: `adb -s 127.0.0.1:5555 shell "dumpsys activity activities | grep -m 1 ResumedActivity"`.
- Shade: `adb -s 127.0.0.1:5555 shell cmd statusbar expand-notifications` / `collapse`.
- Screen info: `adb -s 127.0.0.1:5555 shell wm size` / `wm density`.

## `open_app` URIs & `am start`
- WhatsApp: `https://wa.me/<cc+number>?text=<urlencoded>` (confirm before **Send**). YouTube: `https://www.youtube.com/results?search_query=<urlencoded>`. Dialer: `tel:+<number>`.
- Prefer `adb -s 127.0.0.1:5555 shell am start ...` (faster than Termux's `am` wrapper):
  - Alarm: `SET_ALARM --ei android.intent.extra.alarm.HOUR <H> --ei android.intent.extra.alarm.MINUTES <M> --ez android.intent.extra.alarm.SKIP_UI true` (`-a android.intent.action.SET_ALARM`)
  - Timer: `SET_TIMER --ei android.intent.extra.alarm.LENGTH <sec> --ez android.intent.extra.alarm.SKIP_UI true` (`-a android.intent.action.SET_TIMER`)
  - Camera: `-a android.media.action.STILL_IMAGE_CAMERA`
  - Settings: `-a android.settings.<WIFI|BLUETOOTH|DISPLAY|SOUND>_SETTINGS` or `android.settings.ACTION_NOTIFICATION_LISTENER_SETTINGS`

## Termux:API
- **Status:** `termux-battery-status` | `termux-wifi-connectioninfo` (`<unknown ssid>` if disconnected or Location off) | `termux-telephony-deviceinfo` | `termux-location -p network` | `termux-sensor -l` (or `-s <name> -n 1`)
- **Controls:** `termux-wifi-enable true|false` | `termux-brightness <0-255>` | `termux-volume` (`termux-volume music 12`) | `termux-torch on|off` | `termux-vibrate -d 300` | `termux-toast "<msg>"`
- **Comms (confirm sends/calls):** `termux-telephony-call <num>` | `termux-sms-send -n <num> "<text>"` | `termux-notification -t "<title>" -c "<body>" --id <id>` / `termux-notification-remove <id>`
- **Files & IR:** `termux-download <url>` | `termux-share <file>` | `termux-media-scan <path>` | `termux-job-scheduler` | `termux-infrared-frequencies` / `termux-infrared-transmit -f <hz> <pattern>`
- **Fallbacks & extras:**
  - Non-ASCII paste (Telugu, Hindi, emoji): `termux-clipboard-set "<text>"` then `adb -s 127.0.0.1:5555 shell input keyevent 279` (wrap `termux-clipboard-get` in `timeout 5`; hangs in background on Android 10+).
  - Notifications fallback (if `termux-notification-list` hangs without Notification access): `adb -s 127.0.0.1:5555 shell "dumpsys notification --noredact | grep -i -A2 'android.title='" | head -n 30`.
  - System TTS / audio / media: `termux-tts-engines` (wrap in `timeout 5`) | `termux-tts-speak "<text>"` | `termux-microphone-record -f out.m4a -l 5` | `termux-media-player play|pause|stop <file>`.
  - Camera / radio / UI / storage: `termux-camera-info` | `termux-camera-photo -c 0 out.jpg` | `termux-wifi-scaninfo` | `termux-telephony-cellinfo` | `termux-usb` | `termux-fingerprint` | `termux-dialog` | `termux-wallpaper` | `termux-storage-get <out>`.
- Pipes and state changes ask confirmation; 15 s limit.

## Other
- `type_text` handles Telugu/Unicode; never `input text` for non-ASCII (use `termux-clipboard-set` + `keyevent 279` fallback). URL-encode URI text.
- `delegate_task`: `yt-dlp`, `ffmpeg`, installs, large searches.
