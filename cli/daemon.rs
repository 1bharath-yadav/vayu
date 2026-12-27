//! Unified NDJSON RPC + HUD event bus daemon over `$XDG_RUNTIME_DIR/vayu.sock` (`0600`)
//! and optional allowlisted loopback TCP listener for the Android/Waydroid bubble.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, broadcast, oneshot};
use vayu_core::config::{Config, state_dir};
#[cfg(unix)]
use vayu_core::config::runtime_socket_path;
use vayu_core::fsm::{VoiceFsm, VoicePhase};
use vayu_core::protocol::{HudEvent, OverlayKind, OverlayShape, RpcRequest, RpcResponse, SwarmNode};
use vayu_core::{Result, SafetyPolicy, VayuError};
use vayu_platform::android::is_bubble_method_allowed;
use vayu_platform::{PlatformBackend, default_backend};
use vayu_swarm::SwarmRegistry;

const MAX_SESSION_TURNS: usize = 10;
const MAX_TURN_CHARS: usize = 600;
const MAX_RPC_LINE_BYTES: usize = 256 * 1024;
const MAX_SWARM_LINKS: usize = 24;
pub const SUSPEND_ACK_TIMEOUT_MS: u64 = 80;

pub struct DaemonState {
    pub cfg: Config,
    pub fsm: VoiceFsm,
    pub hud_hidden: bool,
    pub last_text: String,
    pub hub_seq: u64,
    pub session: String,
    pub session_title: String,
    pub project_id: String,
    pub history: Vec<(String, String)>,
    pub persist_session: bool,
    pub ducked: bool,
    pub aborted: bool,
    pub abort_signal: Arc<AtomicBool>,
    pub steer_queue: Vec<String>,
    pub swarm_link_seq: u64,
    pub swarm_links: Vec<(String, String, u64)>,
    pub active_annotations: HashMap<String, Option<Instant>>,
    pub suspend_ack_seq: u64,
    pub pending_suspend_acks: HashMap<u64, oneshot::Sender<()>>,
    pub pending_confirms: HashMap<String, oneshot::Sender<bool>>,
    pub readiness_cache: Option<Value>,
    pub live_running: bool,
    pub live_zoom_bounds: Option<[f32; 4]>,
    pub live_stop_tx: Option<oneshot::Sender<()>>,
    pub jobs: crate::jobs::JobStore,
    pub artifact_http_token: String,
    pub platform: Box<dyn PlatformBackend>,
    pub tx: broadcast::Sender<HudEvent>,
}

impl DaemonState {
    pub fn new(cfg: Config) -> Self {
        let (tx, _) = broadcast::channel(64);
        Self {
            cfg,
            fsm: VoiceFsm::default(),
            hud_hidden: false,
            last_text: "Ready".into(),
            hub_seq: 0,
            session: "default".into(),
            session_title: "New chat".into(),
            project_id: String::new(),
            history: Vec::new(),
            persist_session: false,
            ducked: false,
            aborted: false,
            abort_signal: Arc::new(AtomicBool::new(false)),
            steer_queue: Vec::new(),
            swarm_link_seq: 0,
            swarm_links: Vec::new(),
            active_annotations: HashMap::new(),
            suspend_ack_seq: 0,
            pending_suspend_acks: HashMap::new(),
            pending_confirms: HashMap::new(),
            readiness_cache: None,
            live_running: false,
            live_zoom_bounds: None,
            live_stop_tx: None,
            jobs: crate::jobs::JobStore::default(),
            artifact_http_token: crate::artifact_http::generate_session_token(),
            platform: default_backend(),
            tx,
        }
    }

    pub fn prune_expired_annotations(&mut self) {
        let now = Instant::now();
        self.active_annotations.retain(|_, exp| exp.is_none_or(|d| d > now));
    }

    pub fn has_active_annotations(&mut self) -> bool {
        self.prune_expired_annotations();
        !self.active_annotations.is_empty()
    }

    pub fn track_annotation(&mut self, shape: &OverlayShape) {
        self.prune_expired_annotations();
        let exp = (shape.ttl_ms > 0).then(|| Instant::now() + Duration::from_millis(shape.ttl_ms));
        self.active_annotations.insert(shape.id.clone(), exp);
    }

    pub fn clear_annotations(&mut self, id: Option<&str>) -> usize {
        self.prune_expired_annotations();
        match id {
            Some(target) => usize::from(self.active_annotations.remove(target).is_some()),
            None => {
                let n = self.active_annotations.len();
                self.active_annotations.clear();
                n
            }
        }
    }

    pub fn record_swarm_link(&mut self, from: String, to: String) -> u64 {
        self.swarm_link_seq += 1;
        let seq = self.swarm_link_seq;
        self.swarm_links.push((from.clone(), to.clone(), seq));
        if self.swarm_links.len() > MAX_SWARM_LINKS {
            let drop_n = self.swarm_links.len() - MAX_SWARM_LINKS;
            self.swarm_links.drain(..drop_n);
        }
        let _ = self.tx.send(HudEvent::SwarmLink { from, to });
        seq
    }

    pub fn load_session(&mut self) {
        let Ok(raw) = std::fs::read_to_string(session_file_path()) else {
            return;
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            return;
        };
        if let Some(id) = val.get("session").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            self.session = id.to_string();
        }
        if let Some(title) = val.get("title").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            self.session_title = title.to_string();
        }
        if let Some(pid) = val.get("project_id").and_then(Value::as_str) {
            self.project_id = pid.to_string();
        }
        if let Some(arr) = val.get("history").and_then(Value::as_array) {
            self.history = arr
                .iter()
                .filter_map(|e| {
                    let u = e.get(0)?.as_str()?;
                    let a = e.get(1)?.as_str()?;
                    Some((u.to_string(), a.to_string()))
                })
                .collect();
            if self.history.len() > MAX_SESSION_TURNS {
                let drop_n = self.history.len() - MAX_SESSION_TURNS;
                self.history.drain(..drop_n);
            }
        }
    }

    pub fn save_session(&self) {
        if !self.persist_session {
            return;
        }
        let path = session_file_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("json.tmp");
        let payload = json!({
            "session": self.session,
            "title": self.session_title,
            "project_id": self.project_id,
            "history": self.history,
        });
        if let Ok(bytes) = serde_json::to_vec(&payload)
            && std::fs::write(&tmp, bytes).is_ok()
        {
            let _ = std::fs::rename(&tmp, &path);
        }
        if !self.history.is_empty() {
            let prev = crate::sessions::load_session(&self.session);
            let _ = crate::sessions::save_session(&crate::sessions::SavedSession {
                id: self.session.clone(),
                title: self.session_title.clone(),
                project_id: self.project_id.clone(),
                pinned: prev.as_ref().is_some_and(|p| p.pinned),
                summary: prev.as_ref().map(|p| p.summary.clone()).unwrap_or_default(),
                notes: prev.as_ref().map(|p| p.notes.clone()).unwrap_or_default(),
                updated_at: crate::sessions::now_ms(),
                history: self.history.clone(),
            });
        }
    }

    pub fn reset_session_in_project(&mut self, custom_id: Option<&str>, project_id: Option<&str>) {
        // Persist any non-empty active session before clearing so history never drops a chat.
        if !self.history.is_empty() {
            self.save_session();
        }
        let next = custom_id
            .and_then(crate::sessions::sanitize_id)
            .unwrap_or_else(|| format!("s-{}", crate::sessions::now_ms()));
        self.session = next;
        self.session_title = "New chat".into();
        if let Some(pid) = project_id {
            self.project_id = pid.trim().to_string();
        }
        self.history.clear();
        self.last_text = "New session".into();
        self.hub_seq += 1;
        self.save_session();
        self.emit_state();
    }

    pub fn record_turn(&mut self, user: &str, reply: &str) {
        let clip = |s: &str| -> String {
            let trimmed = s.trim();
            if trimmed.chars().count() <= MAX_TURN_CHARS {
                trimmed.to_string()
            } else {
                let head: String = trimmed.chars().take(MAX_TURN_CHARS).collect();
                format!("{head}...")
            }
        };
        if self.history.is_empty() || self.session_title == "New chat" {
            self.session_title = crate::sessions::title_from_prompt(user);
        }
        self.history.push((clip(user), clip(reply)));
        if self.history.len() > MAX_SESSION_TURNS {
            let drop_n = self.history.len() - MAX_SESSION_TURNS;
            self.history.drain(..drop_n);
        }
        self.save_session();
    }

    pub fn snapshot_json(&self) -> Value {
        let workers = load_swarm_nodes(&self.cfg);
        json!({
            "session": self.session,
            "session_title": self.session_title,
            "project_id": self.project_id,
            "turns": self.history.len(),
            "voice": voice_state_str(self.fsm.state),
            "phase": voice_phase_str(self.fsm.phase),
            "ducked": self.ducked,
            "turn_id": self.fsm.turn_id,
            "seq": self.fsm.seq,
            "text": self.last_text,
            "hud_hidden": self.hud_hidden,
            "hub_seq": self.hub_seq,
            "platform": self.platform.name(),
            "workers": workers,
        })
    }

    pub fn emit_state(&self) {
        let _ = self.tx.send(HudEvent::State {
            session: self.session.clone(),
            voice: voice_state_str(self.fsm.state).into(),
            phase: voice_phase_str(self.fsm.phase).into(),
            ducked: self.ducked,
            turn_id: self.fsm.turn_id,
            text: self.last_text.clone(),
            user_text: String::new(),
            hub_seq: self.hub_seq,
        });
    }
}

fn voice_state_str(s: vayu_core::VoiceState) -> &'static str {
    match s {
        vayu_core::VoiceState::Idle => "IDLE",
        vayu_core::VoiceState::Listening => "LISTENING",
        vayu_core::VoiceState::Recording => "RECORDING",
        vayu_core::VoiceState::Processing => "PROCESSING",
        vayu_core::VoiceState::Speaking => "SPEAKING",
        vayu_core::VoiceState::Error => "ERROR",
    }
}

fn voice_phase_str(p: VoicePhase) -> &'static str {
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

