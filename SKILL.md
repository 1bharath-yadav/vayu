---
name: vayu
description: Cross-platform desktop automation, window/workspace control, grounded OCR & OpenVINO observation, safety-gated input, batch macros, multi-agent swarm orchestration, voice STT/TTS, and floating HUD daemon via the `vayu` AXI CLI.
---

# Vayu CLI (AXI)

Run `vayu` with no arguments for a compact live dashboard (`bin`, `platform`, `daemon`, `windows`, `swarm`, `voice`, and next-step hints).

## Autonomous Exploration (Unfamiliar Apps)

When a task involves an unfamiliar app, dialog, or workflow, **explore and complete it end-to-end instead of stopping to ask "can I do X next?"**:
1. Run `vayu observe --ascii` (or `--deep --ascii` / `--raw --save`) and `vayu commands` to map the current screen.
2. Check which inference/perception adapters exist (`vayu setup --models`) and use the platform's own stack — never assume OpenVINO exists on Android or Windows.
3. Try keyboard shortcuts first, then click/type/scroll using grounded element coordinates; verify state changes after each step (`--dhash`, `--wait-text`, or re-observe).
4. Stop and ask the user **only** for destructive/irreversible actions, missing credentials/payments, or explicit safety-gate prompts.

## Platform-Aware Inference & Adapters

- **Linux (Intel Iris Xe / CPU):** `oa-openvino` (`--deep`), `rapidocr-uv`, `tesseract`, `llama-mtmd-vlm`.
- **Windows:** `rapidocr-uv` (DirectML/CPU), `tesseract`, `llama-mtmd-vlm` (Vulkan/DirectML/CPU).
- **Android / Termux:** `MediaProjection` (`127.0.0.1:7879`) or Shizuku `rish`, `tesseract`, and `llama.cpp` GGUF VLM (`llama-mtmd-cli` + `mmproj*.gguf`, Vulkan/OpenCL/NEON). No OpenVINO on Android.

## Keyboard Shortcuts First

Prefer `vayu act combo <chord>` / `vayu act press <key>` over GUI observation and clicking wherever a standard shortcut applies:
- **Browser:** `ctrl+t` new tab, `ctrl+l` address bar, `ctrl+w` close tab, `ctrl+shift+t` reopen tab, `ctrl+tab` / `ctrl+shift+tab` switch tab, `ctrl+r` reload, `ctrl+f` find, `alt+left` / `alt+right` back/forward.
- **Editing & General:** `ctrl+a` select all, `ctrl+c` / `ctrl+v` / `ctrl+x` copy/paste/cut, `ctrl+z` / `ctrl+shift+z` undo/redo, `ctrl+s` save, `Enter` confirm, `Escape` cancel/dismiss.
- **Desktop:** `super+x` Spotlight launcher, `vayu window focus <id>` focus window, `vayu workspace switch <n>` switch workspace.

## Common Commands

```bash
vayu                                    # Compact live home dashboard
vayu commands [--group G]               # Discover Omarchy routes (via oa)
vayu run "<route>" -- <args>            # Run native Omarchy route (via oa)
vayu windows [--fields id,app] [--limit 50]
vayu workspace active | switch <target>
vayu window focus|close|move <id> [ws] [--follow]
vayu observe [--target screen|window:<id>] [--cell A1..H8] [--region A1:C4] [--find text] [--dhash] [--ascii] [--deep] [--wait-text T] [--raw] [--save out.png] [--fields id,label,cell] [--limit 60]
vayu act click|dblclick <x> <y> [--button left|right|middle] [--yes]
vayu act paste "<text>" [--yes]         # Clipboard save/restore + Ctrl+v
vayu act combo <ctrl+l|super+x> [--yes] # Safety-gated key combo
vayu act run --file macro.json          # Batch normalized JSON actions
vayu annotate <args...>                 # Wayscriber overlay (via oa)
vayu swarm server [--ensure]            # Active backend (auto: herdr or tmux)
vayu swarm ls [--fields id,agent,status]
vayu swarm spawn <id> --task "<desc>" [--agent omp] [--repo .]
vayu swarm peek <id> [--lines 40] [--full]
vayu swarm send <id> "<text>"
vayu swarm keys <id> <Enter|C-c|Escape>
vayu swarm wait <id> [--timeout 60]
vayu swarm view <id> <name> [--clear] [title] [body]
vayu swarm stop <id> [--force]
vayu swarm link <from> <to>             # Pulse HUD lightning animation
vayu voice status | filter "<text>" | stt [wav|--termux|--provider whisper|sarvam] | tts "<text>" [--out out.wav|--termux]
vayu safety rules | status | check --app X --cmd Y
vayu config path | show | init [--force]
vayu warm                               # Warm-pool policy & readiness
vayu stream [status|timeline|strip]     # Ring-buffer stream settings / oa bridge
vayu audit [tail|compile] [--limit 20]  # Audit log & macro compiler
vayu daemon start [--tcp 127.0.0.1:7878] [--allow-prompt] | stop | status | abort | interrupt | steer "<note>"
vayu ask "<prompt>" [--agent codex|omp|claude|opencode] [--timeout 120]
vayu hud status | listen | stop | show | hide | toggle
vayu setup [--claude] [--codex] [--opencode] [--systemd] [--hypr] [--models] [--check]
```

## Contract

- Default stdout is compact **TOON**; pass `--json` for machine JSON.
- Exit codes: `0` success (including idempotent no-ops), `1` runtime error, `2` usage/flag error.
- Desktop TCP (`--tcp`) is strictly restricted to allowlisted bubble methods (`state`, `swarm`, `listen`, `stop`, `hide`, `show`, `ping`).
