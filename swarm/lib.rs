//! Multi-agent swarm manager with atomic registry, Herdr protocol 22, tmux fallback, and git worktrees.

pub mod herdr;
pub mod registry;
pub mod tmux;
pub mod worktree;

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use vayu_core::config::SwarmConfig;
use vayu_core::protocol::SwarmNode;
use vayu_core::{Result, VayuError};

pub use registry::{SwarmRegistry, WorkerRecord, is_terminal_status, validate_worker_id};
pub use worktree::WorktreeTool;

/// Snapshot of local swarm backend availability.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerStatus {
    pub backend: String,
    pub herdr_available: bool,
    pub herdr_alive: bool,
    pub tmux_available: bool,
    pub herdr_socket: String,
}

/// High-level swarm orchestrator honoring `SwarmConfig`.
pub struct SwarmManager {
    config: SwarmConfig,
    registry: SwarmRegistry,
    session: String,
}

impl SwarmManager {
    /// Creates a manager backed by the default registry (`<state_dir>/swarm.json`).
    pub fn new(config: SwarmConfig) -> Result<Self> {
        let registry = SwarmRegistry::load_default()?;
        Ok(Self::with_registry(config, registry))
    }

    /// Creates a manager with an explicit registry (useful for tests).
    pub fn with_registry(config: SwarmConfig, registry: SwarmRegistry) -> Self {
        Self {
            config,
            registry,
            session: tmux::DEFAULT_SESSION.to_string(),
        }
    }

    /// Returns the active configuration.
    pub fn config(&self) -> &SwarmConfig {
        &self.config
    }

    /// Returns the backing registry.
    pub fn registry(&self) -> &SwarmRegistry {
        &self.registry
    }

