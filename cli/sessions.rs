//! Atomic multi-session history & project storage for `vayu` daemon and CLI.
//! Stored under `~/.local/state/vayu/sessions/<id>.json` and `projects.json`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use vayu_core::config::state_dir;
use vayu_core::{Result, VayuError};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttachmentRef {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedSession {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub project_id: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub notes: Vec<String>,
    pub updated_at: u64,
    #[serde(default)]
    pub history: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionSummary {
    pub id: String,
    pub title: String,
    pub project_id: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub has_memory: bool,
    pub turns: usize,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub cwd: String,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub default_agent: String,
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectSummary {
    #[serde(flatten)]
    pub project: ProjectRecord,
    pub cwd_exists: bool,
    pub session_count: usize,
    pub last_active_at: u64,
}

#[derive(Debug, Default, Clone)]
pub struct ProjectPatch {
    pub name: Option<String>,
    pub cwd: Option<String>,
    pub instructions: Option<String>,
    pub default_agent: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeleteProjectResult {
    pub deleted: bool,
    pub id: String,
    pub detached_sessions: usize,
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn sanitize_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    if trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub fn title_from_prompt(prompt: &str) -> String {
    let first = prompt
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("New chat")
        .trim();
    let count = first.chars().count();
    if count <= 48 {
        first.to_string()
    } else {
        let head: String = first.chars().take(45).collect();
        format!("{head}...")
    }
}

pub fn expand_tilde(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "~" || trimmed.starts_with("~/") {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_default();
        if !home.is_empty() {
            return if trimmed == "~" {
                home
            } else {
                format!("{}{}", home.trim_end_matches('/'), &trimmed[1..])
            };
        }
    }
    trimmed.to_string()
}

fn validate_default_agent(raw: &str) -> Result<String> {
    let clean = raw.trim().to_ascii_lowercase();
    if clean.is_empty() || crate::agent::SUPPORTED_AGENTS.contains(&clean.as_str()) {
        Ok(clean)
    } else {
        Err(VayuError::InvalidArgs(format!(
            "unsupported default agent '{clean}' (use: {} or empty)",
            crate::agent::SUPPORTED_AGENTS.join(", ")
        )))
    }
}

fn generate_project_id(existing: &[ProjectRecord], name: &str, ts_ms: u64) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-').to_string();
    let prefix = if slug.is_empty() {
        "proj"
    } else {
        &slug[..slug.len().min(20)]
    };
    let base_id = format!("{prefix}-{ts_ms}");
    if existing.iter().all(|p| p.id != base_id) {
        return base_id;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base_id}-{n}");
        if existing.iter().all(|p| p.id != candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn sessions_dir_at(base: &Path) -> PathBuf {
    base.join("sessions")
}

fn projects_path_at(base: &Path) -> PathBuf {
    base.join("projects.json")
}

fn write_projects_at(base: &Path, projects: &[ProjectRecord]) -> Result<()> {
    std::fs::create_dir_all(base)?;
    let path = projects_path_at(base);
    let tmp = base.join("projects.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(projects)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

pub fn save_session_at(base: &Path, rec: &SavedSession) -> Result<()> {
    let safe = sanitize_id(&rec.id)
        .ok_or_else(|| VayuError::InvalidArgs(format!("invalid session id '{}'", rec.id)))?;
    let dir = sessions_dir_at(base);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{safe}.json"));
    let tmp = dir.join(format!("{safe}.json.tmp"));
    std::fs::write(&tmp, serde_json::to_vec(rec)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

pub fn load_session_at(base: &Path, id: &str) -> Option<SavedSession> {
    let safe = sanitize_id(id)?;
    let raw = std::fs::read_to_string(sessions_dir_at(base).join(format!("{safe}.json"))).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn list_sessions_at(base: &Path, project_filter: Option<&str>) -> Vec<SessionSummary> {
    let Ok(rd) = std::fs::read_dir(sessions_dir_at(base)) else {
        return Vec::new();
    };
    let mut rows: Vec<SessionSummary> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                return None;
            }
            let raw = std::fs::read_to_string(&p).ok()?;
            let s: SavedSession = serde_json::from_str(&raw).ok()?;
            if let Some(pf) = project_filter.filter(|x| !x.trim().is_empty())
                && s.project_id != pf.trim()
            {
                return None;
            }
            Some(SessionSummary {
                id: s.id,
                title: if s.title.is_empty() {
                    "Untitled".into()
                } else {
                    s.title
                },
                project_id: s.project_id,
                pinned: s.pinned,
                has_memory: !s.summary.trim().is_empty() || !s.notes.is_empty(),
                turns: s.history.len(),
                updated_at: s.updated_at,
            })
        })
        .collect();
    rows.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.updated_at.cmp(&a.updated_at)));
    rows
}

pub fn rename_session_at(base: &Path, id: &str, title: &str) -> Result<SavedSession> {
    let mut rec = load_session_at(base, id)
        .ok_or_else(|| VayuError::NotFound(format!("session '{id}' not found")))?;
    let clean = title.trim();
    if clean.is_empty() {
        return Err(VayuError::InvalidArgs("title cannot be empty".into()));
    }
    rec.title = clean.chars().take(80).collect();
    rec.updated_at = now_ms();
    save_session_at(base, &rec)?;
    Ok(rec)
}

pub fn pin_session_at(base: &Path, id: &str, pinned: bool) -> Result<SavedSession> {
    let mut rec = load_session_at(base, id)
        .ok_or_else(|| VayuError::NotFound(format!("session '{id}' not found")))?;
    rec.pinned = pinned;
    save_session_at(base, &rec)?;
    Ok(rec)
}

pub fn update_session_memory_at(
    base: &Path,
    id: &str,
    summary: Option<&str>,
    add_note: Option<&str>,
    remove_note_idx: Option<usize>,
) -> Result<SavedSession> {
    let mut rec = load_session_at(base, id)
        .ok_or_else(|| VayuError::NotFound(format!("session '{id}' not found")))?;
    if let Some(s) = summary {
        rec.summary = s.trim().chars().take(2000).collect();
    }
    if let Some(n) = add_note.map(str::trim).filter(|s| !s.is_empty()) {
        rec.notes.push(n.chars().take(400).collect());
    }
    if let Some(idx) = remove_note_idx
        && idx < rec.notes.len()
    {
        rec.notes.remove(idx);
    }
    rec.updated_at = now_ms();
    save_session_at(base, &rec)?;
    Ok(rec)
}

pub fn search_sessions_at(base: &Path, query: &str) -> Vec<SessionSummary> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return list_sessions_at(base, None);
    }
    let Ok(rd) = std::fs::read_dir(sessions_dir_at(base)) else {
        return Vec::new();
    };
    let mut rows: Vec<SessionSummary> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                return None;
            }
            let s: SavedSession = serde_json::from_str(&std::fs::read_to_string(&p).ok()?).ok()?;
            let hit = s.title.to_ascii_lowercase().contains(&q)
                || s.summary.to_ascii_lowercase().contains(&q)
                || s.notes.iter().any(|n| n.to_ascii_lowercase().contains(&q))
                || s.history.iter().any(|(u, a)| {
                    u.to_ascii_lowercase().contains(&q) || a.to_ascii_lowercase().contains(&q)
                });
            if !hit {
                return None;
            }
            Some(SessionSummary {
                id: s.id,
                title: s.title,
                project_id: s.project_id,
                pinned: s.pinned,
                has_memory: !s.summary.trim().is_empty() || !s.notes.is_empty(),
                turns: s.history.len(),
                updated_at: s.updated_at,
            })
        })
        .collect();
    rows.sort_by(|a, b| b.pinned.cmp(&a.pinned).then_with(|| b.updated_at.cmp(&a.updated_at)));
    rows
}

pub fn export_session_markdown_at(base: &Path, id: &str) -> Result<String> {
    let rec = load_session_at(base, id)
        .ok_or_else(|| VayuError::NotFound(format!("session '{id}' not found")))?;
    let mut out = format!("# {}\n\n- Session ID: `{}`\n- Pinned: {}\n", rec.title, rec.id, rec.pinned);
    if !rec.summary.trim().is_empty() {
        out.push_str(&format!("\n## Summary\n\n{}\n", rec.summary.trim()));
    }
    if !rec.notes.is_empty() {
        out.push_str("\n## Memory Notes\n\n");
        for n in &rec.notes {
            out.push_str(&format!("- {n}\n"));
        }
    }
    out.push_str("\n## Transcript\n\n");
    for (i, (u, a)) in rec.history.iter().enumerate() {
        out.push_str(&format!("### Turn {}\n**User:**\n{u}\n\n**Assistant:**\n{a}\n\n", i + 1));
    }
    Ok(out)
}

/// Format Orca-style staged file attachments cleanly for CLI agents (`claude @path` or `<attached_files>`).
pub fn format_attachments_block(agent: &str, attachments: &[AttachmentRef]) -> String {
    if attachments.is_empty() {
        return String::new();
    }
    let mut lines = Vec::with_capacity(attachments.len() + 2);
    if agent.eq_ignore_ascii_case("claude") {
        lines.push("Attached files (read directly from disk):".to_string());
        for a in attachments {
            lines.push(format!("@{} ({}, {} bytes)", a.path, a.mime, a.bytes));
        }
    } else {
        lines.push("<attached_files>".to_string());
        for a in attachments {
            lines.push(format!("- {} | path: {} | mime: {} | bytes: {}", a.name, a.path, a.mime, a.bytes));
        }
        lines.push("</attached_files>".to_string());
    }
    lines.join("\n")
}

/// Validate attachment paths (denying `..` traversal) and keep readable local file metadata.
pub fn validate_attachments(raw: &[AttachmentRef]) -> Vec<AttachmentRef> {
    raw.iter()
        .filter_map(|a| {
            let expanded = expand_tilde(&a.path);
            if expanded.is_empty() || expanded.contains("..") {
                return None;
            }
            let p = Path::new(&expanded);
            if !p.is_file() {
                return None;
            }
            let bytes = std::fs::metadata(p).map(|m| m.len()).unwrap_or(a.bytes);
            let name = if a.name.trim().is_empty() {
                p.file_name().and_then(|s| s.to_str()).unwrap_or("file").to_string()
            } else {
                a.name.trim().to_string()
            };
            let mime = if a.mime.trim().is_empty() {
                match p.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
                    "png" => "image/png",
                    "jpg" | "jpeg" => "image/jpeg",
                    "webp" => "image/webp",
                    "md" => "text/markdown",
                    "json" => "application/json",
                    "rs" | "kt" | "py" | "ts" | "js" | "txt" | "toml" | "yaml" | "yml" => "text/plain",
                    _ => "application/octet-stream",
                }
                .to_string()
            } else {
                a.mime.trim().to_string()
            };
            Some(AttachmentRef { name, path: expanded, mime, bytes })
        })
        .collect()
}

