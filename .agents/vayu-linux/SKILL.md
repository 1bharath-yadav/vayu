---
name: vayu-linux
description: Linux-specific `vayu` capabilities on Hyprland, Wayland, and X11 — IPC windows/workspaces, `oa` OpenVINO `--deep`, Wayscriber overlays, `herdr`/`tmux` swarms, `vayu-ui` Rune HUD, and desktop shortcuts.
---

# Vayu — Linux Skill

Read root [`SKILL.md`](../../SKILL.md) first for cross-platform commands and contract. Load this skill when `platform` is `linux-hyprland`, `linux-wayland`, or `linux-x11`.

## Backends by Session

| Session | `capture_method` / Capture | Input | Clipboard | Windows / Workspaces |
| --- | --- | --- | --- | --- |
| **Hyprland (`linux-hyprland`)** | `grim` | `ydotool` / `wtype` | `wl-copy` / `wl-paste` | Native Hyprland IPC (`UnixStream`) |
| **Generic Wayland (`linux-wayland`)** | `grim` | `ydotool` / `wtype` | `wl-copy` / `wl-paste` | `wmctrl` (XWayland) |
| **X11 (`linux-x11`)** | `scrot` | `xdotool` | `xclip` | `wmctrl` |

## Linux-Only Commands & Capabilities

```bash
# Native Omarchy desktop bridge (Hyprland / omarchy-automation `oa`)
vayu commands [--group G]               # List native Omarchy CLI routes
vayu run "<route>" -- <args>            # Invoke exact Omarchy route
vayu annotate <args...>                 # Wayscriber live screen annotations

# Window & workspace control (never invoke raw hyprctl)
vayu windows [--fields id,app] [--limit 50]
vayu workspace active | switch <target>
vayu window focus|close|move <id> [ws] [--follow]

# Multi-agent swarm orchestration (auto: herdr protocol 22 or tmux + git worktrees)
vayu swarm server [--ensure]
vayu swarm ls [--fields id,agent,status]
vayu swarm spawn <id> --task "<desc>" [--agent omp|codex|claude|opencode] [--repo .]
vayu swarm peek <id> [--lines 40] [--full]
vayu swarm send <id> "<text>"
vayu swarm keys <id> <Enter|C-c|Escape>
vayu swarm wait <id> [--timeout 60]
vayu swarm view <id> <name> [--clear] [title] [body]
vayu swarm stop <id> [--force]
vayu swarm link <from> <to>             # Pulse lightning arc on vayu-ui HUD

# Linux setup integrations
vayu setup --systemd --hypr
```

## Linux Perception & Voice Stack

- **Intel Iris Xe / CPU (preferred):** `vayu observe --deep --ascii` delegates to `oa-openvino` (`icon_detect_v3`, `omniparser_v2_icon`, `siglip2_icon`), falling back to `tesseract` / `rapidocr-uv` / `llama-mtmd-vlm`.
- **Voice:** `sherpa-onnx` primary (Kokoro-82M, Piper, Parakeet, Whisper int8), `silero-vad`, `openai-http` (Speaches/Phonon/LAN), `sarvam`, optional `whisper-cli` (`--provider whisper`). `hex` is removed.
- **Desktop Overlay HUD:** `vayu-ui` (Rune `wlr-layer-shell` on Wayland, override-redirect on X11). Controlled via `vayu hud status|listen|stop|show|hide|toggle`.
- **Agents:** `omp`, `codex`, `claude`, and `opencode` are all supported locally.

## Linux Shortcuts (Prefer Over Clicking)

- **Omarchy Launcher:** `vayu act combo super+x` (Spotlight — type app/command + `Enter`).
- **Browser:** `ctrl+t`, `ctrl+l`, `ctrl+w`, `ctrl+shift+t`, `ctrl+tab` / `ctrl+shift+tab`, `ctrl+r`, `ctrl+f`, `alt+left` / `alt+right`.
- **Windows:** `vayu window focus <id>`, `vayu workspace switch <n>`.

## Linux Gotchas

- `ydotool` needs `$XDG_RUNTIME_DIR/.ydotool_socket`; scroll uses `ydotool mousemove --wheel`.
- `vayu daemon start --tcp 127.0.0.1:7878` pairs with the Android bubble app over `adb reverse tcp:7878 tcp:7878`.
- Never use AT-SPI / accessibility APIs; rely on `observe` + grounded coordinates + shortcuts.
