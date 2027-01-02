//! Warm session pool keyed by `(agent, cwd)` honoring `[warm]` policy,
//! keeping currently selected chat/live agents pinned warm through the daemon and
//! cooling down all other idle agents after 10 minutes of inactivity.
//! Supports native ACP v1 (`omp`, `agy`, `opencode`) and `codex app-server`.
//! Falls back transparently to cold one-shot execution in `cli/agent.rs` if unavailable.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use vayu_core::config::{Config, WarmMode};
use vayu_core::env::find_binary;
use vayu_core::Result;

use crate::agent_acp::WarmAcpSession;
use crate::agent_codex::WarmCodexSession;
use crate::agent_permissions::ApprovalHandler;
use crate::agent_stream::EventSink;

/// Idle duration before an unpinned warm agent subprocess is cooled down and terminated.
pub const WARM_IDLE_COOLDOWN: Duration = Duration::from_secs(10 * 60);

enum WarmClient {
    Acp(WarmAcpSession),
    Codex(WarmCodexSession),
}

struct WarmEntry {
    client: WarmClient,
    last_used: Instant,
}

#[derive(Default)]
struct PoolState {
    clients: HashMap<(String, String), WarmEntry>,
    pinned: HashSet<String>,
    /// Keys owned by a running spawn or turn; background pre-warm skips them.
    in_flight: HashSet<(String, String)>,
    /// Process groups of clients checked out for a turn, so shutdown can reach them.
    busy_pids: HashSet<u32>,
    shutting_down: bool,
}

/// Ownership of an `in_flight` key; released on every exit path, including unwind.
struct InFlightGuard((String, String));

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut state) = pool().lock() {
            state.in_flight.remove(&self.0);
        }
    }
}

/// Claim `key` for a background spawn. `None` when already warm, in flight, or shutting down.
fn claim_spawn(key: &(String, String)) -> Option<InFlightGuard> {
    let mut state = pool().lock().ok()?;
    if state.shutting_down || state.clients.contains_key(key) || !state.in_flight.insert(key.clone()) {
        return None;
    }
    Some(InFlightGuard(key.clone()))
}

/// Registration of a checked-out client's process group. `None` once shutdown started.
struct BusyPid(u32);

impl BusyPid {
    fn register(pid: u32) -> Option<Self> {
        let mut state = pool().lock().ok()?;
        if state.shutting_down {
            return None;
        }
        state.busy_pids.insert(pid);
        Some(Self(pid))
    }
}

impl Drop for BusyPid {
    fn drop(&mut self) {
        if let Ok(mut state) = pool().lock() {
            state.busy_pids.remove(&self.0);
        }
    }
}

fn kill_group(pid: u32) {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        if let Ok(pid) = i32::try_from(pid)
            && pid > 1
        {
            // SIGKILL to the process group, matching `kill_child_group` on drop.
            unsafe {
                kill(-pid, 9);
            }
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

fn is_shutting_down() -> bool {
    pool().lock().is_ok_and(|s| s.shutting_down)
}

fn shutdown_error() -> vayu_core::VayuError {
    vayu_core::VayuError::Runtime("daemon shutting down".into())
}

/// Terminate every warm agent, idle or mid-turn, and refuse new ones. Waits at most `wait`.
pub fn shutdown_all(wait: Duration) -> usize {
    let (clients, busy) = {
        let mut state = pool().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        state.shutting_down = true;
        // Killed under the lock: an owner cannot reap (and free the PID) before `BusyPid` drops.
        state.busy_pids.iter().copied().for_each(kill_group);
        (std::mem::take(&mut state.clients), state.busy_pids.len())
    };
    let count = clients.len() + busy;
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(clients);
        let _ = done_tx.send(());
    });
    if done_rx.recv_timeout(wait).is_err() {
        tracing::warn!("warm agent teardown exceeded the shutdown budget");
    }
    count
}

impl WarmClient {
    fn pid(&self) -> u32 {
        match self {
            WarmClient::Acp(s) => s.pid(),
            WarmClient::Codex(s) => s.pid(),
        }
    }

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

fn pool() -> &'static Mutex<PoolState> {
    static POOL: OnceLock<Mutex<PoolState>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(PoolState::default()))
}

fn base_agent_name(key_agent: &str) -> &str {
    key_agent.split('#').next().unwrap_or(key_agent)
}

fn is_warmable(agent: &str) -> bool {
    matches!(agent, "omp" | "agy" | "opencode" | "codex")
}

fn compute_pinned_agents(cfg: &Config) -> HashSet<String> {
    let mut set = HashSet::new();
    let def = cfg.voice.default_backend.trim().to_ascii_lowercase();
    if is_warmable(&def) {
        set.insert(def);
    }
    if cfg.live.provider.trim().eq_ignore_ascii_case("agent") {
        let la = cfg.live.agent.trim().to_ascii_lowercase();
        if is_warmable(&la) {
            set.insert(la);
        }
    }
    set
}

