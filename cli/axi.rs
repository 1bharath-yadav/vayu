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
description: Cross-platform automation CLI, grounded screen observation, safety-gated input, batch macros, voice STT/TTS, daemon RPC, and agent delegation via `vayu` (AXI). Load the matching platform skill in `.agents/` before OS-specific actions.
---

# Vayu CLI (Cross-Platform Core)

Run `vayu` with no arguments for a compact live dashboard (`bin`, `platform`, `daemon`, `swarm`, `voice`, and next-step hints).

## Load Your Platform Skill First

Check the `platform` field from `vayu` (or `vayu status`) and read **only** the matching companion skill for platform-specific capture, input, shortcuts, adapters, and limits:

- **Linux (`linux-hyprland` / `linux-wayland` / `linux-x11`):** [`.agents/vayu-linux/SKILL.md`](.agents/vayu-linux/SKILL.md)
- **Windows (`windows`):** [`.agents/vayu-windows/SKILL.md`](.agents/vayu-windows/SKILL.md)
- **Android / Termux (`android`):** [`.agents/vayu-android/SKILL.md`](.agents/vayu-android/SKILL.md)

Never assume one platform's binaries, window APIs, or inference stack exist on another.

## Autonomous Exploration (All Platforms)

When a task involves an unfamiliar app, dialog, or workflow, **explore and finish it end-to-end instead of asking "can I do X next?"**:
1. Run `vayu setup --models` to see which perception and voice adapters are actually installed here.
2. Run `vayu observe --ascii` (or `--raw --save out.png`) to ground the current screen.
3. Prefer keyboard shortcuts (`vayu act combo` / `vayu act press`) before clicking coordinates.
4. Execute one step, then verify state change (`--dhash`, `--wait-text`, or re-observe).
5. Follow all applicable platform-skill and safety-gate confirmation requirements, even when this core skill favors end-to-end completion. Ask before destructive or irreversible actions, when credentials or payments are missing, when a safety gate denies an action, or whenever a platform skill requires confirmation. Never send messages to others through email, chat, or similar services unless the user explicitly authorized it.

## Communication & Background Tasks (Core)

- Never repeat the same sentence twice.
- For background or multi-step tasks, give concise updates at meaningful milestones and at least every 60 seconds during sustained work. Avoid repetitive updates that do not report progress.

## Fuzzy & Regex Search First (All Platforms)

Never dump full lists (all contacts, all apps, all files, all SMS) or match **exact/literal names** — agents cannot guess exact spelling, casing, or package IDs. Always search with fuzzy ranking or case-insensitive regex and cap output:

- **Fuzzy (best for typos/partial names):** `fzf --filter="<query>" | head -n 20` (non-interactive; never invoke bare `fzf`).
- **Regex in text/logs/output:** `rg -i "<regex>"` (or `rg -i -m 20 "<regex>" <path>`).
- **Regex/fuzzy files:** `fd -i "<pattern>" <dir> | head -n 20`.
- **Regex in JSON:** `jq -r '.[] | select(.name | test("<regex>"; "i")) | ...' | head -n 20`.

All platform installers (`ops/install-termux.sh`, `ops/install-linux.sh`, `ops/install-windows.ps1`) install `fzf`, `rg`, `fd`, and `jq`.

## Keyboard Shortcuts First (Universal)

- **Editing:** `ctrl+a` select all, `ctrl+c` copy, `ctrl+v` paste, `ctrl+x` cut, `ctrl+z` undo, `ctrl+shift+z` redo, `ctrl+s` save.
- **Navigation:** `Enter` confirm, `Escape` cancel/dismiss, `Tab` next field, `ctrl+f` find.
- **Browser:** `ctrl+t` new tab, `ctrl+l` address bar, `ctrl+w` close tab, `ctrl+r` reload.

## Cross-Platform Commands

These commands exist on **Linux, Windows, and Android/Termux** (see platform skills for backend requirements & OS-only extras):

