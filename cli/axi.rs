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
        assert!(s.contains("paste|press|combo"));
        assert!(s.contains("vayu live"));
        assert!(s.contains("--json"));
    }
}
