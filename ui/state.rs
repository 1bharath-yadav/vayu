//! Central desktop app state (`DesktopState`) + RPC event dispatcher + demo snapshots.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::sync::mpsc::Receiver;

use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use crate::models::{
    ActiveTab, ArtifactItem, AttachmentRef, CatalogData, ChatMessage, ComposerPopover, JobItem,
    ProjectItem, SessionItem, SettingsSubTab, SkillItem, UiPrefs,
};
use crate::rpc::{RpcClient, RpcCmd, UiEvent};
use crate::swarm_view::{LinkPulse, WorkerNode};

pub const AGENTS: &[&str] = &["codex", "claude", "opencode", "omp", "agy"];

pub struct DesktopState {
    pub rpc: RpcClient,
    pub ev_rx: Arc<Mutex<Receiver<UiEvent>>>,
    pub ui_ev_tx: std::sync::mpsc::Sender<UiEvent>,
    pub prefs: UiPrefs,
    pub now: f64,
    pub online: bool,
    pub status_note: String,
    pub voice_state: String,
    pub hud_hidden: bool,
    pub active_tab: ActiveTab,
    pub settings_tab: SettingsSubTab,
    pub sidebar_open: bool,
    pub search_input: TextEdit,
    pub toast: String,
    pub toast_until: f64,

    // Chat & Swarm
    pub chat_mode: String, // "chat" | "swarm"
    pub messages: Vec<ChatMessage>,
    pub composer: TextEdit,
    pub composer_popover: ComposerPopover,
    pub proj_search: TextEdit,
    pub quoted_reply: Option<(String, String)>,
    pub mention_files: Vec<String>,
    pub last_mention_query: String,
    pub thinking_expanded: bool,
    pub staging_count: usize,
    pub pending_attachments: Vec<AttachmentRef>,
    pub prompt_busy: bool,
    pub voice_busy: bool,
    pub speak_next_reply: bool,
    pub mic_levels: Vec<f32>,
    pub shared_levels: Arc<Mutex<Vec<f32>>>,
    pub active_session_id: String,
    pub active_session_title: String,
    pub active_session_pinned: bool,
    pub active_session_summary: String,
    pub active_session_notes: Vec<String>,
    pub session_panel_open: bool,
    pub sess_rename_in: TextEdit,
    pub sess_summary_in: TextEdit,
    pub sess_note_in: TextEdit,
    pub active_project_id: String,
    pub active_agent_override: String,
    pub workers: Vec<WorkerNode>,
    pub pulses: Vec<LinkPulse>,

    // Sessions & Projects
    pub sessions: Vec<SessionItem>,
    pub projects: Vec<ProjectItem>,
    pub proj_form_open: bool,
    pub proj_name: TextEdit,
    pub proj_cwd: TextEdit,
    pub proj_inst: TextEdit,
    pub proj_agent: String,

    // Plugins / Skills
    pub skills: Vec<SkillItem>,
    pub skill_filter: TextEdit,
    pub skill_import_open: bool,
    pub skill_id_in: TextEdit,
    pub skill_name_in: TextEdit,
    pub skill_desc_in: TextEdit,
    pub skill_body_in: TextEdit,

    // Artifacts
    pub artifacts: Vec<ArtifactItem>,
    pub artifact_grid: bool,
    pub artifact_cat: String,
    pub artifact_search: TextEdit,
    pub selected_artifact_id: String,
    pub selected_concept_id: String,
    pub selected_preset_id: String,
    pub selected_action_id: String,
    pub preset_dirty: bool,
    pub panel_open: bool,
    pub show_advanced: bool,
    pub show_verbose: bool,
    pub params_draft: BTreeMap<String, String>,
    pub param_edits: BTreeMap<String, TextEdit>,
    pub output_dir_edit: TextEdit,
    pub rename_tpl_edit: TextEdit,
    pub formats_data: Option<Value>,
    pub formats_url: String,
    pub formats_loading: bool,
    pub formats_error: String,
    pub preview_open: bool,
    pub preview_cmd: String,
    pub save_preset_open: bool,
    pub save_preset_name: TextEdit,
    pub save_preset_desc: TextEdit,
    pub deps_open: bool,
    pub import_open: bool,
    pub import_manifest: TextEdit,
    pub import_html: TextEdit,
    pub active_job: Option<JobItem>,
    pub last_job_poll: f64,

