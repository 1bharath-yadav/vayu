//! Multi-agent swarm manager with atomic registry, Herdr protocol 22, tmux fallback, and git worktrees.

pub mod herdr;
pub mod registry;
pub mod tmux;
pub mod worktree;

use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use vayu_core::config::{DispatchProfile, SwarmConfig};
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

/// Typed completion contract written to `scratch/<run_id>/result.json` on the Swarm message plane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerResult {
    pub run_id: String,
    pub worker_id: String,
    #[serde(default)]
    pub dot_id: String,
    pub status: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub artifacts: Vec<String>,
    #[serde(default)]
    pub diff_stat: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Returns the isolated scratch directory (`<state_dir>/scratch/<run_id>/`) for a Swarm run.
pub fn scratch_run_dir(run_id: &str) -> std::path::PathBuf {
    let clean: String = run_id
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let id = if clean.is_empty() { "default" } else { clean.as_str() };
    vayu_core::config::scratch_dir().join(id)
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

    /// Resolves the best crew dispatch profile (`agent`, `model`, `effort`) for `task`
    /// using `config.dispatch_rules`, `config.preferred_provider`, and `config.default_profiles`.
    pub fn resolve_dispatch_profile(&self, task: &str) -> DispatchProfile {
        let stop = ["the", "and", "for", "with", "that", "this", "from", "task", "into", "when", "work", "are", "not"];
        let tokens: Vec<String> = task
            .to_ascii_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.len() >= 3 && !stop.contains(w))
            .map(String::from)
            .collect();
        let pref = self.config.preferred_provider.trim().to_ascii_lowercase();
        let mut best: Option<(usize, bool, DispatchProfile)> = None;
        for rule in &self.config.dispatch_rules {
            let cond = rule.when.to_ascii_lowercase();
            let hits = tokens.iter().filter(|t| cond.contains(t.as_str())).count();
            if hits == 0 {
                continue;
            }
            let is_pref = !pref.is_empty() && rule.agent.trim().eq_ignore_ascii_case(&pref);
            let better = match &best {
                None => true,
                Some((b_hits, b_pref, _)) => hits > *b_hits || (hits == *b_hits && is_pref && !*b_pref),
            };
            if better {
                best = Some((
                    hits,
                    is_pref,
                    DispatchProfile {
                        agent: if rule.agent.trim().is_empty() {
                            self.config.default_agent.clone()
                        } else {
                            rule.agent.trim().to_string()
                        },
                        model: rule.model.trim().to_string(),
                        effort: rule.effort.trim().to_string(),
                    },
                ));
            }
        }
        if let Some((_, _, profile)) = best {
            return profile;
        }
        if let Some(def) = self.config.default_profiles.first() {
            return DispatchProfile {
                agent: if def.agent.trim().is_empty() {
                    self.config.default_agent.clone()
                } else {
                    def.agent.trim().to_string()
                },
                model: def.model.trim().to_string(),
                effort: def.effort.trim().to_string(),
            };
        }
        DispatchProfile {
            agent: self.config.default_agent.clone(),
            model: String::new(),
            effort: String::new(),
        }
    }

    /// Formats a launch CLI string applying optional `model` and `effort` flags per harness.
    pub fn build_worker_cmd(profile: &DispatchProfile) -> String {
        let agent = profile.agent.trim();
        let mut parts = vec![agent.to_string()];
        let model = profile.model.trim();
        let effort = profile.effort.trim();
        match agent {
            "omp" => {
                if !model.is_empty() { parts.push(format!("--model={model}")); }
                if !effort.is_empty() { parts.push(format!("--thinking={effort}")); }
            }
            "codex" | "claude" => {
                if !model.is_empty() { parts.push(format!("--model \"{model}\"")); }
                if !effort.is_empty() { parts.push(format!("--effort {effort}")); }
            }
            "agy" => {
                if !model.is_empty() { parts.push(format!("--model \"{model}\"")); }
                if !effort.is_empty() { parts.push(format!("--effort {effort}")); }
            }
            "opencode" => {
                if !model.is_empty() { parts.push(format!("--model \"{model}\"")); }
            }
            _ => {}
        }
        parts.join(" ")
    }

    /// Checks per-project capacity (`config.project_capacity`) by repo directory name.
    pub fn check_project_capacity(&self, repo: &Path) -> Result<()> {
        let Some(name) = repo.file_name().and_then(|s| s.to_str()) else {
            return Ok(());
        };
        let Some(&cap) = self.config.project_capacity.get(name) else {
            return Ok(());
        };
        if cap == 0 {
            return Ok(());
        }
        let active = self
            .registry
            .list()
            .iter()
            .filter(|w| {
                !is_terminal_status(&w.status)
                    && Path::new(&w.repo).file_name().and_then(|s| s.to_str()) == Some(name)
            })
            .count();
        if active >= cap {
            return Err(VayuError::Denied(format!(
                "project_capacity limit ({cap}) reached for '{name}'"
            )));
        }
        Ok(())
    }

    /// Compact Firstmate operating contract injected into daemon turns when `role == "firstmate"`.
    pub fn render_firstmate_context(&mut self) -> String {
        let crew_summary = {
            let active_workers = self.list();
            if active_workers.is_empty() {
                "none".to_string()
            } else {
                active_workers
                    .iter()
                    .take(8)
                    .map(|w| {
                        let st = if w.stalled { "stalled" } else { w.status.as_str() };
                        format!("{} ({} · {})", w.id, w.agent, st)
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        };
        let c = &self.config;
        let rules_summary = if c.dispatch_rules.is_empty() {
            "default crew agent only".to_string()
        } else {
            c.dispatch_rules
                .iter()
                .take(6)
                .map(|r| format!("[{}] -> {} {} {}", r.when.trim(), r.agent, r.model, r.effort).trim().to_string())
                .collect::<Vec<_>>()
                .join("; ")
        };
        let yolo_note = if c.default_yolo {
            "yolo=on (explicit standing merge consent enabled)"
        } else {
            "yolo=off (ask captain before merging/destructive actions)"
        };
        format!(
            "Firstmate mode active (role={}):\n\
             - Coordinate crew via `vayu swarm spawn|list|peek|send|stop`; keep direct repo edits in isolated worktrees.\n\
             - Backend={}, worktree_tool={}, default_agent={}, max_workers={}, stall_sec={}, delivery_mode={}, branch_prefix={}, {}.\n\
             - Calm={}, wait_no_turns={}, fast_wake={}, shared_quota={}, startup_memory_budget={}.\n\
             - Active crew: {}.\n\
             - Dispatch rules: {}.",
            c.role, c.backend, c.worktree_tool, c.default_agent, c.max_workers, c.stall_sec,
            c.default_delivery_mode, c.branch_prefix, yolo_note,
            c.calm, c.wait_no_turns, c.fast_wake, c.shared_quota, c.startup_memory_budget,
            crew_summary, rules_summary
        )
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
        self.spawn_in_session(id, repo, task, agent, cmd, None)
    }

    /// Creates a worker bound to an explicit `session_id` (falling back to `VAYU_SESSION_ID`).
    pub fn spawn_in_session(
        &mut self,
        id: &str,
        repo: &Path,
        task: &str,
        agent: Option<&str>,
        cmd: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<WorkerRecord> {
        validate_worker_id(id)?;
        if self.registry.get(id).is_some() {
            return Err(VayuError::Denied(format!(
                "worker '{id}' already exists in the registry"
            )));
        }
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
        self.check_project_capacity(repo)?;
        let backend = self.resolve_backend()?;
        let (wt_path, branch, worktree_tool) =
            worktree::create_worktree_with_tool(repo, id, &self.config.worktree_tool)?;
        let resolved = self.resolve_dispatch_profile(task);
        let agent_name = agent
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&resolved.agent)
            .to_string();
        let launch_profile = DispatchProfile {
            agent: agent_name.clone(),
            model: if agent.is_some() { String::new() } else { resolved.model },
            effort: if agent.is_some() { String::new() } else { resolved.effort },
        };
        let default_cmd = Self::build_worker_cmd(&launch_profile);
        let launch_cmd = cmd.unwrap_or(&default_cmd);

        let target_result = match backend {
            "herdr" => herdr::spawn_tab(&self.session, id, &wt_path, launch_cmd),
            "tmux" => tmux::spawn(&self.session, id, &wt_path, launch_cmd),
            _ => unreachable!(),
        };
        let target = match target_result {
            Ok(target) => target,
            Err(cause) => {
                let cleanup_errors = cleanup_spawn_resources(
                    None,
                    repo,
                    &wt_path,
                    &branch,
                    worktree_tool,
                    false,
                );
                return Err(with_cleanup_context(cause, cleanup_errors));
            }
        };

        let mut record = WorkerRecord::new(
            id, agent_name, repo.to_string_lossy(), wt_path.to_string_lossy(),
            branch, backend, target, task, now_unix(),
        );
        record.worktree_tool = worktree_tool.as_str().to_string();
        if let Some(sid) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
            record.session_id = sid.to_string();
        } else if let Ok(sid) = std::env::var("VAYU_SESSION_ID") {
            record.session_id = sid.trim().to_string();
        }
        if let Ok(pid) = std::env::var("VAYU_PARENT_WORKER") {
            record.parent_id = pid.trim().to_string();
        }
        if let Err(cause) = self.registry.upsert(record.clone()) {
            let cleanup_errors = cleanup_spawn_resources(
                Some((&record.backend, &record.target)),
                repo,
                &wt_path,
                &record.branch,
                worktree_tool,
                true,
            );
            return Err(with_cleanup_context(cause, cleanup_errors));
        }
        if let Err(cause) = self.registry.save() {
            self.registry.remove(id);
            let mut cleanup_errors = Vec::new();
            if let Err(err) = self.registry.save() {
                cleanup_errors.push(format!("could not roll back registry record: {err}"));
            }
            cleanup_errors.extend(cleanup_spawn_resources(
                Some((&record.backend, &record.target)),
                repo,
                &wt_path,
                &record.branch,
                worktree_tool,
                true,
            ));
            return Err(with_cleanup_context(cause, cleanup_errors));
        }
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
            let tool = recorded_worktree_tool(
                &worker.worktree_tool,
                Path::new(&worker.repo),
                &self.config.worktree_tool,
            )?;
            worktree::remove_worktree_with_tool(
                Path::new(&worker.repo),
                Path::new(&worker.worktree),
                &worker.branch,
                force,
                tool,
            )?;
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

fn recorded_worktree_tool(recorded: &str, repo: &Path, requested: &str) -> Result<WorktreeTool> {
    match recorded.trim().to_ascii_lowercase().as_str() {
        "treehouse" => Ok(WorktreeTool::Treehouse),
        "git" => Ok(WorktreeTool::Git),
        "" => Ok(worktree::detect_tool(repo, requested)),
        other => Err(VayuError::InvalidArgs(format!(
            "unknown worktree tool '{other}'"
        ))),
    }
}

fn cleanup_spawn_resources(
    target: Option<(&str, &str)>,
    repo: &Path,
    worktree_path: &Path,
    branch: &str,
    worktree_tool: WorktreeTool,
    force: bool,
) -> Vec<String> {
    let backend_cleanup = || {
        if let Some((backend, target)) = target {
            match backend {
                "herdr" => herdr::stop_target(target),
                "tmux" => tmux::stop(target),
                other => Err(VayuError::InvalidArgs(format!(
                    "unknown worker backend '{other}' during rollback"
                ))),
            }
        } else {
            Ok(())
        }
    };
    let worktree_cleanup = || {
        worktree::remove_worktree_with_tool(
            repo,
            worktree_path,
            branch,
            force,
            worktree_tool,
        )
    };
    collect_cleanup_errors(backend_cleanup, worktree_cleanup)
}

fn collect_cleanup_errors(
    backend_cleanup: impl FnOnce() -> Result<()>,
    worktree_cleanup: impl FnOnce() -> Result<()>,
) -> Vec<String> {
    let mut errors = Vec::new();
    if let Err(err) = backend_cleanup() {
        errors.push(format!("backend cleanup failed: {err}"));
    }
    if let Err(err) = worktree_cleanup() {
        errors.push(format!("worktree cleanup failed: {err}"));
    }
    errors
}

fn with_cleanup_context(cause: VayuError, cleanup_errors: Vec<String>) -> VayuError {
    if cleanup_errors.is_empty() {
        cause
    } else {
        VayuError::Runtime(format!(
            "{cause}; rollback was incomplete: {}",
            cleanup_errors.join("; ")
        ))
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
    fn rollback_attempts_worktree_cleanup_after_backend_cleanup_fails() {
        let backend_called = std::cell::Cell::new(false);
        let worktree_called = std::cell::Cell::new(false);
        let errors = collect_cleanup_errors(
            || {
                backend_called.set(true);
                Err(VayuError::Runtime("backend unavailable".into()))
            },
            || {
                worktree_called.set(true);
                Err(VayuError::Runtime("worktree busy".into()))
            },
        );

        assert!(backend_called.get());
        assert!(worktree_called.get());
        assert_eq!(errors.len(), 2);
        assert!(errors[0].contains("backend unavailable"));
        assert!(errors[1].contains("worktree busy"));
        let error = with_cleanup_context(
            VayuError::Runtime("registry write failed".into()),
            errors,
        );
        assert!(error.to_string().contains("registry write failed"));
        assert!(error.to_string().contains("rollback was incomplete"));
    }

    #[test]
    fn persisted_worktree_tool_wins_over_current_configuration() {
        let repo = std::env::temp_dir();
        assert_eq!(
            recorded_worktree_tool("treehouse", &repo, "git").unwrap(),
            WorktreeTool::Treehouse
        );
        assert_eq!(
            recorded_worktree_tool("git", &repo, "treehouse").unwrap(),
            WorktreeTool::Git
        );
        assert_eq!(
            recorded_worktree_tool("", &repo, "git").unwrap(),
            WorktreeTool::Git
        );
        assert!(recorded_worktree_tool("unknown", &repo, "auto").is_err());
    }

    #[test]
    fn stop_removal_error_does_not_mark_worker_stopped() {
        let root = std::env::temp_dir().join(format!(
            "vayu-swarm-stop-cleanup-{}-{}",
            std::process::id(),
            now_unix()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let repo = root.join("not-a-git-repository");
        std::fs::create_dir_all(&repo).unwrap();
        let registry_path = root.join("swarm.json");
        let mut registry = SwarmRegistry::load(&registry_path).unwrap();
        registry
            .upsert(WorkerRecord::new(
                "cleanup-worker",
                "codex",
                repo.to_string_lossy(),
                root.join("missing-worktree").to_string_lossy(),
                "vayu/cleanup-worker",
                "tmux",
                "missing-target",
                "exercise cleanup error handling",
                now_unix(),
            ))
            .unwrap();
        registry.save().unwrap();
        let mut manager = SwarmManager::with_registry(SwarmConfig::default(), registry);

        let err = manager.stop("cleanup-worker", true, true).unwrap_err();

        assert!(err.to_string().contains("git") || err.to_string().contains("worktree"));
        assert_eq!(
            manager.registry().get("cleanup-worker").unwrap().status,
            "running"
        );
        let _ = std::fs::remove_dir_all(root);
    }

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

    #[test]
    fn resolves_dispatch_profile_and_enforces_project_capacity() {
        let path = std::env::temp_dir().join(format!(
            "vayu-swarm-dispatch-test-{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let reg = SwarmRegistry::load(&path).unwrap();
        let mut cfg = SwarmConfig {
            default_agent: "codex".into(),
            preferred_provider: "claude".into(),
            dispatch_rules: vec![vayu_core::config::DispatchRule {
                when: "frontend UI components styling design".into(),
                agent: "agy".into(),
                model: "Gemini Helium (High)".into(),
                effort: "medium".into(),
                why: "UI work".into(),
            }],
            ..SwarmConfig::default()
        };
        cfg.project_capacity.insert("vayu".into(), 1);
        let mut mgr = SwarmManager::with_registry(cfg, reg);
        let prof = mgr.resolve_dispatch_profile("polish frontend UI components");
        assert_eq!(prof.agent, "agy");
        assert_eq!(prof.model, "Gemini Helium (High)");
        assert_eq!(
            SwarmManager::build_worker_cmd(&prof),
            "agy --model \"Gemini Helium (High)\" --effort medium"
        );
        let ctx = mgr.render_firstmate_context();
        assert!(ctx.contains("Firstmate mode active"));

        mgr.link("w1", "tmux", "%1", Some("codex"), Some(Path::new("/tmp/vayu")), Some("fix")).unwrap();
        assert!(mgr.check_project_capacity(Path::new("/tmp/vayu")).is_err());
        assert!(mgr.check_project_capacity(Path::new("/tmp/other")).is_ok());

        let _ = std::fs::remove_file(&path);
    }
}