fn should_evict_entry(key_agent: &str, last_used: Instant, now: Instant, pinned: &HashSet<String>) -> bool {
    !pinned.contains(base_agent_name(key_agent)) && now.saturating_duration_since(last_used) >= WARM_IDLE_COOLDOWN
}

fn drain_expired_locked(state: &mut PoolState, now: Instant) -> Vec<((String, String), WarmClient)> {
    let expired_keys: Vec<(String, String)> = state
        .clients
        .iter()
        .filter(|(k, e)| should_evict_entry(&k.0, e.last_used, now, &state.pinned))
        .map(|(k, _)| k.clone())
        .collect();
    let mut dropped = Vec::with_capacity(expired_keys.len());
    for k in expired_keys {
        if let Some(entry) = state.clients.remove(&k) {
            let idle_sec = now.saturating_duration_since(entry.last_used).as_secs();
            tracing::info!(agent = %k.0, idle_sec, "cooled down idle warm agent");
            dropped.push((k, entry.client));
        }
    }
    dropped
}

/// Cool down and terminate any unpinned warm agent idle for >= 10 minutes.
pub fn evict_idle() -> usize {
    let dropped = match pool().lock() {
        Ok(mut state) => drain_expired_locked(&mut state, Instant::now()),
        Err(_) => return 0,
    };
    let count = dropped.len();
    drop(dropped);
    count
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

fn pool_key(agent: &str, pool_tag: Option<&str>, cwd: &Path) -> (String, String) {
    let name = match pool_tag.map(str::trim).filter(|t| !t.is_empty()) {
        Some(tag) => format!("{agent}#{tag}"),
        None => agent.to_string(),
    };
    (name, cwd.to_string_lossy().into_owned())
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
    try_run_warm_turn_tagged(cfg, agent, None, false, prompt, timeout_sec, cancel, cwd, on_event, on_approval)
}

/// Like `try_run_warm_turn`, with an optional `pool_tag` so Live Agent turns stay warm without
/// leaking conflicting model overrides into chat sessions, and `force_warm` for latency-critical live mode.
#[allow(clippy::too_many_arguments)]
pub fn try_run_warm_turn_tagged(
    cfg: &Config,
    agent: &str,
    pool_tag: Option<&str>,
    force_warm: bool,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    cwd: Option<&Path>,
    on_event: Option<&EventSink>,
    on_approval: Option<&ApprovalHandler>,
) -> Option<Result<(String, String)>> {
    if !matches!(agent, "omp" | "agy" | "opencode" | "codex") || (!force_warm && !warm_enabled(cfg, agent)) {
        return None;
    }
    let work_dir: PathBuf = cwd
        .filter(|d| d.is_dir())
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    let key = pool_key(agent, pool_tag, &work_dir);
    let timeout = Duration::from_secs(timeout_sec.clamp(5, 300));

    evict_idle();
    // Take ownership out of the map so concurrent turns on different agents never block each other.
    // Spawning happens outside the lock: a cold start takes seconds.
    let (cached, _claim) = {
        let mut state = pool().lock().ok()?;
        if state.shutting_down {
            return Some(Err(shutdown_error()));
        }
        let cached = state.clients.remove(&key);
        let claim = state.in_flight.insert(key.clone()).then(|| InFlightGuard(key.clone()));
        (cached, claim)
    };
    let mut client = match cached {
        Some(mut entry) => {
            if entry.client.is_alive() { entry.client } else { spawn_client(cfg, agent, &work_dir)? }
        }
        None => spawn_client(cfg, agent, &work_dir)?,
    };
    let Some(_busy) = BusyPid::register(client.pid()) else {
        return Some(Err(shutdown_error()));
    };

    let res = client.run_turn(prompt, timeout, cancel, on_event, on_approval);
    // A turn killed by shutdown must not fall back to a new cold subprocess.
    if !matches!(&res, Ok(reply) if !reply.is_empty()) && is_shutting_down() {
        return Some(Err(shutdown_error()));
    }
    match res {
        Ok(reply) if !reply.is_empty() => {
            if client.is_alive()
                && let Ok(mut state) = pool().lock()
                && !state.shutting_down
            {
                state.clients.insert(key, WarmEntry { client, last_used: Instant::now() });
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
                    && let Ok(mut state) = pool().lock()
                    && !state.shutting_down
                {
                    state.clients.insert(key, WarmEntry { client, last_used: Instant::now() });
                }
                return Some(Err(e));
            }
            // Drop broken warm session and fall back to cold one-shot execution once.
            None
        }
    }
}

fn spawn_warm_bg(cfg: Config, agent: String, pool_tag: Option<String>, cwd: PathBuf, label: &'static str) {
    let key = pool_key(&agent, pool_tag.as_deref(), &cwd);
    let Some(claim) = claim_spawn(&key) else {
        return;
    };
    std::thread::spawn(move || {
        let _claim = claim;
        let t0 = Instant::now();
        if let Some(client) = spawn_client(&cfg, &agent, &cwd)
            && let Ok(mut state) = pool().lock()
            && !state.shutting_down
        {
            tracing::info!(
                agent = %agent,
                tag = pool_tag.as_deref().unwrap_or("shared"),
                elapsed_ms = t0.elapsed().as_millis() as u64,
                "{label}"
            );
            state.clients.entry(key).or_insert(WarmEntry { client, last_used: Instant::now() });
        }
    });
}

/// Pin currently selected chat/live agents so they stay warm in the daemon without cooling down,
/// immediately pre-warm them in the background, and evict any unpinned agents idle >= 10 minutes.
pub fn sync_pinned_and_warm(cfg: &Config) {
    let pinned = compute_pinned_agents(cfg);
    let dropped = if let Ok(mut state) = pool().lock() {
        state.pinned = pinned.clone();
        drain_expired_locked(&mut state, Instant::now())
    } else {
        Vec::new()
    };
    drop(dropped);

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for agent in pinned {
        spawn_warm_bg(cfg.clone(), agent, None, cwd.clone(), "selected agent pre-warmed");
    }
}

/// Best-effort background pre-warming on daemon startup for pinned selected agents and `[warm] = warm`.
pub fn prewarm_configured(cfg: Config) {
    sync_pinned_and_warm(&cfg);
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for (agent, mode) in [
        ("omp", cfg.warm.omp),
        ("codex", cfg.warm.codex),
        ("opencode", cfg.warm.opencode),
    ] {
        if mode != WarmMode::Warm {
            continue;
        }
        spawn_warm_bg(cfg.clone(), agent.to_string(), None, cwd.clone(), "agent pre-warmed");
    }
}

/// Pre-warm the selected Live Agent in the background when a Live session starts.
/// Shares the chat session's `(agent, cwd)` pool slot when `pool_tag` is `None`.
pub fn prewarm_live_agent(cfg: Config, agent: String, pool_tag: Option<String>) {
    if !is_warmable(&agent) {
        return;
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    spawn_warm_bg(cfg, agent, pool_tag, cwd, "live agent pre-warmed");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_spawn_claims_for_one_key_admit_exactly_one() {
        let key = ("test#claim".to_string(), "/nonexistent".to_string());
        let barrier = std::sync::Barrier::new(8);
        let held: Vec<Option<InFlightGuard>> = std::thread::scope(|s| {
            let handles: Vec<_> = (0..8)
                .map(|_| {
                    s.spawn(|| {
                        barrier.wait();
                        claim_spawn(&key)
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().expect("claim thread")).collect()
        });
        assert_eq!(held.iter().filter(|g| g.is_some()).count(), 1);
        assert!(claim_spawn(&key).is_none());
        drop(held);
        // Released on drop, including unwind out of a failed spawn.
        let unwound = std::panic::catch_unwind(|| {
            let _claim = claim_spawn(&key).expect("released after drop");
            panic!("simulated spawn failure");
        });
        assert!(unwound.is_err());
        assert!(claim_spawn(&key).is_some());
    }

    #[test]
    fn pins_selected_chat_and_live_agents_and_enforces_10m_cooldown() {
        let mut cfg = Config::default();
        cfg.voice.default_backend = "codex".into();
        cfg.live.provider = "agent".into();
        cfg.live.agent = "agy".into();
        let pinned = compute_pinned_agents(&cfg);
        assert!(pinned.contains("codex"));
        assert!(pinned.contains("agy"));
        assert!(!pinned.contains("omp"));

        let now = Instant::now();
        let stale = now - WARM_IDLE_COOLDOWN - Duration::from_secs(1);
        let fresh = now - Duration::from_secs(60);
        // Pinned agents (even with #live tag) never cool down.
        assert!(!should_evict_entry("codex", stale, now, &pinned));
        assert!(!should_evict_entry("agy#live:fast", stale, now, &pinned));
        // Unpinned agents stay warm under 10 min and cool down after 10 min.
        assert!(!should_evict_entry("omp", fresh, now, &pinned));
        assert!(should_evict_entry("omp", stale, now, &pinned));

        // Non-agent live provider pins only the chat default agent.
        cfg.live.provider = "gemini".into();
        let pinned_chat = compute_pinned_agents(&cfg);
        assert!(pinned_chat.contains("codex"));
        assert!(!pinned_chat.contains("agy"));
    }
}