    // Settings & Catalog
    pub catalog: CatalogData,
    pub setup_filter: String,
    pub voice_test_in: TextEdit,
    pub voice_status: String,
    pub selected_agent_cfg: String,
    pub agent_configs: Value,
    pub agent_edits: BTreeMap<String, TextEdit>,
    pub swarm_config: Value,
    pub swarm_edits: BTreeMap<String, TextEdit>,
    pub live_config: Value,
    pub live_keys: Value,
    pub live_running: bool,
    pub live_feature_ws: bool,
    pub live_edits: BTreeMap<String, TextEdit>,
    pub live_key_in: BTreeMap<String, TextEdit>,
    pub cfg_endpoint: TextEdit,
    pub cfg_token: TextEdit,
    pub cfg_outdir: TextEdit,
    pub settings_search: TextEdit,
    pub shortcut_quick_in: TextEdit,
    pub shortcut_dict_in: TextEdit,
    pub system_info: Value,
    pub readiness: Value,
    pub readiness_loading: bool,
    pub app_config: Value,
    pub artifact_storage: Value,
    pub jobs_list: Vec<JobItem>,
    pub proj_edit_id: Option<String>,
    pub pending_confirm: Option<(String, String, String)>, // (req_id, summary, reason)
    pub confirm_state: crate::components::ConfirmState,
    pub palette_open: bool,
    pub palette_query: TextEdit,
    pub last_ping: f64,
}

impl DesktopState {
    pub fn new_with_tx(rpc: RpcClient, ev_rx: Receiver<UiEvent>, ui_ev_tx: std::sync::mpsc::Sender<UiEvent>) -> Self {
        let prefs = UiPrefs::load();
        let output_dir = prefs.output_dir.clone();
        let ep = prefs.endpoint.clone();
        let tok = prefs.token.clone();
        let def_agent = prefs.default_agent.clone();
        let sc_quick = prefs.quick_entry_shortcut.clone();
        let sc_dict = prefs.dictation_shortcut.clone();
        Self {
            rpc,
            ev_rx: Arc::new(Mutex::new(ev_rx)),
            ui_ev_tx,
            prefs,
            now: 0.0,
            online: false,
            status_note: "Connecting…".into(),
            voice_state: "IDLE".into(),
            hud_hidden: false,
            active_tab: ActiveTab::Chat,
            settings_tab: SettingsSubTab::Home,
            sidebar_open: true,
            search_input: TextEdit::new(""),
            toast: String::new(),
            toast_until: 0.0,
            chat_mode: "chat".into(),
            messages: Vec::new(),
            composer: TextEdit::new(""),
            composer_popover: ComposerPopover::None,
            proj_search: TextEdit::new(""),
            quoted_reply: None,
            mention_files: Vec::new(),
            last_mention_query: String::new(),
            thinking_expanded: false,
            staging_count: 0,
            pending_attachments: Vec::new(),
            prompt_busy: false,
            voice_busy: false,
            speak_next_reply: false,
            mic_levels: Vec::new(),
            shared_levels: Arc::new(Mutex::new(Vec::new())),
            active_session_id: String::new(),
            active_session_title: String::new(),
            active_session_pinned: false,
            active_session_summary: String::new(),
            active_session_notes: Vec::new(),
            session_panel_open: false,
            sess_rename_in: TextEdit::new(""),
            sess_summary_in: TextEdit::new(""),
            sess_note_in: TextEdit::new(""),
            active_project_id: String::new(),
            active_agent_override: String::new(),
            workers: Vec::new(),
            pulses: Vec::new(),
            sessions: Vec::new(),
            projects: Vec::new(),
            proj_form_open: false,
            proj_name: TextEdit::new(""),
            proj_cwd: TextEdit::new(""),
            proj_inst: TextEdit::new(""),
            proj_agent: def_agent.clone(),
            skills: Vec::new(),
            skill_filter: TextEdit::new(""),
            skill_import_open: false,
            skill_id_in: TextEdit::new(""),
            skill_name_in: TextEdit::new(""),
            skill_desc_in: TextEdit::new(""),
            skill_body_in: TextEdit::new(""),
            artifacts: Vec::new(),
            artifact_grid: false,
            artifact_cat: "all".into(),
            artifact_search: TextEdit::new(""),
            selected_artifact_id: String::new(),
            selected_concept_id: String::new(),
            selected_preset_id: String::new(),
            selected_action_id: String::new(),
            preset_dirty: false,
            panel_open: false,
            show_advanced: false,
            show_verbose: false,
            params_draft: BTreeMap::new(),
            param_edits: BTreeMap::new(),
            output_dir_edit: TextEdit::new(&output_dir),
            rename_tpl_edit: TextEdit::new("{stem}_{preset}.{ext}"),
            formats_data: None,
            formats_url: String::new(),
            formats_loading: false,
            formats_error: String::new(),
            preview_open: false,
            preview_cmd: String::new(),
            save_preset_open: false,
            save_preset_name: TextEdit::new(""),
            save_preset_desc: TextEdit::new(""),
            deps_open: false,
            import_open: false,
            import_manifest: TextEdit::new(""),
            import_html: TextEdit::new(""),
            active_job: None,
            last_job_poll: 0.0,
            catalog: CatalogData::default(),
            setup_filter: "all".into(),
            voice_test_in: TextEdit::new(""),
            voice_status: String::new(),
            selected_agent_cfg: def_agent,
            agent_configs: json!({}),
            agent_edits: BTreeMap::new(),
            swarm_config: json!({}),
            swarm_edits: BTreeMap::new(),
            live_config: json!({
                "enabled": false,
                "provider": "gemini",
                "model": "gemini-4-live",
                "thinking_level": "minimal",
                "max_frame_edge": 1024,
                "jpeg_quality": 75,
                "default_ttl_ms": 5000,
                "post_action_delay_ms": 200,
                "proactive_video": false,
                "coordinate_grid": true,
                "duplex_mode": "half_duplex"
            }),
            live_keys: json!({}),
            live_running: false,
            live_feature_ws: false,
            live_edits: BTreeMap::new(),
            live_key_in: BTreeMap::new(),
            cfg_endpoint: TextEdit::new(&ep),
            cfg_token: TextEdit::new(&tok).secure(),
            cfg_outdir: TextEdit::new(&output_dir),
            settings_search: TextEdit::new(""),
            shortcut_quick_in: TextEdit::new(&sc_quick),
            shortcut_dict_in: TextEdit::new(&sc_dict),
            system_info: json!({}),
            readiness: json!({}),
            readiness_loading: false,
            app_config: json!({
                "gate": { "mode": "smart", "strict_exit": false, "prompt_timeout_sec": 30 },
                "execution": { "action_speed": "fast" },
                "observe": { "full_screen": false },
                "warm": { "omp": "warm", "codex": "lazy", "opencode": "off", "claude": "off", "ptts": "lazy", "perception": "warm" }
            }),
            artifact_storage: json!({}),
            jobs_list: Vec::new(),
            proj_edit_id: None,
            pending_confirm: None,
            confirm_state: crate::components::ConfirmState::default(),
            palette_open: false,
            palette_query: TextEdit::new(""),
            last_ping: -10.0,
        }
    }

