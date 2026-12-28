//! Warm session pool keyed by `(agent, cwd)` honoring `[warm]` policy.
//! Supports native ACP v1 (`omp`, `agy`, `opencode`) and `codex app-server`.
//! Falls back transparently to cold one-shot execution in `cli/agent.rs` if unavailable.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use vayu_core::config::{Config, WarmMode};
use vayu_core::env::find_binary;
use vayu_core::Result;

use crate::agent_acp::WarmAcpSession;
use crate::agent_codex::WarmCodexSession;
use crate::agent_permissions::ApprovalHandler;
use crate::agent_stream::EventSink;

enum WarmClient {
    Acp(WarmAcpSession),
    Codex(WarmCodexSession),
}

impl WarmClient {
    fn is_alive(&mut self) -> bool {
        match self {
            WarmClient::Acp(s) => s.is_alive(),
            WarmClient::Codex(s) => s.is_alive(),
        }
    }

    fn run_turn(
        &mut self,
        prompt: &str,
        timeout: Duration,
        cancel: Option<&AtomicBool>,
        on_event: Option<&EventSink>,
        on_approval: Option<&ApprovalHandler>,
    ) -> Result<String> {
        match self {
            WarmClient::Acp(s) => s.run_turn(prompt, timeout, cancel, on_event, on_approval),
            WarmClient::Codex(s) => s.run_turn(prompt, timeout, cancel, on_event, on_approval),
        }
    }
}

fn pool() -> &'static Mutex<HashMap<(String, String), WarmClient>> {
    static POOL: OnceLock<Mutex<HashMap<(String, String), WarmClient>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

fn warm_enabled(cfg: &Config, agent: &str) -> bool {
    let mode = match agent {
        "omp" => cfg.warm.omp,
        "codex" => cfg.warm.codex,
        "opencode" => cfg.warm.opencode,
        "claude" => cfg.warm.claude,
        "agy" => WarmMode::Lazy,
        _ => WarmMode::Off,
    };
    mode != WarmMode::Off
}

fn spawn_client(cfg: &Config, agent: &str, cwd: &Path) -> Option<WarmClient> {
    let bin = find_binary(agent)?;
    match agent {
        "omp" | "agy" | "opencode" => WarmAcpSession::spawn_and_init(agent, &bin, cwd).ok().map(WarmClient::Acp),
        "codex" => WarmCodexSession::spawn_and_init(&bin, cwd, &cfg.agents.codex).ok().map(WarmClient::Codex),
        _ => None,
    }
}

/// Returns `Some(Ok((agent, reply)))` when a warm session handled the turn cleanly,
/// or `None` when the caller should fall back to the cold one-shot subprocess path.
pub fn try_run_warm_turn(
    cfg: &Config,
    agent: &str,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    cwd: Option<&Path>,
    on_event: Option<&EventSink>,
    on_approval: Option<&ApprovalHandler>,
) -> Option<Result<(String, String)>> {
    if !matches!(agent, "omp" | "agy" | "opencode" | "codex") || !warm_enabled(cfg, agent) {
        return None;
    }
    let work_dir: PathBuf = cwd
        .filter(|d| d.is_dir())
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let key = (agent.to_string(), work_dir.to_string_lossy().into_owned());
    let timeout = Duration::from_secs(timeout_sec.clamp(5, 300));

    // Take ownership out of the map so concurrent turns on different agents never block each other.
    let mut client = {
        let mut map = pool().lock().ok()?;
        match map.remove(&key) {
            Some(mut c) => {
                if c.is_alive() { c } else { spawn_client(cfg, agent, &work_dir)? }
            }
            None => spawn_client(cfg, agent, &work_dir)?,
        }
    };

    let res = client.run_turn(prompt, timeout, cancel, on_event, on_approval);
    match res {
        Ok(reply) if !reply.is_empty() => {
            if client.is_alive()
                && let Ok(mut map) = pool().lock()
            {
                map.insert(key, client);
            }
            Some(Ok((agent.to_string(), crate::agent::clean_reply(&reply, crate::agent::MAX_REPLY_CHARS))))
        }
        Ok(_) => {
            // Empty warm response (e.g. unconfigured `opencode acp`): drop & let caller fall back.
            None
        }
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("aborted by user") {
                if client.is_alive()
                    && let Ok(mut map) = pool().lock()
                {
                    map.insert(key, client);
                }
                return Some(Err(e));
            }
            // Drop broken warm session and fall back to cold one-shot execution once.
            None
        }
    }
}

/// Best-effort background pre-warming for agents set to `"warm"` in `[warm]`.
pub fn prewarm_configured(cfg: Config) {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for (agent, mode) in [
        ("omp", cfg.warm.omp),
        ("codex", cfg.warm.codex),
        ("opencode", cfg.warm.opencode),
    ] {
        if mode != WarmMode::Warm {
            continue;
        }
        let key = (agent.to_string(), cwd.to_string_lossy().into_owned());
        let already = pool().lock().ok().is_some_and(|m| m.contains_key(&key));
        if already {
            continue;
        }
        let cwd_c = cwd.clone();
        let cfg_c = cfg.clone();
        std::thread::spawn(move || {
            if let Some(client) = spawn_client(&cfg_c, agent, &cwd_c)
                && let Ok(mut map) = pool().lock()
            {
                map.entry(key).or_insert(client);
            }
        });
    }
}