```bash
vayu                                    # Compact live home dashboard
vayu status                             # Platform, daemon, and readiness summary
vayu config path | show | init [--force]
vayu warm                               # Warm-pool policy & readiness
vayu stream                             # Standalone frame ring-buffer config status
vayu observe [--target screen|window:<id>] [--cell A1..H8] [--region A1:C4] [--find text] [--dhash] [--ascii] [--deep] [--wait-text T] [--raw] [--no-ax] [--save out.png] [--fields id,label,cell] [--limit 60]
vayu act click-text "<label>" [--button left|right|middle] [--yes] # 1-turn find & click center
vayu act click|dblclick <x> <y> [--button left|right|middle] [--yes]
vayu act drag <x1> <y1> <x2> <y2> [--yes]
vayu act draw <shape> [--x X --y Y --w W --h H --x2 X2 --y2 Y2 --sides N --points JSON --speed fast|balanced|deliberate] [--yes]
vayu act handwrite "<text>" [--x X --y Y --w W --h H --style neat|tech|script --align left|center|right --speed S --seed N] [--yes]
vayu act math "<latex>" [--x X --y Y --w W --h H --style tech|neat|script --align center --speed S] [--yes]
vayu act scroll <x> <y> --dx N --dy N
vayu act type "<text>" [--yes]
vayu act press <key> [--yes]
vayu act combo <mod+key> [--yes]        # e.g. ctrl+l, ctrl+a
vayu act paste "<text>" [--yes]         # Clipboard save/restore + paste
vayu act run --file macro.json          # Batch normalized JSON actions (--stdin supported)
vayu voice status | filter "<text>" | stt [wav|--provider whisper|sarvam] | tts "<text>" [--out out.wav]
vayu safety rules | status | check --app X --cmd Y
vayu audit [tail|compile] [--limit 20]  # Audit log & macro compiler
vayu daemon start [--tcp 127.0.0.1:7878] [--allow-prompt] | stop | status | abort | interrupt | steer "<note>"
vayu ask "<prompt>" [--agent codex|claude|opencode|omp|agy] [--timeout 120]
vayu hud status | listen | stop | show | hide | toggle
vayu setup [--claude] [--codex] [--opencode] [--models] [--check]
vayu skill [--check SKILL.md]
```

## Cross-Platform Voice & Perception Stack

- **Voice:** `sherpa-onnx` (primary local STT + TTS + VAD: Parakeet/Whisper int8, Kokoro-82M 54 voices, Piper/VITS), native `ollama` (`/api/show` capability + live voices discovery, `/v1/audio/{transcriptions,speech}`), `silero-vad`, `sarvam` (cloud Indic/codemix), `moonshine`, optional `whisper-cli`.
- **Inference Artifacts:** Runtime flags, model import formats, voices, and custom presets live in `sherpa-onnx-studio`, `ollama-studio`, and `whisper-cpp-studio` (category `Inference`); Settings → Voice & Audio points to the active artifact/concept.
- **Perception:** `raw-grid` (`dhash`, `A1..H8`, `dirty_tiles`, pure Rust), `tesseract` (TSV OCR), `rapidocr-uv`, `llama-mtmd-vlm` (`llama-mtmd-cli` + `mmproj*.gguf`).

## Contract

- Default stdout is compact **TOON**; pass `--json` for machine JSON.
- Exit codes: `0` success (including idempotent no-ops), `1` runtime error, `2` usage/flag error.
- TCP RPC (`--tcp`) permits only allowlisted bubble methods (`state`, `swarm`, `listen`, `stop`, `hide`, `show`, `ping`, `reset_session`, `get_history`, `list_sessions`, `switch_session`, `delete_session`, `list_projects`, `get_project`, `create_project`, `update_project`, `delete_project`, `list_skills`, `toggle_skill`, `install_skill`, `delete_skill`, `get_agent_config`, `set_agent_config`, `get_swarm_config`, `set_swarm_config`, `list_artifacts`, `get_artifact`, `install_artifact`, `delete_artifact`, `preview_artifact_job`, `run_artifact_job`, `install_artifact_dep`, `save_artifact_preset`, `delete_artifact_preset`, `artifact_storage`, `clean_artifact_storage`, `list_jobs`, `get_job`, `cancel_job`); `prompt` requires `--allow-prompt` or a bearer token.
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
