//! Shareable declarative + optional HTML/JS Artifacts store (`~/.local/state/vayu/artifacts/`).
//! - Built-in artifacts expose real Termux/Linux tools (`ffmpeg`, `sherpa-onnx-offline-denoiser`, `yt-dlp`, `git`/`cargo`).
//! - Actions execute strictly via parameterized `argv[]` templates (NEVER `/bin/sh -c`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vayu_core::config::state_dir;
use vayu_core::env::has_binary;
use vayu_core::{Result, VayuError};

const MAX_MANIFEST_BYTES: usize = 128 * 1024;
const MAX_HTML_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtifactRequires {
    pub bins: Vec<String>,
    pub versions: BTreeMap<String, String>,
    pub install_hint: String,
    pub install_cmd: String,
    pub install_cmds: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtifactScopes {
    pub projects: bool,
    pub roots: Vec<String>,
    /// `"none"` | `"loopback"` | `"any"`.
    pub network: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtifactField {
    pub id: String,
    pub label: String,
    /// `"file"` | `"folder"` | `"project"` | `"text"` | `"number"` | `"select"` | `"toggle"` | `"extra_flags"`.
    pub kind: String,
    pub default: String,
    pub accept: String,
    pub hint: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub options: Vec<String>,
    pub required: bool,
    /// Optional exact CLI flag emitted when non-empty (e.g. `"-crf"`, `"-an"` for toggle).
    pub flag: String,
    /// Optional UI group (`"core"` | `"advanced"`).
    pub group: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtifactPreset {
    pub id: String,
    pub label: String,
    pub description: String,
    pub action: String,
    pub values: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtifactConcept {
    pub id: String,
    pub label: String,
    pub description: String,
    pub actions: Vec<String>,
    pub fields: Vec<String>,
    pub presets: Vec<ArtifactPreset>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArtifactAction {
    pub id: String,
    pub label: String,
    pub bin: String,
    pub args: Vec<String>,
    /// `"ffmpeg"` | `"yt-dlp"` | `"lines"`.
    pub progress: String,
    pub service: bool,
    pub output_ext: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ArtifactManifest {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default = "default_category")]
    pub category: String,
    /// `"builtin"` | `"local"` | `"url"`.
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub requires: ArtifactRequires,
    #[serde(default)]
    pub scopes: ArtifactScopes,
    #[serde(default)]
    pub fields: Vec<ArtifactField>,
    #[serde(default)]
    pub actions: Vec<ArtifactAction>,
    #[serde(default)]
    pub concepts: Vec<ArtifactConcept>,
    /// Supported platforms (`"linux"`, `"windows"`, `"android"`). Empty = all platforms.
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub share_accept: Vec<String>,
    #[serde(default)]
    pub has_html: bool,
}

const VALID_PLATFORMS: &[&str] = &["linux", "windows", "android"];

pub fn artifact_supports_platform(m: &ArtifactManifest, platform: &str) -> bool {
    if m.platforms.is_empty() {
        return true;
    }
    let target = platform.trim();
    m.platforms.iter().any(|p| p.trim().eq_ignore_ascii_case(target))
}

fn default_version() -> String {
    "1.0.0".into()
}
fn default_category() -> String {
    "Utility".into()
}
fn default_source() -> String {
    "local".into()
}

pub(crate) fn artifacts_dir_at(base: &Path) -> PathBuf {
    base.join("artifacts")
}

pub use crate::artifact_presets::*;

pub fn sanitize_artifact_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let clean: String = trimmed
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let clean = clean.trim_matches('-').to_string();
    (!clean.is_empty()).then_some(clean)
}

pub fn builtin_artifacts() -> Vec<ArtifactManifest> {
    crate::artifact_builtins::builtin_artifacts()
}

fn is_dep_installed(name: &str) -> bool {
    if let Some(rel) = name.strip_prefix("model:") {
        let rel = rel.trim();
        if rel.is_empty() || rel.contains("..") {
            return false;
        }
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_else(|_| ".".into());
        return std::path::PathBuf::from(home)
            .join(".local/share/vayu/models")
            .join(rel)
            .exists();
    }
    has_binary(name)
}

pub fn bin_status_map(m: &ArtifactManifest) -> BTreeMap<String, bool> {
    let mut map = BTreeMap::new();
    for b in &m.requires.bins {
        map.insert(b.clone(), is_dep_installed(b));
    }
    for a in &m.actions {
        if !a.bin.trim().is_empty() {
            map.entry(a.bin.clone()).or_insert_with(|| is_dep_installed(&a.bin));
        }
    }
    map
}

/// Probe installed CLI versions (`-version` for ffmpeg, `--version` for others).
pub fn bin_version_map(m: &ArtifactManifest) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (bin, ok) in bin_status_map(m) {
        if !ok || bin.starts_with("model:") {
            continue;
        }
        if matches!(bin.as_str(), "sv" | "pkg" | "termux-wake-lock" | "termux-wake-unlock") {
            continue;
        }
        let (probe_bin, flag) = if bin == "sherpa-onnx-offline-denoiser" {
            ("sherpa-onnx-version", "")
        } else if bin == "ffmpeg" || bin == "ffprobe" {
            (bin.as_str(), "-version")
        } else {
            (bin.as_str(), "--version")
        };
        let mut cmd = std::process::Command::new(probe_bin);
        if !flag.is_empty() {
            cmd.arg(flag);
        }
        let line = cmd
            .output()
            .ok()
            .and_then(|o| {
                let s = String::from_utf8_lossy(&o.stdout);
                let first = s.lines().next().unwrap_or("").trim().to_string();
                if first.is_empty() {
                    let e = String::from_utf8_lossy(&o.stderr);
                    let ef = e.lines().next().unwrap_or("").trim().to_string();
                    (!ef.is_empty()).then_some(ef)
                } else {
                    Some(first)
                }
            })
            .map(|l| l.chars().take(64).collect::<String>())
            .unwrap_or_default();
        if !line.is_empty() {
            out.insert(bin, line);
        }
    }
    out
}

pub fn list_artifacts_at(base: &Path) -> Vec<ArtifactManifest> {
    let mut out = builtin_artifacts();
    let dir = artifacts_dir_at(base);
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return out;
    };
    for ent in entries.flatten() {
        let p = ent.path().join("artifact.json");
        if let Ok(raw) = std::fs::read_to_string(&p)
            && let Ok(mut m) = serde_json::from_str::<ArtifactManifest>(&raw)
        {
            m.has_html = ent.path().join("ui.html").is_file();
            if !out.iter().any(|x| x.id == m.id) {
                out.push(m);
            }
        }
    }
    out
}

pub fn get_artifact_at(base: &Path, id: &str) -> Option<(ArtifactManifest, Option<String>)> {
    let needle = id.trim();
    if let Some(b) = builtin_artifacts().into_iter().find(|a| a.id == needle) {
        let html = crate::artifact_builtins::builtin_artifact_html(&b.id);
        return Some((b, html));
    }
    let dir = artifacts_dir_at(base).join(sanitize_artifact_id(needle)?);
    let raw = std::fs::read_to_string(dir.join("artifact.json")).ok()?;
    let mut m: ArtifactManifest = serde_json::from_str(&raw).ok()?;
    let html = std::fs::read_to_string(dir.join("ui.html")).ok();
    m.has_html = html.is_some();
    Some((m, html))
}

pub fn asset_mime(rel: &str) -> Option<&'static str> {
    let ext = Path::new(rel).extension().and_then(|s| s.to_str())?.to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => Some("text/html; charset=utf-8"),
        "js" | "mjs" => Some("application/javascript; charset=utf-8"),
        "css" => Some("text/css; charset=utf-8"),
        "json" => Some("application/json; charset=utf-8"),
        "svg" => Some("image/svg+xml"),
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "gif" => Some("image/gif"),
        "wasm" => Some("application/wasm"),
        "woff2" => Some("font/woff2"),
        _ => None,
    }
}

