---
name: vayu-windows
description: Windows 10/11-specific `vayu` capabilities — universal visual navigation (Start/app search, click_text/UIA, click, drag, scroll), 80/20 PowerShell + `ms-settings:` URIs + keyboard shortcuts, multilingual Unicode clipboard paste, daily tasks (WhatsApp, YouTube, calls, settings, files, TTS), Win32 GDI capture, and `SendInput`.
---

# Vayu — Windows Skill

Read root [`SKILL.md`](../../SKILL.md) first for cross-platform commands and contract. Load this skill when `platform` is `windows`.

## 1. Core Universal Loop (Works in Every App)

Visual navigation is the **primary cross-platform workflow** whenever a shortcut isn't guaranteed:
1. Focus or switch apps via `open_app`, `focus_window`, `alt+tab`, or pressing **Win** (`press_key("win")`) to open Start / app search and pick apps visually.
2. Inside any app, Electron window, or browser: use `click_text` (`ax-win-uia` first) → `zoom_region + click` / `drag` / `scroll`.
3. `click` and `drag` verify frame freshness automatically — if `stale_frame: true` is returned, inspect the newly attached fresh frame and retry.

### Fast Shortcuts (80/20 Layer on Top of Visual Navigation)
1. **URI Schemes & CLI (`Start-Process`, `ms-settings:`)**: Instant, skips menus completely.
2. **Keyboard Shortcuts (`vayu act combo` / `press_key` / `SendKeys`)**: Fast tab/media/window control.
3. **Windows UI Automation (`ax-win-uia` / `UIAutomationClient`)**: Click controls by Name without guessing coordinates.
4. **Live Shell (`run_command`)**: PowerShell/cmd checks (`Get-StartApps`, battery, Wi-Fi, TTS; mutating commands confirm first).

### Live Agent Tools Available
- **Visual & input:** `inspect_screen`, `inspect_camera`, `zoom_region`, `click_text`, `click`, `drag`, `draw_canvas`, `scroll`, `type_text`, `press_key`
- **Canvas strokes (CLI):** `vayu act draw <shape>` (`rect`, `circle`, `ellipse`, `arc`, `poly`, `line`, `arrow`, `polyline`, `pen`, `bezier`), `vayu act handwrite "<text>" --style neat|tech|script`, `vayu act math "<latex>" --style tech|neat|script` (pure Rust, zero matplotlib).
- **Navigation & shell:** `open_app`, `focus_window`, `run_command` (PowerShell/cmd/bash), `delegate_task`
- **Overlay:** `point_at`, `draw_annotation`, `clear_overlay`

## 2. Safety & Multilingual Text Input Rules

- **Hard Confirmation Required**: NEVER execute UPI/netbanking payments, permanently delete files (`Remove-Item` / Shift+Delete), uninstall programs, send messages, or change passwords without explicit user confirmation.
- **Voice Feedback (built-in Windows TTS):**
  ```powershell
  powershell -NoProfile -Command "Add-Type -AssemblyName System.Speech; (New-Object System.Speech.Synthesis.SpeechSynthesizer).Speak('Opening YouTube now')"
  ```
- **Multilingual / Unicode Text (Telugu, Hindi, Tamil, emojis):**
  `SendKeys` drops/corrupts non-ASCII text. Prefer `vayu act type` (Win32 `SendInput` Unicode) or set clipboard + `Ctrl+V`:
  ```powershell
  powershell -NoProfile -Command "Set-Clipboard -Value 'నమస్కారం, ఎలా ఉన్నారు?'; (New-Object -ComObject WScript.Shell).SendKeys('^v')"
  ```

## 3. Fuzzy & Regex Search First (`fzf`, `rg`, `fd`, `jq`)

Never dump full app lists, directories, or logs, and never match **exact/literal names** (avoid `-eq` / exact spelling). Always use fuzzy or case-insensitive regex (installed by `ops/install-windows.ps1`) and cap results:
- **Fuzzy apps/items:** `... | fzf --filter="<query>" | Select-Object -First 15` *(always pass `--filter`; never interactive `fzf`)*
- **Regex files/content:** `fd -i "<pattern>" "$env:USERPROFILE" | Select-Object -First 20` | `rg -i -m 20 "<regex>" <path>`
- **PowerShell regex:** `... | Where-Object Name -match "<regex>" | Select-Object -First 15`

## 4. Frequent Media Tools (`yt-dlp` & `ffmpeg`)

