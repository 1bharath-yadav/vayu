# Vayu Artifact Style Guide

Use this guide when creating any new non-builtin artifact under `artifacts/<id>/`.

## Visual Design (Catppuccin Mocha)
- **Palette:**
  - Base `#1e1e2e` · Mantle `#181825` · Crust `#11111b`
  - Surface0 `#313244` · Surface1 `#45475a` · Surface2 `#585b70`
  - Text `#cdd6f4` · Subtext1 `#bac2de` · Subtext0 `#a6adc8` · Overlay0 `#6c7086`
  - Accents: Mauve `#cba6f7` (primary) · Blue `#89b4fa` · Sapphire `#74c7ec` · Teal `#94e2d5` · Green `#a6e3a1` (on/live) · Peach `#fab387` (warn/offline) · Yellow `#f9e2af` (PIN/highlight) · Red `#f38ba8` (off/revoke/error)
- **Icons:** Crisp inline Lucide-style SVGs (`16–20px`, `stroke-width: 1.9`, rounded caps/joins, `currentColor`).
- **Layout:** Mobile-first, edge-to-edge (`html, body { width: 100%; max-width: 100%; overflow-x: hidden; }`), rounded `12–16px` cards, compact segmented tabs (icon + 1-word label), pill toggles & status badges, toast feedback.

## Copy & UX Rules
- **Zero unneeded descriptions.** No intro paragraphs, helper walls, or filler subtitles under every field.
- Use short, obvious labels (`Port`, `Heartbeat s`, `Auto-send`, `Save dir`, `Revoke`).
- Surface state directly via color-coded pills (`On` / `Off`, `Live 2ms` / `Offline` / `Key miss`).

## Features & Config
- Expose real, useful options for every feature (switches, selects, number inputs, paths) in a dedicated **Config** tab.
- When a background listener/daemon exists, always include an explicit **Daemon mode ON/OFF** toggle — one-shot actions must still work when daemon mode is off.
- For networked/device tools: support **multiple persistent connections** until manual revoke or key mismatch, strip secrets from UI responses, and offer `All` + per-device targeting.

## Bundle Contract
```text
artifacts/
  registry.json            # Add entry (id, name, description, category, platforms, tags, path, files)
  <id>/
    artifact.json          # Non-builtin manifest, parameterized argv[] only (no shell)
    ui.html                # Catppuccin Mocha UI calling window.vayu.invoke(...)
    <helper>.py            # Prefer stdlib-only / zero extra deps when feasible
```
- Keep `artifact.json <= 128 KB` and each asset `<= 512 KB`.
- Reference bundled scripts via `{artifact_dir}/<helper>.py`.
- Never bake optional/custom artifacts into `cli/artifact_builtins.rs`.
- Avoid `ThreadingHTTPServer`'s 5 s `getfqdn("0.0.0.0")` stall in Python servers (override `server_bind` via `socketserver.TCPServer.server_bind`).
