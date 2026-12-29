# BUADive & OpenSky Competitive Parity, Speed & Accuracy Plan

* **Date:** 2026-12-29
* **Base Commit:** `7dd325c` (`main`, `vayu 0.5.10`)
* **References Inspected (shallow-cloned to `/tmp`, source-verified):**
  * **BUADive** (`https://github.com/AliSharjeell/BUADive`, `4.0.0`)
  * **OpenSky** (`https://github.com/saadkamal/opensky`, `0.9.x`)

---

## 1. Critique First (Source vs. Headlines)

* **BUADive `4.0.0`:** Dive 5 local-model stack (`DIVE5.md`) is roadmap, not shipped. Linux support embeds Python/PyGObject/GTK3/AT-SPI helpers (brittle under active venvs). Monolithic files (`harness.rs` 8,053 LOC, `companion.rs` 4,835 LOC, `executor.rs` 4,696 LOC).
* **OpenSky `0.9.x`:** Electron + Node.js desktop shell with strong evaluation rigor (`desktop-benchmarks.md`, `fast-voice.md`, `bench:scroll`), zero mobile/Android client, zero worktree swarm, zero HTML artifact server, and no spoken TTS output yet (text replies only).
* **Vayu `0.5.10` advantages already shipped:** Single pure-Rust binary (zero Python on Linux), Android/Termux + Windows + Linux parity, multi-agent git-worktree swarm, tokenized `:7881` HTTP+SSE artifact server, Gemini Live WS + OpenAI Realtime GA WS + Ollama VLM live + Sherpa/NeuTTS/Sarvam voice, and Hyprland `0.57.2` Lua IPC (`2.6–3.1 ms` window/workspace).

---

## 2. Benchmark Comparison Matrix (Target Clocks)

| Benchmark / Metric | BUADive `4.0` (Docs) | OpenSky `0.9` (Docs) | Vayu `0.5.10` Baseline | Goal / Action |
| --- | ---: | ---: | ---: | --- |
| Zero-LLM local route (`scroll` / `open` / `ws`) | `12 ms` wheel / `60 ms` folder / `507 ms` URL | `260.5 ms` voice→action (`266 ms` paint) | `2.6–3.1 ms` focus/ws, `1.8 ms` reflex | Expand hesitation stripping + tab/zoom/edit shortcuts (**< 1 ms** match) |
| Screen change / dHash detect | `96×54` Sobel `< 0.1 ms` compare | Offscreen 60 fps scroll pixel check | `35–39 ms` capture+dHash | Add pure-Rust **direction-verified scroll NCC** (`verify_scroll_shift`) `< 0.5 ms` |
| Direct canvas drawing (`rect` / `pen` / `bezier` / `handwrite` / `math`) | `draw_strokes` + `fit_paper` | None | All 10 shapes + `handwrite` + `math` (`1.29–1.41 s` live Excalidraw) | Add **SVG path (`d`) tessellation + uniform `fit_subpaths_to_bounds`** (multi-stroke single turn) |
| MCP server for external coding agents | `buadive mcp` (stdio + HTTP) | None | None | Add lightweight **`vayu mcp`** stdio JSON-RPC 2.0 server (`cli/mcp.rs`, zero new crates) |
| Gemini Live setup + first action | N/A | `0.83 s` setup / `1.31 s` after speech | **`1.25 s` total** handshake+tool (`1.23 s` Android) | Keep prefix-stable prompt & `turn_id` fencing |
| Warm CLI/agent turn | `2,108 ms` (OpenCode) / `2,475 ms` (Codex) | `3.47 s` median (Astra Fast desktop) | **`1,821 ms`** warm daemon `prompt` (`codex`) | **Already beats both!** |
| Safety / replay / scroll accuracy | D4.0–D4.6 checks | 10/10 scroll verify, 0 wrong actions | 10/10 live cases, 0 secret leaks | Add deterministic scroll-verify + hesitation + SVG + MCP unit/bench suites |

---

## 3. Ranked Implementation Slices (Minimal-LOC, Cross-Platform, Zero New Crates)

1. **`core/cursor_geom.rs` — Free-Drawing SVG Path Parser & `fit_subpaths_to_bounds`:**
   * Add `parse_svg_path_subpaths(d: &str) -> Result<Vec<Vec<(f64, f64)>>>` supporting `M/m, L/l, H/h, V/v, Q/q, C/c, Z/z` reusing existing `flatten_quad`/`flatten_cubic` and `chaikin_smooth`.
   * Add `fit_subpaths_to_bounds(subpaths, (l, t, r, b))` (uniform aspect-preserving scale so multi-stroke drawings stay aligned inside canvas bounds, matching BUADive `fit_paper`).
   * Wire `"svg"` / `"path"` / `"freehand"` into `build_shape_subpaths` & `vayu act draw` (`--svg` or `--points`).
2. **`cli/reflex.rs` — ASR Hesitation Stripping & Universal Tab/Zoom/Edit Shortcuts:**
   * Strip leading filler words (`uh`, `um`, `er`, `hey`, `okay`, `ok`, `please`, `just`, `actually`, `can you`, `could you`, `would you`, `wait`) in `< 5 µs`.
   * Add `ScrollDx { dx }`, `KeyCombo { mods, key }` variants (or universal shortcut intents: `next tab`, `prev tab`, `new tab`, `close tab`, `zoom in`, `zoom out`, `reload`, `undo`, `redo`, `save`, `copy`, `paste`, `double click`, `bold`) — strictly cross-platform; `switch workspace` remains explicit-Linux-only!
3. **`perception/diff.rs` — Direction-Verified Scroll Detection (`verify_scroll_shift`):**
   * Crop top 12% and bottom 10% (ignore sticky headers/tab bars/carets).
   * Compute 1D row-mean luma projections on `prev` vs `next`, search vertical shifts `Δy` maximizing normalized cross-correlation (NCC).
   * Confirm scroll only if `ncc >= 0.88`, `|Δy| >= min_shift`, sign matches `expected_dir`, and inner changed-tile fraction exceeds threshold (rejects uniform pages, dimming, blinking carets, and opposite-direction scrolls — matching OpenSky `bench:scroll` rigor!).
4. **`cli/mcp.rs` — Built-in `vayu mcp` Stdio JSON-RPC 2.0 Server:**
   * Zero new Cargo crates: pure `std::io::BufRead` + `serde_json`.
   * Implements `initialize` (`2025-03-26`), `ping`, `tools/list`, `tools/call` wrapping Vayu's existing safety-gated commands (`vayu_status`, `vayu_windows`, `vayu_observe`, `vayu_act_click_text`, `vayu_act_combo`, `vayu_act_paste`, `vayu_act_draw`, `vayu_draw_overlay`, `vayu_safety_check`, `vayu_stop`, and platform-gated `vayu_workspace_switch` on Linux only!).
5. **Head-to-Head Benchmark Script & Report (`benchmarks/` + `docs/reports/`):**
   * Benchmark micro-latency of reflex routing (incl. hesitation stripping), SVG path + `fit_subpaths_to_bounds` generation, `verify_scroll_shift` (true/false positive matrix matching OpenSky `bench:scroll`), `vayu mcp` stdio round-trip (`initialize` + `tools/list` + `tools/call`), and live `vayu` window/focus/workspace/overlay/paste/dHash/OCR/Excalidraw freehand draw.
   * Run full unit tests, Windows/Android cross-checks, Goldfish review, rebuild & install `~/.local/bin/vayu`, clean `/tmp/buadive` & `/tmp/opensky`, commit on `main`.
