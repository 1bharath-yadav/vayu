//! Central desktop app state (`DesktopState`) + RPC event dispatcher + demo snapshots.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::sync::mpsc::Receiver;

use rune::TextEdit;
use serde_json::{Value, json};

use crate::models::{
    ActiveTab, ArtifactItem, AttachmentRef, CatalogData, ChatMessage, ComposerPopover, JobItem,
    ProjectItem, SessionItem, SettingsSubTab, SkillItem, UiPrefs,
};
use crate::rpc::{RpcClient, RpcCmd, UiEvent};
use crate::swarm_view::{LinkPulse, WorkerNode};

pub const AGENTS: &[&str] = &["codex", "claude", "opencode", "omp", "agy"];

#[derive(Debug, Clone)]
pub struct PendingConfirm {
    pub req_id: String,
    pub summary: String,
    pub reason: String,
    pub confirm_id: Option<String>,
    pub tool: Option<String>,
    pub target: Option<String>,
    pub kind: Option<String>,
    pub options: Vec<String>,
}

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
    pub bubble_active: bool,
    pub active_tab: ActiveTab,
    pub settings_tab: SettingsSubTab,
    pub sidebar_open: bool,
    pub search_input: TextEdit,
    pub toast: String,
    pub toast_until: f64,
    pub overlays: crate::ui_overlays::UiOverlays,

    // Chat & Swarm
    pub chat_mode: String, // "chat" | "swarm"
    pub messages: Vec<ChatMessage>,
    pub composer: TextEdit,
    pub composer_popover: ComposerPopover,
    pub proj_search: TextEdit,
    pub model_search: TextEdit,
    pub agent_models: std::collections::BTreeMap<String, Vec<(String, String)>>,
    pub agent_models_loading: bool,
    pub quoted_reply: Option<(String, String)>,
    pub mention_files: Vec<String>,
    pub last_mention_query: String,
    pub thinking_expanded: bool,
    pub staging_count: usize,
    pub pending_attachments: Vec<AttachmentRef>,
    pub prompt_busy: bool,
    pub prompt_started_at: f64,
    pub live_tools: Vec<(String, String, String)>,
    pub live_thought: String,
    pub expanded_tools: std::collections::BTreeSet<String>,
    pub live_usage_tok: u64,
    pub last_msg_usage_tok: u64,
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
    pub swarm_zoom: f32,
    pub pulses: Vec<LinkPulse>,
    pub last_swarm_link_seq: u64,
    pub focused_worker: Option<WorkerNode>,
    pub worker_peek_text: String,
    pub worker_peek_loading: bool,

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
    pub artifact_filter_open: bool,
    pub artifact_discover_open: bool,
    pub discover_items: Vec<Value>,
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
    pub installed_agents: Vec<String>,
    pub agent_edits: BTreeMap<String, TextEdit>,
    pub swarm_config: Value,
    pub swarm_edits: BTreeMap<String, TextEdit>,
    pub live_config: Value,
    pub live_keys: Value,
    pub live_base_urls: Value,
    pub live_running: bool,
    pub live_camera_on: bool,
    pub live_feature_ws: bool,
    pub live_edits: BTreeMap<String, TextEdit>,
    pub live_edits_dirty: bool,
    pub live_key_in: BTreeMap<String, TextEdit>,
    pub live_base_url_in: BTreeMap<String, TextEdit>,
    pub autosave_at: BTreeMap<&'static str, f64>,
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
    pub permission_rules: Vec<(String, String, bool)>,
    pub proj_edit_id: Option<String>,
    pub dots: Vec<Value>,
    pub active_dot_id: String,
    pub pending_grace: Option<(String, String, String)>, // (job_id, target, text)
    pub pending_open_html: Option<String>,
    pub server_status: Value,
    pub orch: crate::settings_orchestration::OrchestrationState,
    pub pending_confirm: Option<PendingConfirm>,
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
            bubble_active: false,
            active_tab: ActiveTab::Chat,
            settings_tab: SettingsSubTab::Home,
            sidebar_open: true,
            search_input: TextEdit::new(""),
            toast: String::new(),
            toast_until: 0.0,
            overlays: crate::ui_overlays::UiOverlays::default(),
            chat_mode: "chat".into(),
            messages: Vec::new(),
            composer: TextEdit::new(""),
            composer_popover: ComposerPopover::None,
            proj_search: TextEdit::new(""),
            model_search: TextEdit::new(""),
            agent_models: std::collections::BTreeMap::new(),
            agent_models_loading: false,
            quoted_reply: None,
            mention_files: Vec::new(),
            last_mention_query: String::new(),
            thinking_expanded: false,
            staging_count: 0,
            pending_attachments: Vec::new(),
            prompt_busy: false,
            prompt_started_at: 0.0,
            live_tools: Vec::new(),
            live_thought: String::new(),
            expanded_tools: std::collections::BTreeSet::new(),
            live_usage_tok: 0,
            last_msg_usage_tok: 0,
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
            swarm_zoom: 1.0,
            pulses: Vec::new(),
            last_swarm_link_seq: 0,
            focused_worker: None,
            worker_peek_text: String::new(),
            worker_peek_loading: false,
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
            artifact_filter_open: false,
            artifact_discover_open: false,
            discover_items: Vec::new(),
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
            installed_agents: Vec::new(),
            agent_edits: BTreeMap::new(),
            swarm_config: json!({}),
            swarm_edits: BTreeMap::new(),
            live_config: json!({
                "enabled": false,
                "provider": "gemini",
                "model": "gemini-4-live",
                "agent": "codex",
                "agent_profiles": {},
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
            live_base_urls: json!({}),
            live_running: false,
            live_camera_on: false,
            live_feature_ws: false,
            live_edits: BTreeMap::new(),
            live_edits_dirty: false,
            live_key_in: BTreeMap::new(),
            live_base_url_in: BTreeMap::new(),
            autosave_at: BTreeMap::new(),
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
            permission_rules: Vec::new(),
            proj_edit_id: None,
            dots: Vec::new(),
            active_dot_id: "firstmate".into(),
            pending_grace: None,
            pending_open_html: None,
            server_status: json!({}),
            orch: crate::settings_orchestration::OrchestrationState::default(),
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
            "model", "fallback_model", "profile", "service_tier", "tools", "allowed_tools",
            "disallowed_tools", "local_provider", "max_time", "max_cost", "max_budget_usd",
            "session_dir", "print_timeout", "project", "agent", "cwd", "append_system_prompt",
            "extra_args", "add_dirs",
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

    /// Active live label shown beside Copy/Quote on live assistant replies.
    pub fn current_live_meta(&self) -> String {
        let provider = self
            .live_config
            .get("provider")
            .and_then(Value::as_str)
            .unwrap_or("gemini");
        if provider == "agent" {
            let ag = self
                .live_config
                .get("agent")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("codex");
            ag.to_string()
        } else {
            self.live_config
                .get("model")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("gemini-4-live")
                .to_string()
        }
    }

    /// Upsert a streaming or finalized live transcript bubble keyed by `(turn_id, from_user)`.
    pub fn apply_live_transcript(&mut self, turn_id: u64, role: &str, text: &str, is_final: bool) {
        let from_user = role.eq_ignore_ascii_case("user");
        let meta = if from_user {
            if is_final { "live" } else { "live…" }.to_string()
        } else {
            let model = self.current_live_meta();
            if is_final { model } else { format!("{model}…") }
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
                sender: String::new(),
                text: text.to_string(),
                meta,
                turn_id,
                attachments: Vec::new(),
                tools: Vec::new(),
                thought: String::new(),
                duration_ms: 0,
                out_tokens: 0,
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
        let profiles = m.and_then(|o| o.get("agent_profiles")).and_then(Value::as_object);
        for agent in ["codex", "claude", "opencode", "omp", "agy"] {
            let p = profiles.and_then(|pm| pm.get(agent)).and_then(Value::as_object);
            let pm = p.and_then(|o| o.get("model")).and_then(Value::as_str).unwrap_or("");
            let pe = p
                .and_then(|o| o.get("extra_args"))
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            self.live_edits.insert(format!("agent_model_{agent}"), TextEdit::new(pm));
            self.live_edits.insert(format!("agent_extra_{agent}"), TextEdit::new(&pe));
        }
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
        self.autosave_at.remove("agent");
        self.apply_agent_edits();
        self.send_rpc(RpcCmd::SaveAgentConfig {
            default_backend: self.prefs.default_agent.clone(),
            agents: self.agent_configs.clone(),
        });
    }

    pub fn apply_agent_edits(&mut self) {
        let ag = self.selected_agent_cfg.clone();
        if !self.agent_configs.is_object() { self.agent_configs = json!({}); }
        let Some(root) = self.agent_configs.as_object_mut() else { return; };
        let entry = root.entry(ag).or_insert_with(|| json!({}));
        let Some(m) = entry.as_object_mut() else { return; };
        for (k, ed) in &self.agent_edits {
            let txt = ed.text.trim();
            if matches!(k.as_str(), "extra_args" | "add_dirs" | "allowed_tools" | "disallowed_tools") {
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
        self.workers.clear();
        self.swarm_zoom = 1.0;
        self.pulses.clear();
        self.last_swarm_link_seq = 0;
        self.focused_worker = None;
        self.worker_peek_text.clear();
        self.worker_peek_loading = false;
    }

    pub fn send_rpc(&self, cmd: RpcCmd) {
        self.rpc.send(&self.prefs.endpoint, &self.prefs.token, cmd);
    }

    pub fn show_toast(&mut self, msg: impl Into<String>) {
        let s = msg.into();
        self.toast = s.clone();
        self.toast_until = self.now + 3.2;
        self.overlays.push_toast(s, self.now);
    }

    pub fn selected_artifact(&self) -> Option<&ArtifactItem> {
        self.artifacts.iter().find(|a| a.id == self.selected_artifact_id)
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
        // Ensure empty Status clears old swarm workers & pulses cleanly.
        st.workers.push(WorkerNode { id: "old-w".into(), agent: "codex".into(), status: "working".into(), session_id: "s-old".into(), parent_id: String::new(), task: String::new(), stalled: false });
        st.pulses.push(LinkPulse { from: "firstmate".into(), to: "old-w".into(), started_at: 1.0 });
        st.clear_active_session();
        assert!(st.workers.is_empty());
        assert!(st.pulses.is_empty());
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

    #[test]
    fn live_transcript_meta_uses_active_agent_when_provider_is_agent() {
        let (rpc, tx, rx) = crate::rpc::spawn_rpc();
        let mut st = DesktopState::new_with_tx(rpc, rx, tx);
        st.live_config = json!({
            "provider": "agent",
            "agent": "agy",
            "model": "gemini-4-live"
        });
        st.apply_live_transcript(1, "model", "Done.", true);
        assert_eq!(st.messages[0].meta, "agy");

        st.live_config["provider"] = json!("gemini");
        st.apply_live_transcript(2, "model", "Hello", false);
        assert_eq!(st.messages[1].meta, "gemini-4-live…");
    }
}
