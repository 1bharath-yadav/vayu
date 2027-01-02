---
name: vayu-android
description: Android / Termux live-voice routes — URIs, Intents and Termux API first, then click_text, coordinates last.
---

# Vayu — Android

No `focus_window` or `switch_workspace`. In apps and WebViews try Fast AX `click_text` before coordinate taps; `zoom_region` + `click` only for unlabeled icons.

## Keys
`press_key`: home | back | recents | Enter. `open_app` launches by name or package; swipe up (`drag`) for the drawer only if that fails.
Keyevents: home 3, back 4, recents 187, paste 279, enter 66, play/pause 85, next 87, prev 88, vol up/down 24/25, mute 164. Send via `run_command`: `adb -s 127.0.0.1:5555 shell input keyevent <N>`. Paste: `input keyevent 279`. Notifications: `cmd statusbar expand-notifications` / `collapse`.

## `open_app` URIs (one call)
- WhatsApp: `https://wa.me/<countrycode+number>?text=<urlencoded>`, then `click_text` "Send" after confirmation. Calls: open chat, `click_text` "Voice call" / "Video call".
- YouTube: `https://www.youtube.com/results?search_query=<urlencoded>`, then tap the result.
- Dialer: `tel:+<number>`

## Termux API (`run_command`)
Battery `termux-battery-status` | Wi-Fi `termux-wifi-connectioninfo` | volume `termux-volume` (set: `termux-volume music 12`) | torch `termux-torch on|off` | call `termux-telephony-call <number>` | SMS `termux-sms-list -l 5`; send `termux-sms-send -n <number> "<text>"` (confirm) | notifications `termux-notification-list`
Contacts (never dump all): `termux-contact-list | jq -r '.[]|"\(.name): \(.number)"' | fzf --filter="<name>" | head -n 10`
Pipes and changes ask confirmation; 15 s limit.

## `am start` (`run_command`)
- Alarm: `am start -a android.intent.action.SET_ALARM --ei android.intent.extra.alarm.HOUR 6 --ei android.intent.extra.alarm.MINUTES 30 --ez android.intent.extra.alarm.SKIP_UI true`
- Timer: `am start -a android.intent.action.SET_TIMER --ei android.intent.extra.alarm.LENGTH 600 --ez android.intent.extra.alarm.SKIP_UI true`
- Camera: `am start -a android.media.action.STILL_IMAGE_CAMERA`
- Settings: `am start -a android.settings.<WIFI|BLUETOOTH|DISPLAY|SOUND>_SETTINGS`

## Other
- `type_text` handles Telugu/Unicode by clipboard paste; never `adb shell input text` for non-ASCII. URL-encode URI text.
- Shared files: `~/storage/shared`, `~/storage/downloads` (after `termux-setup-storage`).
- `delegate_task`: `yt-dlp` downloads, `ffmpeg`, installs, large searches.
