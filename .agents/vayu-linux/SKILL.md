---
name: vayu-linux
description: Linux-specific `vayu` capabilities across Shared Linux Base, Ubuntu, Fedora, Omarchy (Arch/Hyprland/Wayland), GNOME, and KDE — universal visual navigation, `yt-dlp`/`ffmpeg`, 80/20 CLI controls, multilingual paste, IPC windows/workspaces, `herdr`/`tmux` swarms, and `vayu-ui`.
---

# Vayu — Linux Skill

Read root [`SKILL.md`](../../SKILL.md) first for cross-platform commands and contract. Load this skill when `platform` is `linux-hyprland`, `linux-wayland`, or `linux-x11`.

## 1. Core Universal Loop (Works in Every App)

Visual navigation is the **primary cross-platform workflow** whenever a shortcut isn't guaranteed:
1. Open apps via `open_app`, `focus_window`, `switch_workspace`, or the launcher (**Omarchy:** `super+x`, **GNOME:** `Super`, **KDE:** `Meta` / `Alt+Space`).
2. Inside any app/browser/game: `click_text` → `zoom_region + click` / `drag` / `scroll`.
3. `click` and `drag` verify frame freshness automatically — if `stale_frame: true` is returned, stay silent, inspect the attached fresh frame, and retry.

### Live Agent Tools Available
- **Visual & input:** `inspect_screen`, `inspect_camera`, `zoom_region`, `click_text`, `click`, `drag`, `scroll`, `type_text`, `press_key`
- **Navigation & shell:** `open_app`, `focus_window`, `switch_workspace`, `run_command` (bash — safe read-only runs immediately; mutating commands confirm first), `delegate_task`
- **Overlay:** `point_at`, `draw_annotation`, `clear_overlay`

## 2. Frequent Media Tools (`yt-dlp` & `ffmpeg`)

- **Download video (best quality):** `yt-dlp -f "bv*+ba/b" -P "$HOME/Downloads" "<URL>"`
- **Download audio only (MP3):** `yt-dlp -x --audio-format mp3 -P "$HOME/Downloads" "<URL>"`
- **List formats:** `yt-dlp -F "<URL>"`
- **Extract audio:** `ffmpeg -i input.mp4 -vn -c:a libmp3lame -q:a 2 output.mp3`
- **Trim clip (no re-encode):** `ffmpeg -ss 00:00:10 -to 00:00:40 -i input.mp4 -c copy clip.mp4`
- **Compress for WhatsApp/sharing:** `ffmpeg -i input.mp4 -vf "scale='min(720,iw)':-2" -c:v libx264 -crf 28 -c:a aac -b:a 96k share.mp4`

## 3. Shared Linux Base (80/20 Rule — Works on Any Distro)

- **Hard Confirmation:** NEVER run `rm -rf`, `sudo`, banking/UPI actions, or `systemctl poweroff` without explicit user confirmation.
- **Voice Feedback:** `spd-say "Opening YouTube now"` (or `espeak-ng "Opening YouTube now"`).
- **Multilingual Text (Telugu, Hindi, emojis):** Never pass non-ASCII to raw typing tools. Copy to clipboard and press `Ctrl+V`:
  - **Wayland:** `printf '%s' "నమస్కారం" | wl-copy`
  - **X11:** `printf '%s' "నమస్కారం" | xclip -selection clipboard`
- **Daily Actions:**
  - YouTube search: `xdg-open "https://www.youtube.com/results?search_query=$(python3 -c 'import urllib.parse,sys; print(urllib.parse.quote(sys.argv[1]))' 'తెలుగు పాత పాటలు')"`
  - WhatsApp chat: `xdg-open "https://wa.me/91XXXXXXXXXX?text=Hello"`
  - Video calls: `xdg-open "https://meet.google.com/<code>"` (or Zoom link)
  - Media: `playerctl play-pause` | `playerctl next` | `playerctl previous`
  - Volume (PipeWire): `wpctl set-volume @DEFAULT_AUDIO_SINK@ 10%+` / `10%-` | `wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle`
  - Brightness: `brightnessctl set +15%` / `brightnessctl set 15%-`
  - Battery: `upower -i $(upower -e | grep BAT) | grep -E "state|percentage"`
  - Wi-Fi: `nmcli device wifi list` | `nmcli device wifi connect "HomeWiFi"`
  - Folders: `xdg-open "$HOME/Pictures"` | `xdg-open "$HOME/Downloads"`
  - Power: `systemctl suspend` | `systemctl poweroff` *(confirm first)*

## 4. Distro & Desktop Environment Overlays

Detect with `/etc/os-release` and `$XDG_CURRENT_DESKTOP`.