- **Download video (best quality):** `yt-dlp -f "bv*+ba/b" -P "$env:USERPROFILE\Downloads" "<URL>"`
- **Download audio only (MP3):** `yt-dlp -x --audio-format mp3 -P "$env:USERPROFILE\Downloads" "<URL>"`
- **List formats:** `yt-dlp -F "<URL>"`
- **Extract audio:** `ffmpeg -i input.mp4 -vn -c:a libmp3lame -q:a 2 output.mp3`
- **Trim clip (no re-encode):** `ffmpeg -ss 00:00:10 -to 00:00:40 -i input.mp4 -c copy clip.mp4`
- **Compress for WhatsApp/sharing:** `ffmpeg -i input.mp4 -vf "scale='min(720,iw)':-2" -c:v libx264 -crf 28 -c:a aac -b:a 96k share.mp4`

## 5. Daily Use Cases (80% of Actions)

### WhatsApp Desktop (Messages, Voice & Video Calls)
- **Open chat with pre-filled message** (country code, no `+` or spaces):
  ```powershell
  Start-Process "whatsapp://send?phone=91XXXXXXXXXX&text=Hello"
  ```
  *(Wait ~1.5 s, confirm with user, then press `Enter`.)*
- **Voice / Video Call:** Open `whatsapp://send?phone=91XXXXXXXXXX`, then use `click_text("Video call")` or `click_text("Voice call")`.

### YouTube, Music, Meet & Zoom
- **Search YouTube (UTF-8 safe):**
  ```powershell
  $q = [uri]::EscapeDataString('తెలుగు పాత పాటలు')
  Start-Process "https://www.youtube.com/results?search_query=$q"
  ```
- **Video call links:** `Start-Process "https://meet.google.com/<code>"` or Zoom URL.
- **Media controls (`WScript.Shell` `SendKeys`):**
  - Play/Pause: `[char]0xB3` (`VK_MEDIA_PLAY_PAUSE`) | Next: `[char]0xB0` | Prev: `[char]0xB1`
  - YouTube: `f` fullscreen, `m` mute, `Space` play/pause

### System Controls (Volume, Brightness, Battery, Wi-Fi, Power)
- **Volume Up / Down / Mute:**
  ```powershell
  powershell -NoProfile -Command '$w = New-Object -ComObject WScript.Shell; 1..10 | ForEach-Object { $w.SendKeys([char]175) }'
  # Down: [char]174 | Mute toggle: [char]173
  ```
- **Brightness (`0..100`):**
  ```powershell
  powershell -NoProfile -Command "(Get-WmiObject -Namespace root/WMI -Class WmiMonitorBrightnessMethods).WmiSetBrightness(1, 80)"
  ```
- **Battery status:**
  ```powershell
  powershell -NoProfile -Command "Get-CimInstance Win32_Battery | Select-Object EstimatedChargeRemaining, BatteryStatus"
  ```
- **Wi-Fi status / connect:** `netsh wlan show interfaces` / `netsh wlan connect name="HomeWiFi"`
- **Lock / Sleep / Shutdown:**
  - Lock: `rundll32.exe user32.dll,LockWorkStation`
  - Sleep: `rundll32.exe powrprof.dll,SetSuspendState 0,1,0`
  - Shutdown (10 s grace): `shutdown /s /t 10` *(Abort: `shutdown /a`)*

### Camera, Photos & Recent Files
- **Camera:** `Start-Process "microsoft.windows.camera:"`
- **Pictures folder:** `Start-Process "$env:USERPROFILE\Pictures"`
- **Find files (fuzzy/regex across Desktop + Downloads):**
  ```powershell
  fd -i "<pattern>" "$env:USERPROFILE\Desktop" "$env:USERPROFILE\Downloads" | Select-Object -First 15
  ```

## 6. Direct Settings Deep Links & App Discovery

| User Request | Command |
| :--- | :--- |
| Wi-Fi settings | `Start-Process "ms-settings:network-wifi"` |
| Bluetooth devices | `Start-Process "ms-settings:bluetooth"` |
| Sound / Speakers / Mic | `Start-Process "ms-settings:sound"` |
| Display / Brightness / Night light | `Start-Process "ms-settings:display"` |
| Make text larger (Accessibility) | `Start-Process "ms-settings:easeofaccess-display"` |
| Battery / Power saver | `Start-Process "ms-settings:batterysaver"` |
| Windows Update | `Start-Process "ms-settings:windowsupdate"` |

