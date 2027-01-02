//! Daemon config patch helpers, auth verification, and HUD formatting.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use serde_json::{Value, json};
use vayu_core::config::{Config, state_dir};
use vayu_core::fsm::VoicePhase;
use vayu_core::protocol::SwarmNode;
use vayu_core::{Result, VayuError};
use vayu_swarm::SwarmRegistry;

use crate::daemon::DaemonState;

pub fn voice_state_str(s: vayu_core::VoiceState) -> &'static str {
    match s {
        vayu_core::VoiceState::Idle => "IDLE",
        vayu_core::VoiceState::Listening => "LISTENING",
        vayu_core::VoiceState::Recording => "RECORDING",
        vayu_core::VoiceState::Processing => "PROCESSING",
        vayu_core::VoiceState::Speaking => "SPEAKING",
        vayu_core::VoiceState::Error => "ERROR",
    }
}

pub fn voice_phase_str(p: VoicePhase) -> &'static str {
    match p {
        VoicePhase::Idle => "idle",
        VoicePhase::Listening => "listening",
        VoicePhase::Recording => "recording",
        VoicePhase::Transcribing => "transcribing",
        VoicePhase::Thinking => "thinking",
        VoicePhase::ToolRunning => "tool_running",
        VoicePhase::Speaking => "speaking",
        VoicePhase::Error => "error",
    }
}

