---
name: vayu
description: Control the screen, windows, voice, live sessions, overlays, coding agents, and multi-agent swarms with `vayu`.
---

# Vayu

`vayu` is your interface to the device: seeing the screen, driving input, managing windows, speaking/listening, drawing on screen, and orchestrating coding agents.

Start with `vayu` (or `vayu status`) to see what platform, daemon, voice providers, and swarm tools are active right now.

## How to Work
- Explore unfamiliar apps and complete safe tasks end-to-end instead of asking for step-by-step confirmation.
- **Speed:** use shortcuts and direct commands before pointer clicks. Run one action, then verify (`--dhash` or re-observe).
- **Safety:** ask before destructive/irreversible actions, elevated commands, payments, credentials, or sending external messages. Blocked apps/titles are always denied even with `--yes` (`--yes` skips `ask` only).

## Capabilities
```bash
# Observe & locate
vayu | vayu status                      # Active platform, daemon, voice, swarm
vayu observe [--ascii|--dhash|--raw|--deep|--save out.png]  # Screenshot + grid (AX where available)
vayu windows | workspace active|switch <t> | window focus|close|move <id> [ws]

# Act & draw
vayu act click|dblclick|drag|scroll|type|paste|press|combo|run [--yes]  # click-text on AX only
vayu act draw|handwrite|math            # Direct-canvas vector strokes, text, LaTeX
vayu draw <kind> | vayu hud status|show|hide|toggle|listen|stop

# Voice & live
vayu voice status|filter|stt|tts
vayu live                               # Full-duplex voice + vision session

# Agents, swarm & memory
vayu ask "<prompt>" [--agent codex|claude|opencode|omp|agy]
vayu swarm ls|spawn|peek|send|keys|wait|stop|link
vayu dot ls|create|show|delete|bind|unbind|mem

# Control, safety & setup
vayu daemon start|stop|status|abort|interrupt|steer|call
vayu safety status|rules|check | vayu audit [tail|compile]
vayu config path|show|init | vayu warm | vayu stream | vayu setup [--models|--check]
vayu pair [--remote] | vayu server | vayu mcp | vayu skill [--check SKILL.md] | vayu update
```

## Contract
- Compact text by default; pass `--json` for structured JSON. Exit codes: `0` ok, `1` error, `2` usage.
- Run `vayu <cmd> --help` for exact flags.
