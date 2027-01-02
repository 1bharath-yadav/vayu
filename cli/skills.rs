//! Managed Plugins / Skills store (`~/.local/state/vayu/skills.json` + `skills/<id>/SKILL.md`).
//! - Built-in UI plugins (e.g. `ui-openui`) toggle runtime prompt/renderer behavior.
//! - Platform guidance lives in `~/.agents/skills/vayu-{android,windows,linux}/SKILL.md`.
//! - On-demand skills (downloaded from `skills.sh` or uploaded locally) load dynamically
//!   when relevant to the user's prompt so we never bloat agent context.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vayu_core::config::state_dir;
use vayu_core::{Result, VayuError};

const MAX_SKILL_BYTES: usize = 128 * 1024;
const MAX_INLINE_SKILL_CHARS: usize = 1800;
const MAX_MATCHED_ON_DEMAND: usize = 2;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SkillEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    /// `"ui"` (built-in UI plugins) or `"on_demand"` (installed skills).
    pub tier: String,
    /// `"builtin"` | `"skills.sh"` | `"local"`.
    pub source: String,
    #[serde(default)]
    pub origin: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub enabled: bool,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub prompt_rule: String,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct SkillsStore {
    builtin_overrides: BTreeMap<String, bool>,
    custom: Vec<SkillEntry>,
}

fn store_path_at(base: &Path) -> PathBuf {
    base.join("skills.json")
}

fn skills_dir_at(base: &Path) -> PathBuf {
    base.join("skills")
}

