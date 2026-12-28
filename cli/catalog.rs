//! Shared cross-platform runtime & model catalog backed by `ops/models.json`.
//! One canonical catalog powers CLI (`vayu setup`), desktop (`vayu-ui`), and Android (`dev.vayu.bubble`).

use std::path::PathBuf;

use serde_json::{Value, json};
use vayu_core::config::state_dir;
use vayu_core::env::has_binary;
use vayu_core::{Result, VayuError};

const EMBEDDED_CATALOG: &str = include_str!("../ops/models.json");

pub fn current_platform_key() -> &'static str {
    if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn load_catalog_raw() -> Value {
    let custom = state_dir().join("models.json");
    if let Ok(raw) = std::fs::read_to_string(custom)
        && let Ok(v) = serde_json::from_str::<Value>(&raw)
    {
        return v;
    }
    serde_json::from_str(EMBEDDED_CATALOG).unwrap_or_else(|_| json!({ "runtimes": [], "models": [] }))
}

fn item_supports_platform(item: &Value, platform: &str) -> bool {
    match item.get("platforms").and_then(Value::as_array) {
        Some(arr) if !arr.is_empty() => arr.iter().any(|v| v.as_str() == Some(platform)),
        _ => true,
    }
}

fn item_recommended_on(item: &Value, platform: &str) -> bool {
    item.get("recommended_on")
        .and_then(Value::as_array)
        .is_some_and(|arr| arr.iter().any(|v| v.as_str() == Some(platform)))
}

fn item_install_cmd(item: &Value, platform: &str) -> Option<String> {
    if let Some(s) = item
        .get("install_cmds")
        .and_then(Value::as_object)
        .and_then(|m| m.get(platform))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(s.to_string());
    }
    // Fall back to legacy single `install_cmd` only on Android Termux where it originated.
    if platform == "android" {
        return item
            .get("install_cmd")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
    }
    None
}

fn models_dir() -> PathBuf {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".local").join("share").join("vayu").join("models")
}

fn is_model_installed(item: &Value) -> bool {
    let needle = item.get("match").and_then(Value::as_str).unwrap_or("").trim();
    if needle.is_empty() {
        return false;
    }
    if item.get("runtime").and_then(Value::as_str) == Some("tesseract") {
        if needle == "tesseract-eng" {
            return has_binary("tesseract");
        }
        for dir in ["/usr/share/tessdata", "/usr/share/tesseract-ocr/5/tessdata"] {
            if PathBuf::from(dir).join(needle).is_file() {
                return true;
            }
        }
        if let Ok(prefix) = std::env::var("PREFIX")
            && PathBuf::from(prefix).join("share/tessdata").join(needle).is_file()
        {
            return true;
        }
        return false;
    }
    let dir = models_dir();
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let lower = needle.to_ascii_lowercase();
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.contains(&lower) {
                return true;
            }
        }
    }
    false
}