    /// Resolves the active backend (`"herdr"` or `"tmux"`) from `config.backend`.
    pub fn resolve_backend(&self) -> Result<&'static str> {
        match self.config.backend.trim().to_ascii_lowercase().as_str() {
            "herdr" => {
                if herdr::is_available() {
                    Ok("herdr")
                } else {
                    Err(VayuError::Runtime("herdr server is not running".into()))
                }
            }
            "tmux" => {
                if tmux::is_available() {
                    Ok("tmux")
                } else {
                    Err(VayuError::NotFound("tmux binary not found on PATH".into()))
                }
            }
            "auto" | "" => {
                if herdr::is_available() {
                    Ok("herdr")
                } else if tmux::is_available() {
                    Ok("tmux")
                } else {
                    Err(VayuError::Runtime(
                        "neither running herdr server nor tmux is available".into(),
                    ))
                }
            }
            other => Err(VayuError::InvalidArgs(format!(
                "unknown swarm backend '{other}' (expected auto, herdr, or tmux)"
            ))),
        }
    }

    /// Reports live backend status without mutating state.
    pub fn server_status(&self) -> ServerStatus {
        let herdr_alive = herdr::is_server_alive();
        let herdr_available = herdr::is_available();
        let tmux_available = tmux::is_available();
        let backend = self
            .resolve_backend()
            .unwrap_or("none")
            .to_string();
        ServerStatus {
            backend,
            herdr_available,
            herdr_alive,
            tmux_available,
            herdr_socket: herdr::socket_path().to_string_lossy().into_owned(),
        }
    }

    /// Creates a disposable worktree, spawns a worker tab/window, and persists its record.
    pub fn spawn(
        &mut self,
        id: &str,
        repo: &Path,
        task: &str,
        agent: Option<&str>,
        cmd: Option<&str>,
    ) -> Result<WorkerRecord> {
        validate_worker_id(id)?;
        let active = self
            .registry
            .list()
            .iter()
            .filter(|w| !is_terminal_status(&w.status))
            .count();
        if self.config.max_workers > 0 && active >= self.config.max_workers {
            return Err(VayuError::Denied(format!(
                "max_workers limit ({}) reached",
                self.config.max_workers
            )));
        }
        let backend = self.resolve_backend()?;
        let (wt_path, branch) = worktree::create_worktree(repo, id, &self.config.worktree_tool)?;
        let agent_name = agent
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.config.default_agent);
        let launch_cmd = cmd.unwrap_or(agent_name);

        let target = match backend {
            "herdr" => herdr::spawn_tab(&self.session, id, &wt_path, launch_cmd)?,
            "tmux" => tmux::spawn(&self.session, id, &wt_path, launch_cmd)?,
            _ => unreachable!(),
        };

        let record = WorkerRecord::new(
            id, agent_name, repo.to_string_lossy(), wt_path.to_string_lossy(),
            branch, backend, target, task, now_unix(),
        );
        self.registry.upsert(record.clone())?;
        self.registry.save()?;
        Ok(record)
    }

    /// Refreshes stall flags and returns all registered workers.
    pub fn list(&mut self) -> &[WorkerRecord] {
        self.registry.refresh_stalls(now_unix(), self.config.stall_sec);
        self.registry.list()
    }

    /// Captures recent output from a worker's backend target.
    pub fn peek(&self, id: &str, lines: usize) -> Result<String> {
        let worker = self
            .registry
            .get(id)
            .ok_or_else(|| VayuError::NotFound(format!("worker '{id}'")))?;
        match worker.backend.as_str() {
            "herdr" => herdr::peek(&worker.target, lines),
            "tmux" => tmux::peek(&worker.target, lines),
            other => Err(VayuError::InvalidArgs(format!(
                "unknown worker backend '{other}'"
            ))),
        }
    }

    /// Sends text input to a worker's backend target and records activity.
    pub fn send(&mut self, id: &str, text: &str) -> Result<()> {
        let (backend, target) = {
            let w = self
                .registry
                .get(id)
                .ok_or_else(|| VayuError::NotFound(format!("worker '{id}'")))?;
            (w.backend.clone(), w.target.clone())
        };
        match backend.as_str() {
            "herdr" => herdr::send_text(&target, text)?,
            "tmux" => tmux::send_text(&target, text)?,
            other => {
                return Err(VayuError::InvalidArgs(format!(
                    "unknown worker backend '{other}'"
                )));
            }
        }
        self.registry
            .set_status(id, "working", now_unix(), self.config.stall_sec)?;
        self.registry.save()
    }

    /// Sends raw key names (e.g. `Enter`, `Escape`, `C-c`) to a worker pane.
    pub fn send_keys(&self, id: &str, keys: &str) -> Result<()> {
        let worker = self
            .registry
            .get(id)
            .ok_or_else(|| VayuError::NotFound(format!("worker '{id}'")))?;
        let key_list: Vec<&str> = keys.split_whitespace().filter(|k| !k.is_empty()).collect();
        if key_list.is_empty() {
            return Err(VayuError::InvalidArgs("keys must not be empty".into()));
        }
        match worker.backend.as_str() {
            "herdr" => herdr::send_text(&worker.target, &key_list.join(" ")),
            "tmux" => tmux::send_keys(&worker.target, &key_list),
            other => Err(VayuError::InvalidArgs(format!(
                "unknown worker backend '{other}'"
            ))),
        }
    }

    /// Ensures the persistent Herdr server is running and returns live server status.
    pub fn ensure_herdr(&self) -> Result<ServerStatus> {
        herdr::ensure_server()?;
        Ok(self.server_status())
    }

    /// Stops a worker's backend target, optionally removing its worktree, and updates the registry.
    pub fn stop(&mut self, id: &str, remove_wt: bool, force: bool) -> Result<()> {
        let worker = self
            .registry
            .get(id)
            .cloned()
            .ok_or_else(|| VayuError::NotFound(format!("worker '{id}'")))?;

        let stop_res = match worker.backend.as_str() {
            "herdr" => herdr::stop_target(&worker.target),
            "tmux" => tmux::stop(&worker.target),
            other => Err(VayuError::InvalidArgs(format!(
                "unknown worker backend '{other}'"
            ))),
        };
        if !force {
            stop_res?;
        }
        if remove_wt && !worker.worktree.is_empty() && !worker.repo.is_empty() {
            let _ = worktree::remove_worktree(
                Path::new(&worker.repo),
                Path::new(&worker.worktree),
                &worker.branch,
                force,
            );
        }
        self.registry
            .set_status(id, "stopped", now_unix(), self.config.stall_sec)?;
        self.registry.save()
    }

    /// Polls until the worker reaches a terminal status, stalls, or `timeout_sec` elapses.
    pub fn wait(&mut self, id: &str, timeout_sec: u64, poll_ms: u64) -> Result<WorkerRecord> {
        let start = now_unix();
        let interval = Duration::from_millis(poll_ms.max(50));
        loop {
            let now = now_unix();
            self.registry.refresh_stalls(now, self.config.stall_sec);
            let worker = self
                .registry
                .get(id)
                .cloned()
                .ok_or_else(|| VayuError::NotFound(format!("worker '{id}'")))?;
            if is_terminal_status(&worker.status) || worker.stalled {
                return Ok(worker);
            }
            if now.saturating_sub(start) >= timeout_sec {
                return Err(VayuError::Runtime(format!(
                    "timed out waiting for worker '{id}' after {timeout_sec}s"
                )));
            }
            std::thread::sleep(interval);
        }
    }

    /// Sets a display-only Herdr agent view grouping.
    pub fn view(&self, target: &str, name: &str, title: &str, body: &str) -> Result<()> {
        if self.resolve_backend()? != "herdr" {
            return Err(VayuError::Unsupported(
                "agent views require the herdr backend".into(),
            ));
        }
        herdr::set_view(target, name, title, body)
    }

    /// Clears a display-only Herdr agent view grouping.
    pub fn clear_view(&self, target: &str, name: &str) -> Result<()> {
        if self.resolve_backend()? != "herdr" {
            return Err(VayuError::Unsupported(
                "agent views require the herdr backend".into(),
            ));
        }
        herdr::clear_view(target, name)
    }

    /// Registers an already-running external pane/window target in the registry.
    pub fn link(
        &mut self, id: &str, backend: &str, target: &str,
        agent: Option<&str>, repo: Option<&Path>, task: Option<&str>,
    ) -> Result<WorkerRecord> {
        validate_worker_id(id)?;
        let repo_s = repo.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let record = WorkerRecord::new(
            id, agent.unwrap_or(&self.config.default_agent), repo_s,
            String::new(), String::new(), backend, target, task.unwrap_or("linked"), now_unix(),
        );
        self.registry.upsert(record.clone())?;
        self.registry.save()?;
        Ok(record)
    }

    /// Returns compact `SwarmNode` projections for the HUD/bubble.
    pub fn hud_nodes(&mut self) -> Vec<SwarmNode> {
        self.registry.refresh_stalls(now_unix(), self.config.stall_sec);
        self.registry.to_hud_nodes()
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_and_wait_terminal_without_daemon() {
        let path = std::env::temp_dir().join(format!(
            "vayu-swarm-mgr-test-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let reg = SwarmRegistry::load(&path).unwrap();
        let cfg = SwarmConfig {
            backend: "tmux".into(),
            max_workers: 2,
            stall_sec: 300,
            ..SwarmConfig::default()
        };
        let mut mgr = SwarmManager::with_registry(cfg, reg);
        let linked = mgr.link("ext-1", "tmux", "%9", Some("omp"), None, Some("watch")).unwrap();
        assert_eq!(linked.target, "%9");
        assert_eq!(mgr.list().len(), 1);
        assert_eq!(mgr.hud_nodes()[0].id, "ext-1");

        mgr.registry
            .set_status("ext-1", "done", now_unix(), 300)
            .unwrap();
        let done = mgr.wait("ext-1", 1, 50).unwrap();
        assert_eq!(done.status, "done");

        let _ = std::fs::remove_file(&path);
    }
}
