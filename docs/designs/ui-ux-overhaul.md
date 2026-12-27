# UI/UX Overhaul, Icon Parity & Backend Wiring (Rune Desktop + Android)

* **Author:** 1bharath-yadav
* **Status:** Draft — Pending architecture choice and plan approval
* **Date:** 2026-12-27

--------------------------------------------------------------------------------

## Overview

Vayu ships a native desktop client (`ui/`, built on `anomalyco/rune`) and an Android companion app (`mobile/src/dev/vayu/bubble/`). Both clients work functionally, but visual inspection across 11 rendered desktop screenshots (`/tmp/audit-*.png`), the Android source tree, and the 3 reference screenshots reveals three systemic gaps:

1. **Nested bordered boxes and inconsistent page geometry** in `vayu-ui`: every section, row, input, badge, and chip wraps itself in a `1 px` rounded border, producing 3 to 4 concentric borders, uneven padding (`18 px` vs `24 px`), no max-width content rail, and inconsistent button/toggle styles across Settings pages.
2. **Missing and mismatched icons** on both platforms: `ui/settings_view.rs` renders zero leading icons on any Settings row; `ui/theme.rs` draws `IC_PLUGINS` as a star while Android draws a plug; Android `NavIcons.kt` is missing the `"live"` icon called by `SettingsTabsView.kt:483` (rendering an empty box) and uses raw Unicode characters (`⚙`, `✕`, `✎`, `◫`, `＋`) inside `SidebarViews.kt`.
3. **Unwired existing RPCs and missing desktop controls**: `cli/daemon.rs` already implements `search_sessions`, `update_project`, `artifact_storage`, `clean_artifact_storage`, `list_jobs`, `abort`, `interrupt`, `steer`, `safety_status`, `windows`, and `reset_session`, none of which `ui/rpc.rs` exposes. Several controls shown in the reference Settings layout (sliding switches, Settings search, About/diagnostics, autostart toggle, readiness checklist, confirmation on destructive deletes, and keyboard-driven quick jump) are also absent.

This draft documents the audited defects, evaluates adopting `anomaly-rune-ui` versus porting its patterns directly into `vayu-ui`, and lays out a concrete, file-by-file plan across Rune desktop, the daemon RPC surface, and Android.

## The Problem (Verified Audit Findings)

### 1. Borders, Layout Asymmetry & Chrome (`ui/`)

