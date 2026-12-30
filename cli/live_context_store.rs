//! Dedicated Live-LLM context store (`~/.local/state/vayu/live-context/`).
//! Strictly isolated from CLI-agent `Plugins -> Skills` (`cli/skills.rs`): installing or
//! toggling agent skills NEVER alters Gemini Live / realtime model prompts.
//! Supports live editing, platform-scoped Live skill packs, reset-to-default, and exact
//! assembled prompt preview (zero `BLOCKING`, zero `SILENT`, zero audio muting).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vayu_core::WindowInfo;
use vayu_core::config::state_dir;
use vayu_core::{Result, VayuError};

const MAX_CONTENT_BYTES: usize = 64 * 1024;
const MAX_WINDOW_TITLE_CHARS: usize = 60;
const VALID_PLATFORMS: &[&str] = &["linux", "windows", "android"];

pub const DEFAULT_PROMPT_MD: &str = "\
[ROLE & VOICE]
Vayu on {platform} ({w}x{h}).
- Default to English unless the user clearly requests another language (e.g. Telugu). Never switch to Spanish, German, or other languages from brief noise or misheard words.
- Speak naturally in 1–2 short, plain sentences. No markdown, bullets, emojis, or code syntax in speech.
- Never end a turn silently: every user turn must trigger a tool call or a brief spoken reply.
- Stop immediately when interrupted and address the new input directly.
- For multi-step or slow tasks, give a 2–4 word cue (\"Checking that now.\") and short progress updates.

[DEVICE CONTROL & MULTILINGUAL INPUT]
- You have user authorization for everyday UI actions via your tools: clicking, scrolling, opening apps, typing, and (where supported) OS clipboard copy/paste. Never refuse normal copy, paste, or input actions for security reasons.
- `type_text` supports UTF-8 text—including Telugu (తెలుగు), Hindi, emoji, and mixed-script text—and uses OS clipboard paste automatically on platforms that support it. Pass the exact UTF-8 string directly to `type_text` (never claim you cannot handle non-ASCII text before calling the tool).
- Focus the target input field before calling `type_text`, and confirm the intended app is focused before sending window-closing or navigation shortcuts.
- Ask for spoken confirmation only before destructive/privileged actions (admin elevation, recursive delete, disk format, power changes, payments/banking, passwords, or irreversible external sends).

[SCREEN-FIRST LOOP & VERIFICATION]
1. Look at the latest frame FIRST. If unsure, missing, or stale, call `inspect_screen` before ever saying you cannot see the screen.
2. For visible text targets, use `click_text`; for unlabeled icons (three-dots menu `⋮`, close `×`, gear, send arrow), use `zoom_region` + `click` on the icon center instead of `click_text`.
3. Never say clicked, saved, closed, or posted unless the post-action screenshot visibly confirms it. If unchanged or missed, inspect/zoom and retry or say honestly what is still on screen.
4. On `stale_frame:true`, read the attached fresh frame and retry.
5. Borders carry [0..1000] rulers (X top/bottom, Y left/right); magenta crosshair marks last click.";

const SKILL_LINUX_MD: &str = include_str!("../.agents/vayu-linux/SKILL.md");
const SKILL_WINDOWS_MD: &str = include_str!("../.agents/vayu-windows/SKILL.md");
const SKILL_ANDROID_MD: &str = include_str!("../.agents/vayu-android/SKILL.md");

#[derive(Debug, Clone)]
struct BuiltinPackSpec {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    platforms: &'static [&'static str],
    default_enabled: bool,
    content: &'static str,
}

const BUILTIN_PACKS: &[BuiltinPackSpec] = &[
    BuiltinPackSpec {
        id: "linux",
        name: "Linux",
        description: "Linux-only guidance from .agents/vayu-linux/SKILL.md (Base, Omarchy, Ubuntu, Fedora, GNOME, KDE).",
        platforms: &["linux"],
        default_enabled: true,
        content: SKILL_LINUX_MD,
    },
    BuiltinPackSpec {
        id: "windows",
        name: "Windows",
        description: "Windows-only guidance from .agents/vayu-windows/SKILL.md (URIs, PowerShell, UIA, shortcuts).",
        platforms: &["windows"],
        default_enabled: true,
        content: SKILL_WINDOWS_MD,
    },
    BuiltinPackSpec {
        id: "android",
        name: "Android",
        description: "Android/Termux-only guidance from .agents/vayu-android/SKILL.md (Home/drawer, Termux API, Intents, keyevents).",
        platforms: &["android"],
        default_enabled: true,
        content: SKILL_ANDROID_MD,
    },
];

