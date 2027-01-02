---
name: vayu-windows
description: Windows 10/11 live-voice routes — shortcuts, ms-settings and whatsapp URIs first, visual fallback.
---

# Vayu — Windows

## Windows keys (`press_key`)
win Start/search | win+d desktop | win+e Explorer | win+i Settings | win+l lock (only if asked) | win+tab Task View | alt+tab switch | alt+f4 close | win+Left/Right snap | win+Up/Down maximize/minimize | win+ctrl+Left/Right virtual desktop | win+shift+s snip | ctrl+shift+esc Task Manager | win+v clipboard history

## Browser
ctrl+t new tab | ctrl+w close tab | ctrl+shift+t reopen | ctrl+l address | ctrl+Tab / ctrl+shift+Tab next/prev | ctrl+1..8 tab N, ctrl+9 last | ctrl+r reload | ctrl+f find | ctrl+d bookmark | ctrl+j downloads | ctrl+h history | alt+Left / alt+Right back/forward | ctrl+equal / ctrl+minus / ctrl+0 zoom | f11 fullscreen
YouTube: k or space play/pause | m mute | f fullscreen | j / l seek 10 s | shift+n next

## `open_app` URIs (one call)
- `ms-settings:network-wifi` | `ms-settings:bluetooth` | `ms-settings:sound` | `ms-settings:display` | `ms-settings:easeofaccess-display` (text size) | `ms-settings:batterysaver` | `ms-settings:windowsupdate`
- `whatsapp://send?phone=<countrycode+number>&text=<urlencoded>` (no + or spaces). Confirm before pressing Enter. Calls: open the chat, then `click_text` "Voice call" / "Video call".
- `https://www.youtube.com/results?search_query=<urlencoded>`, `https://meet.google.com/<code>`
- App by name: `open_app`; no menu hunting.

## `run_command` (PowerShell)
Pipes, chains and changes ask confirmation; 15 s limit.
- Wi-Fi: `netsh wlan show interfaces`; connect `netsh wlan connect name="<SSID>"`
- Battery: `powershell -NoProfile -Command "Get-CimInstance Win32_Battery"`
- Brightness: `powershell -NoProfile -Command "(Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightnessMethods).WmiSetBrightness(1,80)"`
- Volume: `powershell -NoProfile -Command "(New-Object -ComObject WScript.Shell).SendKeys([string][char]175)"` (174 down, 173 mute)

## Fuzzy & Regex First (never dump full lists or guess exact names)
Use `fzf --filter="<q>"` (partial/typos, non-interactive), `rg -i` / `fd -i`, or PowerShell `-match` (regex), capped:
- **Windows:** `vayu windows --json | jq -r '.windows[]|"\(.id) \(.app) — \(.title)"' | fzf --filter="<q>" | head -n 10`
- **Apps:** `powershell -NoProfile -Command "Get-StartApps | Where-Object Name -match '<regex>' | Select-Object -First 10"`
- **Files / text:** `fd -i --max-results 20 "<pat>" <dir>` | `rg -i -m 20 "<regex>" <path>`
- **Processes / services:** `powershell -NoProfile -Command "Get-Process | Where-Object ProcessName -match '<regex>' | Select-Object -First 15"` | `Get-Service | Where-Object DisplayName -match '<regex>' | Select-Object -First 15`
- **Wi-Fi / packages:** `netsh wlan show networks | rg -i "<q>"` | `winget list | rg -i "<pat>"`

## `delegate_task`
Downloads (`yt-dlp -f "bv*+ba/b" <url>`), `ffmpeg` conversion, installs, large searches.

No `switch_workspace` here; use win+ctrl+Left/Right. `type_text` handles any script.
