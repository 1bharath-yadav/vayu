---
name: vayu-linux
description: Linux live-voice routes for Hyprland, GNOME, KDE and generic Wayland/X11 — shortcuts and direct commands first, visual fallback.
---

# Vayu — Linux

A personal desktop pack, if present, overrides the defaults below. Linux has no AT-SPI/OCR here — click `[0..1000]` grid coordinates directly (`zoom_region` first for small targets).

## Browser (`press_key`)
ctrl+t new tab | ctrl+w close tab | ctrl+shift+t reopen | ctrl+l address | ctrl+Tab / ctrl+shift+Tab next/prev | ctrl+1..8 tab N, ctrl+9 last (Firefox: alt+1..8, alt+9) | ctrl+r reload | ctrl+f find | ctrl+d bookmark | ctrl+j downloads (Firefox: ctrl+shift+y) | ctrl+h history | alt+Left / alt+Right back/forward | ctrl+equal / ctrl+minus / ctrl+0 zoom | f11 fullscreen
YouTube: k or space play/pause | m mute | f fullscreen | j / l seek 10 s | shift+n next
Search or open: `open_app` with a full URL-encoded URL, e.g. `https://www.youtube.com/results?search_query=<q>`.

## Desktop defaults (user configs may differ)
- Any: alt+Tab switch | alt+f4 close
- GNOME: super overview | super+a apps | super+PageUp/PageDown workspace | super+shift+PageUp/PageDown move window | super+Left/Right tile | super+Up/Down maximize/restore | super+h minimize | super+l lock
- KDE: super menu | alt+space KRunner | super+ctrl+arrows desktop | super+arrows tile | super+PageUp/PageDown maximize/minimize | super+d show desktop | super+w overview | super+e files | super+l lock
- Hyprland upstream sample (skip if a personal pack exists): super+q terminal | super+c close | super+r launcher | super+e files | super+v float | super+j split | super+arrows focus | super+1..0 workspace | super+shift+1..0 move window | super+s scratchpad. No default fullscreen; config auto-reloads. Never super+m (exits the session).

## `run_command`
Only single read-only commands run at once; pipes, chains and changes ask confirmation, and the limit is 15 s.
- Media: `playerctl play-pause|next|previous`
- Volume: `wpctl set-volume @DEFAULT_AUDIO_SINK@ 10%+` (or `10%-`), `wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle`
- Brightness: `brightnessctl set +15%` (or `15%-`)
- Battery: `upower -i /org/freedesktop/UPower/devices/DisplayDevice`
- Wi-Fi: `nmcli device wifi list`, `nmcli device wifi connect "<SSID>"`
- Settings: `gnome-control-center wifi|bluetooth|sound|display`; KDE `systemsettings kcm_networkmanagement|kcm_bluetooth|kcm_pulseaudio|kcm_kscreen`

## Fuzzy & Regex First (never dump full lists or guess exact names)
Use `fzf --filter="<q>"` (partial/typos, non-interactive) or `rg -i` / `fd -i` (regex), capped with `head`:
- **Windows:** `vayu windows --json | jq -r '.windows[]|"\(.id) \(.app) — \(.title)"' | fzf --filter="<q>" | head -n 10`
- **Apps:** `fd -i '\.desktop$' /usr/share/applications ~/.local/share/applications | fzf --filter="<app>" | head -n 10`
- **Files / text:** `fd -i --max-results 20 "<pat>" <dir>` | `rg -i -m 20 "<regex>" <path>`
- **Processes / services:** `ps -eo pid,comm,args | rg -i -m 15 "<pat>"` | `systemctl --user list-units --all | rg -i -m 15 "<pat>"`
- **Wi-Fi / packages:** `nmcli -t -f SSID,SIGNAL dev wifi list | fzf --filter="<q>" | head -n 10` | `pacman -Qs "<pat>"` (or `dpkg -l | rg -i "<pat>"`)

## `delegate_task`
Downloads (`yt-dlp -f "bv*+ba/b" -P ~/Downloads <url>`; MP3: `-x --audio-format mp3`), `ffmpeg` conversion, installs, updates, large searches.

Text: `type_text` for any script; `clipboard_set` to copy; terminals paste with ctrl+shift+v.
