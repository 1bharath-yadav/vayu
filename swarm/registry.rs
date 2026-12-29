//! Firstmate-inspired atomic JSON worker registry (`<state_dir>/swarm.json`).

use std::fs::{self, OpenOptions};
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
    /// Tool that created this worktree (`git` or `treehouse`), persisted so removal
    /// continues through the matching backend even if repository config changes.
    #[serde(default = "default_worktree_tool")]
    pub worktree_tool: String,
    pub branch: String,
    pub backend: String,
    pub target: String,
    pub status: String,
    pub task: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub parent_id: String,
    pub started_at: u64,
    pub last_status: String,
    pub status_since: u64,
    pub last_transition: u64,
    #[serde(default)]
    pub stalled: bool,
}

fn default_worktree_tool() -> String {
    // Empty marks a pre-field record so removal can use the legacy auto-detection
    // behavior instead of guessing which tool created an existing worktree.
    String::new()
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
            worktree: worktree.into(), worktree_tool: default_worktree_tool(),
            branch: branch.into(), backend: backend.into(),
            target: target.into(), status: initial.clone(), task: task.into(),
            session_id: String::new(), parent_id: String::new(),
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
    /// Snapshot this instance was loaded from. `save` uses it to rebase local edits
    /// onto the latest on-disk state while holding the inter-process lock.
    baseline: Vec<WorkerRecord>,
}

impl SwarmRegistry {
    /// Default registry path (`<state_dir>/swarm.json`).
    pub fn default_path() -> PathBuf {
        state_dir().join("swarm.json")
    }

    /// Loads a registry from `path`; returns an empty registry if the file does not exist.
    pub fn load(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let workers = read_workers(&path)?;
        Ok(Self {
            path,
            baseline: workers.clone(),
            workers,
        })
    }

    /// Loads the registry from `<state_dir>/swarm.json`.
    pub fn load_default() -> Result<Self> {
        Self::load(Self::default_path())
    }

    /// Returns the backing JSON file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Persists local changes atomically and merges independent concurrent updates.
    ///
    /// The lock is held from the latest disk reload through the replacement rename.
    /// Edits are computed against the snapshot loaded by this instance, then applied
    /// to the latest file so two stale registries updating different workers cannot
    /// overwrite each other's records.
    pub fn save(&mut self) -> Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let lock_path = lock_path(&self.path);
        let lock_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(lock_path)?;
        lock_file.lock()?;

        let mut latest = read_workers(&self.path)?;
        merge_local_changes(&self.baseline, &self.workers, &mut latest);

        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let file_name = self
            .path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("swarm.json");
        let tmp_name = format!(".{file_name}.{}.{seq}.tmp", std::process::id());
        let tmp_path = self.path.with_file_name(tmp_name);

        let payload = serde_json::to_vec_pretty(&latest)?;
        let write_result = (|| -> std::io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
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

        self.workers.clone_from(&latest);
        self.baseline.clone_from(&latest);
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

    /// Returns active (non-stopped) workers belonging to `session_id`.
    pub fn for_session(&self, session_id: &str) -> Vec<&WorkerRecord> {
        let sid = session_id.trim();
        if sid.is_empty() {
            return Vec::new();
        }
        self.workers
            .iter()
            .filter(|w| w.status != "stopped" && w.session_id == sid)
            .collect()
    }

    /// Converts workers to compact `SwarmNode` items for the HUD/bubble.
    pub fn to_hud_nodes(&self) -> Vec<SwarmNode> {
        Self::records_to_hud_nodes(self.workers.iter())
    }

    /// Converts active workers scoped to `session_id` into `SwarmNode` items.
    pub fn to_hud_nodes_for_session(&self, session_id: &str) -> Vec<SwarmNode> {
        Self::records_to_hud_nodes(self.for_session(session_id).into_iter())
    }

    fn records_to_hud_nodes<'a>(iter: impl Iterator<Item = &'a WorkerRecord>) -> Vec<SwarmNode> {
        iter.map(|w| SwarmNode {
            id: w.id.clone(),
            agent: w.agent.clone(),
            status: if w.stalled {
                "stalled".to_string()
            } else {
                w.status.clone()
            },
            session_id: w.session_id.clone(),
            parent_id: w.parent_id.clone(),
            task: w.task.clone(),
            stalled: w.stalled,
        })
        .collect()
    }
}

fn lock_path(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("swarm.json");
    path.with_file_name(format!(".{file_name}.lock"))
}

fn read_workers(path: &Path) -> Result<Vec<WorkerRecord>> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(VayuError::Io(err)),
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        Ok(Vec::new())
    } else {
        Ok(serde_json::from_str::<Vec<WorkerRecord>>(trimmed)?)
    }
}