    pub fn sync_agent_edits(&mut self) {
        let obj = self.agent_configs.get(&self.selected_agent_cfg).and_then(Value::as_object);
        let keys = [
            "model", "fallback_model", "profile", "service_tier", "tools", "max_time",
            "max_cost", "max_budget_usd", "session_dir", "print_timeout", "project",
            "agent", "cwd", "append_system_prompt", "extra_args", "add_dirs",
        ];
        self.agent_edits.clear();
        for k in keys {
            let val = match obj.and_then(|m| m.get(k)) {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "),
                _ => String::new(),
            };
            self.agent_edits.insert(k.to_string(), TextEdit::new(&val));
        }
    }

    /// Upsert a streaming or finalized live transcript bubble keyed by `(turn_id, from_user)`.
    pub fn apply_live_transcript(&mut self, turn_id: u64, role: &str, text: &str, is_final: bool) {
        let from_user = role.eq_ignore_ascii_case("user");
        let meta = if from_user {
            if is_final { "live" } else { "live…" }.to_string()
        } else {
            let model = self.live_config.get("model").and_then(Value::as_str).unwrap_or("gemini-4-live");
            if is_final { model.to_string() } else { format!("{model}…") }
        };
        if let Some(existing) = self
            .messages
            .iter_mut()
            .rev()
            .find(|m| m.turn_id == turn_id && m.from_user == from_user && turn_id > 0)
        {
            existing.text = text.to_string();
            existing.meta = meta;
        } else {
            self.messages.push(ChatMessage {
                from_user,
                text: text.to_string(),
                meta,
                turn_id,
                attachments: Vec::new(),
            });
        }
    }

    pub fn sync_live_edits(&mut self) {
        let m = self.live_config.as_object();
        let str_k = |k: &str, def: &str| {
            m.and_then(|o| o.get(k)).and_then(Value::as_str).unwrap_or(def).to_string()
        };
        let num_k = |k: &str, def: u64| {
            m.and_then(|o| o.get(k)).and_then(Value::as_u64).unwrap_or(def).to_string()
        };
        self.live_edits.insert("model".into(), TextEdit::new(&str_k("model", "gemini-4-live")));
        self.live_edits.insert("max_frame_edge".into(), TextEdit::new(&num_k("max_frame_edge", 1024)));
        self.live_edits.insert("jpeg_quality".into(), TextEdit::new(&num_k("jpeg_quality", 75)));
        self.live_edits.insert("default_ttl_ms".into(), TextEdit::new(&num_k("default_ttl_ms", 5000)));
        self.live_edits.insert("post_action_delay_ms".into(), TextEdit::new(&num_k("post_action_delay_ms", 200)));
    }