### Omarchy (Arch + Hyprland / Wayland)
- **Prefer standalone `vayu` IPC (never raw `hyprctl`):**
  `vayu windows [--fields id,app] [--limit 50]` | `vayu workspace active | switch <target>` | `vayu window focus|close|move <id> [ws] [--follow]`
- **Launcher:** `vayu act combo super+x` (Spotlight — type app/command + `Enter`).
- **Input & Clipboard:** `wl-copy` + `vayu act combo ctrl+v` (or `ydotool key 29:1 47:1 47:0 29:0`); scroll uses `ydotool mousemove --wheel`; daemon needs `$XDG_RUNTIME_DIR/.ydotool_socket`.
- **Shortcuts:** `ctrl+t`, `ctrl+l`, `ctrl+w`, `ctrl+shift+t`, `ctrl+tab`, `ctrl+r`, `ctrl+f`, `alt+left`/`alt+right`, lock `hyprlock`.
- **Hyprland 0.57.2 note:** Do **not** set `no_screen_share = true` on `Vayu HUD` / `vayu-annotate` layer rules (breaks `grim` captures with a black box). Never use AT-SPI on Hyprland; rely on `observe` + grounded coordinates.

### Ubuntu (APT / Snap / GNOME)
- **Find / launch apps:** `ls /usr/share/applications ~/.local/share/applications /var/lib/snapd/desktop/applications | grep -i <name>` → `gtk-launch <app-name>.desktop`
- **Update *(confirm first)*:** `sudo apt update && sudo apt install -y <pkg>` | `sudo snap refresh`

### Fedora (DNF / Flatpak)
- **Find / launch apps:** `flatpak list --app` → `flatpak run <app-id>` (e.g. `us.zoom.Zoom`), or `ls /usr/share/applications | grep -i <name>`
- **Update *(confirm first)*:** `sudo dnf upgrade -y` | `flatpak update -y`

### GNOME Desktop
- **Settings deep links:** `gnome-control-center wifi|bluetooth|sound|display|universal-access|power`
- **Quick accessibility:**
  - Large text (1.25×): `gsettings set org.gnome.desktop.interface text-scaling-factor 1.25` (reset `1.0`)
  - Night light: `gsettings set org.gnome.settings-daemon.plugins.color night-light-enabled true`
  - Do Not Disturb: `gsettings set org.gnome.desktop.notifications show-banners false`
- **Shortcuts:** `Super` Activities, `Super+A` all apps, `Alt+Tab` switch, `Super+Up`/`Down` max/restore, `Alt+F4` close, `Super+L` lock.

### KDE Plasma 5/6
- **Settings deep links:** `systemsettings kcm_networkmanagement|kcm_bluetooth|kcm_pulseaudio|kcm_kscreen|kcm_fonts|kcm_powerdevilprofilesconfig`
- **KRunner / notifications / lock:** `qdbus6 org.kde.krunner /App display` *(use `qdbus` on Plasma 5)* | `notify-send "Reminder" "Time for medicine"` | `loginctl lock-session`
- **Shortcuts:** `Meta` menu, `Alt+Space` KRunner, `Alt+Tab` switch, `Meta+PgUp` maximize, `Alt+F4` close, `Meta+L` lock.

## 5. Backends, Swarm & Linux-Only `vayu`

| Session | Capture | Input | Clipboard | Windows |
| --- | --- | --- | --- | --- |
| **Hyprland (`linux-hyprland`)** | `grim` | `ydotool` / `wtype` | `wl-copy` / `wl-paste` | Native Hyprland IPC |
| **Generic Wayland (`linux-wayland`)** | `grim` | `ydotool` / `wtype` | `wl-copy` / `wl-paste` | `wmctrl` (XWayland) |
| **X11 (`linux-x11`)** | `scrot` | `xdotool` | `xclip` | `wmctrl` |

- **Swarm (auto `herdr` / `tmux` + worktrees):** `vayu swarm server [--ensure] | ls | spawn <id> --task "<desc>" | peek <id> | send <id> "<text>" | keys <id> <k> | wait <id> | stop <id> | link <from> <to>`
- **Daemon / setup:** `systemctl --user enable --now vayu.service` | `vayu setup --systemd --hypr` | `vayu daemon start --tcp 127.0.0.1:7878` (for `adb reverse` pairing with Android).
- **Perception / voice:** `grim -t ppm` + `tesseract`/`rapidocr-uv`/`llama-mtmd-vlm`; `sherpa-onnx` primary, `ollama`, `silero-vad`, `sarvam`, optional `whisper-cli`; single-process Rune `vayu-ui` HUD (`vayu hud status|listen|stop|show|hide|toggle`).
- **Agents:** `omp`, `codex`, `claude`, and `opencode` supported locally.
