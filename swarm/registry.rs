//! Firstmate-inspired atomic JSON worker registry (`<state_dir>/swarm.json`).

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use vayu_core::config::state_dir;
use vayu_core::protocol::SwarmNode;
use vayu_core::{Result, VayuError};

/// Maximum allowed length for a worker ID.
pub const MAX_WORKER_ID_LEN: usize = 48;

/// Statuses considered terminal (never marked as stalled).
pub const TERMINAL_STATUSES: &[&str] = &["idle", "done", "blocked", "stopped", "error"];

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Returns true if `status` represents a terminal or quiescent worker state.
pub fn is_terminal_status(status: &str) -> bool {
    let lower = status.trim().to_ascii_lowercase();
    TERMINAL_STATUSES.iter().any(|s| *s == lower)
}

/// Validates a worker ID: non-empty, ASCII alphanumeric plus `'-'`/`'_'`, max 48 chars.
pub fn validate_worker_id(id: &str) -> Result<()> {
    if id.is_empty() {
        return Err(VayuError::InvalidArgs("worker id must not be empty".into()));
    }
    if id.len() > MAX_WORKER_ID_LEN {
        return Err(VayuError::InvalidArgs(format!(
            "worker id '{id}' exceeds {MAX_WORKER_ID_LEN} chars"
        )));
    }
    if !id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(VayuError::InvalidArgs(format!(
            "worker id '{id}' must contain only ASCII alphanumeric, '-', or '_' characters"
        )));
    }
    Ok(())
}

/// Persistent metadata for a single swarm worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerRecord {
    pub id: String,
    pub agent: String,
    pub repo: String,
    pub worktree: String,
    pub branch: String,
    pub backend: String,
    pub target: String,
    pub status: String,
    pub task: String,
    pub started_at: u64,
    pub last_status: String,
    pub status_since: u64,
    pub last_transition: u64,
    #[serde(default)]
    pub stalled: bool,
}

impl WorkerRecord {
    /// Creates a new running worker record initialized at timestamp `now`.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>, agent: impl Into<String>, repo: impl Into<String>,
        worktree: impl Into<String>, branch: impl Into<String>, backend: impl Into<String>,
        target: impl Into<String>, task: impl Into<String>, now: u64,
    ) -> Self {
        let initial = "running".to_string();
        Self {
            id: id.into(), agent: agent.into(), repo: repo.into(),
            worktree: worktree.into(), branch: branch.into(), backend: backend.into(),
            target: target.into(), status: initial.clone(), task: task.into(),
            started_at: now, last_status: initial, status_since: now,
            last_transition: now, stalled: false,
        }
    }
}

/// Atomic JSON-backed registry of swarm workers.
#[derive(Debug, Clone)]
pub struct SwarmRegistry {
    path: PathBuf,
    workers: Vec<WorkerRecord>,
}

impl SwarmRegistry {
    /// Default registry path (`<state_dir>/swarm.json`).
    pub fn default_path() -> PathBuf {
        state_dir().join("swarm.json")
    }

    /// Loads a registry from `path`; returns an empty registry if the file does not exist.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        if !path.exists() {
            return Ok(Self {
                path,
                workers: Vec::new(),
            });
        }
        let raw = fs::read_to_string(&path)?;
        let trimmed = raw.trim();
        let workers = if trimmed.is_empty() {
            Vec::new()
        } else {
            serde_json::from_str::<Vec<WorkerRecord>>(trimmed)?
        };
        Ok(Self { path, workers })
    }

    /// Loads the registry from `<state_dir>/swarm.json`.
    pub fn load_default() -> Result<Self> {
        Self::load(Self::default_path())
    }

    /// Returns the backing JSON file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Persists the registry atomically (sibling temp file + sync + rename).
    pub fn save(&self) -> Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let file_name = self
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("swarm.json");
        let tmp_name = format!(".{file_name}.{}.{seq}.tmp", std::process::id());
        let tmp_path = self.path.with_file_name(tmp_name);

        let payload = serde_json::to_vec_pretty(&self.workers)?;
        let write_result = (|| -> std::io::Result<()> {
            let mut file = File::create(&tmp_path)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
            }
            file.write_all(&payload)?;
            file.write_all(b"\n")?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, &self.path)
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(VayuError::Io(err));
        }
        Ok(())
    }

    /// Validates and inserts or replaces a worker record by ID.
    pub fn upsert(&mut self, record: WorkerRecord) -> Result<()> {
        validate_worker_id(&record.id)?;
        if let Some(existing) = self.workers.iter_mut().find(|w| w.id == record.id) {
            *existing = record;
        } else {
            self.workers.push(record);
        }
        Ok(())
    }

    /// Removes and returns a worker record by ID, if present.
    pub fn remove(&mut self, id: &str) -> Option<WorkerRecord> {
        let idx = self.workers.iter().position(|w| w.id == id)?;
        Some(self.workers.remove(idx))
    }

    /// Looks up a worker record by ID.
    pub fn get(&self, id: &str) -> Option<&WorkerRecord> {
        self.workers.iter().find(|w| w.id == id)
    }

    /// Returns all worker records in insertion order.
    pub fn list(&self) -> &[WorkerRecord] {
        &self.workers
    }

    /// Updates a worker's status, tracking transitions and stall state.
    pub fn set_status(&mut self, id: &str, status: &str, now: u64, stall_sec: u64) -> Result<()> {
        let worker = self
            .workers
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or_else(|| VayuError::NotFound(format!("worker '{id}'")))?;
        if worker.status != status {
            worker.last_status = std::mem::replace(&mut worker.status, status.to_string());
            worker.status_since = now;
            worker.last_transition = now;
        }
        worker.stalled = compute_stalled(&worker.status, worker.status_since, now, stall_sec);
        Ok(())
    }

    /// Recomputes `stalled` flags for all workers at timestamp `now`.
    pub fn refresh_stalls(&mut self, now: u64, stall_sec: u64) {
        for worker in &mut self.workers {
            worker.stalled = compute_stalled(&worker.status, worker.status_since, now, stall_sec);
        }
    }

    /// Converts workers to compact `SwarmNode` items for the HUD/bubble.
    pub fn to_hud_nodes(&self) -> Vec<SwarmNode> {
        self.workers
            .iter()
            .map(|w| SwarmNode {
                id: w.id.clone(),
                agent: w.agent.clone(),
                status: if w.stalled {
                    "stalled".to_string()
                } else {
                    w.status.clone()
                },
            })
            .collect()
    }
}

