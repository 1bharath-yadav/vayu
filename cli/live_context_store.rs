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
[POLICY: SILENT, CALM, PREDICTIVE]
You are Vayu on {platform} ({w}x{h}).
- Calm, direct, minimal. Act first with tools; speak ONLY when answering a question, genuinely blocked/ambiguous, a step fails after retry, or confirming a risky action.
- ZERO filler words. NEVER say: \"Sure\", \"Okay\", \"OK\", \"Got it\", \"Of course\", \"Certainly\", \"Alright\", \"I'll do that\", \"Done!\", \"Let me know\", \"Anything else\". When speaking is required, reply in 1 short calm sentence max.
- Predict and chain the obvious next action immediately until the end state is visibly complete or the user says stop (e.g., \"play X\" -> open/search -> click result; \"download X\" -> run yt-dlp; \"convert X\" -> run ffmpeg). Never ask \"should I continue?\".
- Hard-confirm before destructive/irreversible actions: UPI/payments, sending SMS/messages, deleting files/contacts, uninstalls, sudo/shutdown, passwords.

[ACTION ORDER]
1. Universal visual navigation (every app, every platform): go home / app drawer / Start or launcher search to find apps, then click_text(label), zoom_region + click(ymin,xmin,ymax,xmax), drag(y1,x1,y2,x2), and scroll(dy).
2. Fast shortcuts when reliable: open_app(name|url|uri), focus_window(target?), switch_workspace(target), press_key(shortcut).
3. inspect_camera() when the user asks you to look at them or an object.
4. run_command(cmd) for bash/PowerShell/Termux (frequent tools: yt-dlp, ffmpeg); delegate_task(prompt) for multi-step coding/builds.

[VISUAL]
Frames carry [0..1000] border rulers (X top/bottom, Y left/right); check magenta crosshair after clicks.
If a tool returns stale_frame:true, stay silent, inspect the attached fresh frame, and retry immediately with updated coords (or click_text).";

pub const DEFAULT_SHORTCUTS_MD: &str = "\
Universal: ctrl+l address bar, ctrl+t new tab, ctrl+w close tab, ctrl+r reload, ctrl+f find, ctrl+a/c/v/x/z/s.
Linux: Super+x launcher, alt+left/right browser history, vayu workspace switch <n>.
Windows: win+e Explorer, win+i Settings, win+d Desktop, alt+tab switch app, ctrl+shift+esc Task Manager.
Android: home, back, recents, vol_up/vol_down, play_pause; Android 12+ supports ctrl+l/t/w/f/a/c/v.";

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
        id: "autonomous-loop",
        name: "Autonomous Run-Until-Done",
        description: "Chain obvious multi-step actions continuously until done or stopped.",
        platforms: &[],
        default_enabled: true,
        content: "Infer immediate follow-up steps and chain them without yielding (e.g., \"search rust async\" -> open_app(\"https://google.com\") -> type_text(\"rust async\") -> press_key(\"Return\")). Inspect updated window/frame state after navigation and keep going until the requested end state is visible.",
    },
    BuiltinPackSpec {
        id: "browser-shortcuts",
        name: "Browser Shortcuts",
        description: "Keyboard-first tab, URL, and find navigation.",
        platforms: &[],
        default_enabled: true,
        content: "Inside any browser, focus the URL bar with ctrl+l, open tabs with ctrl+t, close with ctrl+w, reopen with ctrl+shift+t, search page with ctrl+f, switch tabs with ctrl+tab/ctrl+shift+tab.",
    },
    BuiltinPackSpec {
        id: "linux-hypr",
        name: "Linux (Base / Ubuntu / Fedora / Omarchy / GNOME / KDE)",
        description: "Visual nav, 80/20 CLI/media controls, distro/DE deep links, yt-dlp/ffmpeg, Unicode paste.",
        platforms: &["linux"],
        default_enabled: true,
        content: "Universal loop: focus_window/switch_workspace/open_app, launcher (Omarchy Super+x, GNOME Super, KDE Meta/Alt+Space), click_text/zoom_region+click/drag/scroll. Fast paths via run_command: playerctl, wpctl, brightnessctl, upower, nmcli, xdg-open, gnome-control-center/systemsettings, yt-dlp, ffmpeg. Multilingual: NEVER pass non-ASCII to typing tools; use wl-copy (Wayland) or xclip (X11) + Ctrl+V. Vision/OCR on Hyprland (never AT-SPI). Confirm before rm -rf, sudo, payments, or shutdown.",
    },
    BuiltinPackSpec {
        id: "windows-nav",
        name: "Windows Navigation",
        description: "Visual Start/app navigation, URIs, PowerShell, Unicode clipboard, and UIA.",
        platforms: &["windows"],
        default_enabled: true,
        content: "Universal loop: find apps via Start/app search, click_text (UIA), zoom_region + click, drag, and scroll. Fast paths: open_app with ms-settings:* URIs (network-wifi, bluetooth, sound, display, easeofaccess-display, batterysaver, windowsupdate), whatsapp://send?phone=<cc><num>&text=<enc>, or YouTube results?search_query=<enc>; run_command (PowerShell: Get-StartApps, TTS, battery, Wi-Fi). Multilingual: ALWAYS use Set-Clipboard + Ctrl+V (or type_text), never raw SendKeys for Telugu/Hindi/emojis. Confirm before payments, permanent deletes, uninstalls, or passwords.",
    },
    BuiltinPackSpec {
        id: "android-nav",
        name: "Android / Termux",
        description: "Visual Home/drawer navigation, 80/20 Termux API, Intents, Unicode, and safety.",
        platforms: &["android"],
        default_enabled: true,
        content: "Universal loop (primary in any app): press_key(home) -> drag up for app drawer/app center -> find app visually -> click_text (Fast AX), zoom_region + click, drag(y1,x1,y2,x2), and scroll. Fast paths via run_command (bash): termux-* APIs (battery, wifi, volume, contacts, sms, notifications, torch) and am start Intents (WhatsApp wa.me/<cc><num>?text=<enc>, YouTube results?search_query=<enc>, SET_ALARM, SET_TIMER, android.settings.*). Multilingual: NEVER send non-ASCII (Telugu, Hindi, emojis) to `input text`; use URL-encoded deep links or type_text (auto-pastes via termux-clipboard-set + keyevent 279). Always confirm before UPI/payments, sending messages/SMS, deletes, uninstalls, or factory reset.",
    },
];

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
    if clean.is_empty() || clean.len() > 64 || clean == "prompt" || clean == "shortcuts" {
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
    match id {
        "prompt" => Some(base.join("prompt.md")),
        "shortcuts" => Some(base.join("shortcuts.md")),
        _ => None,
    }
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
    match id {
        "prompt" => Some(DEFAULT_PROMPT_MD),
        "shortcuts" => Some(DEFAULT_SHORTCUTS_MD),
        _ => BUILTIN_PACKS.iter().find(|p| p.id == id).map(|p| p.content),
    }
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
    let core = ["prompt", "shortcuts"]
        .into_iter()
        .map(|id| {
            let content = read_or_default(base, id);
            let label = if id == "prompt" { "Core Policy Prompt" } else { "Shortcuts Table" };
            let desc = if id == "prompt" {
                "Front-loaded action-first & run-until-done instructions ({platform}, {w}, {h})."
            } else {
                "Keyboard shortcuts injected across desktop and mobile sessions."
            };
            json!({
                "id": id,
                "name": label,
                "description": desc,
                "chars": content.chars().count(),
                "tokens": approx_tokens(&content),
                "modified": is_modified(base, id),
                "builtin": true,
            })
        })
        .collect::<Vec<_>>();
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
    if matches!(key.as_str(), "prompt" | "shortcuts") {
        let content = read_or_default(base, &key);
        return Ok(json!({
            "id": key,
            "kind": "core",
            "builtin": true,
            "modified": is_modified(base, &key),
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
    let shortcuts = read_or_default(base, "shortcuts");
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
    let wins_block = if win_lines.is_empty() {
        "Open windows: (none detected)".to_string()
    } else {
        format!("Open windows:\n{}", win_lines.join("\n"))
    };
    let mut sections = vec![core.trim().to_string()];
    if !shortcuts.trim().is_empty() {
        sections.push(format!("[SHORTCUTS]\n{}", shortcuts.trim()));
    }
    let mut pack_lines = Vec::new();
    for p in all_packs_at(base) {
        if !p.enabled || !pack_matches_platform(&p, plat) {
            continue;
        }
        let body = read_or_default(base, &p.id);
        let body = body.trim();
        if !body.is_empty() {
            pack_lines.push(format!("## {}\n{body}", p.name));
        }
    }
    if !pack_lines.is_empty() {
        sections.push(format!("[LIVE SKILLS]\n{}", pack_lines.join("\n\n")));
    }
    sections.push(format!("[STATE]\n{wins_block}"));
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
        let base_prompt = assemble_prompt_at(&dir, "linux-hyprland", &[], (1536, 864));
        assert!(base_prompt.contains("[POLICY: SILENT, CALM, PREDICTIVE]"));
        assert!(base_prompt.contains("Linux (Base / Ubuntu / Fedora / Omarchy / GNOME / KDE)"));
        assert!(!base_prompt.contains("Android / Termux"));

        save_entry_at(&dir, "prompt", "Custom policy {platform} {w}x{h}").unwrap();
        toggle_pack_at(&dir, "linux-hypr", false).unwrap();
        create_pack_at(&dir, "my-flow", "My Flow", "Test pack", &["linux".into()], "Always open terminal first.").unwrap();

        let p = assemble_prompt_at(&dir, "linux-hyprland", &[], (1920, 1080));
        assert!(p.contains("Custom policy linux-hyprland 1920x1080"));
        assert!(!p.contains("Linux (Base / Ubuntu / Fedora / Omarchy / GNOME / KDE)"));
        assert!(p.contains("Always open terminal first."));

        assert!(delete_pack_at(&dir, "my-flow").unwrap());
        assert!(!assemble_prompt_at(&dir, "linux-hyprland", &[], (1920, 1080)).contains("Always open terminal first."));

        reset_entry_at(&dir, "prompt").unwrap();
        reset_entry_at(&dir, "linux-hypr").unwrap();
        let restored = assemble_prompt_at(&dir, "linux-hyprland", &[], (1536, 864));
        assert!(restored.contains("[POLICY: SILENT, CALM, PREDICTIVE]"));
        assert!(restored.contains("Linux (Base / Ubuntu / Fedora / Omarchy / GNOME / KDE)"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn platform_filter_scopes_live_packs() {
        let dir = temp_dir("plat");
        let android = assemble_prompt_at(&dir, "android", &[], (1220, 2712));
        assert!(android.contains("Android / Termux"));
        assert!(!android.contains("Windows Navigation"));
        assert!(!android.contains("Linux / Hyprland"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
