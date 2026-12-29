//! Shared UI models, JSON parsers, and local desktop preferences.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::swarm_view::WorkerNode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveTab {
    Chat,
    Projects,
    Plugins,
    Artifacts,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ComposerPopover {
    #[default]
    None,
    AddMenu,
    Project,
    Model,
    ModelList,
    Effort,
    Permission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsSubTab {
    Home,
    Appearance,
    Shortcuts,
    Voice,
    Live,
    ApiKeys,
    Agents,
    Swarm,
    Device,
    Safety,
    Setup,
    Readiness,
    About,
}

impl SettingsSubTab {
    /// Static keyword index so Settings search jumps directly to the matching pane
    /// (e.g., typing `"grid"` opens Live Providers, `"denoise"` opens Voice & Audio).
    pub fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Home => &[],
            Self::Appearance => &["theme", "dark", "light", "black", "white", "system", "hud", "overlay", "tray", "appearance"],
            Self::Shortcuts => &["hotkey", "shortcut", "keybind", "quick entry", "dictation", "keyboard"],
            Self::Voice => &["voice", "audio", "mic", "stt", "tts", "vad", "denoise", "sherpa", "ollama", "sarvam", "neutts", "language"],
            Self::Live => &["live", "gemini", "ollama", "openai", "realtime", "gpt", "duplex", "grid", "coordinate", "thinking", "jpeg", "frame", "ttl", "stream"],
            Self::ApiKeys => &["api", "key", "secret", "gemini", "openai", "sarvam", "token", "env"],
            Self::Agents => &["agent", "agents", "codex", "claude", "opencode", "omp", "agy", "model", "cli", "flags", "dot", "dots", "memory", "route", "grace", "swarm", "firstmate", "worker", "capacity", "dispatch", "crew", "branch", "worktree"],
            Self::Swarm => &["swarm", "firstmate", "worker", "capacity", "dispatch", "crew", "branch"],
            Self::Device => &["device", "daemon", "endpoint", "socket", "token", "output", "folder", "storage", "cleanup"],
            Self::Safety => &["safety", "gate", "confirm", "strict", "smart", "speed", "warm", "observe", "fullscreen"],
            Self::Setup => &["setup", "models", "catalog", "install", "runtime", "download", "weights"],
            Self::Readiness => &["readiness", "permissions", "doctor", "health", "grim", "ydotool", "wtype", "tesseract", "pipewire"],
            Self::About => &["about", "version", "diagnostics", "export", "config", "autostart", "startup", "systemd"],
        }
    }

    pub fn matches_query(self, label: &str, q: &str) -> bool {
        let needle = q.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        label.to_ascii_lowercase().contains(&needle)
            || self.keywords().iter().any(|k| k.contains(&needle))
    }
}

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub from_user: bool,
    /// Optional sender label shown in subagent chats (e.g. `firstmate`, peer ID, or worker ID).
    pub sender: String,
    pub text: String,
    pub meta: String,
    /// Non-zero when streaming/finalized from `HudEvent::LiveTranscript` so barge-in overlaps
    /// update the matching turn bubble instead of colliding.
    pub turn_id: u64,
    pub attachments: Vec<AttachmentRef>,
    pub tools: Vec<(String, String, String)>,
    pub thought: String,
    pub duration_ms: u64,
    pub out_tokens: u64,
}

