//! Canonical append-only `memory.jsonl` store with supersession/tombstones,
//! three-layer secret scrubbing, pure-Rust keyword scoring, and rebuildable `summary.md`.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static MEM_SEQ: AtomicU64 = AtomicU64::new(0);

use serde::{Deserialize, Serialize};
use vayu_core::config::user_core_path;
use vayu_core::scrub::{is_denied_memory_source, scrub_memory_text};
use vayu_core::{Result, VayuError};

use crate::dots::dot_dir_at;
use crate::sessions::now_ms;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryRecord {
    pub id: String,
    pub ts: u64,
    #[serde(default = "default_kind")]
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub needs_review: bool,
}

fn default_kind() -> String { "fact".into() }
fn default_source() -> String { "manual".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppendResult {
    pub record: MemoryRecord,
    pub redacted: bool,
}

fn memory_path(base: &Path, dot_id: &str) -> Option<PathBuf> {
    Some(dot_dir_at(base, dot_id)?.join("memory.jsonl"))
}

fn summary_path(base: &Path, dot_id: &str) -> Option<PathBuf> {
    Some(dot_dir_at(base, dot_id)?.join("summary.md"))
}

fn next_mem_id() -> String {
    format!("m_{}_{}", now_ms(), MEM_SEQ.fetch_add(1, Ordering::Relaxed))
}

pub fn read_raw_records_at(base: &Path, dot_id: &str) -> Vec<MemoryRecord> {
    let Some(path) = memory_path(base, dot_id) else { return Vec::new(); };
    let Ok(raw) = std::fs::read_to_string(path) else { return Vec::new(); };
    raw.lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<MemoryRecord>(l).ok())
        .collect()
}

/// Collapse append-only supersession/tombstone lineage to currently active records.
pub fn active_records_at(base: &Path, dot_id: &str) -> Vec<MemoryRecord> {
    let raw = read_raw_records_at(base, dot_id);
    let mut superseded: HashSet<String> = HashSet::new();
    for rec in &raw {
        if let Some(old) = &rec.supersedes {
            superseded.insert(old.clone());
        }
    }
    let mut by_id: HashMap<String, MemoryRecord> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for rec in raw {
        if !by_id.contains_key(&rec.id) {
            order.push(rec.id.clone());
        }
        by_id.insert(rec.id.clone(), rec);
    }
    order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .filter(|r| !r.deleted && !superseded.contains(&r.id))
        .collect()
}

pub fn active_memory_count_at(base: &Path, dot_id: &str) -> usize {
    active_records_at(base, dot_id).len()
}

fn append_line(path: &Path, rec: &MemoryRecord) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    let line = serde_json::to_string(rec)
        .map_err(|e| VayuError::Runtime(format!("serialize memory record: {e}")))?;
    writeln!(f, "{line}")?;
    Ok(())
}

pub fn append_memory_at(
    base: &Path,
    dot_id: &str,
    text: &str,
    kind: &str,
    source: &str,
    pinned: bool,
    supersedes: Option<String>,
) -> Result<AppendResult> {
    if is_denied_memory_source(source) || is_denied_memory_source(text) {
        return Err(VayuError::Denied("source or text matched memory secret denylist".into()));
    }
    let clean = text.trim();
    if clean.is_empty() {
        return Err(VayuError::InvalidArgs("memory text cannot be empty".into()));
    }
    let path = memory_path(base, dot_id)
        .ok_or_else(|| VayuError::InvalidArgs(format!("invalid dot id '{dot_id}'")))?;
    let scrubbed = scrub_memory_text(clean);
    let norm_kind = match kind.trim().to_ascii_lowercase().as_str() {
        "pref" | "decision" | "note" => kind.trim().to_ascii_lowercase(),
        _ => "fact".into(),
    };
    let rec = MemoryRecord {
        id: next_mem_id(),
        ts: now_ms(),
        kind: norm_kind,
        text: scrubbed.text,
        pinned,
        supersedes,
        deleted: false,
        source: if source.trim().is_empty() { "manual".into() } else { source.trim().into() },
        needs_review: scrubbed.needs_review,
    };
    append_line(&path, &rec)?;
    Ok(AppendResult { record: rec, redacted: scrubbed.redacted })
}

