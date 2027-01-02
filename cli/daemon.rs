//! Unified NDJSON RPC + HUD event bus daemon over `$XDG_RUNTIME_DIR/vayu.sock` (`0600`)
//! and optional allowlisted loopback TCP listener for the Android/Waydroid bubble.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::{broadcast, oneshot};
use vayu_core::config::Config;
use vayu_core::fsm::VoiceFsm;
use vayu_core::protocol::{HudEvent, OverlayShape, RpcRequest, RpcResponse};
use vayu_platform::{PlatformBackend, default_backend};

const MAX_SESSION_TURNS: usize = 10;
const MAX_TURN_CHARS: usize = 600;
pub(crate) const MAX_RPC_LINE_BYTES: usize = 256 * 1024;
const MAX_SWARM_LINKS: usize = 24;
pub(crate) const SUSPEND_ACK_TIMEOUT_MS: u64 = 80;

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
    /// Parallel to `history`: who answered each turn.
    pub turn_meta: Vec<String>,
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
    pub pending_confirms: HashMap<String, oneshot::Sender<crate::daemon_broker::ConfirmReply>>,
    pub pending_confirm_reqs: HashMap<String, String>,
    pub readiness_cache: Option<Value>,
    pub live_running: bool,
    pub live_camera_on: bool,
    #[allow(dead_code)]
    pub live_zoom_bounds: Option<[f32; 4]>,
    pub live_stop_tx: Option<oneshot::Sender<()>>,
    pub live_ctx_tx: Option<tokio::sync::mpsc::UnboundedSender<String>>,
    pub live_frame_tx: Option<tokio::sync::mpsc::UnboundedSender<Vec<u8>>>,
    pub jobs: crate::jobs::JobStore,
    pub artifact_http_token: String,
    pub broker: crate::daemon_broker::DaemonBroker,
    pub platform: Box<dyn PlatformBackend>,
    pub tx: broadcast::Sender<HudEvent>,
}

impl DaemonState {
    pub fn new(cfg: Config) -> Self {
        let (tx, _) = broadcast::channel(64);
        let ring_cap = cfg.server.event_ring_size;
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
            turn_meta: Vec::new(),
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
            pending_confirm_reqs: HashMap::new(),
            readiness_cache: None,
            live_running: false,
            live_camera_on: false,
            live_zoom_bounds: None,
            live_stop_tx: None,
            live_ctx_tx: None,
            live_frame_tx: None,
            jobs: crate::jobs::JobStore::default(),
            artifact_http_token: crate::artifact_http::generate_session_token(),
            broker: crate::daemon_broker::DaemonBroker::new(ring_cap),
            platform: default_backend(),
            tx,
        }
    }

    pub fn emit_event(&mut self, event: HudEvent) -> vayu_core::EventEnvelope {
        let env = self.broker.record_event(event.clone());
        let _ = self.tx.send(event);
        env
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
            let meta = val.get("turn_meta").and_then(Value::as_array);
            (self.history, self.turn_meta) = arr
                .iter()
                .enumerate()
                .filter_map(|(i, e)| {
                    let u = e.get(0)?.as_str()?;
                    let a = e.get(1)?.as_str()?;
                    let by = meta.and_then(|m| m.get(i)).and_then(Value::as_str).unwrap_or_default();
                    Some(((u.to_string(), a.to_string()), by.to_string()))
                })
                .unzip();
            if self.history.len() > MAX_SESSION_TURNS {
                let drop_n = self.history.len() - MAX_SESSION_TURNS;
                self.history.drain(..drop_n);
                self.turn_meta.drain(..drop_n);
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
            "turn_meta": self.turn_meta,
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
                turn_meta: self.turn_meta.clone(),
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
        self.turn_meta.clear();
        self.swarm_links.clear();
        self.last_text = "New session".into();
        self.hub_seq += 1;
        self.save_session();
        let _ = self.tx.send(HudEvent::Swarm { workers: Vec::new() });
        self.emit_state();
    }

    pub fn record_turn(&mut self, user: &str, reply: &str) {
        self.record_turn_by(user, reply, "");
    }

    /// `record_turn` that also remembers which provider/model/agent produced `reply`.
    pub fn record_turn_by(&mut self, user: &str, reply: &str, by: &str) {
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
        self.turn_meta.resize(self.history.len(), String::new());
        self.history.push((clip(user), clip(reply)));
        self.turn_meta.push(by.to_string());
        if self.history.len() > MAX_SESSION_TURNS {
            let drop_n = self.history.len() - MAX_SESSION_TURNS;
            self.history.drain(..drop_n);
            self.turn_meta.drain(..drop_n);
        }
        self.save_session();
    }

    pub fn snapshot_json(&self) -> Value {
        let workers = load_swarm_nodes_for_session(&self.cfg, &self.session);
        let links: Vec<Value> = self
            .swarm_links
            .iter()
            .map(|(from, to, seq)| json!({ "from": from, "to": to, "seq": seq }))
            .collect();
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
            "live_running": self.live_running,
            "hub_seq": self.hub_seq,
            "platform": self.platform.name(),
            "workers": workers,
            "global_worker_count": count_active_swarm_workers(),
            "links": links,
            "link_seq": self.swarm_link_seq,
        })
    }

    pub fn emit_state(&mut self) {
        let ev = HudEvent::State {
            session: self.session.clone(),
            voice: voice_state_str(self.fsm.state).into(),
            phase: voice_phase_str(self.fsm.phase).into(),
            ducked: self.ducked,
            turn_id: self.fsm.turn_id,
            text: self.last_text.clone(),
            user_text: String::new(),
            hub_seq: self.hub_seq,
        };
        let _ = self.emit_event(ev);
    }
}


