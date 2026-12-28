//! Discoverable non-builtin artifact catalog (`artifacts/registry.json`).
//! Reads local `VAYU_ARTIFACTS_DIR` / `./artifacts/` when available and falls back to the
//! embedded registry & `lan-sync` bundle so discovery works offline without polluting builtins.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};
use vayu_core::config::state_dir;
use vayu_core::{Result, VayuError};

use crate::artifacts::{install_artifact_bundle_at, list_artifacts_at, sanitize_artifact_id};

const EMBEDDED_REGISTRY: &str = include_str!("../artifacts/registry.json");
const EMBEDDED_LAN_SYNC_JSON: &str = include_str!("../artifacts/lan-sync/artifact.json");
const EMBEDDED_LAN_SYNC_HTML: &str = include_str!("../artifacts/lan-sync/ui.html");
const EMBEDDED_LAN_SYNC_PY: &str = include_str!("../artifacts/lan-sync/lan_sync.py");

#[derive(Debug, Clone, Deserialize)]
struct RegistryFile {
    #[serde(default)]
    artifacts: Vec<RegistryEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct RegistryEntry {
    id: String,
    name: String,
    description: String,
    #[serde(default = "default_cat")]
    category: String,
    #[serde(default = "default_ver")]
    version: String,
    #[serde(default)]
    platforms: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    path: String,
    #[serde(default)]
    files: Vec<String>,
}

fn default_cat() -> String {
    "Utility".into()
}
fn default_ver() -> String {
    "1.0.0".into()
}

fn local_artifacts_root() -> Option<PathBuf> {
    if let Ok(env) = std::env::var("VAYU_ARTIFACTS_DIR") {
        let p = PathBuf::from(env);
        if p.join("registry.json").is_file() {
            return Some(p);
        }
    }
    let cwd = PathBuf::from("artifacts");
    if cwd.join("registry.json").is_file() {
        return Some(cwd);
    }
    None
}

fn load_registry() -> (Vec<RegistryEntry>, Option<PathBuf>) {
    let root = local_artifacts_root();
    let raw = root
        .as_ref()
        .and_then(|r| std::fs::read_to_string(r.join("registry.json")).ok())
        .unwrap_or_else(|| EMBEDDED_REGISTRY.to_string());
    let parsed: RegistryFile = serde_json::from_str(&raw).unwrap_or(RegistryFile { artifacts: Vec::new() });
    (parsed.artifacts, root)
}

pub fn discover_artifacts_payload_for(platform: &str, base: &Path) -> Value {
    let (entries, _) = load_registry();
    let installed_ids: std::collections::HashSet<String> =
        list_artifacts_at(base).into_iter().map(|a| a.id).collect();
    let plat = platform.trim();
    let items: Vec<Value> = entries
        .into_iter()
        .filter(|e| e.platforms.is_empty() || e.platforms.iter().any(|p| p.eq_ignore_ascii_case(plat)))
        .map(|e| {
            let installed = installed_ids.contains(&e.id);
            json!({
                "id": e.id,
                "name": e.name,
                "description": e.description,
                "category": e.category,
                "version": e.version,
                "platforms": e.platforms,
                "tags": e.tags,
                "installed": installed,
            })
        })
        .collect();
    json!({ "artifacts": items, "count": items.len() })
}

pub fn discover_artifacts_payload(platform: &str) -> Value {
    discover_artifacts_payload_for(platform, &state_dir())
}

pub fn install_discovered_artifact_at(base: &Path, id: &str) -> Result<Value> {
    let clean_id = sanitize_artifact_id(id)
        .ok_or_else(|| VayuError::InvalidArgs("artifact id is required".into()))?;
    let (entries, root) = load_registry();
    let entry = entries
        .into_iter()
        .find(|e| e.id == clean_id)
        .ok_or_else(|| VayuError::NotFound(format!("discoverable artifact '{clean_id}' not found")))?;

    let (manifest_raw, html, assets) = if let Some(r) = root
        && !entry.path.is_empty()
        && r.join(&entry.path).join("artifact.json").is_file()
    {
        let dir = r.join(&entry.path);
        let manifest_raw = std::fs::read_to_string(dir.join("artifact.json"))?;
        let html = std::fs::read_to_string(dir.join("ui.html")).ok();
        let mut assets = BTreeMap::new();
        for f in &entry.files {
            if let Ok(body) = std::fs::read_to_string(dir.join(f)) {
                assets.insert(f.clone(), body);
            }
        }
        (manifest_raw, html, assets)
    } else if clean_id == "lan-sync" {
        let mut assets = BTreeMap::new();
        assets.insert("lan_sync.py".into(), EMBEDDED_LAN_SYNC_PY.to_string());
        (
            EMBEDDED_LAN_SYNC_JSON.to_string(),
            Some(EMBEDDED_LAN_SYNC_HTML.to_string()),
            assets,
        )
    } else {
        return Err(VayuError::NotFound(format!(
            "bundle files for '{clean_id}' not found locally"
        )));
    };

    let m = install_artifact_bundle_at(
        base,
        &manifest_raw,
        html.as_deref(),
        (!assets.is_empty()).then_some(&assets),
        "discover",
        &format!("registry:{clean_id}"),
    )?;
    Ok(json!({ "manifest": m, "installed": true }))
}

pub fn install_discovered_artifact(id: &str) -> Result<Value> {
    install_discovered_artifact_at(&state_dir(), id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_and_installs_non_builtin_lan_sync() {
        let tmp = std::env::temp_dir().join(format!("vayu-disc-test-{}", crate::sessions::now_ms()));
        let _ = std::fs::remove_dir_all(&tmp);
        let list = discover_artifacts_payload_for("android", &tmp);
        let arr = list["artifacts"].as_array().unwrap();
        let lan = arr.iter().find(|x| x["id"] == "lan-sync").expect("lan-sync should be discoverable");
        assert_eq!(lan["installed"], false);
        assert!(!crate::artifacts::builtin_artifacts().iter().any(|b| b.id == "lan-sync"));

        let res = install_discovered_artifact_at(&tmp, "lan-sync").unwrap();
        assert_eq!(res["installed"], true);
        assert!(tmp.join("artifacts/lan-sync/artifact.json").is_file());
        assert!(tmp.join("artifacts/lan-sync/ui.html").is_file());
        assert!(tmp.join("artifacts/lan-sync/lan_sync.py").is_file());

        let list2 = discover_artifacts_payload_for("android", &tmp);
        let lan2 = list2["artifacts"].as_array().unwrap().iter().find(|x| x["id"] == "lan-sync").unwrap();
        assert_eq!(lan2["installed"], true);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