| Page / File | Observed Defect (from `/tmp/audit-*.png` & source) | Reference Expectation |
| :--- | :--- | :--- |
| Sidebar (`ui/sidebar.rs`) | Wraps all four edges in `.border(1.0, border())`, producing a double seam next to main content. Pinned chats sit mixed into `RECENTS`, colliding with a green memory dot and truncating titles to 16 chars. `×` deletes immediately with no confirmation. | Single flush dividing hairline on the right edge only. Separate `Pinned` and `Recents` groups. Confirmed delete. |
| Chat empty state (`ui/chat_view.rs`) | Composer is pinned to the bottom edge far below the centered orb/greeting. No project selector, active model/effort indicator, or safety-mode indicator beside the composer. | Composer centered directly beneath the greeting, with subtle `Project`, `Agent / Model / Effort`, and `Safety Mode` selectors directly below it. |
| Settings shell (`ui/settings_view.rs`) | Full-page swap hides main navigation and stacks `sub_row()` cards with `radius(14)` + `1 px border` + bordered `pill_badge` chips inside. Zero leading icons. `Theme` stacks chips left-aligned under the subtitle; `Overlay HUD` puts an orange ghost button on the right. Clips `Overlay HUD` at `820 px` height with no scroll indicator. | Two-pane Settings layout (modal or split shell): left icon-labeled nav sidebar with Search input, grouped dividers, and bottom `API keys ↗` link; right pane with a centered single-column max-width rail (`~680–720 px`), flat borderless rows, and `1 px` bottom hairlines only. |
| Voice & Audio (`ui/settings_voice.rs`) | Redundant top card repeats `"Voice & Audio"` directly under the page heading. Mixes engine chip groups, bordered sub-cards, and `Configure →` pills inside outer bordered cards. `AUDIO DENOISE` and test buttons fall below `820 px`. | One clean page header with right-aligned action, flat grouped rows separated by hairlines, right-aligned pickers/buttons. |
| Live Providers (`ui/settings_live.rs`) | Left-aligned stacked chip groups for model presets, thinking level, and duplex mode. Bordered text inputs nested inside a bordered card nested next to a bordered sidebar. API keys require scrolling past `820 px`. | Right-aligned segmented controls or inline dropdowns on flat hairline rows; dedicated `API Keys` nav item or clearly grouped section. |
| Agents (`ui/settings_agents.rs`) | Uses literal bullet character `"codex •"` inside an active tab chip. `Install` button is an orange-bordered ghost pill, while `Setup & Models` uses a solid white `Install` pill. | Consistent status dot element and one shared button hierarchy across all pages. |
| Swarm (`ui/settings_swarm.rs`) | No top status header card (unlike `Live` and `Device`). Mixes 5 chip rows, text input, and bordered `Off`/`On` text badges inside tall bordered boxes. | Consistent section header and flat rows with sliding capsule switches. |
| Setup & Models (`ui/settings_setup.rs`) | Left-aligns `Refresh catalog` + `Shared ops/models.json` inside a `kv_row` card while `Live` and `Device` right-align actions in their headers. | Uniform header action alignment and flat rows for runtimes and models. |
| Projects (`ui/projects_view.rs`) | No max-width rail (`932 px` wide cards for 3 short lines). `Delete` is an outlined red pill with no confirmation. Cannot edit existing projects on desktop (even though `update_project` exists in `cli/daemon.rs:784` and Android supports editing). | Centered content rail, edit action, and press-to-arm confirm on `Delete`. |
| Plugins (`ui/plugins_view.rs`) | Toggle pill is a flat green `On` circle rather than a switch. Unbounded width leaves large empty gaps. | Flat hairline rows with sliding switches and consistent content width. |
| Artifacts (`ui/artifacts_view.rs`) | Uses `padding(18.0)` and `gap(9.0)` while all other pages use `padding(24.0)` and `gap(12.0–14.0)`. Category badge sits inside a wide bordered box with empty right space. | Shared page padding, gap, and max-width token across all tabs. |
| Toggle primitive (`ui/theme.rs:297`) | `toggle_row()` draws a bordered `"On"` / `"Off"` text badge instead of a sliding capsule switch. | Capsule track + sliding thumb switch matching the reference Settings screenshots. |

### 2. Missing & Inconsistent Icons

**Desktop (`ui/theme.rs` — currently 19 SVG icons):**
* **Inconsistent:** `IC_PLUGINS` draws a star, while Android `NavIcons.kt` draws a plug.
* **Missing in Settings & chrome:** `IC_VOICE` (mic/audio sliders), `IC_LIVE` (broadcast waves), `IC_AGENTS` (cpu/terminal-bot), `IC_SWARM` (orbital nodes), `IC_DEVICE` (monitor/server), `IC_SETUP` (layers/download), `IC_THEME` (palette/sun-moon), `IC_HUD` (eye/target), `IC_INFO` (circle-i), `IC_KEY` (API key), `IC_SHIELD` (safety/permissions), `IC_KEYBOARD` (shortcuts), `IC_COPY`, `IC_EXTERNAL` (`↗`), `IC_TRASH`, `IC_REFRESH`, `IC_EDIT` (pencil/rename), `IC_MORE` (`⋯`), `IC_GRID`, `IC_LIST`, `IC_POWER` (autostart), `IC_EXPORT` (download/markdown), `IC_FOLDER_OPEN`.