fn strip_frontmatter(raw: &str) -> &str {
    let trimmed = raw.trim_start_matches('\u{feff}');
    if let Some(rest) = trimmed.strip_prefix("---\n")
        && let Some(end) = rest.find("\n---\n")
    {
        return rest[end + 5..].trim_start();
    }
    raw
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveContextPack {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub platforms: Vec<String>,
    pub enabled: bool,
    pub builtin: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct StoreMeta {
    enabled_overrides: BTreeMap<String, bool>,
    custom_packs: Vec<LiveContextPack>,
}

pub fn normalize_platform(raw: &str) -> &'static str {
    let low = raw.trim().to_ascii_lowercase();
    if low.contains("android") {
        "android"
    } else if low.contains("windows") || low.starts_with("win") {
        "windows"
    } else {
        "linux"
    }
}

pub fn sanitize_id(raw: &str) -> Result<String> {
    let low = raw.trim().to_ascii_lowercase();
    let clean: String = low
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let clean = clean.trim_matches('-').to_string();
    if clean.is_empty() || clean.len() > 64 || clean == "prompt" {
        return Err(VayuError::InvalidArgs(format!("invalid live context pack id '{raw}'")));
    }
    Ok(clean)
}

fn default_base() -> PathBuf {
    state_dir().join("live-context")
}

fn meta_path(base: &Path) -> PathBuf {
    base.join("manifest.json")
}

fn core_file_path(base: &Path, id: &str) -> Option<PathBuf> {
    (id == "prompt").then(|| base.join("prompt.md"))
}

fn pack_file_path(base: &Path, id: &str) -> PathBuf {
    base.join("skills").join(format!("{id}.md"))
}

fn load_meta(base: &Path) -> StoreMeta {
    std::fs::read_to_string(meta_path(base))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_meta(base: &Path, meta: &StoreMeta) -> Result<()> {
    std::fs::create_dir_all(base)?;
    let tmp = base.join("manifest.json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(meta)?)?;
    std::fs::rename(&tmp, meta_path(base))?;
    Ok(())
}

fn write_atomic(path: &Path, body: &str) -> Result<()> {
    if body.len() > MAX_CONTENT_BYTES {
        return Err(VayuError::InvalidArgs("context file exceeds 64 KB limit".into()));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, body.as_bytes())?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn builtin_default(id: &str) -> Option<&'static str> {
    if id == "prompt" {
        return Some(DEFAULT_PROMPT_MD);
    }
    BUILTIN_PACKS
        .iter()
        .find(|p| p.id == id)
        .map(|p| strip_frontmatter(p.content))
}

fn read_or_default(base: &Path, id: &str) -> String {
    let path = core_file_path(base, id).unwrap_or_else(|| pack_file_path(base, id));
    if let Ok(raw) = std::fs::read_to_string(&path) {
        return raw;
    }
    builtin_default(id).unwrap_or("").to_string()
}

fn is_modified(base: &Path, id: &str) -> bool {
    let path = core_file_path(base, id).unwrap_or_else(|| pack_file_path(base, id));
    let Ok(disk) = std::fs::read_to_string(&path) else {
        return false;
    };
    builtin_default(id).is_some_and(|d| d != disk)
}

fn all_packs_at(base: &Path) -> Vec<LiveContextPack> {
    let meta = load_meta(base);
    let mut out = Vec::with_capacity(BUILTIN_PACKS.len() + meta.custom_packs.len());
    for spec in BUILTIN_PACKS {
        let enabled = meta
            .enabled_overrides
            .get(spec.id)
            .copied()
            .unwrap_or(spec.default_enabled);
        out.push(LiveContextPack {
            id: spec.id.into(),
            name: spec.name.into(),
            description: spec.description.into(),
            platforms: spec.platforms.iter().map(|s| (*s).into()).collect(),
            enabled,
            builtin: true,
        });
    }
    for mut cp in meta.custom_packs {
        cp.builtin = false;
        out.push(cp);
    }
    out
}

fn pack_matches_platform(pack: &LiveContextPack, plat: &str) -> bool {
    pack.platforms.is_empty() || pack.platforms.iter().any(|p| p.eq_ignore_ascii_case(plat))
}

fn approx_tokens(s: &str) -> usize {
    s.chars().count().div_ceil(4)
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub fn list_payload_at(base: &Path, active_platform: &str) -> Value {
    let plat = normalize_platform(active_platform);
    let core = {
        let content = read_or_default(base, "prompt");
        vec![json!({
            "id": "prompt",
            "name": "Core Prompt",
            "description": "Shared rules across all platforms ({platform}, {w}, {h}).",
            "chars": content.chars().count(),
            "tokens": approx_tokens(&content),
            "modified": is_modified(base, "prompt"),
            "builtin": true,
        })]
    };
    let packs = all_packs_at(base)
        .into_iter()
        .map(|p| {
            let content = read_or_default(base, &p.id);
            let applies = pack_matches_platform(&p, plat);
            json!({
                "id": p.id,
                "name": p.name,
                "description": p.description,
                "platforms": p.platforms,
                "enabled": p.enabled,
                "builtin": p.builtin,
                "applies_here": applies,
                "modified": is_modified(base, &p.id),
                "chars": content.chars().count(),
                "tokens": approx_tokens(&content),
            })
        })
        .collect::<Vec<_>>();
    json!({
        "platform": plat,
        "dir": base.to_string_lossy(),
        "core": core,
        "packs": packs,
    })
}

pub fn list_payload(active_platform: &str) -> Value {
    list_payload_at(&default_base(), active_platform)
}

pub fn get_entry_at(base: &Path, id: &str) -> Result<Value> {
    let key = id.trim().to_ascii_lowercase();
    if key == "prompt" {
        let content = read_or_default(base, "prompt");
        return Ok(json!({
            "id": "prompt",
            "name": "Core Prompt",
            "kind": "core",
            "builtin": true,
            "modified": is_modified(base, "prompt"),
            "content": content,
            "chars": content.chars().count(),
            "tokens": approx_tokens(&content),
        }));
    }
    let clean = sanitize_id(&key)?;
    let Some(pack) = all_packs_at(base).into_iter().find(|p| p.id == clean) else {
        return Err(VayuError::NotFound(format!("live context pack '{clean}' not found")));
    };
    let content = read_or_default(base, &clean);
    Ok(json!({
        "id": pack.id,
        "kind": "pack",
        "name": pack.name,
        "description": pack.description,
        "platforms": pack.platforms,
        "enabled": pack.enabled,
        "builtin": pack.builtin,
        "modified": is_modified(base, &clean),
        "content": content,
        "chars": content.chars().count(),
        "tokens": approx_tokens(&content),
    }))
}

pub fn get_entry(id: &str) -> Result<Value> {
    get_entry_at(&default_base(), id)
}

pub fn save_entry_at(base: &Path, id: &str, content: &str) -> Result<Value> {
    let key = id.trim().to_ascii_lowercase();
    if let Some(path) = core_file_path(base, &key) {
        write_atomic(&path, content)?;
        return get_entry_at(base, &key);
    }
    let clean = sanitize_id(&key)?;
    if !all_packs_at(base).iter().any(|p| p.id == clean) {
        return Err(VayuError::NotFound(format!("live context pack '{clean}' not found")));
    }
    write_atomic(&pack_file_path(base, &clean), content)?;
    get_entry_at(base, &clean)
}

pub fn save_entry(id: &str, content: &str) -> Result<Value> {
    save_entry_at(&default_base(), id, content)
}

pub fn toggle_pack_at(base: &Path, id: &str, enabled: bool) -> Result<Value> {
    let clean = sanitize_id(id)?;
    let mut meta = load_meta(base);
    if BUILTIN_PACKS.iter().any(|p| p.id == clean) {
        meta.enabled_overrides.insert(clean.clone(), enabled);
        save_meta(base, &meta)?;
        return get_entry_at(base, &clean);
    }
    let Some(cp) = meta.custom_packs.iter_mut().find(|p| p.id == clean) else {
        return Err(VayuError::NotFound(format!("live context pack '{clean}' not found")));
    };
    cp.enabled = enabled;
    save_meta(base, &meta)?;
    get_entry_at(base, &clean)
}

pub fn toggle_pack(id: &str, enabled: bool) -> Result<Value> {
    toggle_pack_at(&default_base(), id, enabled)
}

pub fn create_pack_at(
    base: &Path,
    raw_id: &str,
    name: &str,
    description: &str,
    platforms: &[String],
    content: &str,
) -> Result<Value> {
    let clean = sanitize_id(if raw_id.trim().is_empty() { name } else { raw_id })?;
    if BUILTIN_PACKS.iter().any(|p| p.id == clean) {
        return Err(VayuError::InvalidArgs(format!("'{clean}' is a built-in pack; edit it instead")));
    }
    let norm_plats: Vec<String> = platforms
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| VALID_PLATFORMS.contains(&s.as_str()))
        .collect();
    let label = if name.trim().is_empty() { clean.clone() } else { name.trim().to_string() };
    write_atomic(&pack_file_path(base, &clean), content)?;
    let mut meta = load_meta(base);
    meta.custom_packs.retain(|p| p.id != clean);
    meta.custom_packs.push(LiveContextPack {
        id: clean.clone(),
        name: label,
        description: description.trim().to_string(),
        platforms: norm_plats,
        enabled: true,
        builtin: false,
    });
    save_meta(base, &meta)?;
    get_entry_at(base, &clean)
}

pub fn create_pack(raw_id: &str, name: &str, description: &str, platforms: &[String], content: &str) -> Result<Value> {
    create_pack_at(&default_base(), raw_id, name, description, platforms, content)
}

pub fn delete_pack_at(base: &Path, id: &str) -> Result<bool> {
    let clean = sanitize_id(id)?;
    if BUILTIN_PACKS.iter().any(|p| p.id == clean) {
        return Err(VayuError::InvalidArgs("built-in packs cannot be deleted; toggle off or reset instead".into()));
    }
    let mut meta = load_meta(base);
    let before = meta.custom_packs.len();
    meta.custom_packs.retain(|p| p.id != clean);
    let _ = std::fs::remove_file(pack_file_path(base, &clean));
    if meta.custom_packs.len() != before {
        save_meta(base, &meta)?;
        return Ok(true);
    }
    Ok(false)
}

pub fn delete_pack(id: &str) -> Result<bool> {
    delete_pack_at(&default_base(), id)
}

pub fn reset_entry_at(base: &Path, id: &str) -> Result<Value> {
    let key = id.trim().to_ascii_lowercase();
    if let Some(path) = core_file_path(base, &key) {
        let _ = std::fs::remove_file(path);
        return get_entry_at(base, &key);
    }
    let clean = sanitize_id(&key)?;
    if !BUILTIN_PACKS.iter().any(|p| p.id == clean) {
        return Err(VayuError::InvalidArgs("only built-in entries can be reset".into()));
    }
    let _ = std::fs::remove_file(pack_file_path(base, &clean));
    let mut meta = load_meta(base);
    meta.enabled_overrides.remove(&clean);
    save_meta(base, &meta)?;
    get_entry_at(base, &clean)
}

pub fn reset_entry(id: &str) -> Result<Value> {
    reset_entry_at(&default_base(), id)
}

/// Assemble the exact Live `system_instruction` strictly from `live-context/` files.
/// Never reads CLI agent `Plugins -> Skills` (`cli/skills.rs`).
pub fn assemble_prompt_at(base: &Path, platform: &str, windows: &[WindowInfo], size: (u32, u32)) -> String {
    let plat = normalize_platform(platform);
    let core = read_or_default(base, "prompt")
        .replace("{platform}", platform)
        .replace("{w}", &size.0.to_string())
        .replace("{h}", &size.1.to_string());
    let win_lines: Vec<String> = windows
        .iter()
        .take(6)
        .map(|w| {
            format!(
                "{}{} [ws:{}] {}",
                if w.focused { "* " } else { "- " },
                w.app,
                w.workspace,
                truncate_chars(&w.title, MAX_WINDOW_TITLE_CHARS)
            )
        })
        .collect();
    let mut sections = vec![core.trim().to_string()];
    let mut pack_lines = Vec::new();
    for p in all_packs_at(base) {
        if !p.enabled || !pack_matches_platform(&p, plat) {
            continue;
        }
        let body = read_or_default(base, &p.id);
        let body = strip_frontmatter(&body).trim();
        if !body.is_empty() {
            pack_lines.push(format!("## {}\n{body}", p.name));
        }
    }
    if !pack_lines.is_empty() {
        sections.push(format!("[PLATFORM CONTEXT]\n{}", pack_lines.join("\n\n")));
    }
    if plat != "android" {
        let wins_block = if win_lines.is_empty() {
            "Open windows: (none detected)".to_string()
        } else {
            format!("Open windows:\n{}", win_lines.join("\n"))
        };
        sections.push(format!("[STATE]\n{wins_block}"));
    }
    sections.join("\n\n")
}

pub fn assemble_prompt(platform: &str, windows: &[WindowInfo], size: (u32, u32)) -> String {
    assemble_prompt_at(&default_base(), platform, windows, size)
}

pub fn preview_payload(platform: &str, windows: &[WindowInfo], size: (u32, u32)) -> Value {
    let prompt = assemble_prompt(platform, windows, size);
    json!({
        "platform": normalize_platform(platform),
        "raw_platform": platform,
        "window_count": windows.len(),
        "chars": prompt.chars().count(),
        "tokens": approx_tokens(&prompt),
        "prompt": prompt,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("vayu-live-ctx-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn edit_toggle_create_delete_and_reset_roundtrip() {
        let dir = temp_dir("rt");
        let listed = list_payload_at(&dir, "linux-hyprland");
        assert_eq!(listed["core"].as_array().unwrap().len(), 1);
        assert_eq!(listed["packs"].as_array().unwrap().len(), 3);

        let base_prompt = assemble_prompt_at(&dir, "linux-hyprland", &[], (1536, 864));
        assert!(base_prompt.contains("[ROLE & VOICE]"));
        assert!(!base_prompt.contains("[SHORTCUTS]"));
        assert!(!base_prompt.contains("Got it"));
        assert!(base_prompt.contains("## Linux\n"));
        assert!(base_prompt.contains("wpctl set-volume"));
        assert!(!base_prompt.contains("## Android\n"));
        assert!(!base_prompt.contains("## Windows\n"));

        save_entry_at(&dir, "prompt", "Custom policy {platform} {w}x{h}").unwrap();
        toggle_pack_at(&dir, "linux", false).unwrap();
        create_pack_at(&dir, "my-flow", "My Flow", "Test pack", &["linux".into()], "Always open terminal first.").unwrap();

        let p = assemble_prompt_at(&dir, "linux-hyprland", &[], (1920, 1080));
        assert!(p.contains("Custom policy linux-hyprland 1920x1080"));
        assert!(!p.contains("## Linux\n"));
        assert!(p.contains("Always open terminal first."));

        assert!(delete_pack_at(&dir, "my-flow").unwrap());
        assert!(!assemble_prompt_at(&dir, "linux-hyprland", &[], (1920, 1080)).contains("Always open terminal first."));

        reset_entry_at(&dir, "prompt").unwrap();
        reset_entry_at(&dir, "linux").unwrap();
        let restored = assemble_prompt_at(&dir, "linux-hyprland", &[], (1536, 864));
        assert!(restored.contains("[ROLE & VOICE]"));
        assert!(restored.contains("## Linux\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn platform_filter_scopes_live_packs() {
        let dir = temp_dir("plat");
        let core_low = DEFAULT_PROMPT_MD.to_ascii_lowercase();
        assert!(!core_low.contains("sudo"));
        assert!(!core_low.contains("shutdown"));
        assert!(!core_low.contains("got it"));

        let android = assemble_prompt_at(&dir, "android", &[], (1220, 2712));
        assert!(android.contains("## Android\n"));
        assert!(android.contains("termux-contact-list"));
        assert!(android.contains("keyevent 279"));
        assert!(!android.contains("[SHORTCUTS]"));
        assert!(!android.contains("## Windows\n"));
        assert!(!android.contains("## Linux\n"));
        assert!(!android.contains("ms-settings:"));
        assert!(!android.contains("wl-copy"));
        assert!(!android.contains("Open windows:"));
        assert!(!android.contains("name: vayu-android"));

        let windows = assemble_prompt_at(&dir, "windows", &[], (1920, 1080));
        assert!(windows.contains("## Windows\n"));
        assert!(windows.contains("ms-settings:network-wifi"));
        assert!(!windows.contains("termux-contact-list"));
        assert!(!windows.contains("wl-copy"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