pub fn get_artifact_asset_at(base: &Path, id: &str, rel: &str) -> Option<(Vec<u8>, &'static str)> {
    let clean_id = sanitize_artifact_id(id)?;
    let rel_clean = rel.trim().trim_start_matches('/');
    if rel_clean.is_empty() || rel_clean.contains("..") || rel_clean.contains('\\') || rel_clean.contains('\0') {
        return None;
    }
    let mime = asset_mime(rel_clean)?;
    let root = artifacts_dir_at(base).join(clean_id).canonicalize().ok()?;
    let target = root.join(rel_clean).canonicalize().ok()?;
    if !target.starts_with(&root) || !target.is_file() {
        return None;
    }
    let bytes = std::fs::read(&target).ok()?;
    (bytes.len() <= 2 * 1024 * 1024).then_some((bytes, mime))
}

pub fn get_artifact_asset(id: &str, rel: &str) -> Option<(Vec<u8>, &'static str)> {
    get_artifact_asset_at(&state_dir(), id, rel)
}

#[cfg(test)]
pub fn install_artifact_at(
    base: &Path,
    manifest_raw: &str,
    html: Option<&str>,
    source: &str,
    origin: &str,
) -> Result<ArtifactManifest> {
    install_artifact_bundle_at(base, manifest_raw, html, None, source, origin)
}

