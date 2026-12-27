//! Persistent isolated Dots store (`~/.local/state/vayu/dots/<dot_id>/`).
//!
//! Every Vayu install always provisions a built-in coordinator Dot named `firstmate`
//! (matching `SwarmConfig.role = "firstmate"`). Specialist Dots sit beside it as peers
//! linked many-to-many with `ProjectRecord` IDs via `projects[]`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vayu_core::config::dots_dir;
use vayu_core::{Result, VayuError};

use crate::dot_memory::active_memory_count_at;
use crate::sessions::now_ms;

pub const FIRSTMATE_ID: &str = "firstmate";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DotProfile {
    pub id: String,
    pub name: String,
    pub role: String,
    pub default_agent: String,
    pub model: String,
    pub effort: String,
    pub instructions: String,
    pub projects: Vec<String>,
    pub allowed_skills: Vec<String>,
    pub allowed_actuators: Vec<String>,
    pub schedule: String,
    pub created_at: u64,
    pub updated_at: u64,
}

impl Default for DotProfile {
    fn default() -> Self {
        Self {
            id: FIRSTMATE_ID.into(),
            name: "Firstmate".into(),
            role: "coordinator".into(),
            default_agent: "codex".into(),
            model: String::new(),
            effort: "high".into(),
            instructions: "Coordinate tasks across specialist Dots and bounded Swarms; keep replies concise.".into(),
            projects: Vec::new(),
            allowed_skills: Vec::new(),
            allowed_actuators: vec!["click".into(), "type".into(), "press".into(), "screenshot".into()],
            schedule: String::new(),
            created_at: 0,
            updated_at: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DotSummary {
    pub id: String,
    pub name: String,
    pub role: String,
    pub agent: String,
    pub projects: Vec<String>,
    pub mem_count: usize,
    pub builtin: bool,
}

pub fn sanitize_dot_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() > 48 || trimmed.contains("..") {
        return None;
    }
    let clean: String = trimmed
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let clean = clean.trim_matches('-').to_string();
    (!clean.is_empty() && clean != "." && clean != "..").then_some(clean)
}

pub fn dot_dir_at(base: &Path, id: &str) -> Option<PathBuf> {
    let clean = sanitize_dot_id(id)?;
    Some(base.join(clean))
}

pub fn dot_workspace_at(base: &Path, id: &str) -> Option<PathBuf> {
    Some(dot_dir_at(base, id)?.join("workspace"))
}

fn profile_path(dir: &Path) -> PathBuf {
    dir.join("profile.toml")
}

pub fn write_profile_at(base: &Path, profile: &DotProfile) -> Result<()> {
    let dir = dot_dir_at(base, &profile.id)
        .ok_or_else(|| VayuError::InvalidArgs(format!("invalid dot id '{}'", profile.id)))?;
    std::fs::create_dir_all(dir.join("workspace"))?;
    let body = toml::to_string_pretty(profile)
        .map_err(|e| VayuError::Runtime(format!("serialize dot profile: {e}")))?;
    let path = profile_path(&dir);
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, body)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Idempotently provisions the mandatory built-in `firstmate` coordinator Dot.
pub fn ensure_firstmate_dot_at(base: &Path, default_agent: &str) -> Result<DotProfile> {
    if let Some(existing) = get_dot_at(base, FIRSTMATE_ID) {
        return Ok(existing);
    }
    let now = now_ms();
    let agent = if default_agent.trim().is_empty() { "codex" } else { default_agent.trim() };
    let profile = DotProfile {
        id: FIRSTMATE_ID.into(),
        name: "Firstmate".into(),
        role: "firstmate".into(),
        default_agent: agent.to_string(),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };
    write_profile_at(base, &profile)?;
    Ok(profile)
}

pub fn ensure_firstmate_dot(default_agent: &str) -> Result<DotProfile> {
    ensure_firstmate_dot_at(&dots_dir(), default_agent)
}

pub fn get_dot_at(base: &Path, id: &str) -> Option<DotProfile> {
    let dir = dot_dir_at(base, id)?;
    let raw = std::fs::read_to_string(profile_path(&dir)).ok()?;
    let mut p: DotProfile = toml::from_str(&raw).ok()?;
    p.id = sanitize_dot_id(id)?;
    Some(p)
}

pub fn create_dot_at(
    base: &Path,
    raw_id: &str,
    name: Option<&str>,
    role: Option<&str>,
    default_agent: &str,
    projects: &[String],
    skills: &[String],
) -> Result<(DotProfile, bool)> {
    let id = sanitize_dot_id(raw_id)
        .ok_or_else(|| VayuError::InvalidArgs(format!("invalid dot id '{raw_id}'")))?;
    if let Some(existing) = get_dot_at(base, &id) {
        return Ok((existing, false));
    }
    let now = now_ms();
    let profile = DotProfile {
        id: id.clone(),
        name: name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&id).to_string(),
        role: role.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("specialist").to_string(),
        default_agent: if default_agent.trim().is_empty() { "codex".into() } else { default_agent.trim().into() },
        projects: projects.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        allowed_skills: skills.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        created_at: now,
        updated_at: now,
        ..Default::default()
    };
    write_profile_at(base, &profile)?;
    Ok((profile, true))
}

pub fn list_dots_at(base: &Path) -> Vec<DotSummary> {
    let Ok(rd) = std::fs::read_dir(base) else { return Vec::new(); };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        if !entry.path().is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().into_owned();
        if let Some(p) = get_dot_at(base, &id) {
            let mem_count = active_memory_count_at(base, &p.id);
            out.push(DotSummary {
                builtin: p.id == FIRSTMATE_ID,
                id: p.id,
                name: p.name,
                role: p.role,
                agent: p.default_agent,
                projects: p.projects,
                mem_count,
            });
        }
    }
    out.sort_by(|a, b| b.builtin.cmp(&a.builtin).then_with(|| a.id.cmp(&b.id)));
    out
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct DotPatch {
    pub name: Option<String>,
    pub role: Option<String>,
    pub default_agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub instructions: Option<String>,
    pub allowed_skills: Option<Vec<String>>,
    pub allowed_actuators: Option<Vec<String>>,
    pub schedule: Option<String>,
}

/// Updates editable fields on an existing Dot while keeping `id`, `created_at`, and `projects`.
pub fn update_dot_at(base: &Path, dot_id: &str, patch: &DotPatch) -> Result<DotProfile> {
    let mut p = get_dot_at(base, dot_id)
        .ok_or_else(|| VayuError::NotFound(format!("dot '{dot_id}' not found")))?;
    if let Some(v) = &patch.name && !v.trim().is_empty() { p.name = v.trim().to_string(); }
    if let Some(v) = &patch.role && !v.trim().is_empty() { p.role = v.trim().to_string(); }
    if let Some(v) = &patch.default_agent && !v.trim().is_empty() { p.default_agent = v.trim().to_string(); }
    if let Some(v) = &patch.model { p.model = v.trim().to_string(); }
    if let Some(v) = &patch.effort { p.effort = v.trim().to_string(); }
    if let Some(v) = &patch.instructions { p.instructions = v.to_string(); }
    if let Some(v) = &patch.allowed_skills {
        p.allowed_skills = v.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
    if let Some(v) = &patch.allowed_actuators {
        p.allowed_actuators = v.iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
    if let Some(v) = &patch.schedule { p.schedule = v.trim().to_string(); }
    p.updated_at = now_ms();
    write_profile_at(base, &p)?;
    Ok(p)
}

pub fn bind_project_at(base: &Path, dot_id: &str, project_id: &str) -> Result<DotProfile> {
    let mut p = get_dot_at(base, dot_id)
        .ok_or_else(|| VayuError::NotFound(format!("dot '{dot_id}' not found")))?;
    let pid = project_id.trim();
    if pid.is_empty() {
        return Err(VayuError::InvalidArgs("project id is required".into()));
    }
    if !p.projects.iter().any(|x| x == pid) {
        p.projects.push(pid.to_string());
        p.updated_at = now_ms();
        write_profile_at(base, &p)?;
    }
    Ok(p)
}

pub fn unbind_project_at(base: &Path, dot_id: &str, project_id: &str) -> Result<DotProfile> {
    let mut p = get_dot_at(base, dot_id)
        .ok_or_else(|| VayuError::NotFound(format!("dot '{dot_id}' not found")))?;
    let before = p.projects.len();
    p.projects.retain(|x| x != project_id.trim());
    if p.projects.len() != before {
        p.updated_at = now_ms();
        write_profile_at(base, &p)?;
    }
    Ok(p)
}

pub fn delete_dot_at(base: &Path, dot_id: &str) -> Result<bool> {
    let clean = sanitize_dot_id(dot_id)
        .ok_or_else(|| VayuError::InvalidArgs(format!("invalid dot id '{dot_id}'")))?;
    if clean == FIRSTMATE_ID {
        return Err(VayuError::Denied("cannot delete built-in 'firstmate' coordinator dot".into()));
    }
    let dir = base.join(clean);
    if !dir.exists() {
        return Ok(false);
    }
    std::fs::remove_dir_all(dir)?;
    Ok(true)
}