**Android (`mobile/src/dev/vayu/bubble/NavIcons.kt` — currently 22 vector icons):**
* **Confirmed missing (broken UI today):** `"live"` is referenced by `SettingsTabsView.kt:483` but has no `when (kind)` branch in `NavIcons.kt`, so the `Live Providers` row in Settings Home renders blank space instead of an icon.
* **Raw Unicode fallbacks in `SidebarViews.kt`:** `"⚙"` (Settings), `"✕"` (Close), `"✎"` (New chat), `"◫"` (Project row), `"＋"` (Create project) render inconsistently across Android system fonts instead of using `NavIconView`.
* **Missing utility icons:** `"settings"`, `"close"`, `"pin"`, `"key"`, `"shield"`, `"copy"`, `"trash"`, `"refresh"`, `"external"`, `"theme"`, `"keyboard"`, `"power"`, `"grid"`, `"list"`, `"export"`.

### 3. Backend & Functional Gaps

**Already implemented in `cli/daemon.rs`, missing in `ui/rpc.rs` / desktop UI:**
* `search_sessions` (`daemon.rs:716`) — sidebar only filters locally loaded sessions.
* `update_project` (`daemon.rs:784`) — desktop cannot edit projects.
* `artifact_storage` & `clean_artifact_storage` (`daemon.rs:1098-1099`) — no disk usage readout or cleanup action.
* `list_jobs` (`daemon.rs:1103`) — navigating away loses visibility into running/finished artifact jobs.
* `abort`, `interrupt`, `steer` (`daemon.rs:1175-1194`) — composer has no Stop/Interrupt button while an agent turn is running.
* `safety_status` (`daemon.rs:1209`) — no visibility into active gate/safety policy from the UI.
* `reset_session` (`daemon.rs:1122`) and `windows` (`daemon.rs:1219`).
* `confirm_reply` (`daemon.rs:1333`) — main desktop window does not render pending confirmation prompts when HUD is hidden.

**Genuinely missing from `cli/daemon.rs` (needed for Settings parity with reference screenshots):**
* `get_system_info` — daemon version, build features (`live-ws`, etc.), OS/compositor/scale, config path, env file path, session count, and storage summary.
* `check_readiness` — probes required tools/permissions (`grim`, `ydotool`, `wtype`, `tesseract`, `pipewire`/`pw-record`, `ollama`, `sherpa-onnx`, `GEMINI_API_KEY` set flag, overlay socket state).
* `get_app_config` / `set_app_config` — read/write `[gate]`, `[execution]`, `[observe]`, and `[warm]` sections of `core/config.rs` (currently only `[live]`, `[agents]`, and `[swarm]` are editable from UI).
* `set_autostart` / `get_autostart` — inspect and toggle `systemctl --user enable/disable vayu.service` on Linux (Startup entry hint on Windows).
* `export_config` — return redacted `config.toml` diagnostics bundle (explicitly strips all API keys and bearer tokens).

**Local desktop-only features (`ui/`):**
* Quick-entry / dictation shortcut display & edit (`UiPrefs` + clear button pill matching reference Image 12).
* Tray visibility / close-to-tray preference.
* Command palette (`Ctrl+K`) to jump between tabs, Settings rows, recent sessions, and actions (`New chat`, `Toggle HUD`, `Start/Stop Live`, `Switch Theme`).
* Settings sidebar search box filtering nav items and jumping straight to matching rows.
* Two-step press-to-arm confirm state on destructive actions (`Delete` session, `Delete` project, `Delete` skill, `Delete` artifact, `Clean storage`).

## Goals & Non-Goals

### Goals
* Eliminate nested bordered boxes across all Rune desktop views using flat surfaces, single `1 px` hairline row dividers, and a shared max-width content rail (`720 px` inside Settings/list pages).
* Provide consistent, monochrome vector icons for every navigation item, Settings category, and action button on both Rune desktop (`ui/icons.rs`) and Android (`NavIcons.kt`), fixing the missing `"live"` icon on Android immediately.
* Replace `"On"`/`"Off"` bordered text pills with real sliding capsule switches and standardize button hierarchy (one primary solid, one secondary subtle, one danger armed).
* Restructure Settings on desktop into a two-pane shell (left icon nav + search + divider groups + `API keys ↗` footer; right flat hairline rows) matching the reference screenshots.
* Wire the 7 already-existing daemon RPCs into `ui/rpc.rs` and add the 5 missing backend RPCs (`get_system_info`, `check_readiness`, `get_app_config`/`set_app_config`, `get_autostart`/`set_autostart`, redacted `export_config`).
* Keep both `black` (dark), `white` (light), and `system` themes clean and high-contrast, verified via headless `--snap` images in both dark and light modes.