/// Idempotently append a tombstone superseding `mem_id`. Returns `false` if already deleted/absent.
pub fn forget_memory_at(base: &Path, dot_id: &str, mem_id: &str) -> Result<bool> {
    let active = active_records_at(base, dot_id);
    if !active.iter().any(|r| r.id == mem_id) {
        return Ok(false);
    }
    let path = memory_path(base, dot_id)
        .ok_or_else(|| VayuError::InvalidArgs(format!("invalid dot id '{dot_id}'")))?;
    let tomb = MemoryRecord {
        id: next_mem_id(),
        ts: now_ms(),
        kind: "note".into(),
        text: String::new(),
        pinned: false,
        supersedes: Some(mem_id.to_string()),
        deleted: true,
        source: "manual".into(),
        needs_review: false,
    };
    append_line(&path, &tomb)?;
    Ok(true)
}

/// Lightweight keyword + pin-boost scoring over active records (`< 1 ms` for thousands of lines).
pub fn search_memory_at(base: &Path, dot_id: &str, query: &str, pinned_only: bool, limit: usize) -> Vec<MemoryRecord> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|t| t.to_ascii_lowercase())
        .filter(|t| !t.is_empty())
        .collect();
    let mut scored: Vec<(usize, u64, MemoryRecord)> = active_records_at(base, dot_id)
        .into_iter()
        .filter(|r| !pinned_only || r.pinned)
        .filter_map(|r| {
            let low = r.text.to_ascii_lowercase();
            let hits = if terms.is_empty() {
                1
            } else {
                terms.iter().filter(|t| low.contains(t.as_str())).count()
            };
            if hits == 0 {
                return None;
            }
            let boost = if r.pinned { 10 } else { 0 };
            Some((hits + boost, r.ts, r))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    scored.into_iter().take(limit.max(1)).map(|(_, _, r)| r).collect()
}

/// Rebuild the materialized human-readable `summary.md` strictly from `memory.jsonl`.
pub fn rebuild_summary_at(base: &Path, dot_id: &str) -> Result<PathBuf> {
    let path = summary_path(base, dot_id)
        .ok_or_else(|| VayuError::InvalidArgs(format!("invalid dot id '{dot_id}'")))?;
    let active = active_records_at(base, dot_id);
    let mut lines = vec![format!("# Dot Summary: {dot_id}"), String::new()];
    let pinned: Vec<&MemoryRecord> = active.iter().filter(|r| r.pinned).collect();
    if !pinned.is_empty() {
        lines.push("## Pinned".into());
        for r in pinned {
            lines.push(format!("- [{}] {}", r.kind, r.text));
        }
        lines.push(String::new());
    }
    let recent: Vec<&MemoryRecord> = active.iter().rev().filter(|r| !r.pinned).take(30).collect();
    if !recent.is_empty() {
        lines.push("## Recent".into());
        for r in recent {
            let flag = if r.needs_review { " (review)" } else { "" };
            lines.push(format!("- [{}]{flag} {}", r.kind, r.text));
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, format!("{}\n", lines.join("\n")))?;
    Ok(path)
}

/// Build compact read-only memory context injected into CLI agent turns for a Dot.
pub fn format_dot_context_at(base: &Path, dot_id: &str, prompt: &str) -> String {
    let mut parts = Vec::new();
    if let Ok(core) = std::fs::read_to_string(user_core_path()) {
        let t = core.trim();
        if !t.is_empty() {
            parts.push(format!("Shared user preferences (read-only):\n{t}"));
        }
    }
    let top = search_memory_at(base, dot_id, prompt, false, 8);
    if !top.is_empty() {
        let mut blk = format!("Dot '{dot_id}' memory:");
        for r in top {
            let pin = if r.pinned { "*" } else { "" };
            blk.push_str(&format!("\n- [{}{pin}] {}", r.kind, r.text));
        }
        parts.push(blk);
    }
    parts.join("\n\n")
}
