//! Subcommand handlers for `vayu config`, `vayu warm`, and `vayu stream`.

use serde_json::{Value, json};
use vayu_core::config::Config;
use vayu_core::{Result, VayuError};
use vayu_voice::probe_providers;

pub fn handle_config_path() -> Value {
    let path = Config::default_path();
    json!({
        "path": path.display().to_string(),
        "exists": path.exists(),
    })
}

pub fn handle_config_show(cfg: &Config) -> Value {
    let mut val = serde_json::to_value(cfg).unwrap_or(json!({}));
    if let Some(d) = val.get_mut("daemon").and_then(Value::as_object_mut)
        && d.get("auth_token").and_then(Value::as_str).is_some_and(|t| !t.is_empty())
    {
        d.insert("auth_token".into(), Value::String("<redacted>".into()));
    }
    val
}

pub fn handle_config_init(force: bool) -> Result<Value> {
    let path = Config::default_path();
    if path.exists() && !force {
        return Ok(json!({
            "ok": true,
            "status": "already exists (pass --force to overwrite)",
            "path": path.display().to_string(),
        }));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let rendered = Config::default().to_toml_string();
    std::fs::write(&path, rendered)
        .map_err(|e| VayuError::Runtime(format!("failed to write {}: {e}", path.display())))?;
    Ok(json!({
        "ok": true,
        "status": "created",
        "path": path.display().to_string(),
    }))
}

pub fn handle_warm_status(cfg: &Config) -> Value {
    let vp = probe_providers(cfg);
    json!({
        "omp": cfg.warm.omp,
        "codex": cfg.warm.codex,
        "opencode": cfg.warm.opencode,
        "claude": cfg.warm.claude,
        "ptts": cfg.warm.ptts,
        "perception": cfg.warm.perception,
        "sherpa_available": vp.sherpa_available,
        "audio_http_reachable": vp.audio_http_reachable,
        "models_dir_found": vp.models_dir_found,
        "sarvam_key_set": vp.sarvam_key_set,
    })
}

pub fn handle_stream_status(cfg: &Config) -> Value {
    serde_json::to_value(&cfg.stream).unwrap_or(json!({}))
}