### Non-Goals
* Do not redesign Android's overall navigation architecture (keep its bottom nav + slide-out drawer + Settings home; focus Android changes on missing icons, replacing raw Unicode glyphs, and parity tweaks).
* Do not alter the live audio duplex pipeline, coordinate grid overlay, or Hyprland cursor movement code.
* Do not add macOS-only window chrome (traffic-light margins) or break offline AUR `cargo build --release --offline` packaging.
* Do not expose raw API key values over RPC or in exported diagnostics.

## Architecture Choice: `anomaly-rune-ui` Reference Repo

Both `/home/archer/projects/vayu/ui/Cargo.toml` and `/tmp/anomaly-rune-ui/Cargo.toml` pin `rune` to the **exact same commit** (`fe9b5cfd5409a32d66958d3ecad4645197ae2c75`). There are two viable ways to use it:

| Criterion | Option A: Depend on `anomaly-rune-ui` crate directly | Option B: Keep `rune`-only deps; port core patterns into `ui/` |
| :--- | :--- | :--- |
| Dependencies & offline builds | Adds 4 git crates (`anomaly-rune-ui`, `rune-headless`, `rune-kit`, `rune-theme-opencode`) to `ui/Cargo.toml` and `Cargo.lock`. Increases build time and requires updating offline vendor/cache for AUR `PKGBUILD`. | Zero new dependencies. Keeps `cargo build --release --offline` working immediately with no new crate graph. |
| Platform fit (Linux / Windows) | `SettingsShell` in `settings/shell.rs` hardcodes macOS traffic-light clearance (`TRAFFIC_LIGHTS_END = 85.0`) with zero `#[cfg(target_os = ...)]` guards. Needs workarounds or skipping `SettingsShell`. | Native Linux/Windows spacing with no macOS offset constants. |
| Palette & theming | Built on `rune-theme-opencode` tokens (`Paint`); mapping Vayu's warm-charcoal / warm-alabaster `black`/`white`/`system` palette requires adapting `Paint` or duplicating color tokens. | Direct reuse of Vayu's existing `theme_color!` dynamic tokens (`bg`, `drawer_bg`, `surface`, `hairline`, `accent`, `white`, `ink`). |
| Accessibility & widgets | Provides WAI-ARIA `radiogroup`/`switch`/`listbox`/`Disclosure`, `SettingsSelect`, `ConfirmButton`, `Segmented`, `CommandPalette`, and keyboard-only focus rings out of the box. | Must implement simplified local versions (`Switch`, `Segmented`, `ConfirmState`, `CommandPalette`) with manual ARIA roles and key handlers. |
| Stability / maintenance | Upstream README marks `anomaly-rune-ui` as alpha, unpublished, and breaking freely. | Self-contained (`~500–700` lines across `ui/icons.rs`, `ui/components.rs`, `ui/settings_shell.rs`) with full local ownership. |

**Recommendation note:** Option B avoids alpha crate churn, avoids hardcoded macOS traffic-light offsets in `SettingsShell`, and preserves offline AUR builds with zero new git dependencies while still copying the exact visual geometry (top-lit hairlines, recessed segmented grooves, sliding switches, press-to-arm confirm buttons, flat borderless settings rows, and `Ctrl+K` palette) studied in `/tmp/anomaly-rune-ui`. Option A gives fuller WAI-ARIA primitives if you prefer accepting the 4 extra git crates and wrapping `SettingsShell`.

## Technical Plan

