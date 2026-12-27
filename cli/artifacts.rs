//! Shareable declarative + optional HTML/JS Artifacts store (`~/.local/state/vayu/artifacts/`).
//! - Built-in artifacts expose real Termux/Linux tools (`ffmpeg`, `sherpa-onnx-offline-denoiser`, `yt-dlp`, `git`/`cargo`).
//! - Actions execute strictly via parameterized `argv[]` templates (NEVER `/bin/sh -c`).

use std::collections::{BTreeMap, HashMap};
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

fn artifacts_dir_at(base: &Path) -> PathBuf {
    base.join("artifacts")
}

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

pub fn bin_status_map(m: &ArtifactManifest) -> BTreeMap<String, bool> {
    let mut map = BTreeMap::new();
    for b in &m.requires.bins {
        map.insert(b.clone(), has_binary(b));
    }
    for a in &m.actions {
        if !a.bin.trim().is_empty() {
            map.entry(a.bin.clone()).or_insert_with(|| has_binary(&a.bin));
        }
    }
    map
}

/// Probe installed CLI versions (`-version` for ffmpeg, `--version` for others).
pub fn bin_version_map(m: &ArtifactManifest) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (bin, ok) in bin_status_map(m) {
        if !ok {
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
            if clean.is_empty() || clean.contains("..") || clean.contains('\\') || asset_mime(clean).is_none() {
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

/// Strictly expand parameterized `argv[]` template from typed user params (zero shell).
#[cfg(test)]
pub fn resolve_action_argv(
    manifest: &ArtifactManifest,
    action_id: &str,
    params: &HashMap<String, String>,
    default_output_path: &str,
) -> Result<(ArtifactAction, Vec<String>)> {
    resolve_action_argv_for_concept(manifest, action_id, None, params, default_output_path)
}

/// Concept-aware variant: scopes `{flags}` strictly to the active concept's declared fields
/// so stale flags from another concept never leak into the command.
pub fn resolve_action_argv_for_concept(
    manifest: &ArtifactManifest,
    action_id: &str,
    concept_id: Option<&str>,
    params: &HashMap<String, String>,
    default_output_path: &str,
) -> Result<(ArtifactAction, Vec<String>)> {
    let action = manifest
        .actions
        .iter()
        .find(|a| a.id == action_id)
        .cloned()
        .ok_or_else(|| VayuError::NotFound(format!("action '{action_id}' not found")))?;

    if !manifest.requires.bins.is_empty() && !manifest.requires.bins.contains(&action.bin) {
        return Err(VayuError::Denied(format!(
            "binary '{}' is not declared in requires.bins",
            action.bin
        )));
    }

    let active_concept = concept_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|cid| manifest.concepts.iter().find(|c| c.id == cid))
        .or_else(|| manifest.concepts.iter().find(|c| c.actions.iter().any(|a| a == action_id)));

    let mut values: HashMap<String, String> = HashMap::new();
    let mut dynamic_flags: Vec<String> = Vec::new();
    let use_dynamic_flags = action.args.iter().any(|t| t == "{flags}");
    for field in &manifest.fields {
        let in_scope = active_concept
            .is_none_or(|c| c.fields.is_empty() || c.fields.iter().any(|id| id == &field.id));
        let explicit = params.get(&field.id).map(|s| s.trim().to_string());
        // Inside `{flags}` mode, an explicit empty string clears a default optional flag.
        let raw = if use_dynamic_flags && field.flag != "" && explicit.as_deref() == Some("") {
            String::new()
        } else {
            explicit
                .filter(|s| !s.is_empty())
                .or_else(|| (!field.default.is_empty() && in_scope).then(|| field.default.clone()))
                .unwrap_or_default()
        };
        if !in_scope {
            continue;
        }
        if field.required && raw.is_empty() {
            return Err(VayuError::InvalidArgs(format!("missing required field '{}'", field.label)));
        }
        if field.kind == "number" && !raw.is_empty() {
            let n: f64 = raw
                .parse()
                .map_err(|_| VayuError::InvalidArgs(format!("field '{}' must be a number", field.label)))?;
            if let Some(lo) = field.min
                && n < lo
            {
                return Err(VayuError::InvalidArgs(format!("field '{}' must be >= {lo}", field.label)));
            }
            if let Some(hi) = field.max
                && n > hi
            {
                return Err(VayuError::InvalidArgs(format!("field '{}' must be <= {hi}", field.label)));
            }
        }
        if field.kind == "select" && !field.options.is_empty() && !raw.is_empty() && !field.options.contains(&raw) {
            return Err(VayuError::InvalidArgs(format!(
                "invalid value '{raw}' for '{}'",
                field.label
            )));
        }
        if (field.kind == "file" || field.kind == "folder" || field.kind == "project")
            && raw.contains("..")
        {
            return Err(VayuError::InvalidArgs(format!(
                "path traversal ('..') denied for '{}'",
                field.label
            )));
        }
        if (field.id == "package" || field.id == "service")
            && !raw.is_empty()
            && !raw.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'))
        {
            return Err(VayuError::InvalidArgs(format!(
                "invalid characters in '{}'",
                field.label
            )));
        }
        let expanded = expand_tilde(&raw);
        if use_dynamic_flags {
            if field.kind == "extra_flags" && !expanded.is_empty() {
                dynamic_flags.extend(split_args_safe(&expanded)?);
            } else if !field.flag.is_empty() {
                if field.kind == "toggle" {
                    if expanded.eq_ignore_ascii_case("true") {
                        dynamic_flags.push(field.flag.clone());
                    }
                } else if !expanded.is_empty() {
                    dynamic_flags.push(field.flag.clone());
                    dynamic_flags.push(expanded.clone());
                }
            }
        }
        // Normalize labeled speaker options like `"3:af_heart"` down to integer `"3"` for `--sid=`.
        let final_val = if field.id == "sid" && expanded.contains(':') {
            expanded.split(':').next().unwrap_or(&expanded).trim().to_string()
        } else {
            expanded
        };
        values.insert(field.id.clone(), final_val);
    }
    if values.get("output").is_none_or(|s| s.is_empty()) && !default_output_path.is_empty() {
        values.insert("output".into(), default_output_path.to_string());
    }

    let mut argv = Vec::with_capacity(action.args.len() + dynamic_flags.len());
    for tpl in &action.args {
        if tpl == "{flags}" {
            argv.extend(dynamic_flags.iter().cloned());
            continue;
        }
        let mut s = tpl.clone();
        for (k, v) in &values {
            let token = format!("{{{k}}}");
            if s.contains(&token) {
                s = s.replace(&token, v);
            }
        }
        argv.push(s);
    }
    Ok((action, argv))
}

fn expand_tilde(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        return format!("{home}/{rest}");
    }
    raw.to_string()
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedPreset {
    pub id: String,
    pub concept_id: String,
    pub label: String,
    pub description: String,
    pub action: String,
    pub values: BTreeMap<String, String>,
}

fn presets_file_at(base: &Path, artifact_id: &str) -> Option<PathBuf> {
    let clean = sanitize_artifact_id(artifact_id)?;
    Some(artifacts_dir_at(base).join("presets").join(format!("{clean}.json")))
}

pub fn load_saved_presets_at(base: &Path, artifact_id: &str) -> Vec<SavedPreset> {
    let Some(p) = presets_file_at(base, artifact_id) else {
        return Vec::new();
    };
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<SavedPreset>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_preset_at(base: &Path, artifact_id: &str, mut preset: SavedPreset) -> Result<Vec<SavedPreset>> {
    let path = presets_file_at(base, artifact_id)
        .ok_or_else(|| VayuError::InvalidArgs("invalid artifact_id".into()))?;
    let label = preset.label.trim().to_string();
    if label.is_empty() {
        return Err(VayuError::InvalidArgs("preset name is required".into()));
    }
    let id = sanitize_artifact_id(if preset.id.trim().is_empty() { &label } else { &preset.id })
        .ok_or_else(|| VayuError::InvalidArgs("invalid preset name".into()))?;
    preset.id = id.clone();
    preset.label = label;
    preset.concept_id = preset.concept_id.trim().to_string();
    preset.action = preset.action.trim().to_string();

    let mut list = load_saved_presets_at(base, artifact_id);
    list.retain(|x| !(x.concept_id == preset.concept_id && x.id == id));
    list.push(preset);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&list)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(list)
}

pub fn delete_preset_at(base: &Path, artifact_id: &str, concept_id: &str, preset_id: &str) -> Result<bool> {
    let Some(path) = presets_file_at(base, artifact_id) else {
        return Ok(false);
    };
    let mut list = load_saved_presets_at(base, artifact_id);
    let before = list.len();
    list.retain(|x| !(x.concept_id == concept_id.trim() && x.id == preset_id.trim()));
    if list.len() == before {
        return Ok(false);
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(&list)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(true)
}

pub fn load_saved_presets(artifact_id: &str) -> Vec<SavedPreset> {
    load_saved_presets_at(&state_dir(), artifact_id)
}

pub fn save_preset(artifact_id: &str, preset: SavedPreset) -> Result<Vec<SavedPreset>> {
    save_preset_at(&state_dir(), artifact_id, preset)
}

pub fn delete_preset(artifact_id: &str, concept_id: &str, preset_id: &str) -> Result<bool> {
    delete_preset_at(&state_dir(), artifact_id, concept_id, preset_id)
}

/// Render a safe output filename from a template (`{stem}`, `{name}`, `{preset}`, `{index}`, `{ext}`).
pub fn format_rename_template(
    template: &str,
    input_path: &str,
    preset_id: &str,
    index: usize,
    ext: &str,
) -> String {
    let p = Path::new(input_path);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
    let orig_name = p.file_name().and_then(|s| s.to_str()).unwrap_or("output");
    let clean_ext = ext.trim().trim_start_matches('.');
    let clean_preset = sanitize_artifact_id(preset_id).unwrap_or_else(|| "out".into());
    let tpl = if template.trim().is_empty() {
        "{stem}_{preset}.{ext}"
    } else {
        template.trim()
    };
    let rendered = tpl
        .replace("{name}", orig_name)
        .replace("{stem}", stem)
        .replace("{preset}", &clean_preset)
        .replace("{index}", &format!("{:03}", index + 1))
        .replace("{ext}", clean_ext);
    rendered
        .replace(['/', '\\'], "_")
        .replace("..", "_")
        .trim_matches('_')
        .to_string()
}

/// Resolve the destination file path for an artifact action.
/// Prefers `output_dir` directly (never temp staging when the user chose a folder).
/// For `yt-dlp` URL downloads with no custom rename template, uses `%(title).80s.%(ext)s`.
#[allow(clippy::too_many_arguments)]
pub fn build_artifact_output_path(
    output_dir: &str,
    ext_hint: &str,
    bin: &str,
    rename_tpl: &str,
    input_path: &str,
    preset_id: &str,
    index: usize,
    is_batch: bool,
    job_id: &str,
) -> String {
    let clean_dir = output_dir.trim();
    if !clean_dir.is_empty() && !ext_hint.is_empty() {
        let dir = PathBuf::from(clean_dir);
        let _ = std::fs::create_dir_all(&dir);
        let tpl = rename_tpl.trim();
        if bin == "yt-dlp" && input_path.is_empty() && (tpl.is_empty() || tpl == "{stem}_{preset}.{ext}") {
            return dir.join("%(title).80s.%(ext)s").to_string_lossy().into_owned();
        }
        let name = format_rename_template(rename_tpl, input_path, preset_id, index, ext_hint);
        dir.join(name).to_string_lossy().into_owned()
    } else if !ext_hint.is_empty() {
        if is_batch {
            let base_dir = PathBuf::from(crate::jobs::job_staging_output(job_id, ""));
            let name = format_rename_template(rename_tpl, input_path, preset_id, index, ext_hint);
            base_dir.join(name).to_string_lossy().into_owned()
        } else {
            crate::jobs::job_staging_output(job_id, ext_hint)
        }
    } else {
        String::new()
    }
}

pub fn list_artifacts_payload() -> Value {
    list_artifacts_payload_for(crate::catalog::current_platform_key())
}

pub fn list_artifacts_payload_for(platform: &str) -> Value {
    let base = state_dir();
    let items: Vec<Value> = list_artifacts_at(&base)
        .into_iter()
        .filter(|m| artifact_supports_platform(m, platform))
        .map(|m| {
            let status = bin_status_map(&m);
            let saved = load_saved_presets_at(&base, &m.id);
            json!({
                "manifest": m,
                "bin_status": status,
                "saved_presets": saved,
            })
        })
        .collect();
    json!({ "platform": platform, "artifacts": items, "count": items.len() })
}

pub fn get_artifact_for_platform(id: &str, platform: &str) -> Result<(ArtifactManifest, Option<String>)> {
    let (m, html) = get_artifact_at(&state_dir(), id)
        .ok_or_else(|| VayuError::NotFound(format!("artifact '{id}' not found")))?;
    if !artifact_supports_platform(&m, platform) {
        return Err(VayuError::Unsupported(format!(
            "artifact '{}' is not supported on platform '{platform}' (supported: {})",
            m.id,
            m.platforms.join(", ")
        )));
    }
    Ok((m, html))
}


pub fn parse_param_map(val: Option<&Value>) -> HashMap<String, String> {
    let mut out = HashMap::new();
    if let Some(obj) = val.and_then(Value::as_object) {
        for (k, v) in obj {
            let s = match v {
                Value::String(s) => s.clone(),
                Value::Bool(b) => b.to_string(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            };
            out.insert(k.clone(), s);
        }
    }
    out
}

pub enum ResolvedInvocation {
    Single {
        action: ArtifactAction,
        argv: Vec<String>,
        out_path: String,
        cwd: Option<PathBuf>,
    },
    Batch {
        action: ArtifactAction,
        first_argv: Vec<String>,
        steps: Vec<(String, Vec<String>, String)>,
    },
}

/// Shared single/batch action resolver used by both Unix/TCP RPC and loopback HTTP.
pub fn resolve_invocation(
    manifest: &ArtifactManifest,
    req: &Value,
    job_id: &str,
) -> Result<ResolvedInvocation> {
    let act_id = req.get("action_id").and_then(Value::as_str).unwrap_or("");
    let concept_id = req.get("concept_id").and_then(Value::as_str);
    let output_dir = req.get("output_dir").and_then(Value::as_str).unwrap_or("").trim();
    if !output_dir.is_empty() && output_dir.contains("..") {
        return Err(VayuError::InvalidArgs("path traversal ('..') denied for output_dir".into()));
    }
    let rename_tpl = req.get("rename_template").and_then(Value::as_str).unwrap_or("");
    let preset_id = req.get("preset_id").and_then(Value::as_str).unwrap_or(act_id);
    let batch_inputs: Vec<String> = req
        .get("inputs")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let param_map = parse_param_map(req.get("params"));
    let act_meta = manifest.actions.iter().find(|a| a.id == act_id);
    let ext_hint = act_meta.map(|a| a.output_ext.as_str()).unwrap_or("");
    let bin_hint = act_meta.map(|a| a.bin.as_str()).unwrap_or("");
    let build_out = |inp: &str, idx: usize| -> String {
        build_artifact_output_path(
            output_dir,
            ext_hint,
            bin_hint,
            rename_tpl,
            inp,
            preset_id,
            idx,
            batch_inputs.len() > 1,
            job_id,
        )
    };
    if batch_inputs.len() > 1 || (!output_dir.is_empty() && !batch_inputs.is_empty()) {
        let mut steps = Vec::with_capacity(batch_inputs.len());
        let mut first_argv = Vec::new();
        let mut first_action = None;
        for (idx, inp) in batch_inputs.iter().enumerate() {
            let mut p = param_map.clone();
            p.insert("input".into(), inp.clone());
            let out_p = build_out(inp, idx);
            p.insert("output".into(), out_p.clone());
            let (act, argv) = resolve_action_argv_for_concept(manifest, act_id, concept_id, &p, &out_p)?;
            if idx == 0 {
                first_argv = argv.clone();
                first_action = Some(act.clone());
            }
            steps.push((act.bin, argv, out_p));
        }
        return Ok(ResolvedInvocation::Batch {
            action: first_action.expect("batch_inputs non-empty"),
            first_argv,
            steps,
        });
    }
    let inp_hint = param_map.get("input").map(String::as_str).unwrap_or("");
    let default_out = build_out(inp_hint, 0);
    let (action, argv) = resolve_action_argv_for_concept(manifest, act_id, concept_id, &param_map, &default_out)?;
    let cwd = param_map.get("cwd").filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    let out_path = param_map
        .get("output")
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .unwrap_or(default_out);
    Ok(ResolvedInvocation::Single { action, argv, out_path, cwd })
}

pub fn install_artifact_bundle(
    manifest_raw: &str,
    html: Option<&str>,
    assets: Option<&BTreeMap<String, String>>,
    source: &str,
    origin: &str,
) -> Result<ArtifactManifest> {
    install_artifact_bundle_at(&state_dir(), manifest_raw, html, assets, source, origin)
}

pub fn delete_artifact(id: &str) -> Result<bool> {
    delete_artifact_at(&state_dir(), id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_parameterized_argv_without_shell_and_validates_bounds() {
        let ff = builtin_artifacts().into_iter().find(|a| a.id == "ffmpeg-studio").unwrap();
        assert!(ff.concepts.len() >= 6);
        let mut params = HashMap::new();
        params.insert("input".into(), "/tmp/a;rm -rf /.mp4".into());
        params.insert("crf".into(), "24".into());
        params.insert("extra_flags".into(), "-metadata title=\"Demo Clip\"".into());
        let (act, argv) = resolve_action_argv_for_concept(&ff, "encode-mp4", Some("transcode"), &params, "/tmp/out.mp4").unwrap();
        assert_eq!(act.bin, "ffmpeg");
        assert!(argv.contains(&"/tmp/a;rm -rf /.mp4".to_string()));
        assert!(argv.windows(2).any(|w| w == ["-crf", "24"]));
        assert!(argv.windows(2).any(|w| w == ["-metadata", "title=Demo Clip"]));
        assert!(argv.contains(&"/tmp/out.mp4".to_string()));

        // Concept scoping prevents stale video flags leaking into audio extraction
        let mut ap = HashMap::new();
        ap.insert("input".into(), "/tmp/in.mp4".into());
        ap.insert("crf".into(), "18".into());
        ap.insert("vn".into(), "true".into());
        ap.insert("c_a".into(), "pcm_s16le".into());
        ap.insert("ar".into(), "16000".into());
        ap.insert("ac".into(), "1".into());
        let (_, aargv) = resolve_action_argv_for_concept(&ff, "encode-wav", Some("audio"), &ap, "/tmp/out.wav").unwrap();
        assert!(!aargv.contains(&"-crf".to_string()));
        assert!(aargv.contains(&"-vn".to_string()));
        assert!(aargv.windows(2).any(|w| w == ["-ar", "16000"]));

        // Out-of-bounds CRF rejected
        params.insert("crf".into(), "99".into());
        assert!(resolve_action_argv_for_concept(&ff, "encode-mp4", Some("transcode"), &params, "/tmp/out.mp4").is_err());

        // Path traversal rejected
        params.insert("crf".into(), "24".into());
        params.insert("input".into(), "/tmp/../etc/passwd".into());
        assert!(resolve_action_argv_for_concept(&ff, "encode-mp4", Some("transcode"), &params, "/tmp/out.mp4").is_err());

        // GIF preset must not inherit video codec libx264 default
        let mut gp = HashMap::new();
        gp.insert("input".into(), "/tmp/in.mp4".into());
        gp.insert("vf".into(), "fps=12,scale=480:-1:flags=lanczos".into());
        gp.insert("t".into(), "5".into());
        let (_, g_argv) = resolve_action_argv_for_concept(&ff, "make-gif", Some("frames"), &gp, "/tmp/out.gif").unwrap();
        assert!(!g_argv.contains(&"-c:v".to_string()));
        assert!(!g_argv.contains(&"-c:a".to_string()));

        // Unclosed quote in extra_flags rejected
        assert!(split_args_safe("-metadata title=\"oops").is_err());

        // Rename template expands safely without path traversal
        assert_eq!(
            format_rename_template("{stem}_{preset}_{index}.{ext}", "/sdcard/Download/clip.mp4", "H.264 Fast", 2, "mp4"),
            "clip_h-264-fast_003.mp4"
        );
        assert!(!format_rename_template("../../{stem}.{ext}", "/tmp/a.wav", "", 0, "mp3").contains('/'));

        // Save, reload, replace, and delete custom presets
        let pdir = std::env::temp_dir().join(format!("vayu-preset-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pdir);
        let sp = SavedPreset {
            concept_id: "transcode".into(),
            label: "My Web Crisp".into(),
            action: "encode-mp4".into(),
            values: BTreeMap::from([("crf".into(), "21".into())]),
            ..Default::default()
        };
        let saved = save_preset_at(&pdir, "ffmpeg-studio", sp).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(load_saved_presets_at(&pdir, "ffmpeg-studio")[0].values["crf"], "21");
        assert!(delete_preset_at(&pdir, "ffmpeg-studio", "transcode", "my-web-crisp").unwrap());
        assert!(load_saved_presets_at(&pdir, "ffmpeg-studio").is_empty());
        let _ = std::fs::remove_dir_all(&pdir);

        // GTCRN denoiser replaces DeepFilterNet and expands default model path
        let ac = builtin_artifacts().into_iter().find(|a| a.id == "audio-cleaner").unwrap();
        assert!(!ac.requires.bins.iter().any(|b| b.eq_ignore_ascii_case("deepfilter")));
        let mut ac_params = HashMap::new();
        ac_params.insert("input".into(), "/tmp/voice.wav".into());
        let (gact, gargv) = resolve_action_argv(&ac, "gtcrn", &ac_params, "/tmp/clean.wav").unwrap();
        assert_eq!(gact.bin, "sherpa-onnx-offline-denoiser");
        assert!(gargv.iter().any(|a| a.starts_with("--speech-denoiser-gtcrn-model=") && a.ends_with("gtcrn_simple.onnx")));
        assert!(gargv.contains(&"--input-wav=/tmp/voice.wav".to_string()));
        assert!(gargv.contains(&"--output-wav=/tmp/clean.wav".to_string()));

        let dir = std::env::temp_dir().join("vayu-test-outdir-check");
        let dir_s = dir.to_string_lossy().into_owned();
        let yt = build_artifact_output_path(&dir_s, "mp4", "yt-dlp", "{stem}_{preset}.{ext}", "", "best", 0, false, "j-1");
        assert!(yt.ends_with("%(title).80s.%(ext)s"), "got {yt}");
        assert!(yt.starts_with(&dir_s));
        let ff = build_artifact_output_path(&dir_s, "mp4", "ffmpeg", "{stem}_{preset}.{ext}", "/tmp/clip.mov", "web", 0, false, "j-1");
        assert!(ff.ends_with("clip_web.mp4"), "got {ff}");
        let _ = std::fs::remove_dir_all(&dir);

        // Install scripts live strictly inside the artifact manifest
        let (lbl, sc) = resolve_install_script(&ac, Some("sherpa-onnx-offline-denoiser")).unwrap();
        assert!(lbl.contains("sherpa-onnx-offline-denoiser"));
        assert!(sc.contains("gtcrn_simple.onnx"));
        assert!(resolve_install_script(&ac, None).unwrap().1.contains("ffmpeg"));
        assert!(resolve_install_script(&ac, Some("unknown-bin")).is_err());

        // Invariant: every builtin preset's action and values must stay inside its concept scope.
        for art in builtin_artifacts() {
            for c in &art.concepts {
                for p in &c.presets {
                    if !p.action.is_empty() {
                        assert!(c.actions.contains(&p.action), "{}.{}.{}: action '{}' missing from concept.actions", art.id, c.id, p.id, p.action);
                        assert!(art.actions.iter().any(|a| a.id == p.action), "{}.{}.{}: action '{}' missing from manifest.actions", art.id, c.id, p.id, p.action);
                    }
                    for k in p.values.keys() {
                        assert!(c.fields.contains(k), "{}.{}.{}: preset field '{}' missing from concept.fields", art.id, c.id, p.id, k);
                    }
                }
            }
        }
    }

    #[test]
    fn installs_reads_and_deletes_custom_artifact_with_html() {
        let dir = std::env::temp_dir().join(format!("vayu-art-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let manifest = r#"{
            "id": "demo-echo",
            "name": "Demo Echo",
            "description": "Echo test",
            "requires": { "bins": ["echo"] },
            "fields": [{ "id": "msg", "label": "Message", "kind": "text", "required": true }],
            "actions": [{ "id": "say", "label": "Say", "bin": "echo", "args": ["{msg}"], "progress": "lines" }]
        }"#;
        let saved = install_artifact_at(&dir, manifest, Some("<h1>Hi</h1>"), "local", "test").unwrap();
        assert!(saved.has_html);
        let (loaded, html) = get_artifact_at(&dir, "demo-echo").unwrap();
        assert_eq!(loaded.name, "Demo Echo");
        assert_eq!(html.as_deref(), Some("<h1>Hi</h1>"));
        assert!(delete_artifact_at(&dir, "demo-echo").unwrap());
        assert!(delete_artifact_at(&dir, "ffmpeg-studio").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_artifacts_by_supported_platforms() {
        let th = builtin_artifacts().into_iter().find(|a| a.id == "termux-home").unwrap();
        assert_eq!(th.platforms, vec!["android".to_string()]);
        assert!(artifact_supports_platform(&th, "android"));
        assert!(!artifact_supports_platform(&th, "linux"));
        assert!(!artifact_supports_platform(&th, "windows"));

        let ff = builtin_artifacts().into_iter().find(|a| a.id == "ffmpeg-studio").unwrap();
        for p in ["linux", "windows", "android"] {
            assert!(artifact_supports_platform(&ff, p));
        }

        let dir = std::env::temp_dir().join(format!("vayu-art-plat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let linux_only = r#"{
            "id": "linux-only-tool",
            "name": "Linux Only",
            "description": "Linux test",
            "platforms": ["Linux"],
            "requires": { "bins": ["echo"] },
            "actions": [{ "id": "say", "label": "Say", "bin": "echo", "args": ["hi"] }]
        }"#;
        let m = install_artifact_at(&dir, linux_only, None, "local", "test").unwrap();
        assert_eq!(m.platforms, vec!["linux".to_string()]);
        assert!(artifact_supports_platform(&m, "linux"));
        assert!(!artifact_supports_platform(&m, "android"));

        let bad_plat = linux_only.replace("\"Linux\"", "\"templeos\"");
        assert!(install_artifact_at(&dir, &bad_plat, None, "local", "test").is_err());

        // Empty platforms defaults to universal support
        let universal = linux_only.replace("\"platforms\": [\"Linux\"],", "");
        let um = install_artifact_at(&dir, &universal, None, "local", "test").unwrap();
        assert!(um.platforms.is_empty());
        assert!(artifact_supports_platform(&um, "windows"));
        let _ = std::fs::remove_dir_all(&dir);

        // Platform gate blocks termux-home on non-android hosts and shared_files_dir avoids Android path
        assert!(get_artifact_for_platform("termux-home", "linux").is_err());
        assert!(get_artifact_for_platform("termux-home", "android").is_ok());
        #[cfg(not(target_os = "android"))]
        assert!(!shared_files_dir().to_string_lossy().starts_with("/storage/emulated"));

        // Shared invocation helper rejects path traversal and resolves single + batch actions
        let ff = builtin_artifacts().into_iter().find(|a| a.id == "ffmpeg-studio").unwrap();
        let bad = json!({ "action_id": "encode-mp4", "output_dir": "/tmp/../etc", "params": { "input": "/tmp/a.mp4" } });
        assert!(resolve_invocation(&ff, &bad, "j-1").is_err());
        let batch = json!({ "action_id": "encode-mp4", "concept_id": "transcode", "inputs": ["/tmp/a.mp4", "/tmp/b.mp4"], "params": { "crf": "24" } });
        match resolve_invocation(&ff, &batch, "j-2").unwrap() {
            ResolvedInvocation::Batch { steps, .. } => assert_eq!(steps.len(), 2),
            ResolvedInvocation::Single { .. } => panic!("expected batch"),
        }
    }
}
