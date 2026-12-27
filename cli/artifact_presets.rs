//! Artifact saved presets, rename templates, output paths, and invocation planning.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vayu_core::{Result, VayuError, config::state_dir};

use crate::artifact_exec::resolve_action_argv_for_concept;
use crate::artifacts::{
    ArtifactAction, ArtifactManifest, artifact_supports_platform, artifacts_dir_at,
    bin_status_map, delete_artifact_at, get_artifact_at,
    install_artifact_bundle_at, list_artifacts_at, sanitize_artifact_id,
};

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

