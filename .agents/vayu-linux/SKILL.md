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
# Window & workspace control (standalone, never invoke raw hyprctl)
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

# Packaged systemd user daemon (AUR / .deb)
systemctl --user enable --now vayu.service

# Manual setup integrations (non-packaged installs)
vayu setup --systemd --hypr
```

## Linux Perception & Voice Stack

- **Standalone perception:** `grim -t ppm -o <focused_output>` raw `Rgb8` (`grim -l 0` PNG fallback), returning `CapturedFrame` (`physical_size`, `logical_size` scaled + `transform`-swapped, `origin`, `scale_factor`) via shared `CaptureCoordinator` (`suspend_overlay` / `resume_overlay` on Wayland). OCR/VLM: `tesseract` (`OMP_THREAD_LIMIT=1`), `rapidocr-uv`, and `llama-mtmd-vlm` (`--deep`). `vayu` does not delegate to external `oa`.
- **Voice:** `sherpa-onnx` primary (Kokoro-82M 54 voices, Piper/VITS, Parakeet, Whisper int8), native `ollama` (`/api/show` capability + live voices, `/v1/audio/{transcriptions,speech}`), `silero-vad`, `sarvam`, optional `whisper-cli` (`--provider whisper`). `hex` is removed.
- **Inference Artifacts:** Configure runtime flags, voices, presets, and model imports (`.tar.bz2`/`.onnx`, `.gguf`/`safetensors`/`Modelfile`, GGML `.bin`) in `sherpa-onnx-studio`, `ollama-studio`, or `whisper-cpp-studio`.
- **Desktop App & Overlay HUD:** `vayu-ui` (single-process Rune desktop app + close-to-tray Chakra indicator + edge-hugging draggable `wlr-layer-shell` HUD with adaptive pill placement + `System`/`Black`/`White` themes). Controlled via `vayu hud status|listen|stop|show|hide|toggle`.
- **Agents:** `omp`, `codex`, `claude`, and `opencode` are all supported locally.

## Linux Shortcuts (Prefer Over Clicking)

- **Omarchy Launcher:** `vayu act combo super+x` (Spotlight — type app/command + `Enter`).
- **Browser:** `ctrl+t`, `ctrl+l`, `ctrl+w`, `ctrl+shift+t`, `ctrl+tab` / `ctrl+shift+tab`, `ctrl+r`, `ctrl+f`, `alt+left` / `alt+right`.
- **Windows:** `vayu window focus <id>`, `vayu workspace switch <n>`.

## Hyprland 0.57.2 Layer Rules (`vayu setup --hypr`)

Verified against Hyprland `0.57.2` Lua config (`hl.layer_rule`, zero `hyprctl configerrors`). Do **not** set `no_screen_share = true` — it draws a black rectangle in `grim` captures. Capture hiding uses `SuspendOverlay` → `overlay_suspended` (`80 ms` fail-open) → `ResumeOverlay`.

```lua
hl.layer_rule({
    name = "vayu-hud-overlay",
    match = { namespace = "^Vayu HUD$" },
    no_anim = true,
    blur = false,
})
hl.layer_rule({
    name = "vayu-annotate-overlay",
    match = { namespace = "^vayu-annotate$" },
    no_anim = true,
    blur = false,
})
```

## Linux Gotchas

- `ydotool` needs `$XDG_RUNTIME_DIR/.ydotool_socket`; scroll uses `ydotool mousemove --wheel`.
- `vayu daemon start --tcp 127.0.0.1:7878` pairs with the Android bubble app over `adb reverse tcp:7878 tcp:7878`.
- Never use AT-SPI / accessibility APIs; rely on `observe` + grounded coordinates + shortcuts.
