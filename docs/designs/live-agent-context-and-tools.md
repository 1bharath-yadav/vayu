# Live Agent Context Engineering & Cross-Platform Tool Design

* **Status:** Draft (pending review before implementation)
* **Date:** 2026-12-28
* **Scope:** `vayu-live` / `cli/live_runner.rs` / `cli/live_tools.rs` / `cli/skills.rs` / `platform/`

---

## 1. Live Verification: `draw_annotation` Works
Verified live on `eDP-1` (`1920x1080`, `scale = 1.25`) against `vayu.service` + `vayu-ui`:
- RPC `draw` (`box`, `[250, 250, 300, 200]`, `"VAYU DRAW WORKS"`, `#ff6b35`, `ttl_ms: 6000`) returned `ok: true, active_count: 1`.
- Subscriber received exact wire event: `{"t":"draw_overlay","id":"wire1","kind":"box",...}`.
- Screenshot confirmed crisp translucent orange box + pill label floating on top of the active terminal.

---

## 2. Why Live Agent Said *"I can't go to Chrome"*
Three concrete gaps (verified in source):
1. **Missing action primitives in `cli/live_tools.rs`:** only 11 tools exist (`point_at`, `draw_annotation`, `clear_overlay`, `inspect_screen`, `zoom_region`, `click_text`, `click`, `type_text`, `press_key`, `scroll`, `delegate_task`). There is **no** `open_app`, `focus_window`, `list_windows`, `switch_workspace`, `open_url`, or `run_command`.
2. **Missing platform context in `cli/live_runner.rs`:** the Gemini Live `system_instruction` is a static 1-paragraph mouse/grid string — it never receives OS/platform (`linux-hyprland` / `windows` / `android`), running window titles, installed skill rules, keyboard shortcut hints, or active Dot instructions.
3. **Missing platform skill file locally:** `~/.agents/vayu-linux/SKILL.md` is not installed on this host, so regular CLI agents (`omp`/`codex`/`agy`) only receive the 1-line `vayu-linux-core` summary instead of the full command/shortcut playbook.

---

## 3. Lessons Adopted from `omarchy-automation/SKILL.md`
1. **Fast native routes before pixels:** focus/launch apps directly (`omarchy hyprland focus app <app>`, `Super+x` launcher on Omarchy; `am start`/`monkey` on Android; `Start-Process`/Win32 focus on Windows) instead of hunting desktop icons.
2. **Keyboard shortcuts before GUI clicks:** inject a compact universal table (`Ctrl+t`, `Ctrl+l`, `Ctrl+w`, `Ctrl+r`, `Ctrl+f`, `Ctrl+c/v/z/s`, `Alt+Tab`, `Super+x` on Linux, `home/back/recents` on Android).
3. **Tiny token budget + progressive disclosure:** keep the always-on Live prompt `< ~350 tokens`; expose deterministic high-leverage tools instead of dumping giant CLI manuals into the WebSocket setup message.
4. **Autonomous execution, gate only risky ops:** explore and execute benign actions (open app, switch workspace, open URL, read-only shell checks) immediately; gate destructive shell/input actions through `SafetyPolicy` + HUD `confirm_reply`.

---

## 4. Proposed 3-Layer Cross-Platform Context Architecture

### Layer A — Static Core (always injected, ~180 tokens)
Built programmatically by `cli/live_context.rs::build_live_system_prompt(cfg, platform, windows)`:
- **Identity & speed rule:** concise spoken replies; act directly via tools; never say "I can't" without trying the matching tool first.
- **Platform + capabilities line:** e.g. `platform: linux-hyprland | tools: open_app, focus_window, list_windows, switch_workspace, open_url, run_command, click_text, zoom_region, draw_annotation, delegate_task`.
- **Action priority ladder:** `focus_window` / `open_app` / `open_url` → `press_key` shortcuts → `click_text(label)` → `zoom_region` + `click(box)` → `delegate_task` (for multi-step coding/file edits).
- **Compact shortcut cheat-sheet** (platform-specific, ~5 lines).

