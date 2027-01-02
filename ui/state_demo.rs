//! Seeded demo snapshots for headless `--snap` visual verification.

use rune::TextEdit;
use serde_json::json;
use std::collections::BTreeMap;
use crate::models::{
    ActiveTab, ArtifactItem, AttachmentRef, CatalogData, ChatMessage, ComposerPopover, JobItem,
    ProjectItem, SessionItem, SettingsSubTab, SkillItem,
};
use crate::state::DesktopState;

use crate::swarm_view::WorkerNode;

impl DesktopState {
    pub fn seed_demo(&mut self, tab: &str) {
        self.online = true;
        self.live_feature_ws = true;
        self.status_note = "Connected".into();
        self.voice_state = "IDLE".into();
        self.sessions = vec![
            SessionItem { id: "s1".into(), title: "Fix yt-dlp output folder".into(), pinned: true, has_memory: true, turns: 12 },
            SessionItem { id: "s2".into(), title: "Benchmark GTCRN denoiser".into(), pinned: false, has_memory: false, turns: 6 },
        ];
        self.catalog = CatalogData {
            platform: "linux".into(),
            models_dir: "~/.local/share/vayu/models".into(),
            runtimes: vec![
                crate::models::CatalogRuntime { id: "sherpa-onnx".into(), group: "Inferences".into(), title: "sherpa-onnx v1.13.8".into(), badge: "BINARY".into(), size: "16 MB".into(), kind: "stt+tts+vad+denoise".into(), installed: true, auth_supported: false, logged_in: false, recommended: true, install_cmd: Some("echo install".into()) },
                crate::models::CatalogRuntime { id: "openvino".into(), group: "Inferences".into(), title: "OpenVINO (Iris Xe)".into(), badge: "GPU".into(), size: "~180 MB".into(), kind: "vision+ocr".into(), installed: true, auth_supported: false, logged_in: false, recommended: true, install_cmd: Some("echo install".into()) },
                crate::models::CatalogRuntime { id: "omp".into(), group: "Agents".into(), title: "omp (Oh My Pi)".into(), badge: "BINARY".into(), size: "~45 MB".into(), kind: "agent".into(), installed: true, auth_supported: false, logged_in: false, recommended: true, install_cmd: Some("echo install".into()) },
                crate::models::CatalogRuntime { id: "codex".into(), group: "Agents".into(), title: "codex".into(), badge: "PKG".into(), size: "~35 MB".into(), kind: "agent".into(), installed: false, auth_supported: true, logged_in: false, recommended: true, install_cmd: Some("npm i -g @openai/codex".into()) },
            ],
            models: vec![
                crate::models::CatalogModel { id: "silero-vad-v5".into(), runtime: "sherpa-onnx".into(), kind: "vad".into(), label: "Silero VAD v5".into(), size: "2 MB".into(), installed: true, recommended: true, install_cmd: Some("echo install".into()) },
                crate::models::CatalogModel { id: "parakeet-tdt-0.6b-v3".into(), runtime: "sherpa-onnx".into(), kind: "stt".into(), label: "Parakeet TDT 0.6B v3 int8".into(), size: "460 MB".into(), installed: false, recommended: true, install_cmd: Some("echo install".into()) },
                crate::models::CatalogModel { id: "vits-piper-en_US-ryan".into(), runtime: "sherpa-onnx".into(), kind: "tts".into(), label: "Piper Ryan EN-US".into(), size: "63 MB".into(), installed: false, recommended: true, install_cmd: Some("echo install".into()) },
            ],
        };
        self.swarm_config = json!({
            "role": "firstmate", "backend": "herdr", "worktree_tool": "git",
            "default_agent": "omp", "default_delivery_mode": "direct-PR",
            "branch_prefix": "fm/", "max_workers": 3, "stall_sec": 300,
            "progress_sweep_sec": 120, "min_avail_gb": 2, "min_disk_gb": 10,
            "startup_memory_budget": 7500, "wait_no_turns": true, "fast_wake": true,
            "dispatch_rules": [
                { "when": "Multi-file feature or deep debugging", "agent": "codex", "effort": "high" }
            ]
        });
        self.sync_agent_edits();
        self.sync_swarm_edits();
        self.projects = vec![
            ProjectItem { id: "p1".into(), name: "vayu".into(), cwd: "~/projects/vayu".into(), instructions: "Keep files <= 700 lines".into(), default_agent: "codex".into(), session_count: 8 },
        ];
        self.skills = vec![
            SkillItem { id: "vayu-core".into(), name: "Vayu Core".into(), description: "Cross-platform observe, act, voice, and swarm".into(), tier: "primary".into(), source: "builtin".into(), enabled: true },
            SkillItem { id: "vayu-linux".into(), name: "Vayu Linux".into(), description: "Hyprland, grim, ydotool, OpenVINO".into(), tier: "on_demand".into(), source: "builtin".into(), enabled: true },
        ];
        self.workers = vec![
            WorkerNode { id: "codex-01".into(), agent: "codex".into(), status: "working".into(), session_id: "demo-1".into(), parent_id: String::new(), task: "Refactor parser tests".into(), stalled: false },
            WorkerNode { id: "claude-02".into(), agent: "claude".into(), status: "working".into(), session_id: "demo-1".into(), parent_id: String::new(), task: "Review security boundary".into(), stalled: false },
            WorkerNode { id: "omp-03".into(), agent: "omp".into(), status: "stalled".into(), session_id: "demo-1".into(), parent_id: String::new(), task: "Benchmark OCR pipeline".into(), stalled: true },
            WorkerNode { id: "opencode-04".into(), agent: "opencode".into(), status: "done".into(), session_id: "demo-1".into(), parent_id: String::new(), task: "Update Starlight docs".into(), stalled: false },
            WorkerNode { id: "helper-05".into(), agent: "codex".into(), status: "working".into(), session_id: "demo-1".into(), parent_id: "codex-01".into(), task: "Write edge-case fixtures".into(), stalled: false },
        ];
        self.pulses = vec![
            crate::swarm_view::LinkPulse { from: "firstmate".into(), to: "codex-01".into(), started_at: self.now - 0.35 },
            crate::swarm_view::LinkPulse { from: "claude-02".into(), to: "firstmate".into(), started_at: self.now - 0.60 },
            crate::swarm_view::LinkPulse { from: "codex-01".into(), to: "claude-02".into(), started_at: self.now - 0.25 },
            crate::swarm_view::LinkPulse { from: "codex-01".into(), to: "helper-05".into(), started_at: self.now - 0.15 },
        ];
        self.messages = vec![
            ChatMessage { from_user: true, sender: String::new(), text: "Fetch formats for this YouTube link and save to ~/Downloads/Vayu".into(), meta: String::new(), turn_id: 0, attachments: Vec::new(), tools: Vec::new(), thought: String::new(), duration_ms: 0, out_tokens: 0 },
            ChatMessage { from_user: false, sender: String::new(), text: "Fetched 20 video and 5 audio formats using node JS runtime. Pick a stream or run Best Available directly — output goes straight to ~/Downloads/Vayu.".into(), meta: "codex".into(), turn_id: 0, attachments: Vec::new(), tools: Vec::new(), thought: String::new(), duration_ms: 1400, out_tokens: 34 },
        ];
        self.artifacts = vec![
            ArtifactItem {
                id: "yt-dlp-grab".into(),
                name: "Media Grabber (yt-dlp)".into(),
                description: "Download video or audio streams offline with live format selection.".into(),
                category: "Media".into(),
                source: "builtin".into(),
                has_html: false,
                bin_status: BTreeMap::from([("yt-dlp".into(), true), ("ffmpeg".into(), true), ("python3".into(), true)]),
                manifest: json!({
                    "fields": [
                        { "id": "url", "label": "Media URL", "kind": "text", "group": "core" },
                        { "id": "format", "label": "Format (-f)", "kind": "text", "group": "core", "default": "bv*+ba/b" },
                        { "id": "js_runtime", "label": "JS runtime", "kind": "select", "group": "advanced", "options": ["node","bun","deno","quickjs"] }
                    ],
                    "actions": [
                        { "id": "download", "label": "Download Video", "bin": "yt-dlp", "output_ext": "mp4" },
                        { "id": "download-audio", "label": "Download Audio", "bin": "yt-dlp", "output_ext": "m4a" },
                        { "id": "list-formats", "label": "List Formats", "bin": "python3" }
                    ],
                    "concepts": [
                        {
                            "id": "video", "label": "Video Download", "description": "Fetch real video/audio formats or use presets",
                            "actions": ["download"], "fields": ["url", "format", "js_runtime"],
                            "presets": [
                                { "id": "best", "label": "Best Available", "action": "download", "values": { "format": "bv*+ba/b" } },
                                { "id": "cap-1080", "label": "Cap 1080p", "action": "download", "values": { "format": "bv*[height<=1080]+ba/b" } }
                            ]
                        }
                    ]
                }),
                ..Default::default()
            },
            ArtifactItem {
                id: "ffmpeg-studio".into(), name: "FFmpeg Studio".into(),
                description: "Transcode, trim, GIF, extract audio, filters, and muxing.".into(),
                category: "Media".into(), source: "builtin".into(), ..Default::default()
            },
            ArtifactItem {
                id: "audio-cleaner".into(), name: "Voice & Podcast Cleaner".into(),
                description: "Denoise voice recordings with sherpa-onnx GTCRN or ffmpeg.".into(),
                category: "Audio".into(), source: "builtin".into(), ..Default::default()
            },
        ];
        match tab {
            "chat-empty" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
            }
            "comp-project" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
                self.projects.push(ProjectItem {
                    id: "p2".into(), name: "mitham".into(), cwd: "~/projects/mitham".into(),
                    instructions: String::new(), default_agent: "claude".into(), session_count: 3,
                });
                self.composer_popover = ComposerPopover::Project;
            }
            "comp-model" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
                self.active_project_id = "p1".into();
                self.composer_popover = ComposerPopover::Model;
            }
            "comp-effort" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
                self.active_project_id = "p1".into();
                self.composer_popover = ComposerPopover::Effort;
            }
            "comp-perm" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
                self.active_project_id = "p1".into();
                self.composer_popover = ComposerPopover::Permission;
            }
            "comp-add" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
                self.composer_popover = ComposerPopover::AddMenu;
            }
            "comp-live" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
                self.active_project_id = "p1".into();
                self.live_running = true;
            }
            "call-mode" => {
                self.active_tab = ActiveTab::Chat;
                self.overlays.call_mode_open = true;
                self.live_running = true;
            }
            "comp-busy" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.active_project_id = "p1".into();
                self.prompt_busy = true;
                self.quoted_reply = Some(("codex".into(), "Fetched 20 video and 5 audio formats using node JS runtime.".into()));
            }
            "comp-slash" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
                self.composer = TextEdit::new("/");
            }
            "comp-files" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.active_project_id = "p1".into();
                let sent_atts = vec![
                    AttachmentRef { name: "design_draft.md".into(), path: "/home/archer/projects/vayu/design_draft.md".into(), mime: "text/markdown".into(), bytes: 14_200 },
                    AttachmentRef { name: "24f1001694_tables.pdf".into(), path: "/tmp/demo.pdf".into(), mime: "application/pdf".into(), bytes: 420_000 },
                ];
                self.messages = vec![
                    ChatMessage { from_user: true, sender: String::new(), text: "Summarize both attached documents.".into(), meta: String::new(), turn_id: 0, attachments: sent_atts, tools: Vec::new(), thought: String::new(), duration_ms: 0, out_tokens: 0 },
                    ChatMessage { from_user: false, sender: String::new(), text: "Reviewed both files and extracted the key tables and action items.".into(), meta: "codex".into(), turn_id: 0, attachments: Vec::new(), tools: Vec::new(), thought: String::new(), duration_ms: 900, out_tokens: 18 },
                ];
                self.pending_attachments = vec![
                    AttachmentRef { name: "23f2004169-notes.ipynb".into(), path: "/tmp/notes.ipynb".into(), mime: "application/json".into(), bytes: 185_000 },
                    AttachmentRef { name: "USER.md".into(), path: "/tmp/USER.md".into(), mime: "text/markdown".into(), bytes: 4_800 },
                ];
                self.staging_count = 1;
            }
            "comp-mention" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
                self.composer = TextEdit::new("Review @ui/");
                self.mention_files = vec![
                    "ui/chat_view.rs".into(),
                    "ui/composer.rs".into(),
                    "ui/state.rs".into(),
                    "ui/theme.rs".into(),
                ];
            }
            "palette" => {
                self.active_tab = ActiveTab::Chat;
                self.chat_mode = "chat".into();
                self.messages.clear();
                self.palette_open = true;
            }
            "swarm" => { self.active_tab = ActiveTab::Chat; self.chat_mode = "swarm".into(); }
            "projects" => self.active_tab = ActiveTab::Projects,
            "plugins" => self.active_tab = ActiveTab::Plugins,
            "artifacts" => self.active_tab = ActiveTab::Artifacts,
            "artifact-runner" | "artifact-panel" => {
                self.active_tab = ActiveTab::Artifacts;
                self.open_artifact("yt-dlp-grab");
                self.open_concept("video");
                self.panel_open = tab == "artifact-panel";
                self.param_edits.insert("url".into(), TextEdit::new("https://youtu.be/QSjFEYJTnBo"));
                self.formats_url = "https://youtu.be/QSjFEYJTnBo".into();
                self.formats_data = Some(json!({
                    "title": "Sample Video — Telugu Cinema",
                    "video": [
                        { "selector": "137+ba/b", "label": "1080p · mp4 · h264 · 145.8 MB" },
                        { "selector": "399+ba/b", "label": "1080p · mp4 · av1 · 84.1 MB" },
                        { "selector": "247+ba/b", "label": "720p · webm · vp9 · 67.2 MB" }
                    ],
                    "audio": [
                        { "selector": "251", "label": "webm · 136k · opus · 12.7 MB" },
                        { "selector": "140", "label": "m4a · 129k · aac · 12.1 MB" }
                    ]
                }));
                self.active_job = Some(JobItem {
                    id: "j1".into(), artifact_id: "yt-dlp-grab".into(),
                    action_id: "download-audio".into(),
                    label: "Download Audio".into(), status: "done".into(),
                    status_line: "completed".into(),
                    outputs: vec!["~/Downloads/Vayu/Sample Video.m4a".into()],
                    logs: Vec::new(),
                });
            }
            "settings" => {
                self.active_tab = ActiveTab::Settings;
                self.settings_tab = SettingsSubTab::Appearance;
            }
            "settings-about" => {
                self.active_tab = ActiveTab::Settings;
                self.settings_tab = SettingsSubTab::About;
                self.system_info = json!({
                    "version": env!("CARGO_PKG_VERSION"),
                    "os": std::env::consts::OS,
                    "arch": std::env::consts::ARCH,
                    "platform": "linux",
                    "features": ["live-ws"],
                    "config_path": "~/.config/vayu/config.toml",
                    "env_path": "~/.config/vayu/env",
                    "sessions_count": 2,
                    "artifacts_bytes": 148_200_000u64,
                    "autostart": { "supported": true, "enabled": true, "state": "enabled", "unit": "vayu.service" }
                });
            }
            "settings-safety" => { self.active_tab = ActiveTab::Settings; self.settings_tab = SettingsSubTab::Safety; }
            "settings-readiness" => {
                self.active_tab = ActiveTab::Settings;
                self.settings_tab = SettingsSubTab::Readiness;
                self.readiness = json!({
                    "passed": 7, "total": 9, "platform": "linux",
                    "checks": [
                        { "id": "grim", "label": "Screen capture (grim)", "ok": true, "detail": "grim found in PATH", "fix_hint": "" },
                        { "id": "ydotool", "label": "Pointer control (ydotool)", "ok": true, "detail": "ydotool found in PATH", "fix_hint": "" },
                        { "id": "ollama", "label": "Local Ollama CLI", "ok": false, "detail": "ollama not found", "fix_hint": "Install Ollama if using local models" }
                    ]
                });
            }
            "settings-apikeys" => {
                self.active_tab = ActiveTab::Settings;
                self.settings_tab = SettingsSubTab::ApiKeys;
                self.live_keys = json!({ "GEMINI_API_KEY": "env", "VAYU_LIVE_API_KEY": "unset", "OPENAI_API_KEY": "unset", "SARVAM_API_KEY": "env_file" });
            }
            "settings-shortcuts" => { self.active_tab = ActiveTab::Settings; self.settings_tab = SettingsSubTab::Shortcuts; }
            "settings-voice" => { self.active_tab = ActiveTab::Settings; self.settings_tab = SettingsSubTab::Voice; }
            "settings-live" => {
                self.active_tab = ActiveTab::Settings;
                self.settings_tab = SettingsSubTab::Live;
                self.live_feature_ws = true;
                self.live_keys = json!({
                    "GEMINI_API_KEY": "env",
                    "VAYU_LIVE_API_KEY": "unset",
                    "OPENAI_API_KEY": "unset",
                    "SARVAM_API_KEY": "env_file"
                });
                self.sync_live_edits();
            }
            "settings-agents" => { self.active_tab = ActiveTab::Settings; self.settings_tab = SettingsSubTab::Agents; }
            "settings-swarm" => { self.active_tab = ActiveTab::Settings; self.settings_tab = SettingsSubTab::Swarm; }
            "settings-device" => { self.active_tab = ActiveTab::Settings; self.settings_tab = SettingsSubTab::Device; }
            "settings-setup" => { self.active_tab = ActiveTab::Settings; self.settings_tab = SettingsSubTab::Setup; }
            "ollama-voices" => {
                self.artifacts.push(ArtifactItem {
                    id: "ollama-studio".into(),
                    name: "Ollama Inference".into(),
                    description: "Live Ollama STT/TTS & GGUF import".into(),
                    category: "Inference".into(),
                    source: "builtin".into(),
                    manifest: json!({
                        "id": "ollama-studio",
                        "fields": [
                            { "id": "tts_model", "label": "Speech / TTS Model", "kind": "select", "group": "core", "default": "lfm3-omni:latest", "options": ["lfm3-omni:latest"] },
                            { "id": "text", "label": "Text to speak", "kind": "text", "group": "core", "default": "Vayu voice ready." },
                            { "id": "voice", "label": "Voice (39 live from /api/show)", "kind": "select", "group": "core", "default": "default", "options": [
                                "default","female-american-english","male-american-english","female-arabic","male-arabic",
                                "female-british-english","male-british-english","female-chinese","male-chinese","female-danish",
                                "male-danish","female-dutch","male-dutch","female-finnish","male-finnish","female-french",
                                "male-french","female-german","male-german","female-greek","male-greek","female-hebrew",
                                "male-hebrew","female-italian","male-italian","female-japanese","male-japanese","female-korean",
                                "male-korean","female-polish","male-polish","female-portuguese","male-portuguese","female-spanish",
                                "male-spanish","female-swedish","male-swedish","female-turkish","male-turkish"
                            ]}
                        ],
                        "actions": [{ "id": "ollama-tts", "label": "Synthesize", "bin": "python3", "output_ext": "wav" }],
                        "concepts": [{ "id": "tts", "label": "Speech Synthesis (TTS)", "actions": ["ollama-tts"], "fields": ["text","tts_model","voice"], "presets": [{ "id": "default", "label": "Default", "action": "ollama-tts", "values": { "tts_model": "lfm3-omni:latest", "voice": "female-british-english" } }] }]
                    }),
                    ..Default::default()
                });
                self.active_tab = ActiveTab::Artifacts;
                self.open_artifact("ollama-studio");
                self.open_concept("tts");
            }
            "voice-wave" => {
                self.active_tab = ActiveTab::Chat;
                self.voice_busy = true;
                let sample = vec![
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0, 0.0, 0.0, 0.10, 0.16, 0.06, 0.20, 0.74, 0.86, 0.68, 0.92, 0.82, 0.64,
                    0.48, 0.70, 0.84, 0.58, 0.36, 0.18, 0.10, 0.0, 0.0, 0.0, 0.28, 0.58, 0.80, 0.90,
                    0.72, 0.44, 0.20, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.42, 0.76, 0.86,
                    0.60, 0.34, 0.14, 0.0, 0.0, 0.48, 0.70, 0.52, 0.24, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0,
                    0.0, 0.0,
                ];
                self.mic_levels = sample.clone();
                if let Ok(mut lv) = self.shared_levels.lock() { *lv = sample; }
            }
            _ => self.active_tab = ActiveTab::Chat,
        }
    }
}
