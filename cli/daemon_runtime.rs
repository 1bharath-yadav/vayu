//! Daemon server lifecycle (`run_daemon`, `stop_daemon`, `call_daemon`).

use std::sync::Arc;
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use vayu_core::config::{Config, state_dir};
#[cfg(unix)]
use vayu_core::config::runtime_socket_path;
#[cfg(unix)]
use vayu_core::protocol::RpcRequest;
use vayu_core::protocol::RpcResponse;
use vayu_core::{Result, VayuError};

use crate::daemon::DaemonState;
use crate::daemon_config::pid_file_path;
use crate::daemon_server::handle_stream;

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
    if !tcp_addr.is_empty() && cfg.daemon.auth_token.trim().is_empty() {
        let token = vayu_core::config::ensure_server_token()
            .map_err(|e| VayuError::Runtime(format!("cannot secure TCP daemon: failed to create/read private server token: {e}")))?;
        cfg.daemon.auth_token = token;
        cfg.save().map_err(|e| VayuError::Runtime(format!("cannot secure TCP daemon: failed to save private auth configuration: {e}")))?;
    }
    let tcp_auth_mode = if cfg.daemon.auth_token.trim().is_empty() { "open" } else { "bearer" };
    let _ = crate::dots::ensure_firstmate_dot(&cfg.swarm.default_agent);
    let mut init_state = DaemonState::new(cfg);
    init_state.persist_session = true;
    init_state.load_session();
    init_state.jobs.load_persisted();
    let prewarm_cfg = init_state.cfg.clone();
    let shared = Arc::new(Mutex::new(init_state));
    crate::artifact_http::spawn_artifact_http_server(shared.clone());
    crate::agent_pool::prewarm_configured(prewarm_cfg);
    let warm_sweeper = tokio::spawn(async {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
        tick.tick().await; // skip immediate first tick
        loop {
            tick.tick().await;
            let _ = crate::agent_pool::evict_idle();
        }
    });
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
        tracing::info!(addr = %tcp_addr, auth_mode = tcp_auth_mode, "vayu tcp listener started (opencode auth model)");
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
    warm_sweeper.abort();
    // The pool is a static, so nothing drops it. Stay well inside systemd's stop timeout.
    let stopped = crate::agent_pool::shutdown_all(std::time::Duration::from_millis(750));
    tracing::info!(stopped, "warm agents stopped");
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