### Layer B — Live Dynamic Snapshot (injected at Live start, refreshed on `focus_window`/`list_windows`, ~120 tokens)
- Active window + top 8 open window titles/classes (`backend.list_windows()`).
- Current workspace/display logical size (`eDP-1 1536x864 @1.25`).
- Active Dot name + short instruction line (e.g. `firstmate`).
- Top 3 enabled primary skills' 1-line rules from `cli/skills.rs` (zero duplicate prose).

### Layer C — On-Demand Deep Context (never bloated into boot)
- Full platform `SKILL.md` (`~/.agents/skills/vayu-{linux,windows,android}/SKILL.md`) auto-installed by `ops/install-*.sh` and read only by deep delegated agents (`omp`/`codex`/`claude`/`agy`).
- Artifact/tool manifests and Dot memory loaded only when relevant via `cli/skills.rs` & `cli/dot_memory.rs`.

---

## 5. New Cross-Platform Tools for Live Agent (`platform/` + `cli/live_tools.rs`)

Add 2 methods to `PlatformBackend` (`platform/lib.rs`) + expose 6 lean tools in `cli/live_tools.rs`:

| Tool | Tier | What It Does | Linux | Windows | Android |
| --- | --- | --- | --- | --- | --- |
| `open_app(name)` | `AutoAllow` | Focus if running, else launch by fuzzy app name | `hyprctl`/`omarchy` focus or `gtk-launch`/PATH | Win32 focus or `Start-Process` | `pm list` fuzzy + `monkey`/`am start` |
| `open_url(url)` | `AutoAllow` | Open URL in default browser (validates `http(s)://`) | `xdg-open` | `cmd /C start` | `am start -a VIEW` |
| `list_windows()` | `AutoAllow` | Compact list of open windows + workspaces | `backend.list_windows()` | `backend.list_windows()` | current foreground app |
| `focus_window(id_or_title)` | `AutoAllow` | Fuzzy-match title/class/id and focus | `backend.focus_window()` | `backend.focus_window()` | `am start` |
| `switch_workspace(target)` | `AutoAllow` | Switch workspace/desktop (`1..9`, name) | `backend.switch_workspace()` | virtual desktop shortcut fallback | `Unsupported` |
| `run_command(cmd, cwd?, timeout_sec?)` | **`SafetyGated`** | Run shell command with stdout/stderr capped at `2000` chars & `15 s` default timeout | `sh -c` | `powershell -NoProfile -Command` | `sh -c` (Termux) |

**Safety rules for `run_command`:**
- **Auto-allow read-only allowlist (fast zero-popup):** simple queries like `ls`, `pwd`, `whoami`, `date`, `uname`, `cat`, `rg`, `git status/log/diff`, `vayu status/windows` (only when free of `; | && > < $()` command chaining).
- **HUD confirm required (`SafetyPolicy`):** everything else (mutations, installs, redirects, network writes, chained commands).
- **Hard deny:** `rm -rf /`, disk formatters, credential exfil patterns, and existing `gate.deny_apps`.
- **No silent hang:** strict `15 s` timeout, stdout+stderr truncated to `2000` chars, return `{ ok, exit_code, stdout, stderr, truncated }`.

---

## 6. Minimal Implementation Order
1. **`platform/{lib,linux,windows,android}.rs`:** add `open_app(&self, name: &str)` and `open_url(&self, url: &str)` with unit tests for fuzzy matching and URL scheme validation.
2. **`cli/live_context.rs`:** new small module (<150 lines) assembling Layer A + Layer B from `PlatformBackend`, `skills.rs`, and `dots.rs` (`< 350 tokens`).
3. **`cli/live_tools.rs`:** register the 6 new tools, wire `run_command` through `SafetyPolicy` + `request_confirmation` + read-only fast path, and keep `delegate_task` for long coding jobs.
4. **`cli/live_runner.rs`:** pass `build_live_system_prompt(...)` into `GeminiLiveSession::connect(...)`.
5. **Install platform skills:** update `ops/install-linux.sh` (and copy locally to `~/.agents/skills/vayu-linux/SKILL.md`) so CLI agents get the full platform manual too.
6. **Verify:** unit tests for `open_url` validation, `run_command` read-only classifier + timeout/truncation, and live voice smoke test: *"go to Chrome"*, *"open workspace 2"*, *"run git status"*.

