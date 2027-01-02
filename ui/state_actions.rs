//! Agent effort, permission mode, composer trigger, and artifact/preset helpers for `DesktopState`.

use rune::TextEdit;
use serde_json::{Value, json};

use crate::rpc::RpcCmd;
use crate::state::DesktopState;

impl DesktopState {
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

    pub fn current_agent_model(&self) -> String {
        let ag = self.active_agent();
        self.agent_configs
            .get(&ag)
            .and_then(|o| o.get("model"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string()
    }

    pub fn set_active_agent_model(&mut self, model: &str) {
        let ag = self.active_agent();
        if !self.agent_configs.is_object() {
            self.agent_configs = json!({});
        }
        if let Some(root) = self.agent_configs.as_object_mut() {
            let entry = root.entry(ag).or_insert_with(|| json!({}));
            if let Some(m) = entry.as_object_mut() {
                m.insert("model".into(), Value::String(model.trim().to_string()));
            }
        }
        self.send_rpc(RpcCmd::SaveAgentConfig {
            default_backend: self.prefs.default_agent.clone(),
            agents: self.agent_configs.clone(),
        });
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

    /// Returns `(config_field, heading, options)` matching each agent CLI's real permission/mode flag.
    pub fn agent_perm_spec(&self) -> (&'static str, &'static str, &'static [(&'static str, &'static str, &'static str)]) {
        match self.active_agent().as_str() {
            "codex" => (
                "approval_policy",
                "Codex approval",
                &[
                    ("untrusted", "Untrusted", "Ask before every command"),
                    ("on-failure", "On failure", "Run in sandbox, ask on failure"),
                    ("on-request", "On request", "Ask when leaving sandbox"),
                    ("never", "Never", "Never prompt for approval"),
                ],
            ),
            "claude" => (
                "permission_mode",
                "Claude permissions",
                &[
                    ("default", "Default", "Prompt before edits and commands"),
                    ("acceptEdits", "Accept edits", "Auto-accept file edits"),
                    ("plan", "Plan", "Read-only planning mode"),
                    ("bypassPermissions", "Bypass", "Skip all permission prompts"),
                ],
            ),
            "omp" => (
                "approval_mode",
                "OMP approval",
                &[
                    ("always-ask", "Always ask", "Prompt before tools"),
                    ("write", "Write", "Auto-approve edits"),
                    ("yolo", "YOLO", "Skip all approval prompts"),
                ],
            ),
            "opencode" => (
                "mode",
                "OpenCode mode",
                &[
                    ("plan", "Plan", "Read-only planning"),
                    ("build", "Build", "Edit and run tools"),
                ],
            ),
            _ => (
                "mode",
                "Agent mode",
                &[
                    ("plan", "Plan", "Read-only planning"),
                    ("agent", "Agent", "Execute edits and commands"),
                ],
            ),
        }
    }

    pub fn current_agent_perm(&self) -> String {
        let (field, _, opts) = self.agent_perm_spec();
        let ag = self.active_agent();
        self.agent_configs
            .get(&ag)
            .and_then(|o| o.get(field))
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .map(String::from)
            .unwrap_or_else(|| opts.first().map(|o| o.0.to_string()).unwrap_or_default())
    }

    pub fn current_agent_perm_label(&self) -> &'static str {
        let cur = self.current_agent_perm();
        let (_, _, opts) = self.agent_perm_spec();
        opts.iter().find(|o| o.0 == cur).map(|o| o.1).unwrap_or("Default")
    }

    pub fn set_active_agent_perm(&mut self, value: &str) {
        let (field, _, _) = self.agent_perm_spec();
        let ag = self.active_agent();
        if !self.agent_configs.is_object() {
            self.agent_configs = json!({});
        }
        if let Some(root) = self.agent_configs.as_object_mut() {
            let entry = root.entry(ag).or_insert_with(|| json!({}));
            if let Some(m) = entry.as_object_mut() {
                m.insert(field.into(), Value::String(value.to_string()));
            }
        }
        self.send_rpc(RpcCmd::SaveAgentConfig {
            default_backend: self.prefs.default_agent.clone(),
            agents: self.agent_configs.clone(),
        });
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

    /// Schedule a debounced auto-save for a settings group (`"live"`, `"agent"`, `"swarm"`, `"shortcuts"`, `"route"`, `"dot"`).
    pub fn schedule_autosave(&mut self, key: &'static str) {
        self.autosave_at.insert(key, self.now + 0.45);
    }

    /// Flush any debounced auto-save timers whose deadline has passed.
    pub fn flush_autosaves(&mut self, now: f64) {
        if self.autosave_at.is_empty() {
            return;
        }
        let due: Vec<&'static str> = self
            .autosave_at
            .iter()
            .filter_map(|(&k, &at)| (now >= at).then_some(k))
            .collect();
        for key in due {
            self.autosave_at.remove(key);
            match key {
                "live" => crate::settings_live::save_live_config_now(self),
                "agent" => {
                    self.apply_agent_edits();
                    self.send_rpc(RpcCmd::SaveAgentConfig {
                        default_backend: self.prefs.default_agent.clone(),
                        agents: self.agent_configs.clone(),
                    });
                }
                "swarm" => {
                    self.apply_swarm_edits();
                    self.send_rpc(RpcCmd::SaveSwarmConfig(self.swarm_config.clone()));
                }
                "shortcuts" => {
                    self.prefs.quick_entry_shortcut = self.shortcut_quick_in.text.trim().to_string();
                    self.prefs.dictation_shortcut = self.shortcut_dict_in.text.trim().to_string();
                    self.prefs.save();
                }
                "route" => crate::settings_dots::save_route_config_now(self),
                "dot" => {
                    let patch = self.orch.build_dot_patch();
                    self.send_rpc(RpcCmd::UpdateDot(patch));
                }
                _ => {}
            }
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

    /// Opens an HTML dashboard directly in WebView/browser without bouncing through an
    /// intermediate Artifacts page or an extra "Open" button.
    pub fn open_html_direct(&mut self, id: &str) {
        if let Some(art) = self.artifacts.iter().find(|a| a.id == id)
            && !art.http_url.is_empty()
        {
            crate::rpc::open_html_artifact(&art.id, &art.http_url, &art.name);
            return;
        }
        self.pending_open_html = Some(id.to_string());
        self.send_rpc(RpcCmd::GetArtifact(id.to_string()));
    }

    pub fn open_artifact(&mut self, id: &str) {
        if let Some(art) = self.artifacts.iter().find(|a| a.id == id).cloned()
            && art.has_html
            && art.concepts().is_empty()
        {
            self.open_html_direct(&art.id);
            return;
        }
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
            if art.concepts().is_empty() {
                if let Some(first_a) = art.actions().first().and_then(|a| a.get("id")).and_then(Value::as_str) {
                    self.selected_action_id = first_a.to_string();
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
}
