//! Unified NDJSON RPC + HUD event bus daemon over `$XDG_RUNTIME_DIR/vayu.sock` (`0600`)
//! and optional allowlisted loopback TCP listener for the Android/Waydroid bubble.

use std::path::PathBuf;
use std::sync::Arc;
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

pub struct DaemonState {
    pub cfg: Config,
    pub fsm: VoiceFsm,
    pub hud_hidden: bool,
    pub last_text: String,
    pub hub_seq: u64,
    pub session: String,
    pub ducked: bool,
    pub aborted: bool,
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
            ducked: false,
            aborted: false,
            steer_queue: Vec::new(),
            platform: default_backend(),
            tx,
        }
    }

    pub fn snapshot_json(&self) -> Value {
        let workers = load_swarm_nodes(&self.cfg);
        json!({
            "session": self.session,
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

pub fn pid_file_path() -> PathBuf {
    state_dir().join("daemon.pid")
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
        return RpcResponse::err(
            &req.id,
            "forbidden_tcp",
            format!("method '{}' is not allowed over TCP", req.method),
            Some("Desktop input and window RPCs are restricted to local Unix socket.".into()),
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
            let res = state.fsm.transition(
                vayu_core::VoiceState::Listening,
                Some(VoicePhase::Listening),
                "Listening...",
            );
            if res.is_ok() || state.fsm.state == vayu_core::VoiceState::Listening {
                state.last_text = "Listening...".into();
                state.hub_seq += 1;
                state.emit_state();
            }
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
            let _ = state.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), "Aborted");
            state.last_text = "Aborted".into();
            state.hub_seq += 1;
            state.emit_state();
            let _ = state.tx.send(HudEvent::Audit { op: "abort".into(), ctx: "user".into() });
            RpcResponse::ok(&req.id, json!({ "ok": true, "aborted": true }))
        }
        "interrupt" => {
            state.aborted = false;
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
            Some("Available: ping, state, swarm, listen, stop, hide, show, toggle_hud, swarm_link, windows, safety_check".into()),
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
    let mut lines = BufReader::new(reader).lines();
    while let Ok(Some(line)) = lines.next_line().await {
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

        let resp = {
            let mut st = state.lock().await;
            dispatch_rpc(&mut st, &req, is_tcp)
        };
        if write_json_line(&mut writer, &resp).await.is_err() {
            break;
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

pub async fn run_daemon(cfg: Config, tcp_override: Option<String>) -> Result<()> {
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
    let shared = Arc::new(Mutex::new(DaemonState::new(cfg)));
    let my_pid = std::process::id().to_string();

    let sdir = state_dir();
    let _ = std::fs::create_dir_all(&sdir);
    let _ = std::fs::write(pid_file_path(), &my_pid);

    let tcp_task = if !tcp_addr.is_empty() {
        let listener = TcpListener::bind(&tcp_addr).await?;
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
        let listener = tokio::net::UnixListener::bind(&sock_path)?;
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
}