pub fn delete_session_at(base: &Path, id: &str) -> Result<bool> {
    let safe = sanitize_id(id)
        .ok_or_else(|| VayuError::InvalidArgs(format!("invalid session id '{id}'")))?;
    let path = sessions_dir_at(base).join(format!("{safe}.json"));
    if path.is_file() {
        std::fs::remove_file(path)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

pub fn list_projects_at(base: &Path) -> Vec<ProjectRecord> {
    let Ok(raw) = std::fs::read_to_string(projects_path_at(base)) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn summarize_project(rec: ProjectRecord, count: usize, last_sess_at: u64) -> ProjectSummary {
    let cwd_exists = !rec.cwd.is_empty() && Path::new(&rec.cwd).is_dir();
    let updated = rec.updated_at.max(rec.created_at);
    let last_active_at = last_sess_at.max(updated);
    ProjectSummary {
        project: rec,
        cwd_exists,
        session_count: count,
        last_active_at,
    }
}

pub fn list_project_summaries_at(base: &Path) -> Vec<ProjectSummary> {
    let mut stats: HashMap<String, (usize, u64)> = HashMap::new();
    for s in list_sessions_at(base, None) {
        if !s.project_id.is_empty() {
            let entry = stats.entry(s.project_id).or_insert((0, 0));
            entry.0 += 1;
            entry.1 = entry.1.max(s.updated_at);
        }
    }
    let mut out: Vec<ProjectSummary> = list_projects_at(base)
        .into_iter()
        .map(|rec| {
            let (count, last_at) = stats.get(&rec.id).copied().unwrap_or((0, 0));
            summarize_project(rec, count, last_at)
        })
        .collect();
    out.sort_by(|a, b| {
        b.last_active_at
            .cmp(&a.last_active_at)
            .then_with(|| b.project.created_at.cmp(&a.project.created_at))
    });
    out
}

pub fn get_project_at(base: &Path, id: &str) -> Option<ProjectRecord> {
    let needle = id.trim();
    list_projects_at(base).into_iter().find(|p| p.id == needle)
}

pub fn get_project_detail_at(
    base: &Path,
    id: &str,
) -> Option<(ProjectSummary, Vec<SessionSummary>)> {
    let rec = get_project_at(base, id)?;
    let sessions = list_sessions_at(base, Some(&rec.id));
    let last_at = sessions.first().map(|s| s.updated_at).unwrap_or(0);
    let summary = summarize_project(rec, sessions.len(), last_at);
    Some((summary, sessions))
}

pub fn create_project_at(
    base: &Path,
    name: &str,
    cwd: &str,
    instructions: &str,
    default_agent: &str,
) -> Result<ProjectRecord> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(VayuError::InvalidArgs("project name cannot be empty".into()));
    }
    let agent = validate_default_agent(default_agent)?;
    let mut projects = list_projects_at(base);
    let ts = now_ms();
    let rec = ProjectRecord {
        id: generate_project_id(&projects, clean, ts),
        name: clean.to_string(),
        cwd: expand_tilde(cwd),
        instructions: instructions.trim().to_string(),
        default_agent: agent,
        created_at: ts,
        updated_at: ts,
    };
    projects.insert(0, rec.clone());
    write_projects_at(base, &projects)?;
    Ok(rec)
}

pub fn update_project_at(base: &Path, id: &str, patch: ProjectPatch) -> Result<ProjectRecord> {
    let needle = id.trim();
    let mut projects = list_projects_at(base);
    let Some(proj) = projects.iter_mut().find(|p| p.id == needle) else {
        return Err(VayuError::NotFound(format!("project '{needle}' not found")));
    };
    if let Some(name) = patch.name {
        let clean = name.trim();
        if clean.is_empty() {
            return Err(VayuError::InvalidArgs("project name cannot be empty".into()));
        }
        proj.name = clean.to_string();
    }
    if let Some(cwd) = patch.cwd {
        proj.cwd = expand_tilde(&cwd);
    }
    if let Some(instructions) = patch.instructions {
        proj.instructions = instructions.trim().to_string();
    }
    if let Some(default_agent) = patch.default_agent {
        proj.default_agent = validate_default_agent(&default_agent)?;
    }
    proj.updated_at = now_ms();
    let updated = proj.clone();
    write_projects_at(base, &projects)?;
    Ok(updated)
}

pub fn delete_project_at(base: &Path, id: &str) -> Result<DeleteProjectResult> {
    let needle = id.trim().to_string();
    let mut projects = list_projects_at(base);
    let before = projects.len();
    projects.retain(|p| p.id != needle);
    if projects.len() == before {
        return Ok(DeleteProjectResult {
            deleted: false,
            id: needle,
            detached_sessions: 0,
        });
    }
    write_projects_at(base, &projects)?;

    // Preserve chat history by clearing orphaned project_id references.
    let mut detached_sessions = 0usize;
    if let Ok(rd) = std::fs::read_dir(sessions_dir_at(base)) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = std::fs::read_to_string(&p) else {
                continue;
            };
            let Ok(mut rec) = serde_json::from_str::<SavedSession>(&raw) else {
                continue;
            };
            if rec.project_id == needle {
                rec.project_id.clear();
                if save_session_at(base, &rec).is_ok() {
                    detached_sessions += 1;
                }
            }
        }
    }
    Ok(DeleteProjectResult {
        deleted: true,
        id: needle,
        detached_sessions,
    })
}