- **Find installed apps (regex):** `powershell -NoProfile -Command "Get-StartApps | Where-Object Name -match '<regex>' | Select-Object -First 15 Name, AppID"`
- **Find installed apps (fuzzy):** `powershell -NoProfile -Command "Get-StartApps | ForEach-Object { \"$($_.Name)`t$($_.AppID)\" } | fzf --filter='<query>' | Select-Object -First 10"`
- **Launch by AppID:** `Start-Process "shell:AppsFolder\<AppID>"`

### UI Automation Tree Dump (PowerShell Fallback)
```powershell
powershell -NoProfile -Command '
Add-Type -AssemblyName UIAutomationClient
$root = [System.Windows.Automation.AutomationElement]::RootElement
$win = [System.Windows.Automation.AutomationElement]::FocusedElement
while ($win -and $win.Current.ControlType.ProgrammaticName -ne "ControlType.Window") {
    $win = [System.Windows.Automation.TreeWalker]::ControlViewWalker.GetParent($win)
}
if (-not $win) { $win = $root }
$cond = [System.Windows.Automation.Condition]::TrueCondition
$win.FindAll([System.Windows.Automation.TreeScope]::Descendants, $cond) |
  Where-Object { $_.Current.Name -ne "" -and -not $_.Current.IsOffscreen } |
  Select-Object -First 60 @{N="Type";E={$_.Current.ControlType.ProgrammaticName -replace "ControlType\.",""}},
                           @{N="Name";E={$_.Current.Name}},
                           @{N="Rect";E={$_.Current.BoundingRectangle}} | Format-Table -AutoSize
'
```

## 7. Essential Windows Keyboard Shortcuts Cheat Sheet

Via `vayu act combo` or `(New-Object -ComObject WScript.Shell).SendKeys("<KEYS>")` (`^` Ctrl, `+` Shift, `%` Alt):

| Action | Shortcut | `SendKeys` |
| :--- | :--- | :--- |
| Switch Windows | `Alt+Tab` | `%{TAB}` |
| Close Active Window | `Alt+F4` | `%{F4}` |
| Show Desktop | `Win+D` | `(New-Object -ComObject Shell.Application).MinimizeAll()` |
| Maximize Window | `Alt+Space, X` | `% x` |
| Address Bar / New / Close Tab | `Ctrl+L` / `Ctrl+T` / `Ctrl+W` | `^l` / `^t` / `^w` |
| Back / Forward | `Alt+Left` / `Alt+Right` | `%{LEFT}` / `%{RIGHT}` |
| Find / Zoom In / Out / Reset | `Ctrl+F` / `+` / `-` / `0` | `^f` / `^{+}` / `^-` / `^0` |
| Copy / Paste / Select All | `Ctrl+C` / `Ctrl+V` / `Ctrl+A` | `^c` / `^v` / `^a` |
| Submit / Cancel | `Enter` / `Escape` | `{ENTER}` / `{ESC}` |

## 8. `vayu` Windows Backends & Limitations

| Capability | Windows Implementation |
| --- | --- |
| **Capture (`capture_method: gdi`)** | Win32 `BitBlt` / `GetDIBits` |
| **Input (`vayu act`)** | Win32 `SendInput` (Unicode typing, mouse move/click/drag/wheel, `key_combo`) |
| **Windows (`vayu windows` / `window`)** | `EnumWindows`, `SetForegroundWindow`, `PostMessageW(WM_CLOSE)` |
| **Daemon RPC** | TCP only (`--tcp 127.0.0.1:7878`; no Unix socket) |
| **Perception** | Hybrid `ax-win-uia` + `tesseract-tsv` fusion (`--no-ax` forces pure vision); fallback `rapidocr-uv` / `llama-mtmd-vlm` / `raw-grid`. No OpenVINO. |
| **Voice** | `sherpa-onnx` primary, `ollama` (`/api/show` + `/v1/audio/{transcriptions,speech}`), `silero-vad`, `moonshine`, `sarvam`, optional `whisper-cli`. |

**Not available on Windows:** `vayu workspace switch`, `vayu window move`, `vayu swarm` (Unix-only), Linux `oa` bridge (`commands`/`run`/`annotate`), `vayu-ui` desktop overlay.

## 9. Install / Update

```powershell
irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1 | iex
```
