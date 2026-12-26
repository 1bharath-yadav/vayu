//! Unified NDJSON RPC + HUD event bus daemon over `$XDG_RUNTIME_DIR/vayu.sock` (`0600`)
//! and optional allowlisted loopback TCP listener for the Android/Waydroid bubble.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::{Mutex, broadcast};
use vayu_core::config::{Config, state_dir};
#[cfg(unix)]
use vayu_core::config::runtime_socket_path;
use vayu_core::fsm::{VoiceFsm, VoicePhase};
use vayu_core::protocol::{HudEvent, RpcRequest, RpcResponse, SwarmNode};
use vayu_core::{Result, SafetyPolicy, VayuError};
use vayu_platform::android::is_bubble_method_allowed;
use vayu_platform::{PlatformBackend, default_backend};
use vayu_swarm::SwarmRegistry;

const MAX_SESSION_TURNS: usize = 10;
const MAX_TURN_CHARS: usize = 600;
const MAX_RPC_LINE_BYTES: usize = 256 * 1024;

pub struct DaemonState {
    pub cfg: Config,
    pub fsm: VoiceFsm,
    pub hud_hidden: bool,
    pub last_text: String,
    pub hub_seq: u64,
    pub session: String,
    pub history: Vec<(String, String)>,
    pub persist_session: bool,
    pub ducked: bool,
    pub aborted: bool,
    pub abort_signal: Arc<AtomicBool>,
    pub steer_queue: Vec<String>,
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
            history: Vec::new(),
            persist_session: false,
            ducked: false,
            aborted: false,
            abort_signal: Arc::new(AtomicBool::new(false)),
            steer_queue: Vec::new(),
            platform: default_backend(),
            tx,
        }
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
            "history": self.history,
        });
        if let Ok(bytes) = serde_json::to_vec(&payload)
            && std::fs::write(&tmp, bytes).is_ok()
        {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    pub fn reset_session(&mut self, custom_id: Option<&str>) {
        let next = custom_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| {
                let ms = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                format!("s-{ms}")
            });
        self.session = next;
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

fn has_termux_stt() -> bool {
    crate::agent::find_binary("termux-speech-to-text").is_some()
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

pub fn format_prompt_with_history(history: &[(String, String)], prompt: &str) -> String {
    if history.is_empty() {
        return prompt.to_string();
    }
    let mut out = String::from("Recent conversation:\n");
    for (u, a) in history {
        out.push_str("User: ");
        out.push_str(u);
        out.push_str("\nAssistant: ");
        out.push_str(a);
        out.push('\n');
    }
    out.push_str("\nCurrent request:\n");
    out.push_str(prompt);
    out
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
            let workers = load_swarm_nodes(&state.cfg);
            RpcResponse::ok(&req.id, json!({ "workers": workers, "count": workers.len() }))
        }
        "listen" => {
            let mic_ok = has_termux_stt();
            let msg = if mic_ok {
                "Listening via Termux mic..."
            } else {
                "No host mic STT active — send a prompt or use mobile Mic button"
            };
            let res = state.fsm.transition(
                vayu_core::VoiceState::Listening,
                Some(VoicePhase::Listening),
                msg,
            );
            if res.is_ok() || state.fsm.state == vayu_core::VoiceState::Listening {
                state.last_text = msg.into();
                state.hub_seq += 1;
                state.emit_state();
            }
            let mut snap = state.snapshot_json();
            snap["mic_available"] = json!(mic_ok);
            snap["hint"] = json!(if mic_ok {
                "Send {\"method\":\"listen\",\"params\":{\"mode\":\"voice_turn\"}} for a full mic->agent->TTS turn."
            } else {
                "Send {\"method\":\"prompt\",\"params\":{\"text\":\"...\"}} to talk to the configured agent directly."
            });
            RpcResponse::ok(&req.id, snap)
        }
        "get_history" => RpcResponse::ok(
            &req.id,
            json!({
                "session": state.session,
                "turns": state.history.len(),
                "history": state.history,
            }),
        ),
        "reset_session" => {
            let custom = req.params.get("session").and_then(Value::as_str);
            state.reset_session(custom);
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
            let _ = state.tx.send(HudEvent::SwarmLink {
                from: from.clone(),
                to: to.clone(),
            });
            RpcResponse::ok(&req.id, json!({ "from": from, "to": to }))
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
        other => RpcResponse::err(
            &req.id,
            "unknown_method",
            format!("unknown RPC method '{other}'"),
            Some("Available: ping, state, swarm, prompt, listen, stop, hide, show, toggle_hud, swarm_link, windows, safety_check".into()),
        ),
    }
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

        if req.method == "listen"
            && req.params.get("mode").and_then(Value::as_str) == Some("voice_turn")
            && has_termux_stt()
        {
            let resp = handle_voice_turn_rpc(&state, &req, is_tcp).await;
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
    let label = agent_opt
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&cfg.voice.default_backend)
        .to_string();

    let reset_req = req.params.get("reset").and_then(Value::as_bool).unwrap_or(false);
    let session_req = req.params.get("session").and_then(Value::as_str);

    let (full_prompt, abort_sig) = {
        let mut st = state.lock().await;
        if reset_req || session_req.is_some_and(|s| !s.trim().is_empty() && s.trim() != st.session) {
            st.reset_session(session_req);
        }
        st.aborted = false;
        st.abort_signal.store(false, Ordering::Relaxed);
        let msg = format!("Thinking ({label})...");
        let _ = st.fsm.transition(vayu_core::VoiceState::Processing, Some(VoicePhase::Thinking), &msg);
        st.last_text = msg;
        st.hub_seq += 1;
        st.emit_state();
        (
            format_prompt_with_history(&st.history, &prompt_text),
            Arc::clone(&st.abort_signal),
        )
    };

    let started = std::time::Instant::now();
    let cfg_run = cfg.clone();
    let agent_run = agent_opt.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        crate::agent::run_agent_prompt_cancellable(
            &cfg_run,
            agent_run.as_deref(),
            &full_prompt,
            timeout_sec,
            Some(&abort_sig),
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

async fn handle_voice_turn_rpc(
    state: &Arc<Mutex<DaemonState>>,
    req: &RpcRequest,
    is_tcp: bool,
) -> RpcResponse {
    let (token_ok, tcp_ok) = {
        let st = state.lock().await;
        (verify_token(&st.cfg, req.token.as_deref()), !is_tcp || is_tcp_prompt_allowed(&st.cfg))
    };
    if !token_ok {
        return RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None);
    }
    if !tcp_ok {
        return RpcResponse::err(
            &req.id,
            "forbidden_tcp",
            "voice_turn requires --allow-prompt or auth_token over TCP",
            None,
        );
    }
    {
        let mut st = state.lock().await;
        let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(VoicePhase::Listening), "Listening via Termux mic...");
        st.last_text = "Listening via Termux mic...".into();
        st.hub_seq += 1;
        st.emit_state();
    }
    let stt_out = tokio::task::spawn_blocking(|| {
        let out = std::process::Command::new("termux-speech-to-text").output()?;
        Ok::<_, std::io::Error>(out)
    })
    .await;
    let transcript = match stt_out {
        Ok(Ok(out)) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_string(),
        Ok(Ok(out)) => {
            return RpcResponse::err(&req.id, "internal_error", String::from_utf8_lossy(&out.stderr).trim().to_string(), None);
        }
        _ => return RpcResponse::err(&req.id, "internal_error", "termux-speech-to-text failed", None),
    };
    if transcript.is_empty() {
        return RpcResponse::err(&req.id, "invalid_args", "no speech captured from mic", None);
    }
    let wait_sec = {
        let st = state.lock().await;
        st.cfg.voice.transcript_wait_sec.clamp(0.0, 15.0)
    };
    if wait_sec > 0.0 {
        let preview = preview_for_hud(&transcript);
        let msg = format!("{preview} (waiting {:.0}s for more...)", wait_sec);
        {
            let mut st = state.lock().await;
            st.aborted = false;
            st.last_text = msg;
            st.hub_seq += 1;
            st.emit_state();
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs_f32(wait_sec);
        while std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            if state.lock().await.aborted {
                return RpcResponse::err(&req.id, "aborted_by_user", "cancelled during transcript wait window", None);
            }
        }
    }
    let mut forwarded = req.clone();
    forwarded.method = "prompt".into();
    let mut params = forwarded.params.as_object().cloned().unwrap_or_default();
    params.insert("text".into(), json!(transcript));
    forwarded.params = Value::Object(params);
    let mut resp = handle_prompt_rpc(state, &forwarded, is_tcp).await;
    if resp.ok
        && let Some(reply) = resp.result.as_ref().and_then(|v| v.get("reply")).and_then(Value::as_str).map(String::from)
    {
        if let Some(res) = resp.result.as_mut() {
            res["transcript"] = json!(transcript);
            res["mic_available"] = json!(true);
        }
        if crate::agent::find_binary("termux-tts-speak").is_some() {
            let spoken = vayu_voice::strip_markdown_for_tts(&reply);
            let _ = tokio::task::spawn_blocking(move || {
                let _ = std::process::Command::new("termux-tts-speak").arg(spoken).status();
            })
            .await;
        }
    }
    resp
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
    let shared = Arc::new(Mutex::new(init_state));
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
        assert!(res.get("mic_available").is_some());
        assert!(res.get("hint").is_some());
    }

    #[test]
    fn formats_prompt_with_history_and_caps_turns() {
        let mut st = DaemonState::new(Config::default());
        assert_eq!(format_prompt_with_history(&st.history, "hi"), "hi");
        for i in 0..12 {
            st.record_turn(&format!("q{i}"), &format!("a{i}"));
        }
        assert_eq!(st.history.len(), MAX_SESSION_TURNS);
        assert_eq!(st.history[0].0, "q2");
        let built = format_prompt_with_history(&st.history, "next");
        assert!(built.contains("User: q2\nAssistant: a2"));
        assert!(built.ends_with("Current request:\nnext"));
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
}