fn load_store_at(base: &Path) -> SkillsStore {
    let Ok(raw) = std::fs::read_to_string(store_path_at(base)) else {
        return SkillsStore::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_store_at(base: &Path, store: &SkillsStore) -> Result<()> {
    std::fs::create_dir_all(base)?;
    let path = store_path_at(base);
    let tmp = base.join("skills.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(store)?)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

pub fn sanitize_skill_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.len() > 80 {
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
    if clean.is_empty() { None } else { Some(clean) }
}

fn home_dir() -> String {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default()
}

fn existing_platform_skill_path(platform: &str) -> String {
    let home = home_dir();
    if home.is_empty() {
        return String::new();
    }
    let name = match platform {
        "android" => "vayu-android",
        "windows" => "vayu-windows",
        _ => "vayu-linux",
    };
    [format!("{home}/.agents/skills/{name}/SKILL.md")]
    .into_iter()
    .find(|p| Path::new(p).is_file())
    .unwrap_or_default()
}

pub fn openui_prompt_rule() -> &'static str {
    "UI plugin `openui` is active. When a structured card, dashboard, metric grid, table, or action buttons genuinely help, emit a fenced ```openui block using line-oriented OpenUI Lang (`root = Stack([a, b])`, `id = Component(...)`). Allowed components: Stack, Row, Card, Heading, Text, Badge, Metric, Progress, List, Table, KeyValue, Callout, Code, Button, Divider. Variables use `$name = \"val\"`. For normal prose, keep concise Markdown."
}

fn builtin_ui_plugins() -> Vec<SkillEntry> {
    vec![SkillEntry {
        id: "ui-openui".into(),
        name: "OpenUI Lang Renderer".into(),
        description: "Pluggable native UI renderer for streaming ```openui blocks (Markdown stays primary).".into(),
        tier: "ui".into(),
        source: "builtin".into(),
        origin: "vayu-ui".into(),
        tags: vec!["ui".into(), "openui".into(), "cards".into(), "plugin".into()],
        enabled: false,
        path: String::new(),
        prompt_rule: openui_prompt_rule().into(),
    }]
}

pub fn builtin_skills(_platform: &str) -> Vec<SkillEntry> {
    builtin_ui_plugins()
}

pub fn list_skills_at(base: &Path, platform: &str) -> Vec<SkillEntry> {
    let store = load_store_at(base);
    let mut out = Vec::new();
    for mut s in builtin_skills(platform) {
        if let Some(&flag) = store.builtin_overrides.get(&s.id) {
            s.enabled = flag;
        }
        out.push(s);
    }
    for s in store.custom {
        out.push(s);
    }
    out
}

pub fn set_skill_enabled_at(base: &Path, platform: &str, id: &str, enabled: bool) -> Result<SkillEntry> {
    let needle = id.trim();
    let mut store = load_store_at(base);
    if let Some(mut b) = builtin_skills(platform).into_iter().find(|s| s.id == needle) {
        store.builtin_overrides.insert(b.id.clone(), enabled);
        save_store_at(base, &store)?;
        b.enabled = enabled;
        return Ok(b);
    }
    if let Some(c) = store.custom.iter_mut().find(|s| s.id == needle) {
        c.enabled = enabled;
        let updated = c.clone();
        save_store_at(base, &store)?;
        return Ok(updated);
    }
    Err(VayuError::NotFound(format!("skill '{needle}' not found")))
}

/// Extract short description from YAML frontmatter (`description: ...`) or first prose line.
pub fn parse_skill_description(content: &str) -> String {
    if let Some(rest) = content.strip_prefix("---")
        && let Some(end) = rest.find("\n---")
    {
        for line in rest[..end].lines() {
            if let Some(val) = line.trim().strip_prefix("description:") {
                let d = val.trim().trim_matches('"').trim_matches('\'');
                if !d.is_empty() {
                    return d.chars().take(180).collect();
                }
            }
        }
    }
    content
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("---") && !l.starts_with("name:"))
        .map(|l| l.chars().take(160).collect())
        .unwrap_or_else(|| "Custom on-demand skill".into())
}

pub fn install_skill_at(
    base: &Path,
    id_raw: &str,
    name: &str,
    description: &str,
    source: &str,
    origin: &str,
    content: &str,
) -> Result<SkillEntry> {
    let id = sanitize_skill_id(id_raw)
        .or_else(|| sanitize_skill_id(name))
        .ok_or_else(|| VayuError::InvalidArgs("invalid skill id/name".into()))?;
    if content.trim().is_empty() {
        return Err(VayuError::InvalidArgs("skill SKILL.md content cannot be empty".into()));
    }
    if content.len() > MAX_SKILL_BYTES {
        return Err(VayuError::InvalidArgs(format!(
            "skill exceeds {} KB limit",
            MAX_SKILL_BYTES / 1024
        )));
    }
    let clean_name = name.trim();
    let display_name = if clean_name.is_empty() { &id } else { clean_name };
    let desc = if description.trim().is_empty() {
        parse_skill_description(content)
    } else {
        description.trim().chars().take(180).collect()
    };

    let dir = skills_dir_at(base).join(&id);
    std::fs::create_dir_all(&dir)?;
    let skill_file = dir.join("SKILL.md");
    let tmp = dir.join("SKILL.md.tmp");
    std::fs::write(&tmp, content.as_bytes())?;
    std::fs::rename(&tmp, &skill_file)?;

    let mut store = load_store_at(base);
    let entry = SkillEntry {
        id: id.clone(),
        name: display_name.to_string(),
        description: desc,
        tier: "on_demand".into(),
        source: if source.trim().is_empty() { "local".into() } else { source.trim().to_string() },
        origin: origin.trim().to_string(),
        tags: Vec::new(),
        enabled: true,
        path: skill_file.to_string_lossy().to_string(),
        prompt_rule: String::new(),
    };
    store.custom.retain(|s| s.id != id);
    store.custom.insert(0, entry.clone());
    save_store_at(base, &store)?;
    Ok(entry)
}

pub fn delete_skill_at(base: &Path, platform: &str, id: &str) -> Result<bool> {
    let needle = id.trim();
    if builtin_skills(platform).iter().any(|s| s.id == needle) {
        return Err(VayuError::InvalidArgs(
            "built-in skills cannot be deleted — toggle them off instead".into(),
        ));
    }
    let mut store = load_store_at(base);
    let before = store.custom.len();
    store.custom.retain(|s| s.id != needle);
    if store.custom.len() == before {
        return Ok(false);
    }
    save_store_at(base, &store)?;
    if let Some(safe) = sanitize_skill_id(needle) {
        let _ = std::fs::remove_dir_all(skills_dir_at(base).join(safe));
    }
    Ok(true)
}

fn relevance_score(skill: &SkillEntry, query_tokens: &[String]) -> usize {
    if query_tokens.is_empty() {
        return 0;
    }
    let hay = format!("{} {} {} {}", skill.id, skill.name, skill.description, skill.tags.join(" "))
        .to_ascii_lowercase();
    query_tokens
        .iter()
        .filter(|tok| tok.len() >= 3 && hay.contains(tok.as_str()))
        .count()
}

/// Build compact runtime + active-skill context for a prompt without dumping every skill at once.
pub fn build_skills_context_at(base: &Path, platform: &str, prompt: &str) -> String {
    let all = list_skills_at(base, platform);
    let mut lines = Vec::new();
    lines.push(format!("Runtime platform: {platform}. Reply concisely."));

    // Enabled UI plugins inject their concise rule lines.
    for s in all.iter().filter(|s| s.tier == "ui" && s.enabled) {
        if !s.prompt_rule.is_empty() {
            lines.push(format!("- [{}] {}", s.name, s.prompt_rule));
        }
    }

    // On-demand enabled skills: inline top matching SKILL.md bodies, list others by path only.
    let tokens: Vec<String> = prompt
        .split(|c: char| !c.is_alphanumeric())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.len() >= 3)
        .collect();

    let on_demand: Vec<&SkillEntry> = all.iter().filter(|s| s.tier == "on_demand" && s.enabled).collect();
    if !on_demand.is_empty() {
        let mut scored: Vec<(usize, &SkillEntry)> = on_demand
            .iter()
            .map(|s| (relevance_score(s, &tokens), *s))
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0));

        let mut inlined = HashMap::new();
        for (score, s) in scored.iter().take(MAX_MATCHED_ON_DEMAND) {
            if *score > 0
                && !s.path.is_empty()
                && let Ok(raw) = std::fs::read_to_string(&s.path)
            {
                let snippet: String = raw.trim().chars().take(MAX_INLINE_SKILL_CHARS).collect();
                lines.push(format!("\nActive on-demand skill ({}):\n{}", s.name, snippet));
                inlined.insert(s.id.as_str(), true);
            }
        }
        let others: Vec<String> = on_demand
            .iter()
            .filter(|s| !inlined.contains_key(s.id.as_str()))
            .map(|s| format!("- {}: {} ({})", s.name, s.description, s.path))
            .collect();
        if !others.is_empty() {
            lines.push(format!("\nOther installed skills (read path if needed):\n{}", others.join("\n")));
        }
    }

    let skill_doc = existing_platform_skill_path(platform);
    if !skill_doc.is_empty() {
        lines.push(format!("Full platform skill: {skill_doc}"));
    }
    lines.join("\n")
}