### 1. Design Tokens & Surface Rules (`ui/theme.rs`, `ui/components.rs`)
* **Single outer rule:** Sidebar uses a single `1 px` right-edge hairline instead of a 4-sided box border.
* **Flat row rhythm:** Settings, Projects, Plugins, and Artifacts lists sit directly on the canvas (or inside one subtle group sheet with `border(0.5, border().alpha(0.55))` and no nested borders inside). Rows are separated by `hairline()` dividers inset to the text rail.
* **Shared page geometry:** Every non-chat page uses `PAGE_PAD = 24.0`, `CONTENT_MAX_W = 720.0` (centered), `SECTION_GAP = 20.0`, `ROW_PY = 12.0`.
* **New primitives in `ui/components.rs`:**
  * `switch_control(key, on)` — `36x20` capsule track (`accent()` when on, muted track when off) + `16x16` thumb aligned right/left with subtle contact shadow.
  * `segmented_control(key, options, active_idx)` — recessed groove + raised active pill (matching `anomaly-rune-ui`'s `Segmented`), no nested `1 px` borders on inactive options.
  * `confirm_button(key, idle_label, armed_label, confirm_state)` — press-to-arm 4 s destructive button using `Tx::clock` and `wake_at`, disarming on Escape or timeout.
  * `settings_row(key, icon, title, desc, trailing)` — unified row with fixed `20 px` leading icon slot, title + optional description/status line, and right-aligned control slot.
  * `page_header(title, subtitle, actions)` — uniform header bar used by Projects, Plugins, Artifacts, and Settings panes.
  * `empty_state(icon, title, body, action)` — consistent empty-list state replacing plain one-line cards.
  * `status_badge(label, tone)` — subtle tinted fill with no `1 px` border (removes nested border noise).
  * `shortcut_pill(key, label, on_clear)` — keycap pill with optional `×` clear button matching reference Image 12.

### 2. Icon Set Unification (`ui/icons.rs` & Android `NavIcons.kt`)
* Move all `IC_*` definitions out of `ui/theme.rs` into a dedicated `ui/icons.rs` (keeps `theme.rs` well under 400 lines and gives one icon index).
* Change `IC_PLUGINS` to a plug outline matching Android `NavIcons.kt`.
* Add all missing SVG icons listed in Problem §2 with uniform `view: 24.0`, `stroke-width="1.8"`, rounded caps/joins.
* Update Android `NavIcons.kt` to add `"live"` (concentric broadcast waves + center dot), `"settings"`, `"close"`, `"pin"`, `"key"`, `"shield"`, `"copy"`, `"trash"`, `"refresh"`, `"external"`, `"theme"`, `"keyboard"`, `"power"`, `"grid"`, `"list"`, `"export"`.
* Replace raw Unicode glyphs (`"⚙"`, `"✕"`, `"✎"`, `"◫"`, `"＋"`) in `SidebarViews.kt` with `NavIconView`.

### 3. Two-Pane Settings Shell (`ui/settings_view.rs` + sub-modules)
* Replace the single-column Settings Home drill-down with a **two-pane Settings shell** (centered panel overlay or full-area split matching Reference Images 11–12):
  * **Left rail (`220 px`):** Search input (`Filter settings…`), grouped `NavItem` rows with leading icons and subtle dividers:
    * *General:* `Appearance` (Theme, HUD overlay, Close-to-tray), `App & Shortcuts` (Version, Run on startup, Quick Entry & Dictation shortcut pills, Export diagnostics, Reset UI prefs)
    * *AI & Voice:* `Voice & Audio`, `Live Providers`, `Agents`, `Swarm`
    * *System:* `Device & Daemon`, `Safety & Gate` (new: edits `[gate]`, `[execution]`, `[observe]`, `[warm]`), `Setup & Models`, `Readiness` (permissions & tool checklist), `About`
    * *Footer:* `API keys ↗` shortcut jumping straight to the API Keys view inside `Live Providers`.
  * **Right pane:** Flat `settings_row` groups on a `720 px` rail with single `1 px` bottom hairlines, sliding switches, right-aligned segmented controls/inputs, and consistent top header (optional right-aligned primary action like `Start`/`Stop` or `Refresh`).
  * Collapse left rail into a compact scrollable top tab strip when window width `< 760 px`.

### 4. Main Window, Chat, Projects, Plugins, Artifacts & Palette
* **Sidebar (`ui/sidebar.rs`):** Flush right hairline (no 4-sided border). Split `PINNED` and `RECENTS`. Add hover/aligned `⋯` or pin/delete confirm controls so titles get full width instead of truncating at 16 chars. Add quick `Ctrl+K` hint button next to Search. Wire `search_sessions` RPC on debounce.
* **Chat (`ui/chat_view.rs`):** On empty state, center greeting + orb + composer vertically together (matching Reference Image 10). Place a quiet selector strip directly under the composer: `Project` dropdown-chip (left), active `Agent · Model / Effort` and `Safety Gate` pill (right). Show `Stop` (`abort`) button when `prompt_busy` is true. Render inline `ConfirmPrompt` banner when the daemon sends a confirmation request and HUD is hidden.
* **Projects (`ui/projects_view.rs`):** Add `Edit` action backed by `RpcCmd::UpdateProject`, `720 px` max-width rail, flat list rows with hairline dividers, and `confirm_button` on `Delete`.
* **Plugins (`ui/plugins_view.rs`):** Replace `On` green text circle with `switch_control`, add `confirm_button` on imported skill delete, and use `720 px` max-width rail.
* **Artifacts (`ui/artifacts_view.rs`):** Match `PAGE_PAD = 24.0`, replace wide bordered rows with clean icon + title + category tag + chevron rows, add `artifact_storage` stats + confirmed `Clean storage` button, and show recent/active jobs strip (`list_jobs`).
* **Command Palette (`ui/palette.rs`):** `Ctrl+K` modal overlay with filtered search over tabs, Settings sections, recent sessions, theme switch (`System`/`Black`/`White`), `Toggle HUD`, `Start/Stop Live`, and `New chat`.

### 5. Backend RPC Additions (`cli/daemon.rs`, `ui/rpc.rs`)
* **Expose existing daemon methods in `ui/rpc.rs`:** `SearchSessions`, `UpdateProject`, `ArtifactStorage`, `CleanArtifactStorage`, `ListJobs`, `AbortRun`, `InterruptRun`, `SteerRun`, `SafetyStatus`, `ResetSession`.
* **Add 5 compact daemon RPCs in `cli/daemon.rs`:**
  * `get_system_info` — `{ version, os, arch, compositor, scale, features, config_path, env_path, sessions_count, artifacts_bytes }`
  * `check_readiness` — `{ checks: [{ id, label, ok, detail, fix_hint }] }` checking `grim`, `ydotool`, `wtype`, `tesseract`, `pipewire`, `ollama`, `sherpa-onnx`, `GEMINI_API_KEY` presence, overlay socket.
  * `get_app_config` / `set_app_config` — patches `[gate]`, `[execution]`, `[observe]`, `[warm]` with validation and `cfg.save()`.
  * `get_autostart` / `set_autostart` — wraps `systemctl --user is-enabled / enable / disable vayu.service` on Linux (reports unsupported hint elsewhere).
  * `export_config` — returns redacted TOML/JSON diagnostics with secrets stripped.
* Enforce `platform/android.rs` allowlist review so Android can safely query `get_system_info`, `check_readiness`, `artifact_storage`, and `update_project` without breaking security boundaries.

## Detailed File-by-File Implementation Plan

1. **Slice 1 — Icons & Core Primitives (Desktop + Android):**
   * `ui/icons.rs` (new): unified SVG icon set (`IC_PLUGINS` fixed to plug + 20+ new icons).
   * `ui/theme.rs`: re-export `icons::*`, tune subtle border/track alpha tokens for both `black` and `white` themes, add layout constants (`PAGE_PAD`, `CONTENT_MAX_W`).
   * `ui/components.rs` (new): `switch_control`, `segmented_control`, `confirm_button`, `settings_row`, `page_header`, `empty_state`, `status_badge`, `shortcut_pill`.
   * `mobile/src/dev/vayu/bubble/NavIcons.kt`: add `"live"` and missing utility icons.
   * `mobile/src/dev/vayu/bubble/SidebarViews.kt`: replace raw Unicode symbols with `NavIconView`.
2. **Slice 2 — Backend RPC Parity:**
   * `cli/daemon.rs`: add `get_system_info`, `check_readiness`, `get_app_config`, `set_app_config`, `get_autostart`, `set_autostart`, `export_config` + unit tests.
   * `platform/android.rs`: allowlist read-only info/readiness RPCs.
   * `ui/rpc.rs` & `ui/models.rs` & `ui/state.rs`: wire existing 7 RPCs + 5 new RPCs, add `ConfirmState` map, `SettingsSubTab` additions (`Appearance`, `Shortcuts`, `Safety`, `Readiness`, `About`, `ApiKeys`), palette state, and `tick()` polling.
3. **Slice 3 — Two-Pane Settings Shell & All Sub-Pages:**
   * `ui/settings_view.rs`: two-pane shell with search, divider groups, leading icons, `API keys ↗` footer, responsive `< 760 px` strip, plus `Appearance`, `Shortcuts`, `Safety`, `Readiness`, and `About` panes.
   * `ui/settings_voice.rs`, `ui/settings_live.rs`, `ui/settings_agents.rs`, `ui/settings_swarm.rs`, `ui/settings_setup.rs`: migrate from nested bordered cards and text-pill toggles to flat `settings_row`, `switch_control`, `segmented_control`, and uniform button hierarchy.
4. **Slice 4 — Main Shell, Views & Command Palette:**
   * `ui/sidebar.rs`: flush right hairline, `Pinned` vs `Recents`, confirmed delete, `search_sessions` debounce, `Ctrl+K` pill.
   * `ui/chat_view.rs`: centered empty-state composer + `Project` / `Agent` / `Safety` selector strip + Stop/Abort button + inline `ConfirmPrompt`.
   * `ui/projects_view.rs`, `ui/plugins_view.rs`, `ui/artifacts_view.rs`: unified `PAGE_PAD`/`CONTENT_MAX_W`, edit project, storage cleanup, jobs strip, `switch_control`, `confirm_button`.
   * `ui/palette.rs` (new) & `ui/main.rs`: `Ctrl+K` palette overlay, keyboard shortcuts, `ConfirmState::tick` in `main_poll`.
5. **Slice 5 — Verification & Packaging:**
   * Run unit tests across workspace + `ui` + `live-ws`.
   * Capture `--snap` screenshots of every view in **both** `--theme black` and `--theme white` and visually inspect all of them for border symmetry, alignment, icons, and clipping.
   * Rebuild and install `vayu-bin` AUR package and rebuild/install `vayu-bubble.apk` via `./mobile/build.sh --install`.

## Verification Plan

* **Unit tests:** `cargo test --workspace --offline`, `cargo test -p vayu-cli --features live-ws --offline`, `cargo test --manifest-path ui/Cargo.toml --offline` (add tests for `export_config` secret redaction, `ConfirmState` arm/disarm/expire, settings search filtering, and `app_config` validation).
* **Desktop visual matrix:** Render headless `1180x820` snaps for `chat` (empty + active), `settings` (each section), `projects`, `plugins`, `artifacts` in both `black` and `white` themes, plus one narrow `720x820` snap checking responsive collapse.
* **Android build check:** `./mobile/build.sh --install` succeeds cleanly; verify `Live Providers` icon renders in Settings Home and drawer icons render via `NavIconView`.
* **Runtime check:** `vayu.service` restarts cleanly, live `get_system_info` / `check_readiness` / `export_config` return valid JSON with zero secrets leaked.

## Open Decision Before Implementation

1. **Dependency choice for Rune UI primitives:**
   * **Option B** (zero new dependencies, port visual/interaction patterns into `ui/icons.rs`, `ui/components.rs`, `ui/settings_view.rs`, keeping offline AUR builds unchanged and avoiding hardcoded macOS traffic-light offsets in `anomaly-rune-ui`'s `SettingsShell`).
   * **Option A** (add `anomaly-rune-ui` + `rune-headless` + `rune-kit` + `rune-theme-opencode` as git dependencies pinned to rev `fe9b5cfd5409a32d66958d3ecad4645197ae2c75`, inheriting full WAI-ARIA widgets while wrapping/skipping `SettingsShell` and updating offline vendor/cache for AUR builds).
