---
name: vayu
description: Cross-platform desktop automation, window/workspace control, screen observation, safety-gated input, multi-agent swarm orchestration, and floating HUD daemon via the `vayu` AXI CLI.
---

# Vayu CLI (AXI)

Run `vayu` with no arguments for a compact live dashboard (`bin`, `platform`, `daemon`, `windows`, `swarm`, `voice`, and next-step hints).

## Common Commands

```bash
vayu                                    # Compact live home dashboard
vayu windows [--fields id,app,title]    # List open windows
vayu workspace active                   # Active workspace name
vayu workspace switch <target>          # Switch workspace
vayu window focus|close|move <id> [ws]  # Manage windows
vayu observe [--target screen|window:<id>] [--cell A1..H8] [--dhash] [--ascii] [--deep] [--raw] [--save out.png]
vayu act click <x> <y> [--button left|right|middle] [--yes]
vayu act combo <ctrl+l|super+x> [--yes] # Safety-gated key combo
vayu swarm server                       # Active backend (auto: herdr or tmux)
vayu swarm ls [--fields id,agent,status]
vayu swarm spawn <id> --task "<desc>" [--agent omp] [--repo .]
vayu swarm peek <id> [--lines 40] [--full]
vayu swarm send <id> "<text>"
vayu swarm keys <id> <Enter|C-c|Escape>
vayu swarm wait <id> [--timeout 60]
vayu swarm stop <id> [--force]
vayu swarm link <from> <to>             # Pulse HUD lightning animation
vayu voice status                       # Probe hex/sarvam/phonon & models
vayu voice filter "<text>"              # Indic/Unicode-safe TTS hygiene
vayu safety rules | check --app X --cmd Y
vayu config path | show | init [--force] # Full config.toml (oa-compatible)
vayu warm                               # Warm-pool policy & readiness
vayu stream                             # Ring-buffer stream settings
vayu audit [--limit 20]                 # Recent gated actions
vayu daemon start [--tcp 127.0.0.1:7878] | stop | status
vayu hud status | listen | stop | show | hide | toggle
vayu setup hooks                        # Install Claude/Codex/OpenCode hooks
```

## Contract

- Default stdout is compact **TOON**; pass `--json` for machine JSON.
- Exit codes: `0` success (including idempotent no-ops), `1` runtime error, `2` usage/flag error.
- Desktop TCP (`--tcp`) is strictly restricted to allowlisted bubble methods (`state`, `swarm`, `listen`, `stop`, `hide`, `show`, `ping`).