fn load_swarm_nodes_detail(cfg: &Config) -> Vec<Value> {
    let Ok(mut reg) = SwarmRegistry::load_default() else {
        return Vec::new();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    reg.refresh_stalls(now, cfg.swarm.stall_sec);
    reg.list()
        .iter()
        .map(|w| {
            json!({
                "id": w.id,
                "agent": w.agent,
                "status": w.status,
                "task": w.task,
                "stalled": w.stalled,
                "branch": w.branch,
            })
        })
        .collect()
}

fn load_swarm_nodes(cfg: &Config) -> Vec<SwarmNode> {
    let Ok(mut reg) = SwarmRegistry::load_default() else {
        return Vec::new();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    reg.refresh_stalls(now, cfg.swarm.stall_sec);
    reg.to_hud_nodes()
}

fn constant_time_eq(a: &str, b: &str) -> bool {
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

fn verify_token(cfg: &Config, provided: Option<&str>) -> bool {
    if cfg.daemon.auth_token.is_empty() {
        return true;
    }
    match provided {
        Some(tok) => constant_time_eq(tok, &cfg.daemon.auth_token),
        None => false,
    }
}

pub fn is_tcp_prompt_allowed(cfg: &Config) -> bool {
    cfg.daemon.allow_tcp_prompt || !cfg.daemon.auth_token.is_empty()
}

fn preview_for_hud(text: &str) -> String {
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

const ALLOWED_API_KEYS: &[&str] = &[
    "GEMINI_API_KEY",
    "VAYU_LIVE_API_KEY",
    "OPENAI_API_KEY",
    "SARVAM_API_KEY",
];

pub fn live_config_snapshot_json(state: &DaemonState) -> Value {
    json!({
        "live": state.cfg.live,
        "feature_live_ws": cfg!(feature = "live-ws"),
        "running": state.live_running,
        "env_file": vayu_core::config::env_file_path().display().to_string(),
        "keys": {
            "GEMINI_API_KEY": vayu_core::config::api_key_status("GEMINI_API_KEY"),
            "VAYU_LIVE_API_KEY": vayu_core::config::api_key_status("VAYU_LIVE_API_KEY"),
            "OPENAI_API_KEY": vayu_core::config::api_key_status("OPENAI_API_KEY"),
            "SARVAM_API_KEY": vayu_core::config::api_key_status("SARVAM_API_KEY"),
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
        if !matches!(p.as_str(), "gemini" | "openai") {
            return Err(VayuError::InvalidArgs(format!("unsupported live provider '{p}' (use gemini or openai)")));
        }
        cfg.live.provider = p;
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

pub fn dispatch_rpc(state: &mut DaemonState, req: &RpcRequest, is_tcp: bool) -> RpcResponse {
    if !verify_token(&state.cfg, req.token.as_deref()) {
        return RpcResponse::err(
            &req.id,
            "unauthorized",
            "missing or invalid bearer token",
            Some("Pass matching daemon auth_token (VAYU_DAEMON_TOKEN).".into()),
        );
    }

    if is_tcp && !is_bubble_method_allowed(&req.method) {
        let hint = if req.method == "prompt" {
            "Start daemon with `vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt` or set VAYU_DAEMON_TOKEN."
        } else {
            "Desktop input and window RPCs are restricted to local Unix socket."
        };
        return RpcResponse::err(
            &req.id,
            "forbidden_tcp",
            format!("method '{}' is not allowed over TCP", req.method),
            Some(hint.into()),
        );
    }

    match req.method.as_str() {
        "ping" => RpcResponse::ok(&req.id, json!({ "pong": true, "platform": state.platform.name() })),
        "state" => RpcResponse::ok(&req.id, state.snapshot_json()),
        "swarm" => {
            let workers = load_swarm_nodes_detail(&state.cfg);
            let links: Vec<Value> = state
                .swarm_links
                .iter()
                .map(|(from, to, seq)| json!({ "from": from, "to": to, "seq": seq }))
                .collect();
            RpcResponse::ok(
                &req.id,
                json!({
                    "workers": workers,
                    "count": workers.len(),
                    "links": links,
                    "link_seq": state.swarm_link_seq,
                }),
            )
        }
        "listen" => {
            let provider = state.cfg.voice.stt_provider.clone();
            let has_mic = crate::voice_io::has_mic_recorder();
            let msg = if has_mic {
                format!("Mic ready ({provider}); pass {{\"record\":true}} to capture & transcribe")
            } else {
                format!("Client mic handles STT ({provider}); daemon accepts prompt text")
            };
            let mut snap = state.snapshot_json();
            snap["mic_available"] = json!(has_mic);
            snap["stt_provider"] = json!(provider);
            snap["text"] = json!(msg);
            snap["hint"] = json!("Pass {\"record\":true,\"seconds\":4} for desktop mic STT or send {\"method\":\"prompt\",\"params\":{\"text\":\"...\"}}.");
            RpcResponse::ok(&req.id, snap)
        }
        "get_history" => RpcResponse::ok(
            &req.id,
            json!({
                "session": state.session,
                "title": state.session_title,
                "project_id": state.project_id,
                "turns": state.history.len(),
                "history": state.history,
            }),
        ),
        "list_sessions" => {
            let pf = req.params.get("project_id").and_then(Value::as_str);
            let rows = crate::sessions::list_sessions(pf);
            RpcResponse::ok(&req.id, json!({ "sessions": rows, "count": rows.len() }))
        }
        "switch_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            match crate::sessions::load_session(id) {
                Some(rec) => {
                    state.session = rec.id;
                    state.session_title = rec.title;
                    state.project_id = rec.project_id;
                    state.history = rec.history;
                    state.last_text = state.session_title.clone();
                    state.hub_seq += 1;
                    state.save_session();
                    state.emit_state();
                    RpcResponse::ok(&req.id, json!({
                        "session": state.session,
                        "title": state.session_title,
                        "project_id": state.project_id,
                        "pinned": rec.pinned,
                        "summary": rec.summary,
                        "notes": rec.notes,
                        "turns": state.history.len(),
                        "history": state.history,
                    }))
                }
                None => RpcResponse::err(&req.id, "not_found", format!("session '{id}' not found"), None),
            }
        }
        "delete_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            match crate::sessions::delete_session(id) {
                Ok(deleted) => RpcResponse::ok(&req.id, json!({ "deleted": deleted, "id": id })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "rename_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            let title = req.params.get("title").and_then(Value::as_str).unwrap_or("");
            match crate::sessions::rename_session(id, title) {
                Ok(rec) => {
                    if state.session == rec.id { state.session_title = rec.title.clone(); }
                    RpcResponse::ok(&req.id, json!({ "session": rec }))
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "pin_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            let pinned = req.params.get("pinned").and_then(Value::as_bool).unwrap_or(true);
            match crate::sessions::pin_session(id, pinned) {
                Ok(rec) => RpcResponse::ok(&req.id, json!({ "session": rec })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "update_session_memory" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            let summary = req.params.get("summary").and_then(Value::as_str);
            let add_note = req.params.get("add_note").and_then(Value::as_str);
            let rm_idx = req.params.get("remove_note_idx").and_then(Value::as_u64).map(|n| n as usize);
            match crate::sessions::update_session_memory(id, summary, add_note, rm_idx) {
                Ok(rec) => RpcResponse::ok(&req.id, json!({ "session": rec })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "search_sessions" => {
            let q = req.params.get("query").and_then(Value::as_str).unwrap_or("");
            let rows = crate::sessions::search_sessions(q);
            RpcResponse::ok(&req.id, json!({ "sessions": rows, "count": rows.len() }))
        }
        "export_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            match crate::sessions::export_session_markdown(id) {
                Ok(markdown) => RpcResponse::ok(&req.id, json!({ "id": id, "markdown": markdown })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "get_catalog" => {
            let plat = req.params.get("platform").and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| crate::catalog::current_platform_key());
            RpcResponse::ok(&req.id, crate::catalog::get_catalog_payload(plat))
        }
        "install_catalog_item" => {
            let item_id = req.params.get("id").and_then(Value::as_str).unwrap_or("").trim();
            let plat = crate::catalog::current_platform_key();
            if cfg!(windows) {
                return RpcResponse::err(&req.id, "unsupported", "automatic sh install is unsupported on stock Windows", None);
            }
            match crate::catalog::resolve_catalog_install_cmd(item_id, plat) {
                Ok((label, script)) => {
                    let jid = state.jobs.next_id();
                    match state.jobs.start(
                        jid,
                        "catalog".into(),
                        item_id.into(),
                        format!("Install {label}"),
                        "sh".into(),
                        vec!["-c".into(), script],
                        "lines".into(),
                        String::new(),
                        None,
                    ) {
                        Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                        Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
                    }
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "list_projects" => {
            let rows = crate::sessions::list_project_summaries();
            RpcResponse::ok(&req.id, json!({ "projects": rows, "count": rows.len() }))
        }
        "get_project" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::sessions::get_project_detail(id) {
                Some((project, sessions)) => {
                    RpcResponse::ok(&req.id, json!({ "project": project, "sessions": sessions }))
                }
                None => RpcResponse::err(&req.id, "not_found", format!("project '{id}' not found"), None),
            }
        }
        "create_project" => {
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or("");
            let cwd = req.params.get("cwd").and_then(Value::as_str).unwrap_or("");
            let instructions = req.params.get("instructions").and_then(Value::as_str).unwrap_or("");
            let default_agent = req.params.get("default_agent").and_then(Value::as_str).unwrap_or("");
            match crate::sessions::create_project(name, cwd, instructions, default_agent) {
                Ok(proj) => RpcResponse::ok(&req.id, json!({ "project": proj })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "update_project" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let patch = crate::sessions::ProjectPatch {
                name: req.params.get("name").and_then(Value::as_str).map(String::from),
                cwd: req.params.get("cwd").and_then(Value::as_str).map(String::from),
                instructions: req.params.get("instructions").and_then(Value::as_str).map(String::from),
                default_agent: req.params.get("default_agent").and_then(Value::as_str).map(String::from),
            };
            match crate::sessions::update_project(id, patch) {
                Ok(proj) => RpcResponse::ok(&req.id, json!({ "project": proj })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "delete_project" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::sessions::delete_project(id) {
                Ok(res) => {
                    if res.deleted && state.project_id == res.id {
                        state.project_id.clear();
                        state.hub_seq += 1;
                        state.save_session();
                        state.emit_state();
                    }
                    RpcResponse::ok(&req.id, json!(res))
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "list_skills" => {
            let rows = crate::skills::list_skills(state.platform.name());
            RpcResponse::ok(&req.id, json!({ "skills": rows, "count": rows.len() }))
        }
        "toggle_skill" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let enabled = req.params.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            match crate::skills::set_skill_enabled(state.platform.name(), id, enabled) {
                Ok(skill) => RpcResponse::ok(&req.id, json!({ "skill": skill })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "install_skill" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or(id);
            let desc = req.params.get("description").and_then(Value::as_str).unwrap_or("");
            let source = req.params.get("source").and_then(Value::as_str).unwrap_or("local");
            let origin = req.params.get("origin").and_then(Value::as_str).unwrap_or("");
            let content = req.params.get("content").and_then(Value::as_str).unwrap_or("");
            match crate::skills::install_skill(id, name, desc, source, origin, content) {
                Ok(skill) => RpcResponse::ok(&req.id, json!({ "skill": skill })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "delete_skill" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::skills::delete_skill(state.platform.name(), id) {
                Ok(deleted) => RpcResponse::ok(&req.id, json!({ "deleted": deleted, "id": id })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "get_agent_config" => RpcResponse::ok(
            &req.id,
            json!({
                "default_backend": state.cfg.voice.default_backend,
                "supported_agents": crate::agent::SUPPORTED_AGENTS,
                "agents": state.cfg.agents,
            }),
        ),
        "set_agent_config" => {
            let mut next = state.cfg.clone();
            if let Err(e) = apply_agent_config_patch(&mut next, &req.params) {
                return RpcResponse::err(&req.id, e.code(), e.to_string(), None);
            }
            if let Err(e) = next.save() {
                return RpcResponse::err(
                    &req.id,
                    "io_error",
                    format!("failed to save config.toml: {e}"),
                    None,
                );
            }
            state.cfg = next;
            RpcResponse::ok(
                &req.id,
                json!({
                    "saved": true,
                    "default_backend": state.cfg.voice.default_backend,
                    "supported_agents": crate::agent::SUPPORTED_AGENTS,
                    "agents": state.cfg.agents,
                }),
            )
        }
        "get_swarm_config" => RpcResponse::ok(
            &req.id,
            json!({
                "swarm": state.cfg.swarm,
                "supported_agents": crate::agent::SUPPORTED_AGENTS,
            }),
        ),
        "set_swarm_config" => {
            let mut next = state.cfg.clone();
            if let Err(e) = apply_swarm_config_patch(&mut next, &req.params) {
                return RpcResponse::err(&req.id, e.code(), e.to_string(), None);
            }
            if let Err(e) = next.save() {
                return RpcResponse::err(
                    &req.id,
                    "io_error",
                    format!("failed to save config.toml: {e}"),
                    None,
                );
            }
            state.cfg = next;
            RpcResponse::ok(
                &req.id,
                json!({
                    "saved": true,
                    "swarm": state.cfg.swarm,
                    "supported_agents": crate::agent::SUPPORTED_AGENTS,
                }),
            )
        }
        "list_artifacts" => {
            let plat = req.params.get("platform").and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| crate::catalog::current_platform_key());
            RpcResponse::ok(&req.id, crate::artifacts::list_artifacts_payload_for(plat))
        }
        "get_artifact" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let plat = req.params.get("platform").and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| crate::catalog::current_platform_key());
            match crate::artifacts::get_artifact_for_platform(id, plat) {
                Ok((m, html)) => {
                    let bins = crate::artifacts::bin_status_map(&m);
                    let versions = crate::artifacts::bin_version_map(&m);
                    let saved = crate::artifacts::load_saved_presets(&m.id);
                    let http_url = m.has_html.then(|| crate::artifact_http::artifact_http_url(&m.id, &state.artifact_http_token));
                    RpcResponse::ok(
                        &req.id,
                        json!({
                            "manifest": m,
                            "html": html,
                            "bin_status": bins,
                            "bin_versions": versions,
                            "saved_presets": saved,
                            "http_url": http_url,
                        }),
                    )
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "install_artifact" => {
            let manifest_raw = req
                .params
                .get("manifest")
                .map(|v| {
                    if let Some(s) = v.as_str() {
                        s.to_string()
                    } else {
                        serde_json::to_string(v).unwrap_or_default()
                    }
                })
                .unwrap_or_default();
            let html = req.params.get("html").and_then(Value::as_str);
            let source = req.params.get("source").and_then(Value::as_str).unwrap_or("local");
            let origin = req.params.get("origin").and_then(Value::as_str).unwrap_or("");
            let assets = req.params.get("assets").and_then(Value::as_object).map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect::<std::collections::BTreeMap<String, String>>()
            });
            match crate::artifacts::install_artifact_bundle(&manifest_raw, html, assets.as_ref(), source, origin) {
                Ok(m) => {
                    let bins = crate::artifacts::bin_status_map(&m);
                    RpcResponse::ok(&req.id, json!({ "manifest": m, "bin_status": bins }))
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "delete_artifact" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::artifacts::delete_artifact(id) {
                Ok(deleted) => RpcResponse::ok(&req.id, json!({ "deleted": deleted, "id": id })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "save_artifact_preset" => {
            let aid = req.params.get("artifact_id").and_then(Value::as_str).unwrap_or("");
            let concept_id = req.params.get("concept_id").and_then(Value::as_str).unwrap_or("").to_string();
            let label = req.params.get("label").and_then(Value::as_str).unwrap_or("").to_string();
            let description = req.params.get("description").and_then(Value::as_str).unwrap_or("").to_string();
            let action = req.params.get("action").and_then(Value::as_str).unwrap_or("").to_string();
            let mut values = std::collections::BTreeMap::new();
            if let Some(obj) = req.params.get("values").and_then(Value::as_object) {
                for (k, v) in obj {
                    let s = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                    if !s.trim().is_empty() {
                        values.insert(k.clone(), s.trim().to_string());
                    }
                }
            }
            let sp = crate::artifacts::SavedPreset {
                id: req.params.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                concept_id,
                label,
                description,
                action,
                values,
            };
            match crate::artifacts::save_preset(aid, sp) {
                Ok(list) => RpcResponse::ok(&req.id, json!({ "saved_presets": list })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "delete_artifact_preset" => {
            let aid = req.params.get("artifact_id").and_then(Value::as_str).unwrap_or("");
            let cid = req.params.get("concept_id").and_then(Value::as_str).unwrap_or("");
            let pid = req.params.get("preset_id").and_then(Value::as_str).unwrap_or("");
            match crate::artifacts::delete_preset(aid, cid, pid) {
                Ok(deleted) => RpcResponse::ok(&req.id, json!({ "deleted": deleted })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "preview_artifact_job" | "run_artifact_job" => {
            let aid = req.params.get("artifact_id").and_then(Value::as_str).unwrap_or("");
            let (manifest, _) = match crate::artifacts::get_artifact_for_platform(aid, crate::catalog::current_platform_key()) {
                Ok(pair) => pair,
                Err(e) => return RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            };
            let is_preview = req.method == "preview_artifact_job";
            let job_id = if is_preview { "preview".into() } else { state.jobs.next_id() };
            let resolved = match crate::artifacts::resolve_invocation(&manifest, &req.params, &job_id) {
                Ok(r) => r,
                Err(e) => return RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            };
            match resolved {
                crate::artifacts::ResolvedInvocation::Batch { action, first_argv, steps } => {
                    let first_preview = format!("{} {}", action.bin, first_argv.join(" "));
                    if is_preview {
                        let preview = if steps.len() > 1 {
                            format!("# {} files (showing 1/{}):\n{first_preview}", steps.len(), steps.len())
                        } else {
                            first_preview
                        };
                        return RpcResponse::ok(&req.id, json!({
                            "bin": action.bin, "argv": first_argv, "preview": preview,
                            "count": steps.len(), "installed": vayu_core::env::has_binary(&action.bin),
                        }));
                    }
                    if !vayu_core::env::has_binary(&action.bin) {
                        return RpcResponse::err(
                            &req.id, "not_found", format!("binary '{}' is not installed on PATH", action.bin),
                            (!manifest.requires.install_hint.is_empty()).then(|| manifest.requires.install_hint.clone()),
                        );
                    }
                    let label = if steps.len() > 1 { format!("{} ({} files)", action.label, steps.len()) } else { action.label.clone() };
                    match state.jobs.start_batch(job_id, manifest.id, action.id, label, steps, action.progress, None) {
                        Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                        Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
                    }
                }
                crate::artifacts::ResolvedInvocation::Single { action, argv, out_path, cwd } => {
                    if is_preview {
                        let preview = format!("{} {}", action.bin, argv.join(" "));
                        return RpcResponse::ok(&req.id, json!({
                            "bin": action.bin, "argv": argv, "preview": preview,
                            "installed": vayu_core::env::has_binary(&action.bin),
                        }));
                    }
                    if !vayu_core::env::has_binary(&action.bin) {
                        return RpcResponse::err(
                            &req.id, "not_found", format!("binary '{}' is not installed on PATH", action.bin),
                            (!manifest.requires.install_hint.is_empty()).then(|| manifest.requires.install_hint.clone()),
                        );
                    }
                    match state.jobs.start(job_id, manifest.id, action.id, action.label, action.bin, argv, action.progress, out_path, cwd) {
                        Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                        Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
                    }
                }
            }
        }
        "install_artifact_dep" => {
            let aid = req.params.get("artifact_id").and_then(Value::as_str).unwrap_or("");
            let bin = req.params.get("bin").and_then(Value::as_str);
            let (manifest, _) = match crate::artifacts::get_artifact_for_platform(aid, crate::catalog::current_platform_key()) {
                Ok(pair) => pair,
                Err(e) => return RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            };
            let (label, script) = match crate::artifacts::resolve_install_script(&manifest, bin) {
                Ok(pair) => pair,
                Err(e) => return RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            };
            if !vayu_core::env::has_binary("sh") {
                return RpcResponse::err(&req.id, "unsupported", "POSIX 'sh' not found on PATH for running artifact install script", None);
            }
            let job_id = state.jobs.next_id();
            match state.jobs.start(
                job_id,
                manifest.id,
                "install-dep".into(),
                label,
                "sh".into(),
                vec!["-c".into(), script],
                "lines".into(),
                String::new(),
                None,
            ) {
                Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "artifact_storage" => RpcResponse::ok(&req.id, crate::artifacts::artifact_storage_stats()),
        "clean_artifact_storage" => {
            let include_shared = req.params.get("include_shared").and_then(Value::as_bool).unwrap_or(false);
            RpcResponse::ok(&req.id, crate::artifacts::clean_artifact_temp(include_shared))
        }
        "list_jobs" => {
            let jobs = state.jobs.list();
            state.jobs.persist();
            RpcResponse::ok(&req.id, json!({ "jobs": jobs, "count": jobs.len() }))
        }
        "get_job" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match state.jobs.get(id) {
                Some(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                None => RpcResponse::err(&req.id, "not_found", format!("job '{id}' not found"), None),
            }
        }
        "cancel_job" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match state.jobs.cancel(id) {
                Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "reset_session" => {
            let custom = req.params.get("session").and_then(Value::as_str);
            let proj = req.params.get("project_id").and_then(Value::as_str);
            if let Some(pid) = proj.map(str::trim).filter(|s| !s.is_empty())
                && crate::sessions::get_project(pid).is_none()
            {
                return RpcResponse::err(&req.id, "not_found", format!("project '{pid}' not found"), None);
            }
            state.reset_session_in_project(custom, proj);
            RpcResponse::ok(&req.id, state.snapshot_json())
        }
        "stop" => {
            let _ = state
                .fsm
                .transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), "Ready");
            state.last_text = "Ready".into();
            state.hub_seq += 1;
            state.emit_state();
            RpcResponse::ok(&req.id, state.snapshot_json())
        }
        "hide" => {
            state.hud_hidden = true;
            let _ = state.tx.send(HudEvent::HudHidden { hide: true });
            RpcResponse::ok(&req.id, json!({ "hud_hidden": true }))
        }
        "show" => {
            state.hud_hidden = false;
            let _ = state.tx.send(HudEvent::HudHidden { hide: false });
            RpcResponse::ok(&req.id, json!({ "hud_hidden": false }))
        }
        "toggle_hud" => {
            state.hud_hidden = !state.hud_hidden;
            let _ = state
                .tx
                .send(HudEvent::HudHidden { hide: state.hud_hidden });
            RpcResponse::ok(&req.id, json!({ "hud_hidden": state.hud_hidden }))
        }
        "swarm_link" => {
            let from = req
                .params
                .get("from")
                .and_then(Value::as_str)
                .unwrap_or("parent")
                .to_string();
            let to = req
                .params
                .get("to")
                .and_then(Value::as_str)
                .unwrap_or("worker")
                .to_string();
            let seq = state.record_swarm_link(from.clone(), to.clone());
            RpcResponse::ok(&req.id, json!({ "from": from, "to": to, "seq": seq }))
        }
        "abort" => {
            state.aborted = true;
            state.abort_signal.store(true, Ordering::Relaxed);
            let _ = state.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), "Aborted");
            state.last_text = "Aborted".into();
            state.hub_seq += 1;
            state.emit_state();
            let _ = state.tx.send(HudEvent::Audit { op: "abort".into(), ctx: "user".into() });
            RpcResponse::ok(&req.id, json!({ "ok": true, "aborted": true }))
        }
        "interrupt" => {
            state.aborted = false;
            state.abort_signal.store(false, Ordering::Relaxed);
            let _ = state.fsm.transition(vayu_core::VoiceState::Listening, Some(VoicePhase::Listening), "Interrupted");
            state.last_text = "Interrupted".into();
            state.hub_seq += 1;
            state.emit_state();
            RpcResponse::ok(&req.id, json!({ "ok": true, "interrupted": true }))
        }
        "steer" => {
            let note = req
                .params
                .get("note")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if note.is_empty() {
                return RpcResponse::err(&req.id, "invalid_args", "steer note is required", None);
            }
            state.steer_queue.push(note.clone());
            let _ = state.tx.send(HudEvent::Audit { op: "steer".into(), ctx: note.clone() });
            RpcResponse::ok(&req.id, json!({ "ok": true, "queued": state.steer_queue.len(), "note": note }))
        }
        "safety_status" => RpcResponse::ok(
            &req.id,
            json!({
                "mode": state.cfg.gate.mode,
                "aborted": state.aborted,
                "steer_queued": state.steer_queue.len(),
                "deny_apps": state.cfg.gate.deny_apps.len(),
                "patterns": state.cfg.gate.patterns.len(),
            }),
        ),
        "windows" => match state.platform.list_windows() {
            Ok(list) => RpcResponse::ok(&req.id, json!({ "windows": list })),
            Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
        },
        "safety_check" => {
            let pol = SafetyPolicy::new(state.cfg.gate.clone());
            let app = req.params.get("app").and_then(Value::as_str).unwrap_or("");
            let title = req.params.get("title").and_then(Value::as_str).unwrap_or("");
            let cmd = req.params.get("cmd").and_then(Value::as_str).unwrap_or("");
            let text = req.params.get("text").and_then(Value::as_str).unwrap_or("");
            let d = pol.evaluate(app, title, cmd, text);
            RpcResponse::ok(&req.id, serde_json::to_value(d).unwrap_or(Value::Null))
        }
        "draw" => {
            let kind = match req.params.get("kind").and_then(Value::as_str) {
                Some(raw) => match OverlayKind::parse(raw) {
                    Some(k) => k,
                    None => {
                        return RpcResponse::err(
                            &req.id,
                            "invalid_args",
                            format!("unknown overlay kind '{raw}'"),
                            Some("Valid kinds: box, circle, arrow, underline, text, badge, pointer".into()),
                        );
                    }
                },
                None => OverlayKind::Box,
            };
            let coord = |key: &str, default: f32| -> std::result::Result<f32, RpcResponse> {
                let v = req.params.get(key).and_then(Value::as_f64).unwrap_or(default as f64) as f32;
                if !v.is_finite() {
                    return Err(RpcResponse::err(&req.id, "invalid_args", format!("'{key}' must be finite"), None));
                }
                Ok(v.clamp(0.0, 1000.0))
            };
            let (x, y, w, h) = match (coord("x", 100.0), coord("y", 100.0), coord("w", 200.0), coord("h", 80.0)) {
                (Ok(x), Ok(y), Ok(w), Ok(h)) => (x, y, w, h),
                (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, Err(e), _) | (_, _, _, Err(e)) => return e,
            };
            let id = req
                .params
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("ann-{}", crate::sessions::now_ms()));
            let explicit_ttl = req.params.get("ttl_ms").and_then(Value::as_u64);
            let ttl_ms = crate::reflex::resolve_overlay_ttl_ms(&state.cfg, explicit_ttl);
            let shape = OverlayShape {
                id: id.clone(),
                kind,
                x,
                y,
                w,
                h,
                label: req.params.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                color: req.params.get("color").and_then(Value::as_str).unwrap_or("#D97757").to_string(),
                ttl_ms,
            };
            state.track_annotation(&shape);
            let active_count = state.active_annotations.len();
            let _ = state.tx.send(HudEvent::DrawOverlay(shape));
            RpcResponse::ok(
                &req.id,
                json!({
                    "ok": true,
                    "id": id,
                    "kind": kind.as_str(),
                    "ttl_ms": ttl_ms,
                    "active_count": active_count,
                }),
            )
        }
        "clear_overlay" => {
            let id = req
                .params
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let cleared = state.clear_annotations(id.as_deref());
            let active_count = state.active_annotations.len();
            let _ = state.tx.send(HudEvent::ClearOverlay { id: id.clone() });
            RpcResponse::ok(
                &req.id,
                json!({ "ok": true, "id": id, "cleared": cleared, "active_count": active_count }),
            )
        }
        "overlay_status" => {
            state.prune_expired_annotations();
            RpcResponse::ok(
                &req.id,
                json!({
                    "active_count": state.active_annotations.len(),
                    "suspend_ack_seq": state.suspend_ack_seq,
                }),
            )
        }
        "overlay_suspended" => {
            let ack_id = req.params.get("ack_id").and_then(Value::as_u64).unwrap_or(0);
            let matched = if let Some(tx) = state.pending_suspend_acks.remove(&ack_id) {
                let _ = tx.send(());
                true
            } else {
                false
            };
            RpcResponse::ok(&req.id, json!({ "ok": true, "ack_id": ack_id, "matched": matched }))
        }
        "resume_overlay" => {
            let _ = state.tx.send(HudEvent::ResumeOverlay);
            RpcResponse::ok(&req.id, json!({ "ok": true }))
        }
        "confirm_reply" => {
            let req_id = req.params.get("req_id").and_then(Value::as_str).unwrap_or("").to_string();
            let approved = req.params.get("approved").and_then(Value::as_bool).unwrap_or(false);
            let matched = if let Some(tx) = state.pending_confirms.remove(&req_id) {
                let _ = tx.send(approved);
                true
            } else {
                false
            };
            // Always broadcast ConfirmResolved so HUD and main window both dismiss the prompt.
            let _ = state.tx.send(HudEvent::ConfirmResolved { req_id: req_id.clone(), approved });
            RpcResponse::ok(&req.id, json!({ "ok": true, "req_id": req_id, "approved": approved, "matched": matched }))
        }
        "live_status" => RpcResponse::ok(&req.id, crate::live_runner::live_status_json(state)),
        "live_stop" => RpcResponse::ok(&req.id, crate::live_runner::stop_live_session(state)),
        "get_live_config" => RpcResponse::ok(&req.id, live_config_snapshot_json(state)),
        "set_live_config" => {
            let mut next = state.cfg.clone();
            if let Err(e) = apply_live_config_patch(&mut next, &req.params) {
                return RpcResponse::err(&req.id, e.code(), e.to_string(), None);
            }
            if let Err(e) = next.save() {
                return RpcResponse::err(&req.id, "io_error", format!("failed to save config.toml: {e}"), None);
            }
            state.cfg = next;
            let mut out = live_config_snapshot_json(state);
            out["saved"] = json!(true);
            RpcResponse::ok(&req.id, out)
        }
        "set_api_key" => {
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if !ALLOWED_API_KEYS.contains(&name) {
                return RpcResponse::err(
                    &req.id,
                    "invalid_args",
                    format!("unsupported API key '{name}'"),
                    Some(format!("Allowed: {}", ALLOWED_API_KEYS.join(", "))),
                );
            }
            let clear = req.params.get("clear").and_then(Value::as_bool).unwrap_or(false);
            let value = if clear {
                None
            } else {
                req.params.get("value").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
            };
            let path = vayu_core::config::env_file_path();
            if let Err(e) = vayu_core::config::set_env_file_key_at(&path, name, value) {
                return RpcResponse::err(&req.id, "io_error", format!("failed to save env file: {e}"), None);
            }
            let mut out = live_config_snapshot_json(state);
            out["saved"] = json!(true);
            out["name"] = json!(name);
            out["status"] = json!(vayu_core::config::api_key_status(name));
            RpcResponse::ok(&req.id, out)
        }
        "get_system_info" => RpcResponse::ok(
            &req.id,
            crate::sys_rpc::system_info_json(&state.cfg, state.platform.name()),
        ),
        "check_readiness" => {
            let refresh = req.params.get("refresh").and_then(Value::as_bool).unwrap_or(false);
            if !refresh && let Some(cached) = &state.readiness_cache {
                return RpcResponse::ok(&req.id, cached.clone());
            }
            let res = crate::sys_rpc::probe_readiness(&state.cfg);
            state.readiness_cache = Some(res.clone());
            RpcResponse::ok(&req.id, res)
        }
        "get_app_config" => RpcResponse::ok(&req.id, crate::sys_rpc::app_config_json(&state.cfg)),
        "set_app_config" => {
            let mut next = state.cfg.clone();
            if let Err(e) = crate::sys_rpc::apply_app_config_patch(&mut next, &req.params) {
                return RpcResponse::err(&req.id, e.code(), e.to_string(), None);
            }
            if let Err(e) = next.save() {
                return RpcResponse::err(&req.id, "io_error", format!("failed to save config.toml: {e}"), None);
            }
            state.cfg = next;
            let mut out = crate::sys_rpc::app_config_json(&state.cfg);
            out["saved"] = json!(true);
            RpcResponse::ok(&req.id, out)
        }
        "get_autostart" => RpcResponse::ok(&req.id, crate::sys_rpc::get_autostart_json()),
        "set_autostart" => {
            let enabled = req.params.get("enabled").and_then(Value::as_bool).unwrap_or(false);
            match crate::sys_rpc::set_autostart(enabled) {
                Ok(v) => RpcResponse::ok(&req.id, v),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "export_config" => RpcResponse::ok(&req.id, crate::sys_rpc::export_redacted_config_json(&state.cfg)),
        "stage_attachment" => {
            let kind = req.params.get("kind").and_then(Value::as_str).unwrap_or("large_text");
            let session_id = req.params.get("session_id").and_then(Value::as_str).unwrap_or(&state.session);
            let res = match kind {
                "clipboard_image" => crate::attachments::stage_clipboard_image(),
                "screen_capture" => crate::attachments::stage_screen_capture(),
                "upload" => {
                    let name = req.params.get("name").and_then(Value::as_str).unwrap_or("file.bin");
                    let mime = req.params.get("mime").and_then(Value::as_str).unwrap_or("application/octet-stream");
                    let data = req.params.get("data_b64").and_then(Value::as_str).unwrap_or("");
                    crate::attachments::stage_upload_bytes(session_id, name, mime, data)
                }
                _ => {
                    let text = req.params.get("text").and_then(Value::as_str).unwrap_or("");
                    let name = req.params.get("name").and_then(Value::as_str);
                    crate::attachments::stage_large_text(session_id, text, name)
                }
            };
            match res {
                Ok(att) => RpcResponse::ok(&req.id, json!({ "attachment": att })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "list_files" => {
            let query = req.params.get("query").and_then(Value::as_str).unwrap_or("");
            let pid = req.params.get("project_id").and_then(Value::as_str).unwrap_or(&state.project_id);
            let cwd = if pid.is_empty() {
                None
            } else {
                crate::sessions::get_project(pid)
                    .filter(|p| !p.cwd.is_empty())
                    .map(|p| PathBuf::from(p.cwd))
            };
            RpcResponse::ok(&req.id, crate::attachments::list_workspace_files(cwd.as_deref(), query))
        }
        other => RpcResponse::err(
            &req.id,
            "unknown_method",
            format!("unknown RPC method '{other}'"),
            Some("Available: ping, state, swarm, prompt, listen, stop, hide, show, toggle_hud, draw, clear_overlay, overlay_status, overlay_suspended, suspend_overlay, resume_overlay, confirm_reply, live_start, live_stop, live_status, get_live_config, set_live_config, set_api_key, get_system_info, check_readiness, get_app_config, set_app_config, get_autostart, set_autostart, export_config, swarm_link, windows, safety_check".into()),
        ),
    }
}

/// Request `vayu-ui` to hide active annotations before screen capture (`80 ms` fail-open).
/// Short-circuits with `0 ms` overhead when no annotations are active.
/// Always pair with [`resume_overlay_after_capture`] (or call on timeout automatically).
pub async fn suspend_overlay_for_capture(state: &Arc<Mutex<DaemonState>>) -> (Option<u64>, bool) {
    let (ack_id, rx) = {
        let mut st = state.lock().await;
        if !st.has_active_annotations() {
            return (None, false);
        }
        st.suspend_ack_seq = st.suspend_ack_seq.wrapping_add(1).max(1);
        let id = st.suspend_ack_seq;
        let (tx, rx) = oneshot::channel();
        st.pending_suspend_acks.insert(id, tx);
        let _ = st.tx.send(HudEvent::SuspendOverlay { ack_id: id });
        (id, rx)
    };
    match tokio::time::timeout(Duration::from_millis(SUSPEND_ACK_TIMEOUT_MS), rx).await {
        Ok(Ok(())) => (Some(ack_id), false),
        _ => {
            let mut st = state.lock().await;
            st.pending_suspend_acks.remove(&ack_id);
            (Some(ack_id), true)
        }
    }
}

pub async fn resume_overlay_after_capture(state: &Arc<Mutex<DaemonState>>, ack_id: Option<u64>) {
    if ack_id.is_some() {
        let st = state.lock().await;
        let _ = st.tx.send(HudEvent::ResumeOverlay);
    }
}

#[allow(dead_code)]
pub async fn with_overlay_suspended<F, Fut, T>(state: &Arc<Mutex<DaemonState>>, capture: F) -> T
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let (ack_id, _) = suspend_overlay_for_capture(state).await;
    let out = capture().await;
    resume_overlay_after_capture(state, ack_id).await;
    out
}

async fn handle_stream<R, W>(
    reader: R,
    mut writer: W,
    state: Arc<Mutex<DaemonState>>,
    is_tcp: bool,
) where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let mut buf_reader = BufReader::new(reader);
    loop {
        let mut line = String::new();
        let n = match tokio::io::AsyncReadExt::take(&mut buf_reader, (MAX_RPC_LINE_BYTES + 1) as u64)
            .read_line(&mut line)
            .await
        {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if n > MAX_RPC_LINE_BYTES && !line.ends_with('\n') {
            let resp = RpcResponse::err(
                "?",
                "invalid_args",
                format!("request exceeds {MAX_RPC_LINE_BYTES} byte limit"),
                None,
            );
            let _ = write_json_line(&mut writer, &resp).await;
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: RpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let resp = RpcResponse::err("?", "invalid_json", e.to_string(), None);
                if write_json_line(&mut writer, &resp).await.is_err() {
                    break;
                }
                continue;
            }
        };

        if req.method == "subscribe" && !is_tcp {
            let (mut rx, init_state, init_workers, init_hidden) = {
                let st = state.lock().await;
                let s = HudEvent::State {
                    session: st.session.clone(),
                    voice: voice_state_str(st.fsm.state).into(),
                    phase: voice_phase_str(st.fsm.phase).into(),
                    ducked: st.ducked,
                    turn_id: st.fsm.turn_id,
                    text: st.last_text.clone(),
                    user_text: String::new(),
                    hub_seq: st.hub_seq,
                };
                let w = load_swarm_nodes(&st.cfg);
                (st.tx.subscribe(), s, w, st.hud_hidden)
            };
            if write_json_line(&mut writer, &init_state).await.is_err() {
                break;
            }
            if !init_workers.is_empty()
                && write_json_line(&mut writer, &HudEvent::Swarm { workers: init_workers })
                    .await
                    .is_err()
            {
                break;
            }
            if write_json_line(&mut writer, &HudEvent::HudHidden { hide: init_hidden })
                .await
                .is_err()
            {
                break;
            }
            while let Ok(ev) = rx.recv().await {
                if write_json_line(&mut writer, &ev).await.is_err() {
                    break;
                }
            }
            break;
        }

        if req.method == "prompt" {
            let resp = handle_prompt_rpc(&state, &req, is_tcp).await;
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "listen" && req.params.get("record").and_then(Value::as_bool).unwrap_or(false) {
            let resp = handle_listen_rpc(&state, &req, is_tcp).await;
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "speak" {
            let resp = handle_speak_rpc(&state, &req, is_tcp).await;
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "live_start" {
            let token_ok = {
                let st = state.lock().await;
                (!is_tcp || is_bubble_method_allowed(&req.method)) && verify_token(&st.cfg, req.token.as_deref())
            };
            let resp = if !token_ok {
                RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None)
            } else {
                match crate::live_runner::start_live_session(&state).await {
                    Ok(v) => RpcResponse::ok(&req.id, v),
                    Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
                }
            };
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "suspend_overlay" && !is_tcp {
            let token_ok = {
                let st = state.lock().await;
                verify_token(&st.cfg, req.token.as_deref())
            };
            let resp = if !token_ok {
                RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None)
            } else {
                let (ack_id, timed_out) = suspend_overlay_for_capture(&state).await;
                if timed_out {
                    // Fail-open guardrail: ensure ResumeOverlay still fires so UI never stays hidden.
                    resume_overlay_after_capture(&state, ack_id).await;
                }
                RpcResponse::ok(
                    &req.id,
                    json!({
                        "ok": true,
                        "suspended": ack_id.is_some() && !timed_out,
                        "ack_id": ack_id,
                        "timed_out": timed_out,
                    }),
                )
            };
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "check_readiness" {
            let refresh = req.params.get("refresh").and_then(Value::as_bool).unwrap_or(false);
            let (token_ok, cached, cfg_clone) = {
                let st = state.lock().await;
                (
                    verify_token(&st.cfg, req.token.as_deref()),
                    if refresh { None } else { st.readiness_cache.clone() },
                    st.cfg.clone(),
                )
            };
            let resp = if !token_ok {
                RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None)
            } else if let Some(c) = cached {
                RpcResponse::ok(&req.id, c)
            } else {
                // Probe external tools off the RPC lock so vayu.sock stays responsive.
                let probed = tokio::task::spawn_blocking(move || crate::sys_rpc::probe_readiness(&cfg_clone))
                    .await
                    .unwrap_or_else(|e| json!({ "checks": [], "error": e.to_string() }));
                let mut st = state.lock().await;
                st.readiness_cache = Some(probed.clone());
                RpcResponse::ok(&req.id, probed)
            };
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        let resp = {
            let mut st = state.lock().await;
            dispatch_rpc(&mut st, &req, is_tcp)
        };
        if write_json_line(&mut writer, &resp).await.is_err() {
            break;
        }
    }
}

async fn handle_listen_rpc(
    state: &Arc<Mutex<DaemonState>>,
    req: &RpcRequest,
    is_tcp: bool,
) -> RpcResponse {
    if is_tcp {
        return RpcResponse::err(&req.id, "forbidden_tcp", "desktop mic capture is Unix-socket only", None);
    }
    let (cfg, token_ok) = {
        let st = state.lock().await;
        (st.cfg.clone(), verify_token(&st.cfg, req.token.as_deref()))
    };
    if !token_ok {
        return RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None);
    }
    let provider = req.params.get("stt_provider").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&cfg.voice.stt_provider).to_string();
    let model = req.params.get("stt_model").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(String::from);
    let lang = req.params.get("lang").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&cfg.voice.stt_language).to_string();
    let seconds = req.params.get("seconds").and_then(Value::as_u64).unwrap_or(4).clamp(1, 15) as u32;
    {
        let mut st = state.lock().await;
        let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(VoicePhase::Recording), "Listening…");
        st.last_text = "Listening…".into();
        st.emit_state();
    }
    let level_tx = state.lock().await.tx.clone();
    let p_clone = provider.clone();
    let l_clone = lang.clone();
    let res = tokio::task::spawn_blocking(move || {
        crate::voice_io::record_and_transcribe_with_levels(&cfg, &p_clone, model.as_deref(), &l_clone, seconds, move |value| {
            let _ = level_tx.send(HudEvent::Level { value });
        })
    }).await;
    let mut st = state.lock().await;
    match res {
        Ok(Ok(transcript)) => {
            let trimmed = transcript.trim().to_string();
            let note = if trimmed.is_empty() { "No speech detected".to_string() } else { trimmed.clone() };
            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), &note);
            st.last_text = note.clone();
            st.emit_state();
            RpcResponse::ok(&req.id, json!({ "mic_available": true, "stt_provider": provider, "transcript": trimmed, "text": note }))
        }
        Ok(Err(e)) => {
            let msg = e.to_string();
            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), &msg);
            st.last_text = msg.clone();
            st.emit_state();
            RpcResponse::err(&req.id, e.code(), msg, None)
        }
        Err(e) => {
            let msg = format!("mic task failed: {e}");
            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), &msg);
            st.emit_state();
            RpcResponse::err(&req.id, "runtime", msg, None)
        }
    }
}

async fn handle_speak_rpc(
    state: &Arc<Mutex<DaemonState>>,
    req: &RpcRequest,
    is_tcp: bool,
) -> RpcResponse {
    if is_tcp {
        return RpcResponse::err(&req.id, "forbidden_tcp", "desktop TTS playback is Unix-socket only", None);
    }
    let (cfg, token_ok) = {
        let st = state.lock().await;
        (st.cfg.clone(), verify_token(&st.cfg, req.token.as_deref()))
    };
    if !token_ok {
        return RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None);
    }
    let text = req.params.get("text").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if text.is_empty() {
        return RpcResponse::err(&req.id, "invalid_args", "missing 'text' for speak", None);
    }
    let provider = req.params.get("tts_provider").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&cfg.tts.provider).to_string();
    let model = req.params.get("tts_model").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(String::from);
    let voice = req.params.get("tts_voice").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(String::from);
    let lang = req.params.get("lang").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&cfg.tts.sarvam_language_code).to_string();
    {
        let mut st = state.lock().await;
        let _ = st.fsm.transition(vayu_core::VoiceState::Speaking, Some(VoicePhase::Speaking), &preview_for_hud(&text));
        st.last_text = preview_for_hud(&text);
        st.emit_state();
    }
    let p_clone = provider.clone();
    let t_clone = text.clone();
    let res = tokio::task::spawn_blocking(move || {
        crate::voice_io::speak_text(&cfg, &p_clone, model.as_deref(), voice.as_deref(), &lang, &t_clone)
    }).await;
    let mut st = state.lock().await;
    let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), "Ready");
    st.last_text = "Ready".into();
    st.emit_state();
    match res {
        Ok(Ok(())) => RpcResponse::ok(&req.id, json!({ "played": true, "tts_provider": provider, "text": text })),
        Ok(Err(e)) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
        Err(e) => RpcResponse::err(&req.id, "runtime", format!("tts task failed: {e}"), None),
    }
}

async fn handle_prompt_rpc(
    state: &Arc<Mutex<DaemonState>>,
    req: &RpcRequest,
    is_tcp: bool,
) -> RpcResponse {
    let (cfg, token_ok, tcp_ok) = {
        let st = state.lock().await;
        let tok = verify_token(&st.cfg, req.token.as_deref());
        (st.cfg.clone(), tok, !is_tcp || is_tcp_prompt_allowed(&st.cfg))
    };
    if !token_ok {
        return RpcResponse::err(
            &req.id,
            "unauthorized",
            "missing or invalid bearer token",
            Some("Pass matching daemon auth_token (VAYU_DAEMON_TOKEN).".into()),
        );
    }
    if !tcp_ok {
        return RpcResponse::err(
            &req.id,
            "forbidden_tcp",
            "method 'prompt' is disabled over TCP by default",
            Some("Start daemon with `vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt` or set VAYU_DAEMON_TOKEN.".into()),
        );
    }
    let prompt_text = req
        .params
        .get("text")
        .or_else(|| req.params.get("prompt"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if prompt_text.is_empty() {
        return RpcResponse::err(&req.id, "invalid_args", "prompt text is required", None);
    }
    let agent_opt = req
        .params
        .get("agent")
        .and_then(Value::as_str)
        .map(String::from);
    let timeout_sec = req
        .params
        .get("timeout_sec")
        .and_then(Value::as_u64)
        .unwrap_or(120)
        .clamp(5, 300);

    let reset_req = req.params.get("reset").and_then(Value::as_bool).unwrap_or(false);
    let session_req = req.params.get("session").and_then(Value::as_str);
    let project_req = req.params.get("project_id").and_then(Value::as_str);

    if let Some(pid) = project_req.map(str::trim).filter(|s| !s.is_empty())
        && crate::sessions::get_project(pid).is_none()
    {
        return RpcResponse::err(&req.id, "not_found", format!("project '{pid}' not found"), None);
    }

        let (full_prompt, effective_agent, project_cwd, scratch_dir, abort_sig) = {
        let mut st = state.lock().await;
        if reset_req || session_req.is_some_and(|s| !s.trim().is_empty() && s.trim() != st.session) {
            st.reset_session_in_project(session_req, project_req);
        } else if let Some(pid) = project_req {
            st.project_id = pid.trim().to_string();
        }
        let active_proj = (!st.project_id.is_empty())
            .then(|| crate::sessions::get_project(&st.project_id))
            .flatten();
        let proj_inst = active_proj.as_ref().map(|p| p.instructions.as_str()).unwrap_or("");
        let proj_agent = active_proj.as_ref().map(|p| p.default_agent.as_str()).unwrap_or("");
        let proj_cwd = active_proj
            .as_ref()
            .filter(|p| !p.cwd.is_empty())
            .map(|p| PathBuf::from(&p.cwd));
        let label = resolve_effective_agent(agent_opt.as_deref(), proj_agent, &cfg.voice.default_backend);
        let preamble = crate::skills::build_skills_context(st.platform.name(), &prompt_text);
        let fm_note = if cfg.swarm.role.eq_ignore_ascii_case("firstmate") {
            vayu_swarm::SwarmManager::new(cfg.swarm.clone())
                .ok()
                .map(|mut m| m.render_firstmate_context())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let mut sections = vec![preamble];
        if !fm_note.is_empty() {
            sections.push(fm_note);
        }
        if !proj_inst.trim().is_empty() {
            sections.push(proj_inst.to_string());
        }
        let raw_atts: Vec<crate::sessions::AttachmentRef> = req
            .params
            .get("attachments")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let valid_atts = crate::sessions::validate_attachments(&raw_atts);
        let att_block = crate::sessions::format_attachments_block(&label, &valid_atts);
        let prompt_with_atts = if att_block.is_empty() {
            prompt_text.clone()
        } else {
            format!("{att_block}\n\n{prompt_text}")
        };
        if let Some(srec) = crate::sessions::load_session(&st.session) {
            if !srec.summary.trim().is_empty() {
                sections.push(format!("Session memory summary:\n{}", srec.summary.trim()));
            }
            if !srec.notes.is_empty() {
                sections.push(format!("Pinned session notes:\n- {}", srec.notes.join("\n- ")));
            }
        }
        let combined_inst = sections.join("\n\n");

        st.aborted = false;
        st.abort_signal.store(false, Ordering::Relaxed);
        let msg = format!("Thinking ({label})...");
        let _ = st.fsm.transition(vayu_core::VoiceState::Processing, Some(VoicePhase::Thinking), &msg);
        st.last_text = msg;
        st.hub_seq += 1;
        st.emit_state();
        (
            format_prompt_with_context(&combined_inst, &st.history, &prompt_with_atts),
            label,
            proj_cwd,
            crate::attachments::session_scratch_dir(&st.session),
            Arc::clone(&st.abort_signal),
        )
    };

    let started = std::time::Instant::now();
    let cfg_run = cfg.clone();
    let agent_run = (!effective_agent.is_empty()).then_some(effective_agent);
    let outcome = tokio::task::spawn_blocking(move || {
        crate::agent::run_agent_prompt_with_env(
            &cfg_run,
            agent_run.as_deref(),
            &full_prompt,
            timeout_sec,
            Some(&abort_sig),
            project_cwd.as_deref(),
            Some(&scratch_dir),
        )
    })
    .await;
    let latency_ms = started.elapsed().as_millis() as u64;

    match outcome {
        Ok(Ok((resolved_agent, reply))) => {
            let mut st = state.lock().await;
            st.record_turn(&prompt_text, &reply);
            let preview = preview_for_hud(&reply);
            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), &preview);
            st.last_text = preview.clone();
            st.hub_seq += 1;
            st.emit_state();
            let mut snap = st.snapshot_json();
            snap["agent"] = json!(resolved_agent);
            snap["reply"] = json!(reply);
            snap["latency_ms"] = json!(latency_ms);
            RpcResponse::ok(&req.id, snap)
        }
        Ok(Err(e)) => {
            let mut st = state.lock().await;
            let err_msg = preview_for_hud(&e.to_string());
            let _ = st.fsm.transition(vayu_core::VoiceState::Error, Some(VoicePhase::Error), &err_msg);
            st.last_text = err_msg;
            st.hub_seq += 1;
            st.emit_state();
            RpcResponse::err(&req.id, e.code(), e.to_string(), None)
        }
        Err(join_err) => {
            let mut st = state.lock().await;
            let err_msg = format!("agent worker panicked: {join_err}");
            let _ = st.fsm.transition(vayu_core::VoiceState::Error, Some(VoicePhase::Error), &err_msg);
            st.last_text = err_msg.clone();
            st.hub_seq += 1;
            st.emit_state();
            RpcResponse::err(&req.id, "internal_error", err_msg, None)
        }
    }
}

async fn write_json_line<W, T>(writer: &mut W, value: &T) -> std::io::Result<()>
where
    W: tokio::io::AsyncWrite + Unpin,
    T: serde::Serialize,
{
    let mut buf = serde_json::to_vec(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    buf.push(b'\n');
    writer.write_all(&buf).await?;
    writer.flush().await
}

pub async fn run_daemon(mut cfg: Config, tcp_override: Option<String>, allow_tcp_prompt: bool) -> Result<()> {
    if allow_tcp_prompt {
        cfg.daemon.allow_tcp_prompt = true;
    }
    #[cfg(unix)]
    {
        let sock_path = runtime_socket_path();
        if sock_path.exists() && std::os::unix::net::UnixStream::connect(&sock_path).is_ok() {
            return Err(VayuError::Runtime(format!(
                "daemon already running at {} (run `vayu daemon stop` first)",
                sock_path.display()
            )));
        }
    }

    let tcp_addr = tcp_override.unwrap_or_else(|| cfg.daemon.tcp_bind.clone());
    if !tcp_addr.is_empty() && cfg.daemon.allow_tcp_prompt && cfg.daemon.auth_token.is_empty() {
        eprintln!("warning: --allow-prompt enabled on {tcp_addr} with no auth_token; set VAYU_DAEMON_TOKEN to restrict local callers");
    }
    let mut init_state = DaemonState::new(cfg);
    init_state.persist_session = true;
    init_state.load_session();
    init_state.jobs.load_persisted();
    let shared = Arc::new(Mutex::new(init_state));
    crate::artifact_http::spawn_artifact_http_server(shared.clone());
    let my_pid = std::process::id().to_string();

    let sdir = state_dir();
    let _ = std::fs::create_dir_all(&sdir);
    let _ = std::fs::write(pid_file_path(), &my_pid);

    let tcp_task = if !tcp_addr.is_empty() {
        let listener = TcpListener::bind(&tcp_addr).await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::AddrInUse {
                VayuError::Runtime(format!(
                    "TCP port already in use at {tcp_addr} (if `adb reverse` is active on this phone, remove it or pass --tcp 127.0.0.1:7879)"
                ))
            } else {
                VayuError::Runtime(format!("failed to bind TCP {tcp_addr}: {e}"))
            }
        })?;
        let st = shared.clone();
        tracing::info!(addr = %tcp_addr, "vayu tcp bubble listener started (allowlisted)");
        Some(tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let st_c = st.clone();
                        tokio::spawn(async move {
                            let (r, w) = stream.into_split();
                            handle_stream(r, w, st_c, true).await;
                        });
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "tcp accept error");
                        break;
                    }
                }
            }
        }))
    } else {
        None
    };

    #[cfg(unix)]
    {
        let sock_path = runtime_socket_path();
        if let Some(parent) = sock_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if sock_path.exists() {
            let _ = std::fs::remove_file(&sock_path);
        }
        let listener = tokio::net::UnixListener::bind(&sock_path).map_err(|e| {
            VayuError::Runtime(format!(
                "failed to bind Unix socket at {}: {e} (set XDG_RUNTIME_DIR or TMPDIR to a writable directory)",
                sock_path.display()
            ))
        })?;
        set_socket_mode_0600(&sock_path);
        tracing::info!(sock = %sock_path.display(), "vayu unix daemon started");

        let st = shared.clone();
        let unix_task = tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((stream, _)) => {
                        let st_c = st.clone();
                        tokio::spawn(async move {
                            let (r, w) = stream.into_split();
                            handle_stream(r, w, st_c, false).await;
                        });
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "unix accept error");
                        break;
                    }
                }
            }
        });

        #[cfg(unix)]
        {
            let mut sigterm = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = sigterm.recv() => {}
            }
        }
        unix_task.abort();
        let recorded = std::fs::read_to_string(pid_file_path()).unwrap_or_default();
        if recorded.trim() == my_pid {
            let _ = std::fs::remove_file(&sock_path);
        }
    }

    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }

    if let Some(t) = tcp_task {
        t.abort();
    }
    let recorded = std::fs::read_to_string(pid_file_path()).unwrap_or_default();
    if recorded.trim() == my_pid {
        let _ = std::fs::remove_file(pid_file_path());
    }
    Ok(())
}

#[cfg(unix)]
pub fn stop_daemon() -> Result<bool> {
    let pid_str = match std::fs::read_to_string(pid_file_path()) {
        Ok(s) => s.trim().to_string(),
        Err(_) => return Ok(false),
    };
    let pid: i32 = pid_str
        .parse()
        .map_err(|_| VayuError::Runtime(format!("invalid pid in {}", pid_file_path().display())))?;
    let status = std::process::Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()?;
    if status.success() {
        for _ in 0..20 {
            if !runtime_socket_path().exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Ok(true)
    } else {
        let _ = std::fs::remove_file(pid_file_path());
        Ok(false)
    }
}

#[cfg(not(unix))]
pub fn stop_daemon() -> Result<bool> {
    Err(VayuError::Unsupported("daemon stop unsupported on this OS".into()))
}

#[cfg(unix)]
fn set_socket_mode_0600(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_mode(0o600);
        let _ = std::fs::set_permissions(path, perms);
    }
}

#[cfg(unix)]
pub fn call_daemon(method: &str, params: Value, token: Option<&str>) -> Result<RpcResponse> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    let sock = runtime_socket_path();
    let mut stream = UnixStream::connect(&sock)
        .map_err(|e| VayuError::Runtime(format!("daemon not reachable at {}: {e}", sock.display())))?;
    let req = RpcRequest {
        id: "cli1".into(),
        method: method.into(),
        params,
        token: token.map(String::from),
    };
    let mut line = serde_json::to_vec(&req)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    stream.flush()?;
    let mut resp_line = String::new();
    BufReader::new(stream).read_line(&mut resp_line)?;
    serde_json::from_str(resp_line.trim()).map_err(VayuError::from)
}

#[cfg(not(unix))]
pub fn call_daemon(_method: &str, _params: Value, _token: Option<&str>) -> Result<RpcResponse> {
    Err(VayuError::Unsupported("Unix socket client unsupported on this OS".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tcp_blocks_desktop_methods_and_allows_bubble() {
        let mut st = DaemonState::new(Config::default());
        let ok_req = RpcRequest {
            id: "1".into(),
            method: "state".into(),
            params: json!({}),
            token: None,
        };
        assert!(dispatch_rpc(&mut st, &ok_req, true).ok);

        let deny_req = RpcRequest {
            id: "2".into(),
            method: "windows".into(),
            params: json!({}),
            token: None,
        };
        let resp = dispatch_rpc(&mut st, &deny_req, true);
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "forbidden_tcp");
    }

    #[test]
    fn enforces_bearer_token_when_configured() {
        let mut cfg = Config::default();
        cfg.daemon.auth_token = "secret-xyz".into();
        let mut st = DaemonState::new(cfg);

        let bad = RpcRequest {
            id: "1".into(),
            method: "ping".into(),
            params: json!({}),
            token: Some("wrong".into()),
        };
        assert!(!dispatch_rpc(&mut st, &bad, false).ok);

        let good = RpcRequest {
            id: "2".into(),
            method: "ping".into(),
            params: json!({}),
            token: Some("secret-xyz".into()),
        };
        assert!(dispatch_rpc(&mut st, &good, false).ok);
    }

    #[test]
    fn tcp_prompt_gate_requires_opt_in_or_token() {
        let cfg = Config::default();
        assert!(!is_tcp_prompt_allowed(&cfg));

        let mut opt_in = Config::default();
        opt_in.daemon.allow_tcp_prompt = true;
        assert!(is_tcp_prompt_allowed(&opt_in));

        let mut tokenized = Config::default();
        tokenized.daemon.auth_token = "tok".into();
        assert!(is_tcp_prompt_allowed(&tokenized));
    }

    #[test]
    fn listen_reports_mic_availability_honestly() {
        let mut st = DaemonState::new(Config::default());
        let req = RpcRequest {
            id: "l1".into(),
            method: "listen".into(),
            params: json!({}),
            token: None,
        };
        let resp = dispatch_rpc(&mut st, &req, true);
        assert!(resp.ok);
        let res = resp.result.unwrap();
        assert_eq!(res["mic_available"], crate::voice_io::has_mic_recorder());
        assert!(res.get("hint").is_some());
        assert!(!res["text"].as_str().unwrap_or("").to_lowercase().contains("termux"));
    }

    #[test]
    fn formats_prompt_with_history_and_caps_turns() {
        let mut st = DaemonState::new(Config::default());
        assert_eq!(format_prompt_with_context("", &st.history, "hi"), "hi");
        for i in 0..12 {
            st.record_turn(&format!("q{i}"), &format!("a{i}"));
        }
        assert_eq!(st.history.len(), MAX_SESSION_TURNS);
        assert_eq!(st.history[0].0, "q2");
        let built = format_prompt_with_context("Use Rust.", &st.history, "next");
        assert!(built.starts_with("Project instructions:\nUse Rust."));
        assert!(built.contains("User: q2\nAssistant: a2"));
        assert!(built.ends_with("Current request:\nnext"));
        assert_eq!(resolve_effective_agent(Some("claude"), "omp", "codex"), "claude");
        assert_eq!(resolve_effective_agent(None, "omp", "codex"), "omp");
        assert_eq!(resolve_effective_agent(Some(" "), "", "codex"), "codex");
    }

    #[test]
    fn reset_session_clears_history_and_rotates_id() {
        let mut st = DaemonState::new(Config::default());
        st.record_turn("hello", "world");
        let req = RpcRequest {
            id: "r1".into(),
            method: "reset_session".into(),
            params: json!({}),
            token: None,
        };
        let resp = dispatch_rpc(&mut st, &req, true);
        assert!(resp.ok);
        assert!(st.history.is_empty());
        assert_ne!(st.session, "default");
        assert_eq!(resp.result.unwrap()["turns"], 0);
    }

    #[test]
    fn get_history_returns_saved_turns() {
        let mut st = DaemonState::new(Config::default());
        st.record_turn("ping?", "pong!");
        let req = RpcRequest {
            id: "h1".into(),
            method: "get_history".into(),
            params: json!({}),
            token: None,
        };
        let resp = dispatch_rpc(&mut st, &req, true);
        assert!(resp.ok);
        let res = resp.result.unwrap();
        assert_eq!(res["turns"], 1);
        assert_eq!(res["history"][0][0], "ping?");
        assert_eq!(res["history"][0][1], "pong!");
    }

    #[test]
    fn get_and_patch_agent_config_preserves_untouched_fields() {
        let mut cfg = Config::default();
        cfg.agents.codex.model = "o4-mini".into();
        cfg.agents.codex.ephemeral = true;
        apply_agent_config_patch(
            &mut cfg,
            &json!({
                "default_backend": "agy",
                "agent": "agy",
                "config": {
                    "model": "Gemini Helium (High)",
                    "effort": "high",
                    "sandbox": true
                }
            }),
        )
        .unwrap();
        assert_eq!(cfg.voice.default_backend, "agy");
        assert_eq!(cfg.agents.agy.model, "Gemini Helium (High)");
        assert_eq!(cfg.agents.agy.effort, "high");
        assert!(cfg.agents.agy.sandbox);
        assert_eq!(cfg.agents.codex.model, "o4-mini");
        assert!(cfg.agents.codex.ephemeral);

        assert!(
            apply_agent_config_patch(&mut cfg, &json!({ "default_backend": "invalid" })).is_err()
        );
        assert!(
            apply_agent_config_patch(
                &mut cfg,
                &json!({ "agent": "codex", "config": { "ephemeral": "not-a-bool" } })
            )
            .is_err()
        );

        let mut st = DaemonState::new(cfg);
        let resp = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "ac1".into(),
                method: "get_agent_config".into(),
                params: json!({}),
                token: None,
            },
            true,
        );
        assert!(resp.ok);
        let res = resp.result.unwrap();
        assert_eq!(res["default_backend"], "agy");
        assert_eq!(res["agents"]["agy"]["model"], "Gemini Helium (High)");
    }

    #[test]
    fn swarm_link_records_bounded_history_and_surfaces_in_swarm_rpc() {
        let mut st = DaemonState::new(Config::default());
        for i in 0..30 {
            st.record_swarm_link("parent".into(), format!("w{i}"));
        }
        assert_eq!(st.swarm_links.len(), MAX_SWARM_LINKS);
        assert_eq!(st.swarm_link_seq, 30);
        let resp = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "sw1".into(),
                method: "swarm".into(),
                params: json!({}),
                token: None,
            },
            true,
        );
        assert!(resp.ok);
        let res = resp.result.unwrap();
        assert_eq!(res["link_seq"], 30);
        let links = res["links"].as_array().unwrap();
        assert_eq!(links.len(), MAX_SWARM_LINKS);
        assert_eq!(links.last().unwrap()["to"], "w29");
    }

    #[test]
    fn get_and_patch_swarm_config_validates_and_replaces_lists() {
        let mut cfg = Config::default();
        apply_swarm_config_patch(
            &mut cfg,
            &json!({
                "swarm": {
                    "role": "firstmate",
                    "backend": "herdr",
                    "max_workers": 5,
                    "default_yolo": true,
                    "project_capacity": { "vayu": 2 },
                    "dispatch_rules": [
                        { "when": "UI styling", "agent": "agy", "model": "Gemini Helium (High)", "effort": "medium", "why": "UI" }
                    ]
                }
            }),
        )
        .unwrap();
        assert_eq!(cfg.swarm.backend, "herdr");
        assert_eq!(cfg.swarm.max_workers, 5);
        assert!(cfg.swarm.default_yolo);
        assert_eq!(cfg.swarm.project_capacity.get("vayu"), Some(&2));
        assert_eq!(cfg.swarm.dispatch_rules.len(), 1);
        assert!(apply_swarm_config_patch(&mut cfg, &json!({ "swarm": { "role": "bad" } })).is_err());

        let mut st = DaemonState::new(cfg);
        let resp = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "sc1".into(),
                method: "get_swarm_config".into(),
                params: json!({}),
                token: None,
            },
            true,
        );
        assert!(resp.ok);
        assert_eq!(resp.result.unwrap()["swarm"]["backend"], "herdr");
    }

    #[test]
    fn draw_and_clear_overlay_track_active_count_and_ttl() {
        let mut st = DaemonState::new(Config::default());
        let d_default = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "d1".into(),
                method: "draw".into(),
                params: json!({ "id": "b1", "kind": "box", "x": 100, "y": 200, "w": 300, "h": 120, "label": "Target" }),
                token: None,
            },
            false,
        );
        assert!(d_default.ok);
        let r = d_default.result.unwrap();
        assert_eq!(r["ttl_ms"], 5000);
        assert_eq!(r["active_count"], 1);

        let d_persist = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "d2".into(),
                method: "draw".into(),
                params: json!({ "id": "p1", "kind": "pointer", "x": 500, "y": 500, "ttl_ms": 0 }),
                token: None,
            },
            false,
        );
        assert!(d_persist.ok);
        assert_eq!(d_persist.result.unwrap()["ttl_ms"], 0);
        assert_eq!(st.active_annotations.len(), 2);

        let bad_kind = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "d3".into(),
                method: "draw".into(),
                params: json!({ "kind": "triangle" }),
                token: None,
            },
            false,
        );
        assert!(!bad_kind.ok);

        let c_one = dispatch_rpc(
            &mut st,
            &RpcRequest { id: "c1".into(), method: "clear_overlay".into(), params: json!({ "id": "b1" }), token: None },
            false,
        );
        assert_eq!(c_one.result.unwrap()["active_count"], 1);

        let c_all = dispatch_rpc(
            &mut st,
            &RpcRequest { id: "c2".into(), method: "clear_overlay".into(), params: json!({}), token: None },
            false,
        );
        assert_eq!(c_all.result.unwrap()["active_count"], 0);
    }

    #[tokio::test]
    async fn suspend_overlay_short_circuits_empty_and_fails_open_on_timeout() {
        let state = Arc::new(Mutex::new(DaemonState::new(Config::default())));
        let (ack_empty, timed_out_empty) = suspend_overlay_for_capture(&state).await;
        assert_eq!(ack_empty, None);
        assert!(!timed_out_empty);

        {
            let mut st = state.lock().await;
            let _ = dispatch_rpc(
                &mut st,
                &RpcRequest {
                    id: "d".into(),
                    method: "draw".into(),
                    params: json!({ "id": "a1", "kind": "box", "x": 10, "y": 10, "ttl_ms": 0 }),
                    token: None,
                },
                false,
            );
        }
        let (ack_timeout, timed_out) = suspend_overlay_for_capture(&state).await;
        assert!(ack_timeout.is_some());
        assert!(timed_out);
        assert!(state.lock().await.pending_suspend_acks.is_empty());

        let stale = {
            let mut st = state.lock().await;
            dispatch_rpc(
                &mut st,
                &RpcRequest {
                    id: "ack".into(),
                    method: "overlay_suspended".into(),
                    params: json!({ "ack_id": ack_timeout.unwrap() }),
                    token: None,
                },
                false,
            )
        };
        assert_eq!(stale.result.unwrap()["matched"], false);
    }

    #[test]
    fn confirm_reply_resolves_pending_channel() {
        let mut st = DaemonState::new(Config::default());
        let (tx, mut rx) = oneshot::channel();
        st.pending_confirms.insert("req-42".into(), tx);
        let resp = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "cr1".into(),
                method: "confirm_reply".into(),
                params: json!({ "req_id": "req-42", "approved": true }),
                token: None,
            },
            false,
        );
        assert_eq!(resp.result.unwrap()["matched"], true);
        assert_eq!(rx.try_recv(), Ok(true));
    }

    #[test]
    fn live_config_patch_validates_and_clamps_and_api_key_allowlist() {
        let mut cfg = Config::default();
        apply_live_config_patch(
            &mut cfg,
            &json!({
                "live": {
                    "enabled": true,
                    "provider": "gemini",
                    "model": "gemini-3.8-live",
                    "thinking_level": "low",
                    "max_frame_edge": 9999,
                    "jpeg_quality": 10,
                    "default_ttl_ms": 0,
                    "post_action_delay_ms": 300,
                    "proactive_video": true
                }
            }),
        )
        .unwrap();
        assert!(cfg.live.enabled);
        assert_eq!(cfg.live.model, "gemini-3.8-live");
        assert_eq!(cfg.live.thinking_level, "low");
        assert_eq!(cfg.live.max_frame_edge, 4096);
        assert_eq!(cfg.live.jpeg_quality, 30);
        assert_eq!(cfg.live.default_ttl_ms, 0);
        assert_eq!(cfg.live.post_action_delay_ms, 300);
        assert!(cfg.live.proactive_video);
        assert!(apply_live_config_patch(&mut cfg, &json!({ "provider": "bogus" })).is_err());

        let mut st = DaemonState::new(cfg);
        let bad_key = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "k1".into(),
                method: "set_api_key".into(),
                params: json!({ "name": "PATH", "value": "/evil" }),
                token: None,
            },
            false,
        );
        assert!(!bad_key.ok);
    }
}
