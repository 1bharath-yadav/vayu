//! Live model discovery for supported agent CLIs (`codex`, `claude`, `omp`, `opencode`, `agy`).
//! Reads local CLI caches directly where available (`codex`) and falls back to short-timeout CLI listing.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use vayu_core::env::find_binary;

const MAX_MODELS: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgentModelEntry {
    pub id: String,
    pub label: String,
}

fn push_unique(out: &mut Vec<AgentModelEntry>, id: &str, label: &str) {
    let id = id.trim();
    if id.is_empty() || out.len() >= MAX_MODELS || out.iter().any(|m| m.id == id) {
        return;
    }
    let lbl = label.trim();
    out.push(AgentModelEntry {
        id: id.to_string(),
        label: if lbl.is_empty() { id.to_string() } else { lbl.to_string() },
    });
}

fn run_with_timeout(bin: &std::path::Path, args: &[&str], timeout: Duration) -> Option<String> {
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::agent_stream::configure_process_group(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                if !st.success() {
                    return None;
                }
                let mut out = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    use std::io::Read;
                    let _ = stdout.read_to_string(&mut out);
                }
                return Some(out);
            }
            Ok(None) if start.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(30));
            }
            _ => {
                crate::agent_stream::kill_child_group(&mut child);
                return None;
            }
        }
    }
}

pub fn parse_codex_cache_json(raw: &str) -> Vec<AgentModelEntry> {
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(arr) = v.get("models").and_then(Value::as_array) {
        for m in arr {
            let slug = m
                .get("slug")
                .or_else(|| m.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let label = m
                .get("display_name")
                .or_else(|| m.get("name"))
                .and_then(Value::as_str)
                .unwrap_or(slug);
            push_unique(&mut out, slug, label);
        }
    }
    out
}

pub fn parse_opencode_models(raw: &str) -> Vec<AgentModelEntry> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.contains(' ') {
            continue;
        }
        push_unique(&mut out, t, t);
    }
    out
}

pub fn parse_agy_models(raw: &str) -> Vec<AgentModelEntry> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("Fetching ") {
            continue;
        }
        if let Some((id, label)) = t.split_once('\t') {
            push_unique(&mut out, id, label);
        } else if !t.contains(' ') {
            push_unique(&mut out, t, t);
        }
    }
    out
}

pub fn parse_omp_models(raw: &str) -> Vec<AgentModelEntry> {
    let mut out = Vec::new();
    let clean = crate::agent::strip_ansi(raw);
    for line in clean.lines() {
        let t = line.trim();
        if !t.starts_with('│') {
            continue;
        }
        let first = t.trim_start_matches('│').split('│').next().unwrap_or("").trim();
        if first.is_empty() || first == "model" || first.contains(' ') {
            continue;
        }
        push_unique(&mut out, first, first);
    }
    out
}

pub fn list_agent_models(agent: &str) -> Vec<AgentModelEntry> {
    match agent.trim().to_ascii_lowercase().as_str() {
        "codex" => {
            let home = std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from);
            if let Some(p) = home.map(|h| h.join(".codex").join("models_cache.json"))
                && let Ok(raw) = std::fs::read_to_string(p)
            {
                return parse_codex_cache_json(&raw);
            }
            Vec::new()
        }
        "claude" => ["fable", "opus", "sonnet", "haiku"]
            .into_iter()
            .map(|id| AgentModelEntry { id: id.into(), label: id.into() })
            .collect(),
        "opencode" => find_binary("opencode")
            .and_then(|bin| run_with_timeout(&bin, &["models"], Duration::from_secs(6)))
            .map(|s| parse_opencode_models(&s))
            .unwrap_or_default(),
        "agy" => find_binary("agy")
            .and_then(|bin| run_with_timeout(&bin, &["models"], Duration::from_secs(8)))
            .map(|s| parse_agy_models(&s))
            .unwrap_or_default(),
        "omp" => find_binary("omp")
            .and_then(|bin| run_with_timeout(&bin, &["models"], Duration::from_secs(6)))
            .map(|s| parse_omp_models(&s))
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_cli_model_outputs() {
        let codex = parse_codex_cache_json(r#"{"models":[{"slug":"gpt-6-luna"},{"slug":"codex-auto-review","display_name":"Auto Review"}]}"#);
        assert_eq!(codex.len(), 2);
        assert_eq!(codex[0].id, "gpt-6-luna");
        assert_eq!(codex[1].label, "Auto Review");

        let oc = parse_opencode_models("github-copilot/claude-sonnet-5\nnot a model\ngithub-copilot/gemini-4-neon\n");
        assert_eq!(oc.len(), 2);

        let agy = parse_agy_models("Fetching available models...\ngemini-helium-high\tGemini Helium (High)\n");
        assert_eq!(agy[0], AgentModelEntry { id: "gemini-helium-high".into(), label: "Gemini Helium (High)".into() });

        let omp = parse_omp_models("│ model │ context │\n│ gemini-4-hydrogen │ 1M │\n│ gemini-helium │ 1M │\n");
        assert_eq!(omp.len(), 2);
        assert_eq!(omp[0].id, "gemini-4-hydrogen");
    }
}