#[derive(Debug, Clone, Default)]
pub struct SessionItem {
    pub id: String,
    pub title: String,
    pub pinned: bool,
    pub has_memory: bool,
    pub turns: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AttachmentRef {
    pub name: String,
    pub path: String,
    #[serde(default)]
    pub mime: String,
    #[serde(default)]
    pub bytes: u64,
}

impl AttachmentRef {
    pub fn ext_badge(&self) -> String {
        let ext = std::path::Path::new(&self.name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_uppercase();
        match ext.as_str() {
            "" => "FILE".into(),
            "IPYNB" => "NB".into(),
            "MARKDOWN" => "MD".into(),
            "JPEG" => "JPG".into(),
            other => other.chars().take(4).collect(),
        }
    }

    pub fn display_subtitle(&self) -> String {
        let ext = std::path::Path::new(&self.name)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let is_text = matches!(
            ext.as_str(),
            "txt" | "md" | "rs" | "kt" | "py" | "js" | "ts" | "tsx" | "json" | "toml"
                | "yaml" | "yml" | "ipynb" | "sh" | "csv" | "html" | "css" | "sql"
        );
        if is_text && self.bytes <= 2 * 1024 * 1024
            && let Ok(content) = std::fs::read_to_string(&self.path)
        {
            let lines = content.lines().count().max(1);
            return format!("{} lines", format_commas(lines));
        }
        if self.bytes >= 1024 * 1024 {
            format!("{:.1} MB", self.bytes as f64 / (1024.0 * 1024.0))
        } else {
            format!("{} KB", (self.bytes / 1024).max(1))
        }
    }
}

fn format_commas(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 { out.push(','); }
        out.push(ch);
    }
    out.chars().rev().collect()
}

#[derive(Debug, Clone, Default)]
pub struct CatalogRuntime {
    pub id: String,
    pub group: String,
    pub title: String,
    pub badge: String,
    pub size: String,
    pub kind: String,
    pub installed: bool,
    pub auth_supported: bool,
    pub logged_in: bool,
    pub recommended: bool,
    pub install_cmd: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CatalogModel {
    pub id: String,
    pub runtime: String,
    pub kind: String,
    pub label: String,
    pub size: String,
    pub installed: bool,
    pub recommended: bool,
    pub install_cmd: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct CatalogData {
    pub platform: String,
    pub models_dir: String,
    pub runtimes: Vec<CatalogRuntime>,
    pub models: Vec<CatalogModel>,
}

#[derive(Debug, Clone, Default)]
pub struct ProjectItem {
    pub id: String,
    pub name: String,
    pub cwd: String,
    pub instructions: String,
    pub default_agent: String,
    pub session_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct SkillItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub tier: String,
    pub source: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ArtifactItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub source: String,
    pub has_html: bool,
    pub http_url: String,
    pub install_hint: String,
    pub bin_status: BTreeMap<String, bool>,
    pub saved_presets: Vec<Value>,
    pub manifest: Value,
}

impl ArtifactItem {
    pub fn concepts(&self) -> Vec<Value> {
        self.manifest
            .get("concepts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    pub fn actions(&self) -> Vec<Value> {
        self.manifest
            .get("actions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    pub fn fields(&self) -> Vec<Value> {
        self.manifest
            .get("fields")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    pub fn has_list_formats(&self) -> bool {
        self.actions().iter().any(|a| a.get("id").and_then(Value::as_str) == Some("list-formats"))
    }
}

#[derive(Debug, Clone, Default)]
pub struct JobItem {
    pub id: String,
    pub artifact_id: String,
    pub action_id: String,
    pub label: String,
    pub status: String,
    pub status_line: String,
    pub outputs: Vec<String>,
    pub logs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPrefs {
    pub endpoint: String,
    pub token: String,
    pub default_agent: String,
    pub output_dir: String,
    pub stt_provider: String,
    pub stt_model: String,
    pub stt_artifact_id: String,
    pub stt_concept_id: String,
    pub tts_provider: String,
    pub tts_model: String,
    pub tts_voice: String,
    pub tts_artifact_id: String,
    pub tts_concept_id: String,
    pub vad_provider: String,
    pub vad_artifact_id: String,
    pub vad_concept_id: String,
    pub voice_lang: String,
    pub sarvam_key: String,
    pub theme: String,
    pub palette_id: String,
    pub onboarded: bool,
    pub ambient_sounds: bool,
    pub close_to_tray: bool,
    pub quick_entry_shortcut: String,
    pub dictation_shortcut: String,
    pub hud_x: Option<f32>,
    pub hud_y: Option<f32>,
}

impl Default for UiPrefs {
    fn default() -> Self {
        let dl = default_output_dir();
        Self {
            endpoint: "127.0.0.1:7878".into(),
            token: String::new(),
            default_agent: "codex".into(),
            output_dir: dl,
            stt_provider: "sherpa-onnx".into(),
            stt_model: String::new(),
            stt_artifact_id: "sherpa-onnx-studio".into(),
            stt_concept_id: "parakeet-stt".into(),
            tts_provider: "sherpa-onnx".into(),
            tts_model: String::new(),
            tts_voice: String::new(),
            tts_artifact_id: "sherpa-onnx-studio".into(),
            tts_concept_id: "kokoro-tts".into(),
            vad_provider: "silero-vad-v5".into(),
            vad_artifact_id: "sherpa-onnx-studio".into(),
            vad_concept_id: "silero-vad".into(),
            voice_lang: "auto".into(),
            sarvam_key: String::new(),
            theme: "system".into(),
            palette_id: "vayu".into(),
            onboarded: false,
            ambient_sounds: true,
            close_to_tray: true,
            quick_entry_shortcut: "Super+Alt+V".into(),
            dictation_shortcut: "Super+Alt+Space".into(),
            hud_x: None,
            hud_y: None,
        }
    }
}

pub fn config_dir() -> PathBuf {
    #[cfg(target_os = "android")]
    if let Some(dir) = crate::android_jni::files_dir() {
        return dir;
    }
    std::env::var_os("XDG_CONFIG_HOME")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let h = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
            h.join(".config")
        })
}

pub fn default_output_dir() -> String {
    #[cfg(target_os = "android")]
    if let Some(dir) = crate::android_jni::files_dir() {
        return dir.join("Vayu").to_string_lossy().into_owned();
    }
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Downloads").join("Vayu").to_string_lossy().into_owned()
}

pub fn prefs_path() -> PathBuf {
    config_dir().join("vayu").join("ui.json")
}

impl UiPrefs {
    pub fn load() -> Self {
        let p = prefs_path();
        let mut prefs: Self = std::fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // Migrate removed `openai-http` engine back to primary local `sherpa-onnx`.
        if prefs.stt_provider == "openai-http" {
            prefs.stt_provider = "sherpa-onnx".into();
        }
        if prefs.tts_provider == "openai-http" {
            prefs.tts_provider = "sherpa-onnx".into();
        }
        prefs
    }

    pub fn save(&self) {
        let p = prefs_path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(raw) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, raw);
        }
    }
}

pub fn parse_sessions(v: &Value) -> Vec<SessionItem> {
    v.get("sessions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|o| SessionItem {
                    id: o.get("id").and_then(Value::as_str).unwrap_or("").into(),
                    title: o.get("title").and_then(Value::as_str).unwrap_or("Untitled").into(),
                    pinned: o.get("pinned").and_then(Value::as_bool).unwrap_or(false),
                    has_memory: o.get("has_memory").and_then(Value::as_bool).unwrap_or(false),
                    turns: o.get("turns").and_then(Value::as_u64).unwrap_or(0) as usize,
                })
                .filter(|s| !s.id.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_projects(v: &Value) -> Vec<ProjectItem> {
    v.get("projects")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|o| ProjectItem {
                    id: o.get("id").and_then(Value::as_str).unwrap_or("").into(),
                    name: o.get("name").and_then(Value::as_str).unwrap_or("Project").into(),
                    cwd: o.get("cwd").and_then(Value::as_str).unwrap_or("").into(),
                    instructions: o.get("instructions").and_then(Value::as_str).unwrap_or("").into(),
                    default_agent: o.get("default_agent").and_then(Value::as_str).unwrap_or("").into(),
                    session_count: o.get("session_count").and_then(Value::as_u64).unwrap_or(0) as usize,
                })
                .filter(|p| !p.id.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_skills(v: &Value) -> Vec<SkillItem> {
    v.get("skills")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|o| SkillItem {
                    id: o.get("id").and_then(Value::as_str).unwrap_or("").into(),
                    name: o.get("name").and_then(Value::as_str).unwrap_or("").into(),
                    description: o.get("description").and_then(Value::as_str).unwrap_or("").into(),
                    tier: o.get("tier").and_then(Value::as_str).unwrap_or("on_demand").into(),
                    source: o.get("source").and_then(Value::as_str).unwrap_or("local").into(),
                    enabled: o.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                })
                .filter(|s| !s.id.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_artifacts(v: &Value) -> Vec<ArtifactItem> {
    v.get("artifacts")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|o| {
                    let m = o.get("manifest")?.clone();
                    let req = m.get("requires").cloned().unwrap_or(Value::Null);
                    let id = m.get("id").and_then(Value::as_str)?.to_string();
                    let bins = o
                        .get("bin_status")
                        .and_then(Value::as_object)
                        .map(|bm| bm.iter().map(|(k, b)| (k.clone(), b.as_bool().unwrap_or(false))).collect())
                        .unwrap_or_default();
                    let saved = o.get("saved_presets").and_then(Value::as_array).cloned().unwrap_or_default();
                    Some(ArtifactItem {
                        name: m.get("name").and_then(Value::as_str).unwrap_or(&id).into(),
                        description: m.get("description").and_then(Value::as_str).unwrap_or("").into(),
                        category: m.get("category").and_then(Value::as_str).unwrap_or("Utility").into(),
                        source: m.get("source").and_then(Value::as_str).unwrap_or("local").into(),
                        has_html: m.get("has_html").and_then(Value::as_bool).unwrap_or(false),
                        http_url: o.get("http_url").and_then(Value::as_str).unwrap_or("").into(),
                        install_hint: req.get("install_hint").and_then(Value::as_str).unwrap_or("").into(),
                        bin_status: bins,
                        saved_presets: saved,
                        id,
                        manifest: m,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_job(o: &Value) -> JobItem {
    let logs = o
        .get("logs")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    let single = o.get("output_path").and_then(Value::as_str).unwrap_or("").to_string();
    let outputs = o
        .get("outputs")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| if single.is_empty() { Vec::new() } else { vec![single.clone()] });
    JobItem {
        id: o.get("id").and_then(Value::as_str).unwrap_or("").into(),
        artifact_id: o.get("artifact_id").and_then(Value::as_str).unwrap_or("").into(),
        action_id: o.get("action_id").and_then(Value::as_str).unwrap_or("").into(),
        label: o.get("label").and_then(Value::as_str).unwrap_or("Job").into(),
        status: o.get("status").and_then(Value::as_str).unwrap_or("running").into(),
        status_line: o.get("status_line").and_then(Value::as_str).unwrap_or("").into(),
        outputs,
        logs,
    }
}

pub fn parse_catalog(v: &Value) -> CatalogData {
    let runtimes = v
        .get("runtimes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|o| CatalogRuntime {
                    id: o.get("id").and_then(Value::as_str).unwrap_or("").into(),
                    group: o.get("group").and_then(Value::as_str).unwrap_or("Inferences").into(),
                    title: o.get("title").and_then(Value::as_str).unwrap_or("").into(),
                    badge: o.get("badge").and_then(Value::as_str).unwrap_or("").into(),
                    size: o.get("size").and_then(Value::as_str).unwrap_or("").into(),
                    kind: o.get("kind").and_then(Value::as_str).unwrap_or("").into(),
                    installed: o.get("installed").and_then(Value::as_bool).unwrap_or(false),
                    auth_supported: o.get("auth_supported").and_then(Value::as_bool).unwrap_or(false),
                    logged_in: o.get("logged_in").and_then(Value::as_bool).unwrap_or(false),
                    recommended: o.get("recommended").and_then(Value::as_bool).unwrap_or(false),
                    install_cmd: o.get("install_cmd").and_then(Value::as_str).map(String::from),
                })
                .filter(|r| !r.id.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let models = v
        .get("models")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|o| CatalogModel {
                    id: o.get("id").and_then(Value::as_str).unwrap_or("").into(),
                    runtime: o.get("runtime").and_then(Value::as_str).unwrap_or("").into(),
                    kind: o.get("kind").and_then(Value::as_str).unwrap_or("").into(),
                    label: o.get("label").and_then(Value::as_str).unwrap_or("").into(),
                    size: o.get("size").and_then(Value::as_str).unwrap_or("").into(),
                    installed: o.get("installed").and_then(Value::as_bool).unwrap_or(false),
                    recommended: o.get("recommended").and_then(Value::as_bool).unwrap_or(false),
                    install_cmd: o.get("install_cmd").and_then(Value::as_str).map(String::from),
                })
                .filter(|m| !m.id.is_empty())
                .collect()
        })
        .unwrap_or_default();

    CatalogData {
        platform: v.get("platform").and_then(Value::as_str).unwrap_or(std::env::consts::OS).into(),
        models_dir: v.get("models_dir").and_then(Value::as_str).unwrap_or("").into(),
        runtimes,
        models,
    }
}

pub fn parse_workers(v: &Value) -> Vec<WorkerNode> {
    v.get("workers")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|o| serde_json::from_value(o.clone()).ok()).collect())
        .unwrap_or_default()
}
