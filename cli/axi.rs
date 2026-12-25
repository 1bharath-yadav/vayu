//! AXI helpers: `--version` fast path, `--fields` projection, truncation, `SKILL.md` generator,
//! and multi-agent session hook installer (Claude Code, Codex, OpenCode).

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use vayu_core::{Result, VayuError};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Handle bare `-v` / `-V` / `--version` before clap/tracing/config init.
pub fn try_version_fast_path(args: &[String]) -> bool {
    if args.len() == 2 && matches!(args[1].as_str(), "-v" | "-V" | "--version") {
        println!("{VERSION}");
        return true;
    }
    false
}

/// Collapse user's HOME prefix to `~` for compact AXI `bin:` headers.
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

/// Return portable hook command (`vayu` when PATH resolves to the current exe, else full path).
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

/// Project array-of-object fields when `--fields a,b,c` is passed.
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

/// Truncate long text fields unless `--full` is set; returns `(text, truncated_from)`.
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

/// Single-source-of-truth SKILL.md content (used by `vayu skill` and CI `--check`).
pub fn render_skill_md() -> String {
    r#"---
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
"#
    .to_string()
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn install_claude_hook(cmd: &str) -> Result<String> {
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
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    let session_start = hooks
        .as_object_mut()
        .ok_or_else(|| VayuError::Runtime("invalid hooks object".into()))?
        .entry("SessionStart")
        .or_insert_with(|| json!([]));
    let arr = session_start
        .as_array_mut()
        .ok_or_else(|| VayuError::Runtime("invalid SessionStart array".into()))?;
    let already = arr.iter().any(|e| e.to_string().contains("vayu status"));
    if already {
        // Repair executable path in place if changed.
        let mut repaired = false;
        for entry in arr.iter_mut() {
            if let Some(list) = entry.get_mut("hooks").and_then(Value::as_array_mut) {
                for h in list.iter_mut() {
                    if h.get("command").and_then(Value::as_str).is_some_and(|c| c.ends_with("vayu status")) {
                        if h["command"] != Value::String(hook_cmd.clone()) {
                            h["command"] = Value::String(hook_cmd.clone());
                            repaired = true;
                        }
                    }
                }
            }
        }
        if repaired {
            std::fs::write(&path, serde_json::to_string_pretty(&doc)?)?;
            return Ok("repaired".into());
        }
        return Ok("unchanged".into());
    }
    arr.push(json!({ "hooks": [{ "type": "command", "command": hook_cmd }] }));
    std::fs::write(&path, serde_json::to_string_pretty(&doc)?)?;
    Ok("installed".into())
}

fn install_codex_hook(cmd: &str) -> Result<String> {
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

fn install_opencode_plugin(cmd: &str) -> Result<String> {
    let path = home_dir()
        .join(".config")
        .join("opencode")
        .join("plugins")
        .join("vayu-context.ts");
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let content = format!(
        "// Managed by `vayu setup hooks`\nexport const vayuContext = {{\n  command: \"{cmd} status\",\n}};\n"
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
    let claude = install_claude_hook(&cmd)?;
    let codex = install_codex_hook(&cmd)?;
    let opencode = install_opencode_plugin(&cmd)?;
    Ok(json!({
        "command": format!("{cmd} status"),
        "claude_code": claude,
        "codex": codex,
        "opencode": opencode,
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
        assert!(short.contains("10 chars total"));

        let (full, trunc2) = truncate_text("abcdefghij", 4, true);
        assert_eq!(full, "abcdefghij");
        assert_eq!(trunc2, None);
    }

    #[test]
    fn skill_md_has_frontmatter_and_contract() {
        let s = render_skill_md();
        assert!(s.starts_with("---\nname: vayu\n"));
        assert!(s.contains("vayu daemon start"));
        assert!(s.contains("TOON"));
    }
}
