//! Unified XDG config loader (`~/.config/vayu/config.toml`) with full `omarchy-automation`
//! schema parity and `VAYU_*` env overrides.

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

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DispatchProfile {
    pub agent: String,
    pub model: String,
    pub effort: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DispatchRule {
    pub when: String,
    pub agent: String,
    pub model: String,
    pub effort: String,
    pub why: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SwarmConfig {
    pub backend: String,
    pub default_agent: String,
    pub worktree_tool: String,
    pub role: String,
    pub default_delivery_mode: String,
    pub default_yolo: bool,
    pub branch_prefix: String,
    pub calm: bool,
    pub calm_ship: String,
    pub supervision_model: String,
    pub supervision_effort: String,
    pub fast_wake: bool,
    pub wait_no_turns: bool,
    pub orphan_terminal_alarms: bool,
    pub progress_sweep_sec: u64,
    pub max_workers: usize,
    pub min_avail_gb: u64,
    pub min_disk_gb: u64,
    pub stall_sec: u64,
    pub startup_memory_budget: u64,
    pub project_capacity: BTreeMap<String, usize>,
    pub preferred_provider: String,
    pub shared_quota: bool,
    pub dispatch_rules: Vec<DispatchRule>,
    pub default_profiles: Vec<DispatchProfile>,
}

impl SwarmConfig {
    pub fn validate(&self) -> Result<(), String> {
        let role = self.role.trim().to_ascii_lowercase();
        if !matches!(role.as_str(), "solo" | "captain" | "firstmate" | "") {
            return Err(format!("invalid swarm.role '{role}' (use: solo, captain, firstmate)"));
        }
        let backend = self.backend.trim().to_ascii_lowercase();
        if !matches!(backend.as_str(), "auto" | "herdr" | "tmux" | "") {
            return Err(format!("invalid swarm.backend '{backend}' (use: auto, herdr, tmux)"));
        }
        let wt = self.worktree_tool.trim().to_ascii_lowercase();
        if !matches!(wt.as_str(), "auto" | "git" | "treehouse" | "") {
            return Err(format!("invalid swarm.worktree_tool '{wt}' (use: auto, git, treehouse)"));
        }
        let mode = self.default_delivery_mode.trim();
        if !matches!(mode, "direct-PR" | "local-only" | "no-mistakes" | "") {
            return Err(format!(
                "invalid swarm.default_delivery_mode '{mode}' (use: direct-PR, local-only, no-mistakes)"
            ));
        }
        let ship = self.calm_ship.trim().to_ascii_lowercase();
        if !matches!(ship.as_str(), "boat" | "spaceship" | "") {
            return Err(format!("invalid swarm.calm_ship '{ship}' (use: boat, spaceship)"));
        }
        Ok(())
    }
}

impl Default for SwarmConfig {
    fn default() -> Self {
        Self {
            backend: "auto".into(),
            default_agent: "omp".into(),
            worktree_tool: "auto".into(),
            role: "firstmate".into(),
            default_delivery_mode: "direct-PR".into(),
            default_yolo: false,
            branch_prefix: "fm/".into(),
            calm: false,
            calm_ship: "boat".into(),
            supervision_model: String::new(),
            supervision_effort: String::new(),
            fast_wake: true,
            wait_no_turns: true,
            orphan_terminal_alarms: true,
            progress_sweep_sec: 120,
            max_workers: 3,
            min_avail_gb: 2,
            min_disk_gb: 10,
            stall_sec: 300,
            startup_memory_budget: 7500,
            project_capacity: BTreeMap::new(),
            preferred_provider: String::new(),
            shared_quota: false,
            dispatch_rules: Vec::new(),
            default_profiles: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LeaseConfig {
    pub ttl_sec: u64,
    pub min_mem_mb: u64,
}

impl Default for LeaseConfig {
    fn default() -> Self {
        Self {
            ttl_sec: 900,
            min_mem_mb: 2048,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HudConfig {
    pub emblem_size: u32,
}

impl Default for HudConfig {
    fn default() -> Self {
        Self { emblem_size: 56 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamConfig {
    pub enabled: bool,
    pub fps: f32,
    pub max_keyframes: usize,
    pub ttl_sec: u64,
    pub max_memory_mb: u64,
    pub post_turn_tail_sec: u64,
    pub history_scale: String,
    pub history_format: String,
    pub history_quality: u8,
    pub strip_grid: String,
    pub min_diff_tiles: usize,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            fps: 2.0,
            max_keyframes: 60,
            ttl_sec: 30,
            max_memory_mb: 16,
            post_turn_tail_sec: 8,
            history_scale: "960x540".into(),
            history_format: "jpeg".into(),
            history_quality: 78,
            strip_grid: "2x2".into(),
            min_diff_tiles: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceConfig {
    pub default_backend: String,
    pub fallback_backend: String,
    pub model: String,
    pub tools: String,
    pub sandbox: String,
    pub auto_approve: bool,
    pub duplex: bool,
    pub earcon: bool,
    pub audio_profile: String,
    pub vad: String,
    pub vad_start_prob: f32,
    pub vad_end_prob: f32,
    pub stt_provider: String,
    pub stt_language: String,
    pub transcript_wait_sec: f32,
    pub sarvam_stt_model: String,
    pub sarvam_stt_mode: String,
    pub sarvam_stt_language_code: String,
}

impl Default for VoiceConfig {
    fn default() -> Self {
        let def = if cfg!(target_os = "android") { "codex" } else { "omp" };
        Self {
            default_backend: def.into(),
            fallback_backend: def.into(),
            model: String::new(),
            tools: "bash".into(),
            sandbox: "false".into(),
            auto_approve: false,
            duplex: true,
            earcon: false,
            audio_profile: String::new(),
            vad: "auto".into(),
            vad_start_prob: 0.62,
            vad_end_prob: 0.35,
            stt_provider: "sherpa-onnx".into(),
            stt_language: "auto".into(),
            transcript_wait_sec: 3.0,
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
            provider: "sherpa-onnx".into(),
            host: "127.0.0.1".into(),
            port: 8880,
            voice: "default".into(),
            sarvam_model: "bulbul:v4-flash".into(),
            sarvam_language_code: "te-IN".into(),
            sarvam_speaker: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OmpAgentConfig {
    pub model: String,
    pub thinking: String,
    pub profile: String,
    pub service_tier: String,
    pub tools: String,
    pub approval_mode: String,
    pub auto_approve: bool,
    pub no_context_files: bool,
    pub no_rules: bool,
    pub no_skills: bool,
    pub no_judge: bool,
    pub no_spotlight: bool,
    pub print_thoughts: bool,
    pub no_session: bool,
    pub max_time: String,
    pub max_cost: String,
    pub session_dir: String,
    pub add_dirs: Vec<String>,
    pub extra_args: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CodexAgentConfig {
    pub model: String,
    pub effort: String,
    pub service_tier: String,
    pub approval_policy: String,
    pub sandbox: String,
    pub web_search: String,
    pub reasoning_summary: String,
    pub verbosity: String,
    pub profile: String,
    pub approve_for_me: bool,
    pub bypass_approvals_and_sandbox: bool,
    pub no_read_memories: bool,
    pub no_subagents: bool,
    pub oss: bool,
    pub local_provider: String,
    pub ephemeral: bool,
    pub extra_args: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OpencodeAgentConfig {
    pub model: String,
    pub effort: String,
    pub mode: String,
    pub agent: String,
    pub auto_approve: bool,
    pub thinking: bool,
    pub format: String,
    pub archived: bool,
    pub standalone: bool,
    pub worktree: bool,
    pub cwd: String,
    pub log_level: String,
    pub extra_args: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClaudeAgentConfig {
    pub model: String,
    pub fallback_model: String,
    pub effort: String,
    pub bare: bool,
    pub permission_mode: String,
    pub dangerously_skip_permissions: bool,
    pub disable_slash_commands: bool,
    pub no_session_persistence: bool,
    pub max_budget_usd: String,
    pub append_system_prompt: String,
    pub tools: String,
    pub allowed_tools: Vec<String>,
    pub disallowed_tools: Vec<String>,
    pub add_dirs: Vec<String>,
    pub persist_sessions: bool,
    pub extra_args: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgyAgentConfig {
    pub model: String,
    pub effort: String,
    pub mode: String,
    pub dangerously_skip_permissions: bool,
    pub sandbox: bool,
    pub output_format: String,
    pub print_timeout: String,
    pub disable_slash_commands: bool,
    pub no_server: bool,
    pub project: String,
    pub agent: String,
    pub add_dirs: Vec<String>,
    pub extra_args: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentsConfig {
    pub omp: OmpAgentConfig,
    pub codex: CodexAgentConfig,
    pub opencode: OpencodeAgentConfig,
    pub claude: ClaudeAgentConfig,
    pub agy: AgyAgentConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DaemonConfig {
    pub tcp_bind: String,
    pub auth_token: String,
    pub lease_ttl_sec: u64,
    pub allow_tcp_prompt: bool,
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            tcp_bind: String::new(),
            auth_token: String::new(),
            lease_ttl_sec: 900,
            allow_tcp_prompt: false,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LiveConfig {
    pub enabled: bool,
    pub provider: String,
    pub model: String,
    pub thinking_level: String,
    pub max_frame_edge: u32,
    pub jpeg_quality: u8,
    pub default_ttl_ms: u64,
    pub post_action_delay_ms: u64,
    pub proactive_video: bool,
    #[serde(default = "default_true")]
    pub coordinate_grid: bool,
    pub duplex_mode: String,
}

impl Default for LiveConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: "gemini".into(),
            model: "gemini-4-live".into(),
            thinking_level: "minimal".into(),
            max_frame_edge: 1024,
            jpeg_quality: 75,
            default_ttl_ms: crate::protocol::DEFAULT_OVERLAY_TTL_MS,
            post_action_delay_ms: 200,
            proactive_video: false,
            coordinate_grid: true,
            duplex_mode: "half_duplex".into(),
        }
    }
}

/// Path to Vayu's `0600` secrets env file (`~/.config/vayu/env`), separate from `config.toml`.
pub fn env_file_path() -> PathBuf {
    Config::default_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("env")
}

fn strip_env_quotes(raw: &str) -> &str {
    let t = raw.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

pub fn read_env_file_key_at(path: &Path, name: &str) -> Option<String> {
    let raw = std::fs::read_to_string(path).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        let Some((k, v)) = body.split_once('=') else {
            continue;
        };
        if k.trim() == name {
            let val = strip_env_quotes(v);
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

pub fn set_env_file_key_at(path: &Path, name: &str, value: Option<&str>) -> std::io::Result<()> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid env var name"));
    }
    let clean_val = match value.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) if v.contains('\n') || v.contains('\r') => {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "env value cannot contain newlines"));
        }
        Some(v) => Some(v),
        None => None,
    };
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    let mut replaced = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        if let Some((k, _)) = body.split_once('=')
            && k.trim() == name
        {
            if let Some(v) = clean_val
                && !replaced
            {
                lines.push(format!("{name}={v}"));
                replaced = true;
            }
            continue;
        }
        lines.push(line.to_string());
    }
    if let Some(v) = clean_val
        && !replaced
    {
        lines.push(format!("{name}={v}"));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    };
    let tmp = path.with_extension("env.tmp");
    std::fs::write(&tmp, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Resolve an API key from process env first, then `~/.config/vayu/env` (`0600`).
pub fn resolve_api_key(names: &[&str]) -> Option<(String, &'static str)> {
    for &name in names {
        if let Ok(v) = std::env::var(name) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some((trimmed.to_string(), "env"));
            }
        }
    }
    let path = env_file_path();
    for &name in names {
        if let Some(v) = read_env_file_key_at(&path, name) {
            return Some((v, "env_file"));
        }
    }
    None
}

/// Return `"env"`, `"env_file"`, or `"unset"` without ever exposing the key value.
pub fn api_key_status(name: &str) -> &'static str {
    if std::env::var(name).is_ok_and(|v| !v.trim().is_empty()) {
        "env"
    } else if read_env_file_key_at(&env_file_path(), name).is_some() {
        "env_file"
    } else {
        "unset"
    }
}

/// Resolve the live WebSocket API key from process env or `0600` `~/.config/vayu/env` (never `config.toml` or logs).
pub fn resolve_live_api_key() -> Option<String> {
    resolve_api_key(&["VAYU_LIVE_API_KEY", "GEMINI_API_KEY"]).map(|(v, _)| v)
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
    pub lease: LeaseConfig,
    pub hud: HudConfig,
    pub stream: StreamConfig,
    pub voice: VoiceConfig,
    pub tts: TtsConfig,
    pub live: LiveConfig,
    pub agents: AgentsConfig,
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

    pub fn to_toml_string(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        self.save_to(&Self::default_path())
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, body)?;
        std::fs::rename(&tmp, path)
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
        if let Ok(v) = std::env::var("VAYU_TRANSCRIPT_WAIT_SEC")
            && let Ok(n) = v.parse::<f32>()
        {
            self.voice.transcript_wait_sec = n.clamp(0.0, 15.0);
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
        if let Ok(v) = std::env::var("VAYU_ALLOW_TCP_PROMPT") {
            self.daemon.allow_tcp_prompt = matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
        }
        if let Ok(v) = std::env::var("VAYU_LIVE_ENABLED") {
            self.live.enabled = matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
        }
        if let Ok(v) = std::env::var("VAYU_LIVE_PROVIDER") {
            self.live.provider = v;
        }
        if let Ok(v) = std::env::var("VAYU_LIVE_MODEL") {
            self.live.model = v;
        }
        if let Ok(v) = std::env::var("VAYU_LIVE_PROACTIVE_VIDEO") {
            self.live.proactive_video = matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on");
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

pub fn runtime_dir_from(
    xdg_runtime: Option<std::ffi::OsString>,
    tmpdir: Option<std::ffi::OsString>,
    prefix: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> PathBuf {
    for val in [xdg_runtime, tmpdir].into_iter().flatten() {
        let p = PathBuf::from(val);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    if let Some(pref) = prefix {
        let p = PathBuf::from(pref).join("tmp");
        if !p.as_os_str().is_empty() && p.is_dir() {
            return p;
        }
    }
    if let Some(h) = home {
        let p = PathBuf::from(h).join(".local/state/vayu");
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    std::env::temp_dir()
}

pub fn runtime_dir() -> PathBuf {
    runtime_dir_from(
        std::env::var_os("XDG_RUNTIME_DIR"),
        std::env::var_os("TMPDIR"),
        std::env::var_os("PREFIX"),
        std::env::var_os("HOME"),
    )
}

pub fn writable_temp_dir() -> PathBuf {
    let dir = runtime_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn runtime_socket_path() -> PathBuf {
    runtime_dir().join("vayu.sock")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_oa_compatible_config() {
        let raw = r#"
[voice]
default_backend = "omp"
duplex = true
vad = "auto"
stt_provider = "sherpa-onnx"
stt_language = "auto"

[tts]
provider = "sarvam"
sarvam_model = "bulbul:v4-flash"
sarvam_language_code = "te-IN"

[warm]
omp = "warm"
codex = "lazy"

[agents.claude]
effort = "low"
bare = true

[lease]
ttl_sec = 900
min_mem_mb = 2048

[hud]
emblem_size = 56

[stream]
enabled = true
fps = 2.0
max_keyframes = 60
"#;
        let cfg: Config = toml::from_str(raw).unwrap();
        assert_eq!(cfg.voice.duplex, true);
        assert_eq!(cfg.tts.provider, "sarvam");
        assert_eq!(cfg.warm.omp, WarmMode::Warm);
        assert_eq!(cfg.agents.claude.effort, "low");
        assert_eq!(cfg.lease.min_mem_mb, 2048);
        assert_eq!(cfg.hud.emblem_size, 56);
        assert_eq!(cfg.stream.fps, 2.0);
    }

    #[test]
    fn roundtrips_default_config_toml() {
        let cfg = Config::default();
        let text = cfg.to_toml_string();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed.swarm.backend, "auto");
        assert_eq!(parsed.voice.stt_provider, "sherpa-onnx");
        assert_eq!(parsed.voice.transcript_wait_sec, 3.0);
        assert!(!parsed.live.enabled);
        assert_eq!(parsed.live.provider, "gemini");
        assert_eq!(parsed.live.model, "gemini-4-live");
        assert_eq!(parsed.live.thinking_level, "minimal");
        assert_eq!(parsed.live.max_frame_edge, 1024);
        assert_eq!(parsed.live.jpeg_quality, 75);
        assert_eq!(parsed.live.default_ttl_ms, 5000);
        assert_eq!(parsed.live.post_action_delay_ms, 200);
        assert!(!parsed.live.proactive_video);
        assert_eq!(parsed.live.duplex_mode, "half_duplex");
    }

    #[test]
    fn runtime_dir_avoids_android_data_local_tmp() {
        let p1 = runtime_dir_from(
            Some("/run/user/1000".into()),
            Some("/data/data/com.termux/files/usr/tmp".into()),
            None,
            Some("/data/data/com.termux/files/home".into()),
        );
        assert_eq!(p1, PathBuf::from("/run/user/1000"));

        let p2 = runtime_dir_from(
            None,
            Some("/data/data/com.termux/files/usr/tmp".into()),
            None,
            Some("/data/data/com.termux/files/home".into()),
        );
        assert_eq!(p2, PathBuf::from("/data/data/com.termux/files/usr/tmp"));

        let p3 = runtime_dir_from(
            None,
            None,
            None,
            Some("/data/data/com.termux/files/home".into()),
        );
        assert_eq!(p3, PathBuf::from("/data/data/com.termux/files/home/.local/state/vayu"));
    }

    #[test]
    fn env_file_key_roundtrip_update_and_clear() {
        let dir = std::env::temp_dir().join(format!("vayu-env-test-{}", std::process::id()));
        let path = dir.join("env");
        let _ = std::fs::remove_dir_all(&dir);

        assert!(set_env_file_key_at(&path, "bad-name", Some("x")).is_err());
        assert!(set_env_file_key_at(&path, "GEMINI_API_KEY", Some("a\nb")).is_err());

        set_env_file_key_at(&path, "GEMINI_API_KEY", Some("secret-one")).unwrap();
        set_env_file_key_at(&path, "SARVAM_API_KEY", Some("sarv-two")).unwrap();
        assert_eq!(read_env_file_key_at(&path, "GEMINI_API_KEY").as_deref(), Some("secret-one"));
        assert_eq!(read_env_file_key_at(&path, "SARVAM_API_KEY").as_deref(), Some("sarv-two"));

        // Update replaces existing entry in place without duplicating.
        set_env_file_key_at(&path, "GEMINI_API_KEY", Some("secret-updated")).unwrap();
        assert_eq!(read_env_file_key_at(&path, "GEMINI_API_KEY").as_deref(), Some("secret-updated"));
        let raw = std::fs::read_to_string(&path).unwrap();
        assert_eq!(raw.matches("GEMINI_API_KEY=").count(), 1);

        // Clear removes entry cleanly.
        set_env_file_key_at(&path, "GEMINI_API_KEY", None).unwrap();
        assert_eq!(read_env_file_key_at(&path, "GEMINI_API_KEY"), None);
        assert_eq!(read_env_file_key_at(&path, "SARVAM_API_KEY").as_deref(), Some("sarv-two"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