pub use crate::daemon_config::*;
pub use crate::daemon_runtime::{call_daemon, run_daemon, stop_daemon};
pub use crate::daemon_server::with_overlay_suspended;

pub fn dispatch_rpc(state: &mut DaemonState, req: &RpcRequest, is_tcp: bool) -> RpcResponse {
    if is_tcp && !crate::daemon_server::tcp_method_allowed(&req.method) {
        return RpcResponse::err(&req.id, "forbidden_tcp", "method is not available over TCP", None);
    }
    let auth_ok = if is_tcp {
        req.method == "pair_exchange" || verify_tcp_token(&state.cfg, req.token.as_deref())
    } else {
        req.method == "pair_exchange" || verify_token(&state.cfg, req.token.as_deref())
    };
    if !auth_ok {
        return RpcResponse::err(
            &req.id,
            "unauthorized",
            "missing or invalid bearer token",
            Some("Enter the server password/token in Settings → Device or pair via `vayu pair --remote`.".into()),
        );
    }

    if let Some(r) = crate::daemon_rpc_core::handle(state, req) {
        return r;
    }
    if let Some(r) = crate::daemon_rpc_artifacts::handle(state, req) {
        return r;
    }
    if let Some(r) = crate::daemon_rpc_sys::handle(state, req) {
        return r;
    }
    RpcResponse::err(
            &req.id,
        "unknown_method",
        format!("unknown RPC method '{}'", req.method),
            Some("Available: ping, state, swarm, prompt, cancel_grace, listen, stop, hide, show, toggle_hud, draw, clear_overlay, overlay_status, overlay_suspended, suspend_overlay, resume_overlay, confirm_reply, list_dots, create_dot, get_dot, delete_dot, bind_dot_project, unbind_dot_project, dot_mem_ls, dot_mem_add, dot_mem_forget, dot_mem_rebuild, route_status, server_status, server_nodes, resume_from_seq, live_start, live_stop, live_status, live_camera, live_push_frame, live_send_file, get_live_config, set_live_config, set_api_key, get_system_info, check_readiness, get_app_config, set_app_config, get_autostart, set_autostart, export_config, swarm_link, windows, safety_check".into()),
    )
}

/// Request `vayu-ui` to hide active annotations before screen capture (`80 ms` fail-open).
/// Short-circuits with `0 ms` overhead when no annotations are active.
/// Always pair with [`resume_overlay_after_capture`] (or call on timeout automatically).

#[cfg(test)]
#[path = "daemon_tests.rs"]
mod tests;
