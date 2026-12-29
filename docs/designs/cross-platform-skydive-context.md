# Cross-Platform Skydive-Style Context, Skills & Serverless AXI CLI Draft

> **Historical design note (2026-12-29):** This draft predates the UID-checked Android abstract local socket. References below to `127.0.0.1:7880` describe the superseded transport and are not current setup instructions. See [platforms.md](../platforms.md) for current Android behavior.

* **Status:** Draft (revised to serverless one-shot AXI actions)
* **Date:** 2026-12-28
* **Extends:** [live-agent-context-and-tools.md](live-agent-context-and-tools.md) (`§4–§6`)
* **Hard Constraints:**
  1. **Never** force `behavior: "BLOCKING"`, `scheduling: "SILENT"`, or client-side audio muting on `gemini-4-live`. Steer via front-loaded context engineering.
  2. **Zero new HTTP routes or daemons for OS actions.** Every platform action (`win`, `app`, `nav`, `dev`, `focus`, `workspace`, `open_url`) is a stateless one-shot AXI CLI call.

> **Why `:7880` stays strictly for `/audio` + `/dump` (unless you accept the trade-off):**
> Deleting `LocalBridgeServer.kt` (`127.0.0.1:7880`) completely would break two verified existing paths:
> - **`/audio`** ([cli/live_audio.rs](../../cli/live_audio.rs), [AudioLoopbackBridge.kt](../../mobile/src/dev/vayu/bubble/AudioLoopbackBridge.kt)) — the only PCM16 duplex audio bridge for Gemini Live on Android.
> - **`/dump`** ([platform/android.rs](../../platform/android.rs), [benchmarks/EXPERIMENTS.md](../../benchmarks/EXPERIMENTS.md)) — **`18.7–46.5 ms`** (`vayu observe` p50 **`110.1 ms`**, **24.7× faster** than Tesseract `2,725 ms`; `uiautomator dump` was benchmarked and rejected at `2,530 ms`/empty on HyperOS).
>
> **Decision:** Freeze `LocalBridgeServer.kt` strictly to **`/health`, `/dump`, `/audio`** (no `/apps`, `/launch`, `/global`, or `/window` routes, zero APK changes needed for new actions). All actions go through stateless one-shot CLI calls below.

---

## 1. Core Execution & Speech Policy (`cli/live_context.rs`)

Front-loaded `< 350`-token prompt template (no `BLOCKING`, no `SILENT`, no audio muting):

```text
[POLICY: ACTION-FIRST]
You are Vayu on {platform} ({w}x{h}).
- Act first with tools. Do NOT narrate, announce, or confirm routine actions; the HUD shows status.
- Speak ONLY when the user asks a question, intent is genuinely ambiguous, or a step fails after retry.
- For multi-step tasks, keep executing continuously until the goal is visibly complete, the user says stop, or a risky action requires confirmation. Never ask "should I continue?".
- Stop and confirm before destructive/irreversible actions (sending messages, deleting files, payments, passwords).

[ACTION ORDER]
1. open_app(name|url|uri) / focus_window(target?) / switch_workspace(target)
2. press_key(shortcut) — prefer shortcuts over clicking UI chrome
3. click_text(label) — preferred for visible buttons/tabs/menus
4. zoom_region + click(ymin,xmin,ymax,xmax) — dense/unlabeled icons
5. run_command(cmd) for quick checks; delegate_task(prompt) for coding/builds

[VISUAL & STATE]
Frames carry [0..1000] border rulers (X top/bottom, Y left/right); check magenta crosshair after clicks.
{platform_shortcuts_block}
{open_windows_or_active_app_block}
{top_3_primary_skill_rules}
```

---

## 2. AXI Output Contract (All Action Subcommands & `run_command`)

1. **One-line status first:** `OK <action> <target>` or `ERR <code>: <short reason> | hint: <next tool>` (never dump raw `dumpsys` walls or verbose logs).
2. **Strict stdout cap:** max **8** windows, max **20** apps, titles truncated to **60** chars, command output capped at **2000** chars.
3. **Deterministic exit codes:** `0` = success, `1` = runtime/not found, `2` = safety-gated/denied.

---

## 3. Android Pure One-Shot AXI Stack (Zero New HTTP Routes)

Transport auto-selection reuses `AndroidBackend::run_android_cmd` (`adb -s 127.0.0.1:5555 shell` → `rish -c` → `su -c` → `sh -c`), plus direct `$PREFIX/bin/termux-*` when available:

| AXI Subcommand (`vayu ...`) | Underlying One-Shot CLI | Compact AXI Output |
| --- | --- | --- |
| `vayu win` | `adb`/`rish`: `dumpsys activity activities` (parsed to resumed component only) | `active: com.android.chrome/.Main` |
| `vayu app list [q]` | `adb`/`rish`: `pm list packages -3` (filtered, capped to 20) | `com.android.chrome\ncom.spotify.music\n...` |
| `vayu app open <target>` | URL → `termux-open-url` / `am start VIEW`; app → alias map or `cmd package resolve-activity --brief` + `am start --user 0 -n <pkg>/<cls>` | `OK launched com.android.chrome` |
| `vayu nav <action>` | `home` (`3`), `back` (`4`), `recents` (`187`), `notifications` (`cmd statusbar expand-notifications`), `quick_settings` (`cmd statusbar expand-settings`), `vol_up`/`vol_down`/`play_pause` | `OK nav home` |
| `vayu dev <query>` | Direct `$PREFIX/bin/termux-battery-status`, `termux-wifi-connectioninfo`, `termux-clipboard-get`, `termux-volume` | Single-line compact JSON/KV |
| `vayu dev <action>` *(gated)* | `termux-clipboard-set`, `termux-toast`, `termux-torch`, `termux-brightness`, `termux-volume <stream> <val>` | `OK torch on` |

**Verified current bug fixed by this:** [cli/live_context.rs](../../cli/live_context.rs) `spawn_app_no_shell` currently calls raw `Command::new("am")` with 6 hardcoded aliases (bypasses `self-adb`/`rish`) and [platform/android.rs](../../platform/android.rs) returns `Unsupported` for `list_windows()`.

**Read-only `run_command` allowlist additions (Android, zero-shell argv):**
- Allow `termux-battery-status`, `termux-wifi-connectioninfo`, `termux-clipboard-get`, `termux-volume` (read-only, no extra args), `pm list packages` (read-only flags only), `wm size` — while keeping existing `..` / secret-path / shell-metacharacter blocks.

---

## 4. Linux & Windows Parity (Pure One-Shot CLIs)

### Windows (`platform/windows.rs` + `cli/live_context.rs`)
- **Fix broken launcher bug:** replace `rundll32.exe shell32.dll,Control_RunDLL <target>` (Control Panel `.cpl` only!) with **Win32 `ShellExecuteW(NULL, L"open", target, NULL, NULL, SW_SHOWNORMAL)`** (`windows-sys` `Win32_UI_Shell`) — handles executables, folders, `http(s):`/`mailto:`, and navigation URIs (`ms-settings:*`, `calculator://`). Never allow `cmd:`, `powershell:`, or `file:`.
- **Virtual desktops:** implement `switch_workspace` (`prev`/`next`/left/right) via `SendInput` (`Ctrl+Win+Left/Right`).
- **Explorer select:** `explorer.exe /select,"<path>"`.
- **Fuzzy app discovery:** alias map (`chrome`, `edge`, `firefox`, `vscode`/`code`, `wt`/`terminal`, `explorer`/`files`, `notepad`, `calc`, `settings`, `taskmgr`) + Start Menu `.lnk` scan.
- **Native perception:** existing `ax-win-uia` hybrid + GDI fallback; no local server process.

### Linux (`platform/linux.rs` + `platform/hyprland.rs` + `cli/live_context.rs`)
- Already one-shot (`hyprctl` IPC, `ydotool`/`wtype`, `grim`, `xdg-open`, `vayu act draw` Minimum Jerk).
- Add XDG `.desktop` fuzzy lookup (`/usr/share/applications` + `~/.local/share/applications`, matching `Name=` / `StartupWMClass=`) so `"files"`, `"music"`, `"settings"`, etc. resolve cleanly without hardcoding.
- Keep vision-only (no AT-SPI per repo rules).

---

## 5. Implementation Order

1. **`cli/live_context.rs`:** front-loaded `[POLICY: ACTION-FIRST]` + run-until-done prompt; `ms-settings:`/`calculator://` URL validation (no `cmd:`/`powershell:`/`file:`); Android `termux-*` read-only argv allowlist; Linux `.desktop` fuzzy lookup; Windows `ShellExecuteW` launcher.
2. **`platform/android.rs` + `cli/cli_args.rs` / `cli/cli_cmd_ops.rs`:** one-shot `win`, `app list|open`, `nav`, `dev` AXI wrappers using `AndroidBackend::run_android_cmd` (`adb` → `rish` → `su`) and `$PREFIX/bin/termux-*`; wire `list_windows()` to parse `dumpsys activity activities`.
3. **`platform/windows.rs`:** `ShellExecuteW` + `switch_workspace` (`Ctrl+Win+Left/Right`).
4. **`.agents/vayu-{android,windows,linux}/SKILL.md`:** update to document only the concise AXI CLI commands, shortcuts, and deep links (keep `:7880` documented accurately as Fast AX `/dump` + Live `/audio` only).
5. **Tests:** unit tests for `dumpsys` resumed-activity parser, `pm list` cap/filter, `nav` keyevents, prompt front-loading, `ms-settings:` allowlist, `.desktop` parser, and `termux-*` read-only classifier.