    pub fn sync_swarm_edits(&mut self) {
        let obj = self.swarm_config.as_object();
        self.swarm_edits.clear();
        for k in [
            "branch_prefix", "supervision_model", "max_workers", "stall_sec",
            "progress_sweep_sec", "min_avail_gb", "min_disk_gb", "startup_memory_budget",
        ] {
            let val = match obj.and_then(|m| m.get(k)) {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Number(n)) => n.to_string(),
                _ => String::new(),
            };
            self.swarm_edits.insert(k.to_string(), TextEdit::new(&val));
        }
    }

    pub fn set_agent_field_value(&mut self, key: &str, val: Value) {
        let ag = self.selected_agent_cfg.clone();
        if !self.agent_configs.is_object() {
            self.agent_configs = json!({});
        }
        let Some(root) = self.agent_configs.as_object_mut() else { return; };
        let entry = root.entry(ag).or_insert_with(|| json!({}));
        if let Some(m) = entry.as_object_mut() {
            m.insert(key.to_string(), val);
        }
    }

    pub fn apply_agent_edits(&mut self) {
        let ag = self.selected_agent_cfg.clone();
        if !self.agent_configs.is_object() { self.agent_configs = json!({}); }
        let Some(root) = self.agent_configs.as_object_mut() else { return; };
        let entry = root.entry(ag).or_insert_with(|| json!({}));
        let Some(m) = entry.as_object_mut() else { return; };
        for (k, ed) in &self.agent_edits {
            let txt = ed.text.trim();
            if matches!(k.as_str(), "extra_args" | "add_dirs") {
                let list: Vec<Value> = txt.split(|c: char| c.is_whitespace() || c == ',')
                    .filter(|s| !s.is_empty()).map(|s| Value::String(s.to_string())).collect();
                m.insert(k.clone(), Value::Array(list));
            } else {
                m.insert(k.clone(), Value::String(txt.to_string()));
            }
        }
    }

    pub fn apply_swarm_edits(&mut self) {
        if !self.swarm_config.is_object() { self.swarm_config = json!({}); }
        let Some(m) = self.swarm_config.as_object_mut() else { return; };
        for (k, ed) in &self.swarm_edits {
            let txt = ed.text.trim();
            if matches!(k.as_str(), "max_workers" | "stall_sec" | "progress_sweep_sec" | "min_avail_gb" | "min_disk_gb" | "startup_memory_budget") {
                if let Ok(n) = txt.parse::<u64>() { m.insert(k.clone(), json!(n)); }
            } else {
                m.insert(k.clone(), Value::String(txt.to_string()));
            }
        }
    }

    pub fn clear_active_session(&mut self) {
        self.messages.clear();
        self.pending_attachments.clear();
        self.quoted_reply = None;
        self.composer_popover = ComposerPopover::None;
        self.thinking_expanded = false;
        self.active_session_id.clear();
        self.active_session_title.clear();
        self.active_session_pinned = false;
        self.active_session_summary.clear();
        self.active_session_notes.clear();
        self.session_panel_open = false;
        self.sess_rename_in.clear();
        self.sess_summary_in.clear();
        self.sess_note_in.clear();
    }

    pub fn send_rpc(&self, cmd: RpcCmd) {
        self.rpc.send(&self.prefs.endpoint, &self.prefs.token, cmd);
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = msg.into();
        self.toast_until = self.now + 2.8;
    }

    pub fn selected_artifact(&self) -> Option<&ArtifactItem> {
        self.artifacts.iter().find(|a| a.id == self.selected_artifact_id)
    }

    pub fn active_agent(&self) -> String {
        if !self.active_agent_override.is_empty() {
            self.active_agent_override.clone()
        } else {
            self.prefs.default_agent.clone()
        }
    }

    pub fn current_agent_effort(&self) -> String {
        let ag = self.active_agent();
        self.agent_configs
            .get(&ag)
            .and_then(|o| o.get("effort"))
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .unwrap_or("high")
            .to_string()
    }

    pub fn set_active_agent_effort(&mut self, effort: &str) {
        let ag = self.active_agent();
        if !self.agent_configs.is_object() {
            self.agent_configs = json!({});
        }
        if let Some(root) = self.agent_configs.as_object_mut() {
            let entry = root.entry(ag).or_insert_with(|| json!({}));
            if let Some(m) = entry.as_object_mut() {
                m.insert("effort".into(), Value::String(effort.to_string()));
            }
        }
        self.send_rpc(RpcCmd::SaveAgentConfig {
            default_backend: self.prefs.default_agent.clone(),
            agents: self.agent_configs.clone(),
        });
    }

    pub fn permission_mode(&self) -> &'static str {
        match self.app_config.pointer("/gate/mode").and_then(Value::as_str).unwrap_or("manual") {
            "auto" | "smart" => "auto",
            "strict" => "strict",
            _ => "manual",
        }
    }

    pub fn set_permission_mode(&mut self, mode: &str) {
        let backend_mode = match mode {
            "auto" => "smart",
            "strict" => "strict",
            _ => "manual",
        };
        if !self.app_config.is_object() {
            self.app_config = json!({});
        }
        if let Some(root) = self.app_config.as_object_mut() {
            let gate = root.entry("gate").or_insert_with(|| json!({}));
            if let Some(gm) = gate.as_object_mut() {
                gm.insert("mode".into(), Value::String(backend_mode.to_string()));
            }
        }
        self.send_rpc(RpcCmd::SaveAppConfig(json!({ "gate": { "mode": backend_mode } })));
    }

    pub fn active_mention_query(&self) -> Option<String> {
        let t = self.composer.text.as_str();
        let last = t.split_whitespace().last()?;
        if !last.starts_with('@') || t.ends_with(char::is_whitespace) {
            return None;
        }
        Some(last.trim_start_matches('@').to_string())
    }

    pub fn active_slash_query(&self) -> Option<String> {
        let t = self.composer.text.trim_start();
        if !t.starts_with('/') || t.contains(char::is_whitespace) {
            return None;
        }
        Some(t.trim_start_matches('/').to_ascii_lowercase())
    }

    /// Runs lightweight composer triggers: `@` file search & Orca-style large-paste auto-staging.
    pub fn check_composer_triggers(&mut self) {
        if self.staging_count == 0
            && (self.composer.text.chars().count() > crate::composer::LARGE_PASTE_CHARS
                || self.composer.text.lines().count() > crate::composer::LARGE_PASTE_LINES)
        {
            let big = self.composer.text.clone();
            self.composer.clear();
            self.staging_count += 1;
            self.send_rpc(RpcCmd::StageLargeText { text: big, name: None });
            self.show_toast("Staging large paste as file…");
            return;
        }
        if let Some(q) = self.active_mention_query() {
            if q != self.last_mention_query {
                self.last_mention_query = q.clone();
                if self.online {
                    self.send_rpc(RpcCmd::ListFiles { query: q, project_id: self.active_project_id.clone() });
                }
            }
        } else if !self.last_mention_query.is_empty() || !self.mention_files.is_empty() {
            self.last_mention_query.clear();
            self.mention_files.clear();
        }
    }

    pub fn build_params_json(&self) -> Value {
        let mut obj = serde_json::Map::new();
        for (k, v) in &self.params_draft {
            obj.insert(k.clone(), Value::String(v.clone()));
        }
        for (k, ed) in &self.param_edits {
            obj.insert(k.clone(), Value::String(ed.text.trim().to_string()));
        }
        Value::Object(obj)
    }

    pub fn open_artifact(&mut self, id: &str) {
        self.selected_artifact_id = id.to_string();
        self.selected_concept_id.clear();
        self.selected_preset_id.clear();
        self.preset_dirty = false;
        self.panel_open = false;
        self.show_advanced = false;
        self.show_verbose = false;
        self.deps_open = false;
        self.preview_open = false;
        self.save_preset_open = false;
        self.active_job = None;
        self.formats_data = None;
        self.formats_error.clear();
        self.params_draft.clear();
        self.param_edits.clear();
        if let Some(art) = self.artifacts.iter().find(|a| a.id == id).cloned() {
            if art.concepts().is_empty()
                && let Some(first_a) = art.actions().first().and_then(|a| a.get("id")).and_then(Value::as_str)
            {
                self.selected_action_id = first_a.to_string();
            }
            if art.has_html {
                self.send_rpc(RpcCmd::GetArtifact(art.id));
            }
        }
    }

    pub fn open_concept(&mut self, concept_id: &str) {
        self.selected_concept_id = concept_id.to_string();
        self.panel_open = false;
        self.show_advanced = false;
        self.show_verbose = false;
        self.active_job = None;
        self.preset_dirty = false;
        self.selected_preset_id.clear();
        self.params_draft.clear();
        self.param_edits.clear();
        if let Some(art) = self.selected_artifact().cloned()
            && let Some(c) = art.concepts().into_iter().find(|c| c.get("id").and_then(Value::as_str) == Some(concept_id))
        {
            if let Some(aid) = c.get("actions").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str) {
                self.selected_action_id = aid.to_string();
            }
            if let Some(p) = c.get("presets").and_then(Value::as_array).and_then(|a| a.first()) {
                self.apply_preset(p);
            }
            for f in art.fields() {
                let fid = f.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let kind = f.get("kind").and_then(Value::as_str).unwrap_or("text");
                let def = f.get("default").and_then(Value::as_str).unwrap_or("").to_string();
                if !fid.is_empty() && !self.params_draft.contains_key(&fid) && !def.is_empty() {
                    self.params_draft.insert(fid.clone(), def.clone());
                }
                if !fid.is_empty() && !matches!(kind, "toggle" | "select") {
                    let cur = self.params_draft.get(&fid).cloned().unwrap_or(def);
                    self.param_edits.entry(fid).or_insert_with(|| TextEdit::new(&cur));
                }
            }
        }
    }

    pub fn apply_preset(&mut self, p: &Value) {
        self.selected_preset_id = p.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(a) = p.get("action").and_then(Value::as_str) {
            self.selected_action_id = a.to_string();
        }
        if let Some(vals) = p.get("values").and_then(Value::as_object) {
            for (k, v) in vals {
                let s = v.as_str().unwrap_or("").to_string();
                self.params_draft.insert(k.clone(), s.clone());
                self.param_edits.insert(k.clone(), TextEdit::new(&s));
            }
        }
        self.preset_dirty = false;
    }

    pub fn drain_events(&mut self, tx: &mut Tx) -> bool {
        let drained: Vec<UiEvent> = if let Ok(rx) = self.ev_rx.lock() {
            let mut out = Vec::new();
            while let Ok(ev) = rx.try_recv() {
                out.push(ev);
            }
            out
        } else {
            Vec::new()
        };
        let had_events = !drained.is_empty();
        for ev in drained {
            match ev {
                UiEvent::Status { online, voice, workers, note, hud_hidden } => {
                    self.online = online;
                    self.voice_state = voice;
                    if !workers.is_empty() || !online {
                        self.workers = workers;
                    }
                    if let Some(h) = hud_hidden {
                        self.hud_hidden = h;
                    }
                    self.status_note = note;
                }
                UiEvent::HudHidden(h) => self.hud_hidden = h,
                UiEvent::Sessions(s) => self.sessions = s,
                UiEvent::Projects(p) => self.projects = p,
                UiEvent::Skills(sk) => self.skills = sk,
                UiEvent::Artifacts(a) => self.artifacts = a,
                UiEvent::Catalog(c) => self.catalog = c,
                UiEvent::ArtifactHttpUrl { id, url } => {
                    if let Some(a) = self.artifacts.iter_mut().find(|x| x.id == id) {
                        a.http_url = url;
                    }
                }
                UiEvent::AgentConfig { default_backend, agents } => {
                    self.prefs.default_agent = default_backend;
                    self.agent_configs = agents;
                    self.sync_agent_edits();
                }
                UiEvent::SwarmConfig(v) => {
                    self.swarm_config = v;
                    self.sync_swarm_edits();
                }
                UiEvent::LiveConfig { live, keys, running, feature_live_ws } => {
                    self.live_config = live;
                    self.live_keys = keys;
                    self.live_running = running;
                    self.live_feature_ws = feature_live_ws;
                    self.sync_live_edits();
                }
                UiEvent::LiveTranscript { turn_id, role, text, is_final } => {
                    self.apply_live_transcript(turn_id, &role, &text, is_final);
                    tx.scroll_to_bottom("chat-messages");
                }
                UiEvent::ConfirmRequest { req_id, summary, reason } => {
                    self.pending_confirm = Some((req_id, summary, reason));
                }
                UiEvent::ConfirmResolved { req_id } => {
                    if self.pending_confirm.as_ref().is_some_and(|(id, _, _)| id == &req_id) {
                        self.pending_confirm = None;
                    }
                }
                UiEvent::SystemInfo(v) => self.system_info = v,
                UiEvent::Readiness(v) => {
                    self.readiness = v;
                    self.readiness_loading = false;
                }
                UiEvent::AppConfig(v) => self.app_config = v,
                UiEvent::Autostart(v) => {
                    if !self.system_info.is_object() {
                        self.system_info = json!({});
                    }
                    if let Some(m) = self.system_info.as_object_mut() {
                        m.insert("autostart".into(), v);
                    }
                }
                UiEvent::DiagnosticsExported(pretty) => {
                    tx.copy(pretty);
                    self.show_toast("Copied redacted diagnostics JSON");
                }
                UiEvent::ArtifactStorage(v) => self.artifact_storage = v,
                UiEvent::JobsList(jobs) => self.jobs_list = jobs,
                UiEvent::PromptReply { ok, agent, text, err } => {
                    self.prompt_busy = false;
                    let should_speak = std::mem::take(&mut self.speak_next_reply);
                    if ok {
                        self.messages.push(ChatMessage { from_user: false, text: text.clone(), meta: agent, turn_id: 0, attachments: Vec::new() });
                        if should_speak && !text.trim().is_empty() {
                            self.send_rpc(RpcCmd::VoiceSpeak {
                                text,
                                tts_provider: self.prefs.tts_provider.clone(),
                                tts_model: self.prefs.tts_model.clone(),
                                tts_voice: self.prefs.tts_voice.clone(),
                                lang: self.prefs.voice_lang.clone(),
                                sarvam_key: self.prefs.sarvam_key.clone(),
                            });
                        }
                    } else {
                        self.messages.push(ChatMessage { from_user: false, text: format!("Error: {err}"), meta: "error".into(), turn_id: 0, attachments: Vec::new() });
                    }
                    tx.scroll_to_bottom("chat-messages");
                }
                UiEvent::SessionHistory { session_id, title, pinned, summary, notes, turns } => {
                    self.active_session_id = session_id;
                    self.active_session_title = title.clone();
                    self.active_session_pinned = pinned;
                    self.active_session_summary = summary.clone();
                    self.active_session_notes = notes;
                    self.sess_rename_in = TextEdit::new(&title);
                    self.sess_summary_in = TextEdit::new(&summary);
                    self.messages.clear();
                    for (u, a) in turns {
                        if !u.is_empty() { self.messages.push(ChatMessage { from_user: true, text: u, meta: String::new(), turn_id: 0, attachments: Vec::new() }); }
                        if !a.is_empty() { self.messages.push(ChatMessage { from_user: false, text: a, meta: self.active_agent(), turn_id: 0, attachments: Vec::new() }); }
                    }
                    self.active_tab = ActiveTab::Chat;
                    self.chat_mode = "chat".into();
                    tx.scroll_to_bottom("chat-messages");
                }
                UiEvent::SessionExported { markdown } => {
                    tx.copy(markdown);
                    self.show_toast("Copied session Markdown to clipboard");
                }
                UiEvent::PreviewCmd { ok, cmd, err } => {
                    self.preview_open = true;
                    self.preview_cmd = if ok { cmd } else { format!("Error: {err}") };
                }
                UiEvent::JobUpdate(j) => {
                    let was_running_catalog = self.active_job.as_ref().is_some_and(|prev| {
                        prev.id == j.id && prev.artifact_id == "catalog" && prev.status == "running"
                    });
                    if was_running_catalog && j.status != "running" {
                        self.send_rpc(RpcCmd::GetCatalog);
                        if j.status == "done" {
                            self.show_toast(format!("Installed {}", j.label.trim_start_matches("Install ")));
                        } else {
                            let tail = j.logs.last().map(String::as_str).unwrap_or(j.status_line.as_str());
                            self.show_toast(format!("Install failed: {tail}"));
                        }
                    }
                    self.active_job = Some(j);
                }
                UiEvent::FormatsLoaded { ok, data, err } => {
                    self.formats_loading = false;
                    if ok {
                        if let Some(rt) = data.get("js_runtime").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                            self.params_draft.entry("js_runtime".into()).or_insert_with(|| rt.to_string());
                        }
                        self.formats_data = Some(data);
                        self.formats_error.clear();
                    } else {
                        self.formats_error = err;
                    }
                }
                UiEvent::VoiceTranscript { target, ok, text, err } => {
                    self.voice_busy = false;
                    self.mic_levels.clear();
                    if let Ok(mut lv) = self.shared_levels.lock() { lv.clear(); }
                    if !ok {
                        self.voice_status = format!("Mic/STT error: {err}");
                        self.show_toast(format!("Mic/STT error: {err}"));
                    } else if text.is_empty() || text == "No speech detected" {
                        self.voice_status = "No speech detected".into();
                        self.show_toast("No speech detected");
                    } else {
                        match target.as_str() {
                            "voice_test" => {
                                self.voice_test_in = TextEdit::new(&text);
                                self.voice_status = format!("Transcribed: {text}");
                            }
                            "speech_send" => {
                                self.messages.push(ChatMessage { from_user: true, text: text.clone(), meta: "speech".into(), turn_id: 0, attachments: Vec::new() });
                                self.prompt_busy = true;
                                self.speak_next_reply = true;
                                let ag = self.active_agent();
                                let pid = self.active_project_id.clone();
                                self.send_rpc(RpcCmd::SendPrompt { text, agent: ag, project_id: pid, attachments: Vec::new() });
                                tx.scroll_to_bottom("chat-messages");
                            }
                            _ => {
                                let merged = if self.composer.text.trim().is_empty() {
                                    text
                                } else {
                                    format!("{} {text}", self.composer.text.trim())
                                };
                                self.composer = TextEdit::new(&merged);
                            }
                        }
                    }
                }
                UiEvent::VoiceSpeakDone { ok, text, err } => {
                    if ok {
                        self.voice_status = format!("Spoke via {}: \"{text}\"", self.prefs.tts_provider);
                    } else {
                        self.voice_status = format!("TTS error: {err}");
                        self.show_toast(format!("TTS error: {err}"));
                    }
                }
                UiEvent::Toast(m) => self.show_toast(m),
                UiEvent::AttachmentStaged(att) => {
                    self.staging_count = self.staging_count.saturating_sub(1);
                    let name = att.name.clone();
                    if !self.pending_attachments.iter().any(|a| a.path == att.path) {
                        self.pending_attachments.push(att);
                    }
                    self.show_toast(format!("Attached {name}"));
                }
                UiEvent::MentionFiles(files) => {
                    self.mention_files = files;
                }
                UiEvent::PickedPath { target, path } => {
                    match target.as_str() {
                        "chat_attach" => {
                            let name = std::path::Path::new(&path)
                                .file_name().map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.clone());
                            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                            if !self.pending_attachments.iter().any(|a| a.path == path) {
                                self.pending_attachments.push(AttachmentRef { name, path, mime: String::new(), bytes });
                            }
                        }
                        "output_dir" => {
                            self.output_dir_edit = TextEdit::new(&path);
                            self.prefs.output_dir = path;
                            self.prefs.save();
                        }
                        "cfg_outdir" => {
                            self.cfg_outdir = TextEdit::new(&path);
                            self.output_dir_edit = TextEdit::new(&path);
                            self.prefs.output_dir = path;
                            self.prefs.save();
                        }
                        "proj_cwd" => self.proj_cwd = TextEdit::new(&path),
                        fld => {
                            self.params_draft.insert(fld.to_string(), path.clone());
                            self.param_edits.insert(fld.to_string(), TextEdit::new(&path));
                        }
                    }
                }
            }
        }
        had_events
    }

    pub fn seed_demo(&mut self, tab: &str) {
        self.online = true;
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
                crate::models::CatalogRuntime { id: "sherpa-onnx".into(), group: "Inferences".into(), title: "sherpa-onnx v1.13.8".into(), badge: "BINARY".into(), size: "16 MB".into(), kind: "stt+tts+vad+denoise".into(), installed: true, recommended: true, install_cmd: Some("echo install".into()) },
                crate::models::CatalogRuntime { id: "openvino".into(), group: "Inferences".into(), title: "OpenVINO (Iris Xe)".into(), badge: "GPU".into(), size: "~180 MB".into(), kind: "vision+ocr".into(), installed: true, recommended: true, install_cmd: Some("echo install".into()) },
                crate::models::CatalogRuntime { id: "omp".into(), group: "Agents".into(), title: "omp (Oh My Pi)".into(), badge: "BINARY".into(), size: "~45 MB".into(), kind: "agent".into(), installed: true, recommended: true, install_cmd: Some("echo install".into()) },
                crate::models::CatalogRuntime { id: "codex".into(), group: "Agents".into(), title: "codex".into(), badge: "PKG".into(), size: "~35 MB".into(), kind: "agent".into(), installed: false, recommended: true, install_cmd: Some("npm i -g @openai/codex".into()) },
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
            WorkerNode { id: "arch-01".into(), agent: "omp".into(), status: "working".into() },
            WorkerNode { id: "test-02".into(), agent: "codex".into(), status: "done".into() },
        ];
        self.pulses = vec![LinkPulse { from: "parent".into(), to: "arch-01".into(), started_at: 0.0 }];
        self.messages = vec![
            ChatMessage { from_user: true, text: "Fetch formats for this YouTube link and save to ~/Downloads/Vayu".into(), meta: String::new(), turn_id: 0, attachments: Vec::new() },
            ChatMessage { from_user: false, text: "Fetched 20 video and 5 audio formats using node JS runtime. Pick a stream or run Best Available directly — output goes straight to ~/Downloads/Vayu.".into(), meta: "codex".into(), turn_id: 0, attachments: Vec::new() },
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
                    ChatMessage { from_user: true, text: "Summarize both attached documents.".into(), meta: String::new(), turn_id: 0, attachments: sent_atts },
                    ChatMessage { from_user: false, text: "Reviewed both files and extracted the key tables and action items.".into(), meta: "codex".into(), turn_id: 0, attachments: Vec::new() },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_transcript_upserts_by_turn_id_and_role() {
        let (rpc, tx, rx) = crate::rpc::spawn_rpc();
        let mut st = DesktopState::new_with_tx(rpc, rx, tx);
        st.apply_live_transcript(7, "user", "What is", false);
        st.apply_live_transcript(7, "user", "What is on my screen?", true);
        st.apply_live_transcript(7, "model", "A terminal", false);
        st.apply_live_transcript(8, "user", "Stop", true);
        st.apply_live_transcript(7, "model", "A terminal running cargo.", true);

        assert_eq!(st.messages.len(), 3);
        assert_eq!(st.messages[0].text, "What is on my screen?");
        assert_eq!(st.messages[0].turn_id, 7);
        assert_eq!(st.messages[1].text, "A terminal running cargo.");
        assert_eq!(st.messages[1].turn_id, 7);
        assert_eq!(st.messages[2].text, "Stop");
        assert_eq!(st.messages[2].turn_id, 8);
    }
}