---

## 7. Cursor Intelligence Parity (Zero Wayscriber)

Audit of `omarchy-automation/scripts/` (`annotate_geom.py`, `act_draw.py`, `input_exec.py`, `focus_guard.py`, `run_engine.py`, `safety.py`) shows **all** cursor intelligence can run directly in pure Rust across Linux, Windows, and Android with **no Wayscriber dependency**:

| Capability | `omarchy-automation` Source | Vayu Today | Target Module (Rust) |
| --- | --- | --- | --- |
| **Minimum Jerk 5th-order trajectory** (`10τ³−15τ⁴+6τ⁵`, corner-split deceleration, subtle Gaussian jitter, `fast`/`balanced`/`deliberate` speeds) | `annotate_geom.py::sample_minimum_jerk` + `input_exec.py::_travel_to` | Raw instant jump/drag | `core/cursor_geom.rs` + `platform/` |
| **Direct-canvas vector shapes** (`circle`, `ellipse`, `rect`/`box`, `line`, `arrow`, `poly`, `polyline`/`pen`, `bezier` quad/cubic, `arc`, SVG `path` w/ adaptive De Casteljau + Chaikin smoothing + aspect-fit) | `act_draw.py::build_draw_subpaths` + `annotate_geom.py` | Only HUD overlay (`vayu draw`), no pointer-driven canvas drawing | `core/cursor_geom.rs` + `vayu act draw` |
| **Multi-click & smart paste** (`click_multi` 2×/3×, `needs_clipboard_paste` for multiline/whitespace edges/`=` formulas, clipboard snapshot/restore) | `input_exec.py::click_multi`, `needs_clipboard_paste`, `_paste_text` | Basic `click`, `dblclick`, `type`, `paste` | `cli/cli_cmd_ops.rs` + `platform/` |
| **4-stage focus-guarded typing** (pre-click ROI snapshot → click + settle → pixel-delta focus check → OCR readback match) | `focus_guard.py::run_guarded_type` | None | `perception/` + `cli/act_guard.rs` |
| **Focus drift & 3× zero-change `circuit_breaker`** | `daemon.py::_check_focus_drift`, `run_engine.py` | None | `cli/extras.rs` batch runner |
| **Synchronized batch steps** (`wait_text`, `wait_change`, `until_stable`, `--observe`, `--expect-change`, `--restore-focus`, `remaining_steps` on stop) | `run_engine.py` | Basic `click/drag/type/sleep` batch | `cli/extras.rs` |
| **Per-app speed & privacy rules** (`action_speed`, `deny_apps`, `deny_titles`) | `safety.py` | `SafetyPolicy` gate exists; per-app speed missing | `core/safety.rs` + `core/config.rs` |
| **Direct-canvas `handwrite` & `math` strokes** (stroke-font text + LaTeX math on canvas without Wayscriber) | `annotate_handwrite.py`, `annotate_math.py` | None | Optional follow-up (`cli/act_strokes.rs`) |

**Note on `vayu draw` vs `vayu act draw`:**
- `vayu draw` (existing Rune `vayu-annotate` overlay) = **visual callout/pointing** on top of apps (`AutoAllow`, click-through).
- `vayu act draw` (new, pure Rust, zero Wayscriber) = **real pointer/pen strokes** on a drawing canvas (Excalidraw, Figma, Paint, GIMP, whiteboard).
- Keep Wayscriber out completely; on Linux use `ydotool` socket (`YDOTOOL_SOCKET`) / `wtype`, on Windows Win32 `SendInput`, on Android `adb input swipe`/`motionevent` (`drag`/polylines).
