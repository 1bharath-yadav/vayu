//! Unified XDG config loader (`~/.config/vayu/config.toml`) with `VAYU_*` env overrides.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WarmMode {
    Warm,
    #[default]
    Lazy,
    Off,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GateConfig {
    pub mode: String,
    pub patterns: Vec<String>,
    pub allow_apps: Vec<String>,
    pub deny_apps: Vec<String>,
    pub deny_titles: Vec<String>,
    pub deny_titles_browser: Vec<String>,
    pub strict_exit: bool,
    pub prompt_timeout_sec: u64,
}

impl Default for GateConfig {
    fn default() -> Self {
        Self {
            mode: "smart".into(),
            patterns: vec![
                "delete", "remove", "send", "submit", "publish", "purchase", "sudo", "rm -rf",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            allow_apps: Vec::new(),
            deny_apps: vec!["1password", "bitwarden", "keepassxc", "pinentry"]
                .into_iter()
                .map(String::from)
                .collect(),
            deny_titles: vec!["pinentry", "unlock keyring", "polkit", "password"]
                .into_iter()
                .map(String::from)
                .collect(),
            deny_titles_browser: vec!["sign in", "log in", "two-factor", "checkout", "bank"]
                .into_iter()
                .map(String::from)
                .collect(),
            strict_exit: false,
            prompt_timeout_sec: 30,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExecutionConfig {
    pub action_speed: String,
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            action_speed: "fast".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ObserveConfig {
    pub full_screen: bool,
}

impl Default for ObserveConfig {
    fn default() -> Self {
        Self { full_screen: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WarmConfig {
    pub omp: WarmMode,
    pub codex: WarmMode,
    pub opencode: WarmMode,
    pub claude: WarmMode,
    pub ptts: WarmMode,
    pub perception: WarmMode,
}

impl Default for WarmConfig {
    fn default() -> Self {
        Self {
            omp: WarmMode::Warm,
            codex: WarmMode::Lazy,
            opencode: WarmMode::Off,
            claude: WarmMode::Off,
            ptts: WarmMode::Lazy,
            perception: WarmMode::Warm,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SwarmConfig {
    pub backend: String,
    pub default_agent: String,
    pub worktree_tool: String,
    pub max_workers: usize,
    pub stall_sec: u64,
}

impl Default for SwarmConfig {
    fn default() -> Self {
        Self {
            backend: "herdr".into(),
            default_agent: "omp".into(),
            worktree_tool: "auto".into(),
            max_workers: 3,
            stall_sec: 300,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceConfig {
    pub stt_provider: String,
    pub stt_language: String,
    pub default_backend: String,
    pub fallback_backend: String,
    pub earcon: bool,
    pub vad_start_prob: f32,
    pub vad_end_prob: f32,
    pub sarvam_stt_model: String,
    pub sarvam_stt_mode: String,
    pub sarvam_stt_language_code: String,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        Self {
            stt_provider: "hex".into(),
            stt_language: "auto".into(),
            default_backend: "omp".into(),
            fallback_backend: "omp".into(),
            earcon: false,
            vad_start_prob: 0.62,
            vad_end_prob: 0.35,
            sarvam_stt_model: "saaras:v4".into(),
            sarvam_stt_mode: "codemix".into(),
            sarvam_stt_language_code: "unknown".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct TtsConfig {
    pub provider: String,
    pub host: String,
    pub port: u16,
    pub voice: String,
    pub sarvam_model: String,
    pub sarvam_language_code: String,
    pub sarvam_speaker: String,
}

impl Default for TtsConfig {
    fn default() -> Self {
        Self {
            provider: "phonon".into(),
            host: "127.0.0.1".into(),
            port: 8880,
            voice: "default".into(),
            sarvam_model: "bulbul:v4-flash".into(),
            sarvam_language_code: "te-IN".into(),
            sarvam_speaker: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonConfig {
    pub tcp_bind: String,
    pub auth_token: String,
    pub lease_ttl_sec: u64,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            tcp_bind: String::new(),
            auth_token: String::new(),
            lease_ttl_sec: 900,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AppRule {
    pub action_speed: Option<String>,
    pub instructions: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub gate: GateConfig,
    pub execution: ExecutionConfig,
    pub observe: ObserveConfig,
    pub warm: WarmConfig,
    pub swarm: SwarmConfig,
    pub voice: VoiceConfig,
    pub tts: TtsConfig,
    pub daemon: DaemonConfig,
    pub apps: BTreeMap<String, AppRule>,
}

impl Config {
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("vayu").join("config.toml")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::default_path())
    }

    pub fn load_from(path: &Path) -> Self {
        let mut cfg = std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| toml::from_str::<Config>(&raw).ok())
            .unwrap_or_default();
        cfg.apply_env();
        cfg
    }

    fn apply_env(&mut self) {
        if let Ok(v) = std::env::var("VAYU_SWARM_BACKEND") {
            self.swarm.backend = v;
        }
        if let Ok(v) = std::env::var("VAYU_SWARM_AGENT") {
            self.swarm.default_agent = v;
        }
        if let Ok(v) = std::env::var("VAYU_SWARM_MAX_WORKERS")
            && let Ok(n) = v.parse::<usize>()
        {
            self.swarm.max_workers = n.max(1);
        }
        if let Ok(v) = std::env::var("VAYU_STT_PROVIDER") {
            self.voice.stt_provider = v;
        }
        if let Ok(v) = std::env::var("VAYU_TTS_PROVIDER") {
            self.tts.provider = v;
        }
        if let Ok(v) = std::env::var("VAYU_ACTION_SPEED") {
            self.execution.action_speed = v;
        }
        if let Ok(v) = std::env::var("VAYU_DAEMON_TCP") {
            self.daemon.tcp_bind = v;
        }
        if let Ok(v) = std::env::var("VAYU_DAEMON_TOKEN") {
            self.daemon.auth_token = v;
        }
    }
}

pub fn state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("vayu")
}

pub fn runtime_socket_path() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("vayu.sock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_toml_parse() {
        let parsed: Config = toml::from_str(
            r#"
[swarm]
backend = "tmux"
max_workers = 5
[warm]
codex = "warm"
"#,
        )
        .unwrap();
        assert_eq!(parsed.swarm.backend, "tmux");
        assert_eq!(parsed.swarm.max_workers, 5);
        assert_eq!(parsed.warm.codex, WarmMode::Warm);
        assert_eq!(parsed.warm.omp, WarmMode::Warm);
        assert_eq!(parsed.tts.port, 8880);
    }
}
