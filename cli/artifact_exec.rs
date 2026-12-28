//! Strict parameterized `argv[]` resolution for artifact actions (zero shell).

use std::collections::HashMap;
use vayu_core::{Result, VayuError};

use crate::artifacts::{ArtifactAction, ArtifactManifest, split_args_safe};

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
        let used_by_action = action.args.iter().any(|t| t.contains(&format!("{{{}}}", field.id)))
            || (use_dynamic_flags && !field.flag.is_empty());
        if field.required && used_by_action && raw.is_empty() {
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
    if !values.contains_key("artifact_dir")
        && let Some(clean_id) = crate::artifacts::sanitize_artifact_id(&manifest.id)
    {
        let dir = crate::artifacts::artifacts_dir_at(&vayu_core::config::state_dir()).join(clean_id);
        values.insert("artifact_dir".into(), dir.to_string_lossy().into_owned());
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

pub(crate) fn expand_tilde(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        return format!("{home}/{rest}");
    }
    raw.to_string()
}

