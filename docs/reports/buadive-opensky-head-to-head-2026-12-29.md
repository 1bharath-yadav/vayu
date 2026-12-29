# BUADive & OpenSky Head-to-Head Parity, Benchmark & Verification Report

* **Date:** 2026-12-29
* **Base:** `7dd325c` (`main`, `vayu 0.5.10`)
* **References Audited (shallow-cloned to `/tmp`, cleaned after):**
  * **BUADive `4.0.0`** (`https://github.com/AliSharjeell/BUADive`)
  * **OpenSky `0.9.x`** (`https://github.com/saadkamal/opensky`)
* **Strategy & Plan:** [buadive-opensky-godmode-plan.md](../designs/buadive-opensky-godmode-plan.md)
* **Reusable Skill Created:** [~/.agents/skills/god-mode/SKILL.md](file:///home/archer/.agents/skills/god-mode/SKILL.md)

---

## 1. Head-to-Head Benchmark Comparison (Real Measurements)

| Metric / Capability | BUADive `4.0` (Docs) | OpenSky `0.9` (Docs) | Vayu `0.5.10` (Measured on This Laptop) | Notes |
| --- | ---: | ---: | ---: | --- |
| Window list / workspace read | `0 ms` (in-proc) | N/A | **`2.22 ms` / `2.03 ms`** p50 | Subprocess CLI; pure Hyprland `0.57.2` Lua IPC |
| Window focus / workspace switch | — | — | **`2.6–3.1 ms`** | Fixed Lua `hl.dsp.focus` + legacy fallback |
| Overlay draw / clear | separate thread | `7.7 ms` label p50 | **`2.04 ms` / `2.05 ms`** | Daemon Unix socket |
| Screen dHash (1920x1080 raw) | `96×54` `< 0.1 ms` compare | offscreen 60 fps | **`29.90 ms`** p50 (`25.75 ms` via MCP) | Capture + FNV/dHash (`grim-ppm`) |
| OCR ASCII grounding | `37–70 ms` (Win UIA only) | — | **`267.72 ms`** p50 | Pure Rust + Tesseract (`~10x` faster than old `2.63 s` baseline) |
| Safety check | consent gate | Guard | **`2.10 ms`** CLI / **`0.03 ms`** MCP | Zero shell interpolation; `rm -rf` -> `ask` |
| Built-in MCP stdio (`initialize` / `ping` / `tools/list` / `vayu_status`) | `buadive mcp` | None | **`1.20 / 0.01 / 0.07 / 0.21 ms`** | Zero new crates; 11 tools (Linux-gated `vayu_workspace_switch`) |
| Multi-stroke freehand / SVG draw | `draw_strokes` + `fit_paper` | None | **`2,361.6 ms`** (4-stroke house, 132 pts) | One-call `vayu act draw svg --svg ...` on live Excalidraw |
| Gemini Live setup + first tool | N/A | `0.83 s` setup + `1.31 s` act | **`1.25 s`** total (`1.23 s` Android) | Real WS handshake + `point_at` tool call |
| Warm agent turn | `2,108 ms` (OpenCode) / `2,475 ms` (Codex) | `3.47 s` median (Astra Fast) | **`1,821 ms`** warm daemon (`codex`) | Beats both published medians |
| Direction-verified scroll check | settle check only | 10/10 offscreen pixel verify | **`verify_scroll_shift`** unit-verified | 1D row-mean NCC + zero-shift guard rejects dimming/repeating/caret/wrong-dir |
| Zero-LLM hesitation stripping | `local.rs` fillers | `commands.js` shortcuts | **`strip_fillers`** + 16 universal shortcuts | Wired into `live_runner` + `should_skip_llm`; `switch workspace` stays Linux-only |

*Honest scope note:* BUADive's `37–70 ms` UIA numbers are Windows-only and OpenSky's `260.5 ms` scroll numbers are Apple M3 Max offscreen Electron numbers; Vayu's measurements above are real live Linux (`i5-13500H` + Hyprland `0.57.2`) CLI/MCP/desktop timings.

---

## 2. Features Shipped in This Pass

1. **`core/cursor_geom.rs`:** `parse_svg_path_subpaths` (`M/m, L/l, H/h, V/v, Q/q, C/c, Z/z`, max 20,000 points, finiteness overflow guard) + `fit_subpaths_to_bounds` (uniform aspect-preserving scale, `NaN`-safe) + `"freehand"` shape alias; `--svg` wired on `vayu act draw`.
2. **`perception/diff.rs` + `perception/lib.rs`:** `ScrollVerify` & `verify_scroll_shift` (top 12% / bottom 10% crop, checked dimensions, zero-shift `static_or_dimmed` check, `ncc >= 0.88`, `changed_fraction >= 0.15`, direction sign enforcement).
3. **`cli/reflex.rs` + `cli/live_runner.rs` + `cli/live_ollama_audio.rs`:** `strip_fillers` ASR hesitation removal + `ScrollDx` & `KeyCombo` universal shortcuts (tab/zoom/edit/scroll), all safety-gated and executed live with zero LLM calls (`switch workspace` remains explicit-Linux-only).
4. **`cli/mcp.rs` + `cli/cli_args.rs` + `cli/main.rs` + `cli/cli_cmd_ops.rs`:** zero-dependency stdio JSON-RPC 2.0 `vayu mcp` server (`2025-03-26`), safety-gated tool dispatch, platform-gated `vayu_workspace_switch` with `is_safe_workspace_token` injection protection.
5. **Fresh-context Goldfish review (`GoldfishGodModeReview`):** caught 1 `[P1]` (`vayu_workspace_switch` token validation) and 5 `[P2]`s (zero-shift scroll guard, checked `width*height`, SVG relative coordinate overflow, `NaN` bounds guard, wiring `ScrollDx`/`KeyCombo` into `live_runner` & `should_skip_llm`) — **all 6 fixed and re-verified**.

---

## 3. Final Verification & Visual Checks

* **Workspace `--no-default-features`:** **213 passed, 0 failed, 1 ignored**
* **`vayu-cli --features live-ws`:** **100 passed, 0 failed, 2 ignored**
* **Cross-platform `cargo check` (`x86_64-pc-windows-gnu` & `aarch64-linux-android`):** **0 errors** (3 pre-existing non-`live-ws` `dead_code` warnings in `cli/reflex.rs`)
* **Live MCP injection guard:** `vayu_workspace_switch("1; evil()")` -> `isError: true`
* **Live Excalidraw multi-stroke SVG house:** `exit=0`, `2,361.6 ms`, `4 strokes`, `132 points` (walls + roof + door + window visually verified in screenshot)
* **Cleanup:** `/tmp/buadive`, `/tmp/opensky`, and `/tmp/vayu-svg-house.png` removed.
