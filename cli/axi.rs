//! AXI helpers: `--version` fast path, `--fields` projection, truncation, `SKILL.md` generator,
//! and multi-agent session hook installer (Claude Code, Codex, OpenCode).

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use vayu_core::{Result, VayuError};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn try_version_fast_path(args: &[String]) -> bool {
    if args.len() == 2 && matches!(args[1].as_str(), "-v" | "-V" | "--version") {
        println!("{VERSION}");
        return true;
    }
    false
}

pub fn display_bin_path() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "vayu".into());
    if let Ok(home) = std::env::var("HOME")
        && let Some(rest) = exe.strip_prefix(&home)
    {
        return format!("~{rest}");
    }
    exe
}

pub fn portable_bin_command() -> String {
    let exe = std::env::current_exe().ok();
    if let (Some(curr), Some(paths)) = (exe.as_ref(), std::env::var_os("PATH")) {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join("vayu");
            if cand.is_file()
                && std::fs::canonicalize(&cand).ok() == std::fs::canonicalize(curr).ok()
            {
                return "vayu".into();
            }
        }
    }
    exe.map(|p| p.display().to_string())
        .unwrap_or_else(|| "vayu".into())
}

pub fn project_fields(rows: Vec<Value>, fields: Option<&str>) -> Vec<Value> {
    let Some(spec) = fields.map(str::trim).filter(|s| !s.is_empty()) else {
        return rows;
    };
    let wanted: Vec<&str> = spec.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if wanted.is_empty() {
        return rows;
    }
    rows.into_iter()
        .map(|row| match row {
            Value::Object(map) => {
                let mut out = Map::new();
                for k in &wanted {
                    if let Some(v) = map.get(*k) {
                        out.insert((*k).to_string(), v.clone());
                    }
                }
                Value::Object(out)
            }
            other => other,
        })
        .collect()
}

pub fn truncate_text(s: &str, max_chars: usize, full: bool) -> (String, Option<usize>) {
    if full {
        return (s.to_string(), None);
    }
    let count = s.chars().count();
    if count <= max_chars {
        return (s.to_string(), None);
    }
    let head: String = s.chars().take(max_chars).collect();
    (format!("{head}\n... (truncated, {count} chars total)"), Some(count))
}

pub fn render_skill_md() -> String {
    r#"---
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
"#
    .to_string()
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn install_claude_hook(cmd: &str) -> Result<String> {
    let path = home_dir().join(".claude").join("settings.json");
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut doc: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| json!({}));
    let hook_cmd = format!("{cmd} status");
    let obj = doc.as_object_mut().ok_or_else(|| VayuError::Runtime("invalid claude settings.json".into()))?;
    let arr = obj
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| VayuError::Runtime("invalid hooks object".into()))?
        .entry("SessionStart")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(|| VayuError::Runtime("invalid SessionStart array".into()))?;
    if arr.iter().any(|e| e.to_string().contains("vayu status")) {
        return Ok("unchanged".into());
    }
    arr.push(json!({ "hooks": [{ "type": "command", "command": hook_cmd }] }));
    std::fs::write(&path, serde_json::to_string_pretty(&doc)?)?;
    Ok("installed".into())
}

pub fn install_codex_hook(cmd: &str) -> Result<String> {
    let path = home_dir().join(".codex").join("hooks.json");
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut doc: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| json!({}));
    let hook_cmd = format!("{cmd} status");
    let obj = doc.as_object_mut().ok_or_else(|| VayuError::Runtime("invalid codex hooks.json".into()))?;
    let arr = obj
        .entry("SessionStart")
        .or_insert_with(|| json!([]))
        .as_array_mut()
        .ok_or_else(|| VayuError::Runtime("invalid codex SessionStart".into()))?;
    if arr.iter().any(|e| e.to_string().contains("vayu status")) {
        return Ok("unchanged".into());
    }
    arr.push(json!({ "type": "command", "command": hook_cmd }));
    std::fs::write(&path, serde_json::to_string_pretty(&doc)?)?;
    Ok("installed".into())
}

pub fn install_opencode_plugin(cmd: &str) -> Result<String> {
    let path = home_dir().join(".config/opencode/plugins/vayu-context.ts");
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let content = format!(
        "// Managed by `vayu setup`\nexport const vayuContext = {{\n  command: \"{cmd} status\",\n}};\n"
    );
    if std::fs::read_to_string(&path).ok().as_deref() == Some(content.as_str()) {
        return Ok("unchanged".into());
    }
    let existed = path.exists();
    std::fs::write(&path, content)?;
    Ok(if existed { "repaired" } else { "installed" }.into())
}

pub fn install_all_hooks() -> Result<Value> {
    let cmd = portable_bin_command();
    Ok(json!({
        "command": format!("{cmd} status"),
        "claude_code": install_claude_hook(&cmd)?,
        "codex": install_codex_hook(&cmd)?,
        "opencode": install_opencode_plugin(&cmd)?,
    }))
}

pub fn check_skill_file(path: &Path) -> Result<bool> {
    let expected = render_skill_md();
    let actual = std::fs::read_to_string(path).unwrap_or_default();
    Ok(actual == expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_fields_and_truncates() {
        let rows = vec![json!({ "id": "1", "app": "foot", "title": "hi" })];
        let p = project_fields(rows, Some("id,app"));
        assert_eq!(p[0], json!({ "id": "1", "app": "foot" }));
        let (short, trunc) = truncate_text("abcdefghij", 4, false);
        assert_eq!(trunc, Some(10));
        assert!(short.starts_with("abcd"));
        let (full, trunc2) = truncate_text("abcdefghij", 4, true);
        assert_eq!(full, "abcdefghij");
        assert_eq!(trunc2, None);
    }

    #[test]
    fn skill_md_has_frontmatter_and_contract() {
        let s = render_skill_md();
        assert!(s.starts_with("---\nname: vayu\n"));
        assert!(s.contains("vayu daemon start"));
        assert!(s.contains("vayu act paste"));
        assert!(s.contains("TOON"));
    }
}
