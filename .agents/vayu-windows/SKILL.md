---
name: vayu-windows
description: Windows-specific `vayu` capabilities — Win32 GDI capture, `SendInput` automation, window focus/close, DirectML/Vulkan adapters, unsupported Unix features, and PowerShell setup.
---

# Vayu — Windows Skill

Read root [`SKILL.md`](../../SKILL.md) first for cross-platform commands and contract. Load this skill when `platform` is `windows`.

## Backends

| Capability | Windows Implementation |
| --- | --- |
| **Capture (`capture_method: gdi`)** | Win32 `BitBlt` / `GetDIBits` |
| **Input (`vayu act`)** | Win32 `SendInput` (Unicode typing, mouse move/click/drag/wheel, `key_combo`) |
| **Windows (`vayu windows` / `window`)** | `EnumWindows`, `SetForegroundWindow`, `PostMessageW(WM_CLOSE)` |
| **Daemon RPC** | TCP only (`--tcp 127.0.0.1:7878`; no Unix socket) |

## What Works on Windows

```bash
vayu windows [--fields id,app] [--limit 50]
vayu window focus <id> | close <id>
vayu observe --ascii [--save out.png] [--dhash] [--cell A1..H8]
vayu act click|dblclick|drag|scroll|type|press|combo|run ...
vayu daemon start --tcp 127.0.0.1:7878 [--allow-prompt]
vayu ask "<prompt>" [--agent codex|claude|opencode|omp]
vayu voice status | filter "<text>" | stt [wav|--provider whisper|sarvam] | tts "<text>"
vayu safety rules | status | check
vayu audit [tail|compile]
vayu setup --claude --codex --opencode --models --check
```

## Not Available on Windows

- **Virtual desktop / workspace switching:** `vayu workspace switch` and `vayu window move` return `unsupported`.
- **Swarm orchestration:** `vayu swarm` (`herdr` / `tmux`) is Unix-only.
- **Linux `oa` bridge:** `vayu commands`, `vayu run`, `vayu annotate`, and `oa-openvino` do not exist on Windows.
- **Desktop Rune overlay:** `vayu-ui` is Linux-only (Windows overlay is planned).
- **`vayu act paste`:** Partial (use `vayu act type` or `ctrl+v` if clipboard is already populated).

## Windows Perception & Voice Stack

- **Perception (Hybrid AX + Vision):** First queries active top-level window via cached Win32 **UI Automation** (`ax-win-uia`), skipping screenshot/OCR on dense native apps. On sparse trees (Electron, Chromium, games) or unlabeled controls, captures GDI pixels and fuses OCR/VLM via asymmetric `IoMin`/`IoU` merge (`hybrid(ax-win-uia+tesseract-tsv)`). Pass `--no-ax` to force pure vision. Fallback OCR: `tesseract`, `rapidocr-uv` (DirectML/CPU), `llama-mtmd-vlm` (Vulkan/DirectML/CPU), `raw-grid`. No `oa-openvino`.
- **Voice:** `sherpa-onnx` primary, native `ollama` (`/api/show` + `/v1/audio/{transcriptions,speech}`), `silero-vad`, `moonshine`, `sarvam`, optional `whisper-cli`.

## Windows Shortcuts (Prefer Over Clicking)

- **Apps / Switching:** `alt+tab`, `win`, `ctrl+shift+esc` Task Manager.
- **Browser & Editing:** `ctrl+t`, `ctrl+l`, `ctrl+w`, `ctrl+shift+t`, `ctrl+r`, `ctrl+f`, `ctrl+a`, `ctrl+c`, `ctrl+v`, `ctrl+x`, `ctrl+z`, `ctrl+s`.

## Install / Update

```powershell
irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1 | iex
```
