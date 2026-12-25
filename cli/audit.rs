//! Append-only JSONL audit log (`~/.local/state/vayu/audit.jsonl`) with replayable args.

use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use vayu_core::Result;
use vayu_core::config::state_dir;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub ts: u64,
    pub op: String,
    pub target: String,
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Value>,
}

pub fn audit_path() -> PathBuf {
    state_dir().join("audit.jsonl")
}

pub fn record_audit(op: &str, target: &str, outcome: &str) {
    record_audit_with_args(op, target, outcome, None);
}

pub fn record_audit_with_args(op: &str, target: &str, outcome: &str, args: Option<Value>) {
    let dir = state_dir();
    let _ = std::fs::create_dir_all(&dir);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let entry = AuditEntry {
        ts,
        op: op.to_string(),
        target: target.to_string(),
        outcome: outcome.to_string(),
        args,
    };
    if let Ok(line) = serde_json::to_string(&entry)
        && let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(audit_path())
    {
        let _ = writeln!(f, "{line}");
    }
}

pub fn read_tail(limit: usize) -> Result<Vec<AuditEntry>> {
    let path = audit_path();
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Ok(Vec::new());
    };
    let mut entries: Vec<AuditEntry> = raw
        .lines()
        .filter_map(|line| serde_json::from_str::<AuditEntry>(line.trim()).ok())
        .collect();
    if entries.len() > limit {
        entries.drain(0..entries.len() - limit);
    }
    Ok(entries)
}