fn merge_local_changes(
    baseline: &[WorkerRecord],
    local: &[WorkerRecord],
    latest: &mut Vec<WorkerRecord>,
) {
    // A deletion made by this instance is an explicit local change. Apply it even
    // when another writer changed the same record after this instance was loaded.
    for old in baseline {
        if !local.iter().any(|worker| worker.id == old.id) {
            latest.retain(|worker| worker.id != old.id);
        }
    }

    // Only records changed or added by this instance are written. Unchanged stale
    // records leave any newer concurrent value from `latest` intact.
    for worker in local {
        let unchanged = baseline
            .iter()
            .find(|old| old.id == worker.id)
            .is_some_and(|old| old == worker);
        if unchanged {
            continue;
        }
        if let Some(current) = latest.iter_mut().find(|current| current.id == worker.id) {
            *current = worker.clone();
        } else {
            latest.push(worker.clone());
        }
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

        let mut entries: Vec<_> = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        entries.sort();
        assert_eq!(
            entries,
            vec![".swarm.json.lock".to_string(), "swarm.json".to_string()]
        );

        let reloaded = SwarmRegistry::load(&file).unwrap();
        assert_eq!(reloaded.list().len(), 1);
        assert_eq!(reloaded.get("w1").unwrap().branch, "vayu/w1");
    }

    #[test]
    fn old_worker_record_marks_worktree_tool_unknown() {
        let old = serde_json::json!({
            "id":"w1", "agent":"omp", "repo":"/repo", "worktree":"/repo-wt",
            "branch":"vayu/w1", "backend":"tmux", "target":"%1", "status":"running",
            "task":"fix bug", "started_at":1, "last_status":"running", "status_since":1,
            "last_transition":1
        });
        let record: WorkerRecord = serde_json::from_value(old).unwrap();
        assert!(record.worktree_tool.is_empty());
    }

    #[test]
    fn concurrent_saves_preserve_updates_from_stale_snapshots() {
        const WRITERS: usize = 8;
        let dir = TempDir::new("concurrent");
        let file = dir.path().join("swarm.json");
        SwarmRegistry::load(&file).unwrap().save().unwrap();

        let loaded = std::sync::Barrier::new(WRITERS);
        let ready_to_save = std::sync::Barrier::new(WRITERS);
        std::thread::scope(|scope| {
            for index in 0..WRITERS {
                let file = file.clone();
                let loaded = &loaded;
                let ready_to_save = &ready_to_save;
                scope.spawn(move || {
                    let mut registry = SwarmRegistry::load(file).unwrap();
                    registry
                        .upsert(sample_worker(&format!("w{index}"), index as u64))
                        .unwrap();
                    loaded.wait();
                    ready_to_save.wait();
                    registry.save().unwrap();
                });
            }
        });

        let registry = SwarmRegistry::load(&file).unwrap();
        assert_eq!(registry.list().len(), WRITERS);
        for index in 0..WRITERS {
            assert!(registry.get(&format!("w{index}")).is_some());
        }
        let raw = fs::read_to_string(file).unwrap();
        assert_eq!(
            serde_json::from_str::<Vec<WorkerRecord>>(&raw)
                .unwrap()
                .len(),
            WRITERS
        );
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

    #[test]
    fn for_session_filters_by_session_and_excludes_stopped() {
        let mut reg = SwarmRegistry::load(std::env::temp_dir().join(format!("vayu-sw-sess-{}.json", std::process::id()))).unwrap();
        let mut w1 = WorkerRecord::new("w1", "codex", "/r", "/wt1", "b1", "tmux", "t1", "task1", 10);
        w1.session_id = "s-a".into();
        let mut w2 = WorkerRecord::new("w2", "claude", "/r", "/wt2", "b2", "tmux", "t2", "task2", 10);
        w2.session_id = "s-b".into();
        let mut w3 = WorkerRecord::new("w3", "omp", "/r", "/wt3", "b3", "tmux", "t3", "task3", 10);
        w3.session_id = "s-a".into();
        w3.status = "stopped".into();
        let w4 = WorkerRecord::new("w4", "codex", "/r", "/wt4", "b4", "tmux", "t4", "legacy", 10);
        reg.upsert(w1).unwrap();
        reg.upsert(w2).unwrap();
        reg.upsert(w3).unwrap();
        reg.upsert(w4).unwrap();
        let sa: Vec<&str> = reg.for_session("s-a").iter().map(|w| w.id.as_str()).collect();
        assert_eq!(sa, vec!["w1"]);
        assert!(reg.for_session("s-new").is_empty());
        assert!(reg.for_session("").is_empty());
    }
}