/// Filter `ops/models.json` for `platform` and annotate live `installed` + `recommended` state.
pub fn get_catalog_payload(platform: &str) -> Value {
    let raw = load_catalog_raw();
    let runtimes: Vec<Value> = raw
        .get("runtimes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|it| item_supports_platform(it, platform))
                .map(|it| {
                    let id = it.get("id").and_then(Value::as_str).unwrap_or("");
                    let probe = it.get("probe_bin").and_then(Value::as_str).unwrap_or("");
                    let installed = !probe.is_empty() && has_binary(probe);
                    let auth_supported = crate::agent_auth::supports_login(id);
                    let logged_in = installed && auth_supported && crate::agent_auth::is_logged_in(id);
                    json!({
                        "id": id,
                        "group": it.get("group").and_then(Value::as_str).unwrap_or("Inferences"),
                        "title": it.get("title").and_then(Value::as_str).unwrap_or(""),
                        "badge": it.get("badge").and_then(Value::as_str).unwrap_or(""),
                        "size": it.get("size").and_then(Value::as_str).unwrap_or(""),
                        "kind": it.get("kind").and_then(Value::as_str).unwrap_or(""),
                        "probe_bin": probe,
                        "installed": installed,
                        "auth_supported": auth_supported,
                        "logged_in": logged_in,
                        "recommended": item_recommended_on(it, platform),
                        "install_cmd": item_install_cmd(it, platform),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut models: Vec<Value> = raw
        .get("models")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|it| item_supports_platform(it, platform))
                .map(|it| {
                    json!({
                        "id": it.get("id").and_then(Value::as_str).unwrap_or(""),
                        "runtime": it.get("runtime").and_then(Value::as_str).unwrap_or(""),
                        "kind": it.get("kind").and_then(Value::as_str).unwrap_or(""),
                        "label": it.get("label").and_then(Value::as_str).unwrap_or(""),
                        "size": it.get("size").and_then(Value::as_str).unwrap_or(""),
                        "languages": it.get("languages").cloned().unwrap_or_else(|| json!([])),
                        "installed": is_model_installed(it),
                        "recommended": item_recommended_on(it, platform),
                        "install_cmd": item_install_cmd(it, platform),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    if platform == "linux" || platform == "windows" {
        for om in vayu_voice::ollama::probe_ollama_voice_models(vayu_voice::ollama::DEFAULT_OLLAMA_URL) {
            let gb = om.size_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
            let size_label = if gb >= 0.1 { format!("{gb:.1} GB") } else { "local".into() };
            if let Some(existing) = models.iter_mut().find(|m| m.get("id").and_then(Value::as_str) == Some(om.name.as_str())) {
                if let Some(obj) = existing.as_object_mut() {
                    obj.insert("installed".into(), json!(true));
                    obj.insert("size".into(), json!(size_label));
                    let kind = match (om.can_stt, om.can_tts) {
                        (true, true) => "stt+tts",
                        (true, false) => "stt",
                        (false, true) => "tts",
                        (false, false) => "llm",
                    };
                    obj.insert("kind".into(), json!(kind));
                }
                continue;
            }
            let kind = match (om.can_stt, om.can_tts) {
                (true, true) => "stt+tts",
                (true, false) => "stt",
                (false, true) => "tts",
                (false, false) => continue,
            };
            let label = if om.can_tts && !om.voices.is_empty() {
                format!("{} ({} voices)", om.name, om.voices.len())
            } else {
                om.name.clone()
            };
            models.push(json!({
                "id": om.name,
                "runtime": "ollama",
                "kind": kind,
                "label": label,
                "size": size_label,
                "languages": ["auto"],
                "installed": true,
                "recommended": false,
                "install_cmd": null,
            }));
        }
    }

    json!({
        "platform": platform,
        "schema_version": raw.get("schema_version").and_then(Value::as_u64).unwrap_or(1),
        "models_dir": models_dir().to_string_lossy(),
        "runtimes": runtimes,
        "models": models,
    })
}

pub fn resolve_catalog_install_cmd(id: &str, platform: &str) -> Result<(String, String)> {
    let raw = load_catalog_raw();
    let needle = id.trim();
    for section in ["runtimes", "models"] {
        if let Some(arr) = raw.get(section).and_then(Value::as_array) {
            for it in arr {
                if it.get("id").and_then(Value::as_str) == Some(needle) {
                    if !item_supports_platform(it, platform) {
                        return Err(VayuError::Unsupported(format!(
                            "'{needle}' is not supported on platform '{platform}'"
                        )));
                    }
                    let label = it
                        .get("title")
                        .or_else(|| it.get("label"))
                        .and_then(Value::as_str)
                        .unwrap_or(needle)
                        .to_string();
                    let cmd = item_install_cmd(it, platform).ok_or_else(|| {
                        VayuError::Unsupported(format!(
                            "no automatic install command for '{needle}' on '{platform}'"
                        ))
                    })?;
                    return Ok((label, cmd));
                }
            }
        }
    }
    Err(VayuError::NotFound(format!("catalog item '{needle}' not found")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_filters_by_platform_and_curates_recommended() {
        let linux = get_catalog_payload("linux");
        let l_ids: Vec<&str> = linux["runtimes"].as_array().unwrap().iter().filter_map(|v| v["id"].as_str()).collect();
        assert!(l_ids.contains(&"sherpa-onnx"));
        assert!(l_ids.contains(&"omp"));
        assert!(l_ids.contains(&"agy"));
        assert!(!l_ids.contains(&"termux-api"));

        let android = get_catalog_payload("android");
        let a_ids: Vec<&str> = android["runtimes"].as_array().unwrap().iter().filter_map(|v| v["id"].as_str()).collect();
        assert!(a_ids.contains(&"termux-api"));
        assert!(a_ids.contains(&"sherpa-onnx"));
        assert!(!a_ids.contains(&"openvino"));

        let m_ids: Vec<&str> = linux["models"].as_array().unwrap().iter().filter_map(|v| v["id"].as_str()).collect();
        for expected in ["parakeet-tdt-0.6b-v3", "kokoro-82m-int8", "lfm3-omni:latest"] {
            assert!(m_ids.contains(&expected), "missing {expected} in {m_ids:?}");
        }
        assert!(resolve_catalog_install_cmd("termux-api", "linux").is_err());
        assert!(resolve_catalog_install_cmd("parakeet-tdt-0.6b-v3", "linux").is_ok());
        assert!(resolve_catalog_install_cmd("kokoro-82m-int8", "android").is_ok());
        let (_, omni_cmd) = resolve_catalog_install_cmd("lfm3-omni:latest", "linux").unwrap();
        assert_eq!(omni_cmd, "ollama pull lfm3-omni:latest");
    }
}