pub fn save_session(rec: &SavedSession) -> Result<()> { save_session_at(&state_dir(), rec) }
pub fn load_session(id: &str) -> Option<SavedSession> { load_session_at(&state_dir(), id) }
pub fn list_sessions(project_filter: Option<&str>) -> Vec<SessionSummary> { list_sessions_at(&state_dir(), project_filter) }
pub fn delete_session(id: &str) -> Result<bool> { delete_session_at(&state_dir(), id) }
pub fn rename_session(id: &str, title: &str) -> Result<SavedSession> { rename_session_at(&state_dir(), id, title) }
pub fn pin_session(id: &str, pinned: bool) -> Result<SavedSession> { pin_session_at(&state_dir(), id, pinned) }
pub fn update_session_memory(id: &str, summary: Option<&str>, add_note: Option<&str>, remove_note_idx: Option<usize>) -> Result<SavedSession> {
    update_session_memory_at(&state_dir(), id, summary, add_note, remove_note_idx)
}
pub fn search_sessions(query: &str) -> Vec<SessionSummary> { search_sessions_at(&state_dir(), query) }
pub fn export_session_markdown(id: &str) -> Result<String> { export_session_markdown_at(&state_dir(), id) }
pub fn list_project_summaries() -> Vec<ProjectSummary> { list_project_summaries_at(&state_dir()) }
pub fn get_project(id: &str) -> Option<ProjectRecord> { get_project_at(&state_dir(), id) }
pub fn get_project_detail(id: &str) -> Option<(ProjectSummary, Vec<SessionSummary>)> { get_project_detail_at(&state_dir(), id) }
pub fn create_project(name: &str, cwd: &str, instructions: &str, default_agent: &str) -> Result<ProjectRecord> {
    create_project_at(&state_dir(), name, cwd, instructions, default_agent)
}
pub fn update_project(id: &str, patch: ProjectPatch) -> Result<ProjectRecord> {
    update_project_at(&state_dir(), id, patch)
}
pub fn delete_project(id: &str) -> Result<DeleteProjectResult> { delete_project_at(&state_dir(), id) }

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vayu-sess-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn roundtrips_sessions_and_projects_safely() {
        let dir = temp_dir("rt");
        assert!(sanitize_id("../etc").is_none());

        let proj = create_project_at(&dir, "Vayu App", &dir.to_string_lossy(), "Be concise.", "codex").unwrap();
        let proj2 = create_project_at(&dir, "Vayu App", "", "", "").unwrap();
        assert_ne!(proj.id, proj2.id);
        assert!(create_project_at(&dir, "Bad", "", "", "unknown-bot").is_err());

        let s1 = SavedSession {
            id: "s-1".into(),
            title: title_from_prompt("Fix button overlap\nmore details"),
            project_id: proj.id.clone(),
            pinned: false,
            summary: String::new(),
            notes: Vec::new(),
            updated_at: 99_999_999_999_999,
            history: vec![("q".into(), "a".into())],
        };
        let s2 = SavedSession {
            id: "s-2".into(),
            title: "Other".into(),
            project_id: "".into(),
            pinned: false,
            summary: String::new(),
            notes: Vec::new(),
            updated_at: 20,
            history: vec![],
        };
        save_session_at(&dir, &s1).unwrap();
        save_session_at(&dir, &s2).unwrap();

        let summaries = list_project_summaries_at(&dir);
        assert_eq!(summaries[0].project.id, proj.id);
        assert_eq!(summaries[0].session_count, 1);
        assert!(summaries[0].cwd_exists);
        assert_eq!(summaries[1].session_count, 0);

        let updated = update_project_at(
            &dir,
            &proj.id,
            ProjectPatch {
                name: Some("Vayu Core".into()),
                default_agent: Some("omp".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.name, "Vayu Core");
        assert_eq!(updated.default_agent, "omp");
        assert_eq!(updated.instructions, "Be concise.");

        let (detail, sess) = get_project_detail_at(&dir, &proj.id).unwrap();
        assert_eq!(detail.project.name, "Vayu Core");
        assert_eq!(sess.len(), 1);

        let del = delete_project_at(&dir, &proj.id).unwrap();
        assert!(del.deleted);
        assert_eq!(del.detached_sessions, 1);
        assert_eq!(load_session_at(&dir, "s-1").unwrap().project_id, "");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loads_legacy_projects_json_without_new_fields() {
        let dir = temp_dir("legacy");
        let raw = r#"[{"id":"old-1","name":"Legacy","cwd":"","created_at":42}]"#;
        std::fs::write(projects_path_at(&dir), raw).unwrap();
        let rows = list_projects_at(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instructions, "");
        assert_eq!(rows[0].default_agent, "");
        assert_eq!(rows[0].updated_at, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pins_memory_search_export_and_attachments_work() {
        let dir = temp_dir("mem");
        save_session_at(&dir, &SavedSession {
            id: "a1".into(), title: "First".into(), project_id: String::new(),
            pinned: false, summary: String::new(), notes: Vec::new(),
            updated_at: 100, history: vec![("vulkan question".into(), "use mesa anv".into())],
        }).unwrap();
        save_session_at(&dir, &SavedSession {
            id: "a2".into(), title: "Second".into(), project_id: String::new(),
            pinned: false, summary: String::new(), notes: Vec::new(),
            updated_at: 200, history: vec![("hello".into(), "hi".into())],
        }).unwrap();

        pin_session_at(&dir, "a1", true).unwrap();
        rename_session_at(&dir, "a1", "Iris Xe Vulkan").unwrap();
        update_session_memory_at(&dir, "a1", Some("Switched LLM to Vulkan"), Some("Cap ctx at 8k"), None).unwrap();

        let listed = list_sessions_at(&dir, None);
        assert_eq!(listed[0].id, "a1");
        assert!(listed[0].pinned && listed[0].has_memory);

        let hits = search_sessions_at(&dir, "mesa anv");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "a1");

        let md = export_session_markdown_at(&dir, "a1").unwrap();
        assert!(md.contains("# Iris Xe Vulkan") && md.contains("Cap ctx at 8k"));

        let att = vec![AttachmentRef { name: "ui.png".into(), path: "/tmp/ui.png".into(), mime: "image/png".into(), bytes: 42 }];
        assert!(format_attachments_block("claude", &att).contains("@/tmp/ui.png"));
        assert!(format_attachments_block("codex", &att).contains("<attached_files>"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