fn compute_stalled(status: &str, status_since: u64, now: u64, stall_sec: u64) -> bool {
    stall_sec > 0 && !is_terminal_status(status) && now.saturating_sub(status_since) >= stall_sec
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "vayu-swarm-reg-{tag}-{}-{seq}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_worker(id: &str, now: u64) -> WorkerRecord {
        WorkerRecord::new(id, "omp", "/repo", "/repo-wt", format!("vayu/{id}"), "tmux", "%1", "fix bug", now)
    }

    #[test]
    fn id_validation_rules() {
        assert!(validate_worker_id("worker_1-alpha").is_ok());
        assert!(validate_worker_id(&"a".repeat(MAX_WORKER_ID_LEN)).is_ok());
        assert!(validate_worker_id("").is_err());
        assert!(validate_worker_id("bad id").is_err());
        assert!(validate_worker_id("bad/id").is_err());
        assert!(validate_worker_id(&"a".repeat(MAX_WORKER_ID_LEN + 1)).is_err());
    }

    #[test]
    fn atomic_save_and_reload_roundtrip() {
        let dir = TempDir::new("persist");
        let file = dir.path().join("nested").join("swarm.json");

        let mut reg = SwarmRegistry::load(&file).unwrap();
        assert!(reg.list().is_empty());

        reg.upsert(sample_worker("w1", 100)).unwrap();
        reg.save().unwrap();

        let entries: Vec<_> = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["swarm.json".to_string()]);

        let reloaded = SwarmRegistry::load(&file).unwrap();
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.get("w1").unwrap().branch, "vayu/w1");
    }

    #[test]
    fn transition_timestamps_and_stall_detection() {
        let dir = TempDir::new("stall");
        let mut reg = SwarmRegistry::load(dir.path().join("swarm.json")).unwrap();
        reg.upsert(sample_worker("w1", 100)).unwrap();

        // Same status preserves timestamps and marks stalled past threshold.
        reg.set_status("w1", "running", 400, 300).unwrap();
        let w = reg.get("w1").unwrap();
        assert_eq!(w.status_since, 100);
        assert_eq!(w.last_transition, 100);
        assert!(w.stalled);

        let nodes = reg.to_hud_nodes();
        assert_eq!(nodes[0].status, "stalled");

        // Changing status updates last_status/status_since/last_transition and clears stall.
        reg.set_status("w1", "working", 450, 300).unwrap();
        let w = reg.get("w1").unwrap();
        assert_eq!(w.last_status, "running");
        assert_eq!(w.status, "working");
        assert_eq!(w.status_since, 450);
        assert_eq!(w.last_transition, 450);
        assert!(!w.stalled);

        // Terminal statuses never stall, and stall_sec == 0 disables detection.
        reg.set_status("w1", "done", 500, 300).unwrap();
        reg.refresh_stalls(9999, 300);
        assert!(!reg.get("w1").unwrap().stalled);

        reg.set_status("w1", "working", 1000, 0).unwrap();
        reg.refresh_stalls(9999, 0);
        assert!(!reg.get("w1").unwrap().stalled);
        assert!(reg.remove("w1").is_some());
        assert!(reg.set_status("missing", "done", 1, 0).is_err());
    }
}