pub fn list_skills(platform: &str) -> Vec<SkillEntry> { list_skills_at(&state_dir(), platform) }
pub fn set_skill_enabled(platform: &str, id: &str, enabled: bool) -> Result<SkillEntry> {
    set_skill_enabled_at(&state_dir(), platform, id, enabled)
}
pub fn install_skill(
    id: &str,
    name: &str,
    description: &str,
    source: &str,
    origin: &str,
    content: &str,
) -> Result<SkillEntry> {
    install_skill_at(&state_dir(), id, name, description, source, origin, content)
}
pub fn delete_skill(platform: &str, id: &str) -> Result<bool> {
    delete_skill_at(&state_dir(), platform, id)
}
pub fn build_skills_context(platform: &str, prompt: &str) -> String {
    build_skills_context_at(&state_dir(), platform, prompt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_builtins_and_loads_on_demand_skills() {
        let dir = std::env::temp_dir().join(format!("vayu-skills-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let initial = list_skills_at(&dir, "android");
        assert_eq!(initial.len(), 1);
        assert!(initial.iter().all(|s| s.tier != "primary"));
        let openui = initial.iter().find(|s| s.id == "ui-openui").expect("ui-openui plugin present");
        assert_eq!(openui.tier, "ui");
        assert!(!openui.enabled);
        let ctx_off = build_skills_context_at(&dir, "android", "show metrics");
        assert!(!ctx_off.contains("UI plugin `openui` is active"));
        set_skill_enabled_at(&dir, "android", "ui-openui", true).unwrap();
        let ctx_on = build_skills_context_at(&dir, "android", "show metrics");
        assert!(ctx_on.contains("UI plugin `openui` is active"));
        set_skill_enabled_at(&dir, "android", "ui-openui", false).unwrap();
        let ctx_off2 = build_skills_context_at(&dir, "android", "show metrics");
        assert!(!ctx_off2.contains("UI plugin `openui` is active"));

        // Install an on-demand skill and verify keyword-matched inlining.
        let body = "---\nname: firebase-test\ndescription: Debug Firebase crashlytics reports\n---\nCheck stack traces first.";
        let installed = install_skill_at(
            &dir,
            "firebase-crashlytics",
            "firebase-crashlytics",
            "",
            "skills.sh",
            "firebase/agent-skills/firebase-crashlytics",
            body,
        )
        .unwrap();
        assert_eq!(installed.description, "Debug Firebase crashlytics reports");
        let matched = build_skills_context_at(&dir, "android", "check firebase crashlytics");
        assert!(matched.contains("Check stack traces first."));

        let unmatched = build_skills_context_at(&dir, "android", "open calculator");
        assert!(!unmatched.contains("Check stack traces first."));
        assert!(unmatched.contains("firebase-crashlytics"));

        // Built-ins cannot be deleted, custom skills can.
        assert!(delete_skill_at(&dir, "android", "ui-openui").is_err());
        assert!(delete_skill_at(&dir, "android", "firebase-crashlytics").unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