pub fn install_artifact_bundle_at(
    base: &Path,
    manifest_raw: &str,
    html: Option<&str>,
    assets: Option<&BTreeMap<String, String>>,
    source: &str,
    origin: &str,
) -> Result<ArtifactManifest> {
    if manifest_raw.len() > MAX_MANIFEST_BYTES {
        return Err(VayuError::InvalidArgs("artifact.json exceeds 128 KB limit".into()));
    }
    let mut m: ArtifactManifest = serde_json::from_str(manifest_raw)
        .map_err(|e| VayuError::InvalidArgs(format!("invalid artifact.json: {e}")))?;
    let id = sanitize_artifact_id(&m.id)
        .ok_or_else(|| VayuError::InvalidArgs("artifact id is required".into()))?;
    if builtin_artifacts().iter().any(|b| b.id == id) {
        return Err(VayuError::InvalidArgs(format!("'{id}' conflicts with built-in artifact")));
    }
    let mut norm_platforms = Vec::with_capacity(m.platforms.len());
    for p in &m.platforms {
        let clean = p.trim().to_ascii_lowercase();
        if !VALID_PLATFORMS.contains(&clean.as_str()) {
            return Err(VayuError::InvalidArgs(format!(
                "unsupported platform '{p}' in platforms (use: {})",
                VALID_PLATFORMS.join(", ")
            )));
        }
        if !norm_platforms.contains(&clean) {
            norm_platforms.push(clean);
        }
    }
    m.platforms = norm_platforms;
    if m.actions.is_empty() {
        return Err(VayuError::InvalidArgs("artifact must declare at least one action".into()));
    }
    for act in &m.actions {
        if act.bin.trim().is_empty() {
            return Err(VayuError::InvalidArgs(format!("action '{}' has empty bin", act.id)));
        }
        if act.bin.contains('/') && !act.bin.starts_with('/') {
            return Err(VayuError::InvalidArgs(format!("action '{}' bin must be a name or absolute path", act.id)));
        }
    }
    if let Some(h) = html
        && h.len() > MAX_HTML_BYTES
    {
        return Err(VayuError::InvalidArgs("ui.html exceeds 512 KB limit".into()));
    }
    m.id = id.clone();
    m.source = if source.trim().is_empty() { "local".into() } else { source.trim().into() };
    m.origin = origin.trim().into();
    m.has_html = html.is_some_and(|s| !s.trim().is_empty());

    let dir = artifacts_dir_at(base).join(&id);
    std::fs::create_dir_all(&dir)?;
    let tmp = dir.join("artifact.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&m)?)?;
    std::fs::rename(&tmp, dir.join("artifact.json"))?;
    if let Some(h) = html.filter(|s| !s.trim().is_empty()) {
        let htmp = dir.join("ui.html.tmp");
        std::fs::write(&htmp, h.as_bytes())?;
        std::fs::rename(&htmp, dir.join("ui.html"))?;
    }
    if let Some(map) = assets {
        for (rel, body) in map {
            let clean = rel.trim().trim_start_matches('/');
            let is_py = Path::new(clean).extension().and_then(|s| s.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("py"));
            if clean.is_empty() || clean.contains("..") || clean.contains('\\') || (asset_mime(clean).is_none() && !is_py) {
                return Err(VayuError::InvalidArgs(format!("invalid or unsupported asset path '{rel}'")));
            }
            if body.len() > MAX_HTML_BYTES {
                return Err(VayuError::InvalidArgs(format!("asset '{rel}' exceeds 512 KB")));
            }
            let dest = dir.join(clean);
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&dest, body.as_bytes())?;
        }
    }
    Ok(m)
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .map(|ent| {
            let p = ent.path();
            if p.is_dir() {
                dir_size_bytes(&p)
            } else {
                p.metadata().map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

pub fn shared_files_dir() -> PathBuf {
    if cfg!(target_os = "android") {
        PathBuf::from("/storage/emulated/0/Download/Vayu/shared")
    } else {
        state_dir().join("shared")
    }
}

pub fn artifact_storage_stats() -> Value {
    let jobs_dir = vayu_core::config::writable_temp_dir().join("vayu-jobs");
    let shared_dir = shared_files_dir();
    json!({
        "jobs_dir": jobs_dir.to_string_lossy(),
        "jobs_bytes": dir_size_bytes(&jobs_dir),
        "shared_dir": shared_dir.to_string_lossy(),
        "shared_bytes": dir_size_bytes(&shared_dir),
    })
}

pub fn clean_artifact_temp(include_shared: bool) -> Value {
    let jobs_dir = vayu_core::config::writable_temp_dir().join("vayu-jobs");
    let jobs_freed = dir_size_bytes(&jobs_dir);
    let _ = std::fs::remove_dir_all(&jobs_dir);
    let mut shared_freed = 0u64;
    if include_shared {
        let shared_dir = shared_files_dir();
        shared_freed = dir_size_bytes(&shared_dir);
        let _ = std::fs::remove_dir_all(&shared_dir);
    }
    json!({
        "jobs_freed_bytes": jobs_freed,
        "shared_freed_bytes": shared_freed,
    })
}

pub fn delete_artifact_at(base: &Path, id: &str) -> Result<bool> {
    if builtin_artifacts().iter().any(|b| b.id == id.trim()) {
        return Err(VayuError::InvalidArgs("built-in artifacts cannot be deleted".into()));
    }
    let Some(clean) = sanitize_artifact_id(id) else {
        return Ok(false);
    };
    let dir = artifacts_dir_at(base).join(clean);
    if !dir.exists() {
        return Ok(false);
    }
    std::fs::remove_dir_all(&dir)?;
    Ok(true)
}

/// Resolve a tested dependency install script strictly from the artifact's own manifest.
/// Never invents fallback package commands outside the artifact.
pub fn resolve_install_script(manifest: &ArtifactManifest, bin: Option<&str>) -> Result<(String, String)> {
    if let Some(b) = bin.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(cmd) = manifest.requires.install_cmds.get(b).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            return Ok((format!("Install {b}"), cmd.to_string()));
        }
        return Err(VayuError::NotFound(format!(
            "artifact '{}' declares no install script for '{b}'",
            manifest.id
        )));
    }
    let combined = manifest.requires.install_cmd.trim();
    if combined.is_empty() {
        return Err(VayuError::NotFound(format!(
            "artifact '{}' declares no combined install_cmd",
            manifest.id
        )));
    }
    Ok((format!("Install {} deps", manifest.name), combined.to_string()))
}

/// Quote-aware argv tokenizer for `extra_flags` fields (zero shell execution).
pub fn split_args_safe(raw: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut in_token = false;
    for ch in raw.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            in_token = true;
            continue;
        }
        if ch == '\\' && quote != Some('\'') {
            escaped = true;
            in_token = true;
            continue;
        }
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                cur.push(ch);
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                quote = Some(ch);
                in_token = true;
            }
            c if c.is_whitespace() => {
                if in_token {
                    out.push(std::mem::take(&mut cur));
                    in_token = false;
                }
            }
            _ => {
                cur.push(ch);
                in_token = true;
            }
        }
    }
    if quote.is_some() {
        return Err(VayuError::InvalidArgs("unclosed quote in extra flags".into()));
    }
    if in_token {
        out.push(cur);
    }
    Ok(out)
}


#[cfg(test)]
#[path = "artifacts_tests.rs"]
mod tests;