pub(crate) fn load_swarm_nodes_detail(cfg: &Config, session_filter: Option<&str>) -> Vec<Value> {
    let Ok(mut reg) = SwarmRegistry::load_default() else {
        return Vec::new();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    reg.refresh_stalls(now, cfg.swarm.stall_sec);
    let rows: Vec<_> = match session_filter {
        Some(sid) => reg.for_session(sid),
        None => reg.list().iter().collect(),
    };
    rows.into_iter()
        .map(|w| {
            json!({
                "id": w.id,
                "agent": w.agent,
                "status": if w.stalled { "stalled" } else { w.status.as_str() },
                "task": w.task,
                "stalled": w.stalled,
                "branch": w.branch,
                "session_id": w.session_id,
                "parent_id": w.parent_id,
            })
        })
        .collect()
}

pub(crate) fn load_swarm_nodes_for_session(cfg: &Config, session_id: &str) -> Vec<SwarmNode> {
    let Ok(mut reg) = SwarmRegistry::load_default() else {
        return Vec::new();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    reg.refresh_stalls(now, cfg.swarm.stall_sec);
    reg.to_hud_nodes_for_session(session_id)
}

pub(crate) fn count_active_swarm_workers() -> usize {
    let Ok(reg) = SwarmRegistry::load_default() else {
        return 0;
    };
    reg.list().iter().filter(|w| w.status != "stopped").count()
}

pub(crate) fn constant_time_eq(a: &str, b: &str) -> bool {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(crate) fn verify_token(cfg: &Config, provided: Option<&str>) -> bool {
    if cfg.daemon.auth_token.is_empty() {
        return true;
    }
    match provided {
        Some(tok) => constant_time_eq(tok, &cfg.daemon.auth_token),
        None => false,
    }
}

/// OpenCode server model: TCP uses the same optional server password check as local IPC.
/// When `auth_token` is set, callers must present a matching bearer token (constant-time).
#[allow(dead_code)]
pub(crate) fn verify_tcp_token(cfg: &Config, provided: Option<&str>) -> bool {
    !cfg.daemon.auth_token.trim().is_empty() && verify_token(cfg, provided)
}

/// OpenCode server model: once authenticated (or in open mode with startup warning),
/// `prompt` is allowed over TCP without a separate `--allow-prompt` gate.
#[allow(dead_code)]
pub fn is_tcp_prompt_allowed(_cfg: &Config) -> bool {
    true
}

pub(crate) fn preview_for_hud(text: &str) -> String {
    let single = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = single.chars().count();
    if count <= 160 {
        single
    } else {
        let head: String = single.chars().take(157).collect();
        format!("{head}...")
    }
}

pub fn pid_file_path() -> PathBuf {
    state_dir().join("daemon.pid")
}

pub fn session_file_path() -> PathBuf {
    state_dir().join("session.json")
}

pub fn format_prompt_with_context(
    instructions: &str,
    history: &[(String, String)],
    prompt: &str,
) -> String {
    let inst = instructions.trim();
    if inst.is_empty() && history.is_empty() {
        return prompt.to_string();
    }
    let mut out = String::new();
    if !inst.is_empty() {
        out.push_str("Project instructions:\n");
        out.push_str(inst);
        out.push_str("\n\n");
    }
    if !history.is_empty() {
        out.push_str("Recent conversation:\n");
        for (u, a) in history {
            out.push_str("User: ");
            out.push_str(u);
            out.push_str("\nAssistant: ");
            out.push_str(a);
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str("Current request:\n");
    out.push_str(prompt);
    out
}

pub fn resolve_effective_agent(
    explicit: Option<&str>,
    project_default: &str,
    cfg_default: &str,
) -> String {
    explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let p = project_default.trim();
            (!p.is_empty()).then_some(p)
        })
        .unwrap_or_else(|| cfg_default.trim())
        .to_string()
}

pub fn merge_json_object(base: &mut serde_json::Map<String, Value>, patch: &serde_json::Map<String, Value>) {
    for (k, v) in patch {
        match (base.get_mut(k), v) {
            (Some(Value::Object(b_map)), Value::Object(p_map)) => merge_json_object(b_map, p_map),
            _ => {
                base.insert(k.clone(), v.clone());
            }
        }
    }
}

pub fn apply_agent_config_patch(cfg: &mut Config, params: &Value) -> Result<()> {
    if let Some(def) = params.get("default_backend").and_then(Value::as_str) {
        let clean = def.trim().to_ascii_lowercase();
        if !crate::agent::SUPPORTED_AGENTS.contains(&clean.as_str()) {
            return Err(VayuError::InvalidArgs(format!(
                "unsupported agent '{clean}' (use: {})",
                crate::agent::SUPPORTED_AGENTS.join(", ")
            )));
        }
        cfg.voice.default_backend = clean;
    }

    let mut agents_val = serde_json::to_value(&cfg.agents)
        .map_err(|e| VayuError::Runtime(format!("serialize agents config: {e}")))?;
    if let Some(agents_map) = agents_val.as_object_mut() {
        if let Some(agent_name) = params.get("agent").and_then(Value::as_str) {
            let key = agent_name.trim().to_ascii_lowercase();
            if !crate::agent::SUPPORTED_AGENTS.contains(&key.as_str()) {
                return Err(VayuError::InvalidArgs(format!(
                    "unsupported agent '{key}' (use: {})",
                    crate::agent::SUPPORTED_AGENTS.join(", ")
                )));
            }
            if let Some(patch_obj) = params.get("config").and_then(Value::as_object)
                && let Some(target_obj) = agents_map.get_mut(&key).and_then(Value::as_object_mut)
            {
                merge_json_object(target_obj, patch_obj);
            }
        }
        if let Some(all_patch) = params.get("agents").and_then(Value::as_object) {
            merge_json_object(agents_map, all_patch);
        }
    }

    let updated: vayu_core::config::AgentsConfig = serde_json::from_value(agents_val)
        .map_err(|e| VayuError::InvalidArgs(format!("invalid agent config field: {e}")))?;
    cfg.agents = updated;
    Ok(())
}

pub const ALLOWED_API_KEYS: &[&str] = &[
    "GEMINI_API_KEY",
    "VAYU_LIVE_API_KEY",
    "OPENAI_API_KEY",
    "SARVAM_API_KEY",
];

pub const ALLOWED_BASE_URLS: &[&str] = &[
    "GEMINI_BASE_URL",
    "OPENAI_BASE_URL",
    "OLLAMA_HOST",
    "SARVAM_BASE_URL",
];

pub fn validate_base_url(name: &str, raw: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(VayuError::InvalidArgs(format!("{name} cannot contain whitespace or control chars")));
    }
    let valid_scheme = match name {
        "GEMINI_BASE_URL" | "OPENAI_BASE_URL" => {
            trimmed.starts_with("wss://") || trimmed.starts_with("ws://")
        }
        "SARVAM_BASE_URL" => trimmed.starts_with("https://") || trimmed.starts_with("http://"),
        "OLLAMA_HOST" => {
            trimmed.starts_with("http://")
                || trimmed.starts_with("https://")
                || trimmed.contains(':')
        }
        _ => false,
    };
    if !valid_scheme {
        let hint = match name {
            "GEMINI_BASE_URL" | "OPENAI_BASE_URL" => "use ws:// or wss://",
            "OLLAMA_HOST" => "use http://host:port or host:port",
            _ => "use http:// or https://",
        };
        return Err(VayuError::InvalidArgs(format!("invalid {name} '{trimmed}' ({hint})")));
    }
    Ok(())
}

pub fn live_config_snapshot_json(state: &DaemonState) -> Value {
    let base_url_entry = |name: &str| {
        let status = vayu_core::config::api_key_status(name);
        let value = vayu_core::config::resolve_env_value(&[name]).unwrap_or_default();
        json!({ "status": status, "value": value })
    };
    json!({
        "live": state.cfg.live,
        "feature_live_ws": true,
        "running": state.live_running,
        "camera_on": state.live_camera_on,
        "env_file": vayu_core::config::env_file_path().display().to_string(),
        "keys": {
            "GEMINI_API_KEY": vayu_core::config::api_key_status("GEMINI_API_KEY"),
            "VAYU_LIVE_API_KEY": vayu_core::config::api_key_status("VAYU_LIVE_API_KEY"),
            "OPENAI_API_KEY": vayu_core::config::api_key_status("OPENAI_API_KEY"),
            "SARVAM_API_KEY": vayu_core::config::api_key_status("SARVAM_API_KEY"),
        },
        "base_urls": {
            "GEMINI_BASE_URL": base_url_entry("GEMINI_BASE_URL"),
            "OPENAI_BASE_URL": base_url_entry("OPENAI_BASE_URL"),
            "OLLAMA_HOST": base_url_entry("OLLAMA_HOST"),
            "SARVAM_BASE_URL": base_url_entry("SARVAM_BASE_URL"),
        },
    })
}

pub fn apply_live_config_patch(cfg: &mut Config, params: &Value) -> Result<()> {
    let src = params.get("live").unwrap_or(params);
    if let Some(v) = src.get("enabled").and_then(Value::as_bool) {
        cfg.live.enabled = v;
    }
    if let Some(v) = src.get("provider").and_then(Value::as_str) {
        let p = v.trim().to_ascii_lowercase();
        if !matches!(p.as_str(), "gemini" | "ollama" | "openai" | "agent") {
            return Err(VayuError::InvalidArgs(format!(
                "unsupported live provider '{p}' (use gemini, ollama, openai, or agent)"
            )));
        }
        cfg.live.provider = p;
    }
    if let Some(v) = src.get("agent").and_then(Value::as_str) {
        let a = v.trim().to_ascii_lowercase();
        if !crate::agent::SUPPORTED_AGENTS.contains(&a.as_str()) {
            return Err(VayuError::InvalidArgs(format!(
                "unsupported live agent '{a}' (use: {})",
                crate::agent::SUPPORTED_AGENTS.join(", ")
            )));
        }
        cfg.live.agent = a;
    }
    if let Some(obj) = src.get("agent_profiles").and_then(Value::as_object) {
        for (name, val) in obj {
            let key = name.trim().to_ascii_lowercase();
            if !crate::agent::SUPPORTED_AGENTS.contains(&key.as_str()) {
                return Err(VayuError::InvalidArgs(format!(
                    "unsupported live agent_profiles key '{name}' (use: {})",
                    crate::agent::SUPPORTED_AGENTS.join(", ")
                )));
            }
            let prof: vayu_core::config::LiveAgentProfile = serde_json::from_value(val.clone())
                .map_err(|e| VayuError::InvalidArgs(format!("invalid live agent_profiles.{key}: {e}")))?;
            if !prof.effort.trim().is_empty()
                && !matches!(
                    prof.effort.trim().to_ascii_lowercase().as_str(),
                    "none" | "minimal" | "low" | "medium" | "high"
                )
            {
                return Err(VayuError::InvalidArgs(format!(
                    "unsupported effort '{}' for live agent_profiles.{key}",
                    prof.effort
                )));
            }
            cfg.live.agent_profiles.insert(key, prof);
        }
    }
    if let Some(v) = src.get("model").and_then(Value::as_str) {
        let m = v.trim();
        if m.is_empty() {
            return Err(VayuError::InvalidArgs("live model cannot be empty".into()));
        }
        cfg.live.model = m.to_string();
    }
    if let Some(v) = src.get("thinking_level").and_then(Value::as_str) {
        let tl = v.trim().to_ascii_lowercase();
        if !matches!(tl.as_str(), "minimal" | "low" | "medium" | "high") {
            return Err(VayuError::InvalidArgs(format!("unsupported thinking_level '{tl}'")));
        }
        cfg.live.thinking_level = tl;
    }
    if let Some(v) = src.get("max_frame_edge").and_then(Value::as_u64) {
        cfg.live.max_frame_edge = v.clamp(256, 4096) as u32;
    }
    if let Some(v) = src.get("jpeg_quality").and_then(Value::as_u64) {
        cfg.live.jpeg_quality = v.clamp(30, 100) as u8;
    }
    if let Some(v) = src.get("default_ttl_ms").and_then(Value::as_u64) {
        cfg.live.default_ttl_ms = v.min(600_000);
    }
    if let Some(v) = src.get("post_action_delay_ms").and_then(Value::as_u64) {
        cfg.live.post_action_delay_ms = v.min(5000);
    }
    if let Some(v) = src.get("proactive_video").and_then(Value::as_bool) {
        cfg.live.proactive_video = v;
    }
    if let Some(v) = src.get("coordinate_grid").and_then(Value::as_bool) {
        cfg.live.coordinate_grid = v;
    }
    if let Some(v) = src.get("duplex_mode").and_then(Value::as_str) {
        let dm = v.trim().to_ascii_lowercase();
        if !matches!(dm.as_str(), "half_duplex" | "full_duplex") {
            return Err(VayuError::InvalidArgs(format!(
                "unsupported duplex_mode '{dm}' (use half_duplex or full_duplex)"
            )));
        }
        cfg.live.duplex_mode = dm;
    }
    Ok(())
}

pub fn apply_swarm_config_patch(cfg: &mut Config, params: &Value) -> Result<()> {
    let mut swarm_val = serde_json::to_value(&cfg.swarm)
        .map_err(|e| VayuError::Runtime(format!("serialize swarm config: {e}")))?;
    if let (Some(base), Some(patch)) = (
        swarm_val.as_object_mut(),
        params
            .get("swarm")
            .and_then(Value::as_object)
            .or_else(|| params.as_object()),
    ) {
        // Replace maps/arrays wholesale (project_capacity, dispatch_rules, default_profiles)
        // so removing entries from the UI actually persists.
        for (k, v) in patch {
            base.insert(k.clone(), v.clone());
        }
    }
    let updated: vayu_core::config::SwarmConfig = serde_json::from_value(swarm_val)
        .map_err(|e| VayuError::InvalidArgs(format!("invalid swarm config field: {e}")))?;
    updated.validate().map_err(VayuError::InvalidArgs)?;
    cfg.swarm = updated;
    Ok(())
}

