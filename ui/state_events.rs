//! RPC event drain & application state updates (`impl DesktopState::drain_events`).

use rune::{TextEdit, Tx};
use serde_json::{Value, json};
use crate::models::{
    ActiveTab, AttachmentRef, ChatMessage,
};
use crate::rpc::{RpcCmd, UiEvent};
use crate::state::DesktopState;

impl DesktopState {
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
                UiEvent::Status { online, voice, workers, links, note, hud_hidden, live_running } => {
                    let reconnected = online && !self.online;
                    self.online = online;
                    if !(self.voice_state.eq_ignore_ascii_case("CONNECTING") && voice.eq_ignore_ascii_case("IDLE")) {
                        self.voice_state = voice;
                    }
                    // Strictly session-scoped: background workers from other sessions never appear here.
                    self.workers = workers;
                    if self.workers.is_empty() {
                        self.pulses.clear();
                    }
                    for (from, to, seq) in links {
                        if seq > self.last_swarm_link_seq {
                            self.last_swarm_link_seq = seq;
                            self.pulses.push(crate::swarm_view::LinkPulse { from, to, started_at: self.now });
                            if self.pulses.len() > 24 {
                                let drop_n = self.pulses.len() - 24;
                                self.pulses.drain(..drop_n);
                            }
                        }
                    }
                    self.pulses.retain(|p| (self.now - p.started_at).max(0.0) < 2.6);
                    if let Some(h) = hud_hidden {
                        self.hud_hidden = h;
                    }
                    if let Some(lr) = live_running {
                        self.live_running = lr;
                    }
                    self.status_note = note;
                    #[cfg(target_os = "android")]
                    if self.bubble_active {
                        let pay = serde_json::json!({
                            "endpoint": self.prefs.endpoint,
                            "token": self.prefs.token,
                            "runtime": self.prefs.default_agent,
                            "voice": self.voice_state,
                            "workers": self.workers.len(),
                        }).to_string();
                        let _ = crate::android_jni::dispatch_android_cmd("bubble_sync", &pay);
                    }
                    if reconnected {
                        self.send_rpc(RpcCmd::SyncAll);
                    }
                }
                UiEvent::PromptChunk { text } => {
                    if let Some(last) = self.messages.last_mut().filter(|m| !m.from_user && m.meta == "streaming…") {
                        last.text.push_str(&text);
                    } else {
                        self.messages.push(ChatMessage {
                            from_user: false,
                            sender: String::new(),
                            text,
                            meta: "streaming…".into(),
                            turn_id: 0,
                            attachments: Vec::new(),
                            tools: Vec::new(),
                            thought: String::new(),
                            duration_ms: 0,
                            out_tokens: 0,
                        });
                    }
                    tx.scroll_to_bottom("chat-messages");
                }
                UiEvent::PromptThought { text } => {
                    self.live_thought.push_str(&text);
                    if self.live_thought.len() > 6000 {
                        let skip = self.live_thought.len() - 6000;
                        let cut = self.live_thought.char_indices().find(|(i, _)| *i >= skip).map(|(i, _)| i).unwrap_or(0);
                        self.live_thought = self.live_thought[cut..].to_string();
                    }
                }
                UiEvent::PromptToolCall { id, title, status } => {
                    if let Some(slot) = self.live_tools.iter_mut().find(|(k, _, _)| k == &id) {
                        slot.1 = title;
                        slot.2 = status;
                    } else {
                        self.live_tools.push((id, title, status));
                        if self.live_tools.len() > 12 {
                            self.live_tools.remove(0);
                        }
                    }
                }
                UiEvent::PromptUsage { total_tokens } => {
                    self.live_usage_tok = total_tokens;
                }
                UiEvent::PairResult { ok, token, err } => {
                    self.overlays.pair_busy = false;
                    if ok {
                        self.prefs.token = token.clone();
                        self.cfg_token = TextEdit::new(&token).secure();
                        self.prefs.save();
                        self.overlays.pair_code_in.clear();
                        self.overlays.pair_error.clear();
                        self.overlays.pair_sheet = 0;
                        self.overlays.onboarding_step = 1;
                        #[cfg(target_os = "android")]
                        {
                            let pay = serde_json::json!({
                                "endpoint": self.prefs.endpoint,
                                "token": self.prefs.token,
                                "runtime": self.prefs.default_agent,
                            }).to_string();
                            let _ = crate::android_jni::dispatch_android_cmd("sync_prefs", &pay);
                        }
                        #[cfg(target_os = "android")]
                        let _ = crate::android_jni::dispatch_android_cmd("request_permissions", "{}");
                        self.send_rpc(RpcCmd::GetSystemInfo);
                        self.send_rpc(RpcCmd::GetCatalog);
                        self.send_rpc(RpcCmd::SyncAll);
                    } else {
                        self.overlays.pair_error = if err.is_empty() { "Invalid or expired pairing code".into() } else { err };
                    }
                }
                UiEvent::ManualVerifyResult { ok, err } => {
                    self.overlays.pair_busy = false;
                    if ok {
                        self.overlays.pair_error.clear();
                        self.overlays.pair_sheet = 0;
                        self.overlays.onboarding_step = 1;
                        #[cfg(target_os = "android")]
                        let _ = crate::android_jni::dispatch_android_cmd("request_permissions", "{}");
                        self.send_rpc(RpcCmd::GetSystemInfo);
                        self.send_rpc(RpcCmd::GetCatalog);
                        self.send_rpc(RpcCmd::SyncAll);
                    } else {
                        self.overlays.pair_error = if err.is_empty() { "Server rejected credentials".into() } else { err };
                    }
                }
                UiEvent::PairCodeIssued { code, expires_in_sec } => {
                    let ep = self.prefs.endpoint.trim();
                    let cfg_ep = self.cfg_endpoint.text.trim();
                    let srv_ep = self.server_status.get("bind_addr").and_then(Value::as_str).unwrap_or("").trim();
                    let chosen = if !ep.is_empty() && !ep.starts_with("127.0.0.1:") {
                        ep
                    } else if !cfg_ep.is_empty() && !cfg_ep.starts_with("127.0.0.1:") {
                        cfg_ep
                    } else if !srv_ep.is_empty() && !srv_ep.starts_with("127.0.0.1:") && !srv_ep.starts_with("0.0.0.0:") {
                        srv_ep
                    } else if !ep.is_empty() {
                        ep
                    } else {
                        "127.0.0.1:7878"
                    };
                    self.overlays.issued_pair_code = format!("{code} ({}m)", (expires_in_sec + 59) / 60);
                    self.overlays.issued_pair_link = format!("vayu://pair?ep={chosen}&code={code}");
                    self.show_toast(format!("Pairing code: {code}"));
                }
                UiEvent::DaemonAuthUpdated { ok, auth_mode, token, err } => {
                    if ok {
                        if !self.server_status.is_object() {
                            self.server_status = json!({});
                        }
                        if let Some(m) = self.server_status.as_object_mut() {
                            m.insert("auth_mode".into(), json!(auth_mode));
                            m.insert("token_ready".into(), json!(auth_mode == "bearer"));
                        }
                        if let Some(tok) = token {
                            self.prefs.token = tok.clone();
                            self.cfg_token = TextEdit::new(&tok).secure();
                            self.prefs.save();
                        }
                        let msg = if auth_mode == "bearer" {
                            "Server password updated"
                        } else {
                            "Server password cleared (open mode)"
                        };
                        self.show_toast(msg);
                    } else {
                        self.show_toast(format!("Auth update failed: {err}"));
                    }
                }
                UiEvent::HudHidden(h) => self.hud_hidden = h,
                UiEvent::Sessions(s) => self.sessions = s,
                UiEvent::Projects(p) => self.projects = p,
                UiEvent::Skills(sk) => self.skills = sk,
                UiEvent::Artifacts(a) => self.artifacts = a,
                UiEvent::DiscoverArtifacts(items) => self.discover_items = items,
                UiEvent::Catalog(c) => self.catalog = c,
                UiEvent::ArtifactHttpUrl { id, url } => {
                    let mut title = id.clone();
                    if let Some(a) = self.artifacts.iter_mut().find(|x| x.id == id) {
                        a.http_url = url.clone();
                        title = a.name.clone();
                    }
                    if self.pending_open_html.as_deref() == Some(id.as_str()) {
                        self.pending_open_html = None;
                        if !url.is_empty() {
                            crate::rpc::open_html_artifact(&id, &url, &title);
                        }
                    }
                }
                UiEvent::AgentModels { agent, models } => {
                    self.agent_models.insert(agent, models);
                    self.agent_models_loading = false;
                }
                UiEvent::AgentConfig { default_backend, installed_agents, agents } => {
                    self.prefs.default_agent = default_backend;
                    if !installed_agents.is_empty() {
                        self.installed_agents = installed_agents;
                    }
                    self.agent_configs = agents;
                    if !self.autosave_at.contains_key("agent") {
                        self.sync_agent_edits();
                    }
                }
                UiEvent::SwarmConfig(v) => {
                    self.swarm_config = v;
                    if !self.autosave_at.contains_key("swarm") {
                        self.sync_swarm_edits();
                    }
                }
                UiEvent::LiveConfig { live, keys, base_urls, running, camera_on, feature_live_ws } => {
                    // Preserve unsaved live form edits across background SyncAll / LiveStart / LiveCamera refreshes.
                    if !self.live_edits_dirty {
                        self.live_config = live;
                    }
                    self.live_keys = keys;
                    if let Some(map) = base_urls.as_object() {
                        for (name, info) in map {
                            let val = info.get("value").and_then(Value::as_str).unwrap_or("");
                            self.live_base_url_in
                                .entry(name.clone())
                                .or_insert_with(|| TextEdit::new(val));
                        }
                    }
                    self.live_base_urls = base_urls;
                    self.live_running = running;
                    if self.voice_state.eq_ignore_ascii_case("CONNECTING") {
                        self.voice_state = if running { "LISTENING" } else { "IDLE" }.into();
                    }
                    #[cfg(not(target_os = "android"))]
                    {
                        self.live_camera_on = camera_on;
                    }
                    #[cfg(target_os = "android")]
                    if !running {
                        self.live_camera_on = false;
                        let _ = crate::android_jni::dispatch_android_cmd("live_camera_stop", "{}");
                    }
                    #[cfg(target_os = "android")]
                    let _ = camera_on;
                    self.live_feature_ws = feature_live_ws;
                    if !self.live_edits_dirty || self.live_edits.is_empty() {
                        self.sync_live_edits();
                    }
                }
                UiEvent::LiveTranscript { turn_id, role, text, is_final } => {
                    self.apply_live_transcript(turn_id, &role, &text, is_final);
                    tx.scroll_to_bottom("chat-messages");
                }
                UiEvent::Dots(dots) => {
                    self.dots = dots;
                }
                UiEvent::DotDetail(d) => {
                    let same_id = self.orch.dot_detail.get("id") == d.get("id");
                    if let Some(id) = d.get("id").and_then(Value::as_str) {
                        self.orch.selected_dot_id = id.to_string();
                    }
                    self.orch.dot_detail = d;
                    if !same_id || (!self.orch.dot_edits_dirty && !self.autosave_at.contains_key("dot")) {
                        self.orch.sync_dot_edits();
                    }
                }
                UiEvent::DotMemList(rows) => {
                    self.orch.dot_mem = rows;
                }
                UiEvent::RouteConfig(v) => {
                    let incoming_g = v.get("mic_grace_ms").and_then(Value::as_u64).unwrap_or(1800);
                    let cur_matches = self.orch.route_grace_in.text.trim().parse::<u64>().ok() == Some(incoming_g);
                    self.orch.route_config = v;
                    if !self.autosave_at.contains_key("route") && !cur_matches {
                        self.orch.sync_route_edits();
                    }
                }
                UiEvent::ServerStatus(v) => {
                    self.server_status = v;
                }
                UiEvent::ConfirmRequest { req_id, summary, reason, confirm_id, tool, target, kind, options } => {
                    self.pending_confirm = Some(crate::state::PendingConfirm {
                        req_id,
                        summary,
                        reason,
                        confirm_id,
                        tool,
                        target,
                        kind,
                        options,
                    });
                }
                UiEvent::ConfirmResolved { req_id } => {
                    if self.pending_confirm.as_ref().is_some_and(|c| c.req_id == req_id) {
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
                UiEvent::PermissionRules(rules) => self.permission_rules = rules,
                UiEvent::PromptReply { ok, canceled, agent, text, err } => {
                    self.prompt_busy = false;
                    let turn_tok = self.live_usage_tok;
                    let turn_ms = if self.prompt_started_at > 0.0 && self.now >= self.prompt_started_at {
                        ((self.now - self.prompt_started_at) * 1000.0) as u64
                    } else {
                        0
                    };
                    self.last_msg_usage_tok = turn_tok;
                    self.live_usage_tok = 0;
                    let turn_tools = std::mem::take(&mut self.live_tools);
                    let turn_thought = std::mem::take(&mut self.live_thought);
                    self.expanded_tools.remove("live");
                    self.pending_grace = None;
                    let should_speak = std::mem::take(&mut self.speak_next_reply);
                    if canceled {
                        self.show_toast("Canceled before sending");
                    } else if ok {
                        if let Some(last) = self.messages.last_mut().filter(|m| !m.from_user && m.meta == "streaming…") {
                            last.text = text.clone();
                            last.meta = agent;
                            last.tools = turn_tools;
                            last.thought = turn_thought;
                            last.duration_ms = turn_ms;
                            last.out_tokens = turn_tok;
                        } else {
                            self.messages.push(ChatMessage {
                                from_user: false,
                                sender: String::new(),
                                text: text.clone(),
                                meta: agent,
                                turn_id: 0,
                                attachments: Vec::new(),
                                tools: turn_tools,
                                thought: turn_thought,
                                duration_ms: turn_ms,
                                out_tokens: turn_tok,
                            });
                        }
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
                        self.messages.push(ChatMessage {
                            from_user: false,
                            sender: String::new(),
                            text: format!("Error: {err}"),
                            meta: "error".into(),
                            turn_id: 0,
                            attachments: Vec::new(),
                            tools: turn_tools,
                            thought: turn_thought,
                            duration_ms: turn_ms,
                            out_tokens: turn_tok,
                        });
                    }
                    tx.scroll_to_bottom("chat-messages");
                }
                UiEvent::SwarmWorkerSession { worker, messages, turns, output } => {
                    self.focused_worker = Some(worker.clone());
                    self.worker_peek_loading = false;
                    self.worker_peek_text = output;
                    self.active_agent_override = worker.agent.clone();
                    self.messages.clear();
                    self.expanded_tools.remove("worker-terminal");
                    if !messages.is_empty() {
                        self.messages = messages;
                    } else {
                        for (idx, (u, a)) in turns.into_iter().enumerate() {
                            if !u.is_empty() {
                                self.messages.push(ChatMessage { from_user: true, sender: if idx == 0 { "firstmate".into() } else { "user".into() }, text: u, meta: String::new(), turn_id: 0, attachments: Vec::new(), tools: Vec::new(), thought: String::new(), duration_ms: 0, out_tokens: 0 });
                            }
                            if !a.is_empty() {
                                self.messages.push(ChatMessage { from_user: false, sender: worker.id.clone(), text: a, meta: worker.agent.clone(), turn_id: 0, attachments: Vec::new(), tools: Vec::new(), thought: String::new(), duration_ms: 0, out_tokens: 0 });
                            }
                        }
                    }
                    self.active_tab = ActiveTab::Chat;
                    self.chat_mode = "chat".into();
                    tx.scroll_to_bottom("chat-messages");
                }
                UiEvent::SessionHistory { session_id, title, pinned, summary, notes, turns, turn_meta } => {
                    let switching_session = !self.active_session_id.is_empty() && self.active_session_id != session_id;
                    self.active_session_id = session_id;
                    self.active_session_title = title.clone();
                    self.active_session_pinned = pinned;
                    self.active_session_summary = summary.clone();
                    self.active_session_notes = notes;
                    self.focused_worker = None;
                    self.worker_peek_text.clear();
                    self.worker_peek_loading = false;
                    if switching_session {
                        self.workers.clear();
                        self.swarm_zoom = 1.0;
                        self.pulses.clear();
                        self.last_swarm_link_seq = 0;
                    }
                    self.sess_rename_in = TextEdit::new(&title);
                    self.sess_summary_in = TextEdit::new(&summary);
                    self.messages.clear();
                    for (i, (u, a)) in turns.into_iter().enumerate() {
                        let by = turn_meta.get(i).filter(|m| !m.is_empty()).cloned();
                        if !u.is_empty() { self.messages.push(ChatMessage { from_user: true, sender: String::new(), text: u, meta: String::new(), turn_id: 0, attachments: Vec::new(), tools: Vec::new(), thought: String::new(), duration_ms: 0, out_tokens: 0 }); }
                        if !a.is_empty() { self.messages.push(ChatMessage { from_user: false, sender: String::new(), text: a, meta: by.unwrap_or_else(|| self.active_agent()), turn_id: 0, attachments: Vec::new(), tools: Vec::new(), thought: String::new(), duration_ms: 0, out_tokens: 0 }); }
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
                    let prev_running = self.active_job.as_ref().filter(|prev| {
                        prev.id == j.id && prev.status == "running"
                    });
                    let was_catalog = prev_running.is_some_and(|p| p.artifact_id == "catalog");
                    let was_auth = prev_running.is_some_and(|p| p.artifact_id == "agent_auth");
                    let was_update = prev_running.is_some_and(|p| p.artifact_id == "self_update");
                    if (was_catalog || was_auth || was_update) && j.status != "running" {
                        if was_update {
                            self.send_rpc(RpcCmd::GetSystemInfo);
                        } else {
                            self.send_rpc(RpcCmd::GetCatalog);
                        }
                        if j.status == "done" {
                            let msg = if was_update {
                                "Updated vayu via mise".to_string()
                            } else if was_auth {
                                format!("Signed in to {}", j.action_id)
                            } else {
                                format!("Installed {}", j.label.trim_start_matches("Install "))
                            };
                            self.show_toast(msg);
                        } else {
                            let tail = j.logs.last().map(String::as_str).unwrap_or(j.status_line.as_str());
                            let kind = if was_update { "Update" } else if was_auth { "Sign-in" } else { "Install" };
                            self.show_toast(format!("{kind} failed: {tail}"));
                        }
                    }
                    #[cfg(target_os = "android")]
                    if j.artifact_id == "agent_auth" && j.status == "running" {
                        let prev_len = self.active_job.as_ref()
                            .filter(|p| p.id == j.id)
                            .map(|p| p.logs.len())
                            .unwrap_or(0);
                        for line in j.logs.iter().skip(prev_len) {
                            if let Some(start) = line.find("https://") {
                                let rest = &line[start..];
                                let end = rest.find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ')').unwrap_or(rest.len());
                                let pay = serde_json::json!({ "url": &rest[..end] }).to_string();
                                let _ = crate::android_jni::dispatch_android_cmd("open_external", &pay);
                                break;
                            }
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
                UiEvent::VoiceTranscript { target, ok, text, err, keep_listening } => {
                    let was_listening = self.voice_busy;
                    let keep_open = ok && keep_listening && was_listening;
                    let is_empty = text.is_empty() || text == "No speech detected";
                    if !keep_open {
                        self.voice_busy = false;
                        self.mic_levels.clear();
                        if let Ok(mut lv) = self.shared_levels.lock() { lv.clear(); }
                    }
                    if !ok {
                        self.voice_status = format!("Mic/STT error: {err}");
                        self.show_toast(format!("Mic/STT error: {err}"));
                    } else if is_empty {
                        if keep_open {
                            self.voice_status = "Listening…".into();
                        } else {
                            self.voice_status = "No speech detected".into();
                            self.show_toast("No speech detected");
                        }
                    } else {
                        match target.as_str() {
                            "voice_test" => {
                                self.voice_test_in = TextEdit::new(&text);
                                self.voice_status = format!("Transcribed: {text}");
                            }
                            "mic_send" | "speech_send" => {
                                let dot_target = if self.active_dot_id.trim().is_empty() {
                                    "firstmate".to_string()
                                } else {
                                    self.active_dot_id.clone()
                                };
                                let job_id = format!("gr_{}", (self.now * 1000.0) as u64);
                                self.messages.push(ChatMessage { from_user: true, sender: String::new(), text: text.clone(), meta: format!("→ {dot_target}"), turn_id: 0, attachments: Vec::new(), tools: Vec::new(), thought: String::new(), duration_ms: 0, out_tokens: 0 });
                                self.prompt_busy = true;
                                self.prompt_started_at = self.now;
                                self.speak_next_reply = true;
                                self.pending_grace = Some((job_id.clone(), dot_target.clone(), text.clone()));
                                let ag = self.active_agent();
                                let pid = self.active_project_id.clone();
                                let ui_plugin = (self.orch.ui_mode == "openui").then(|| "openui".to_string());
                                self.send_rpc(RpcCmd::SendPrompt {
                                    text,
                                    agent: ag,
                                    project_id: pid,
                                    attachments: Vec::new(),
                                    dot_id: dot_target,
                                    grace_ms: 1800,
                                    job_id,
                                    ui_plugin,
                                });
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
                    #[cfg(not(target_os = "android"))]
                    if keep_open && (target == "composer" || (target == "speech_send" && is_empty)) {
                        self.send_rpc(RpcCmd::VoiceListen {
                            target,
                            stt_provider: self.prefs.stt_provider.clone(),
                            stt_model: self.prefs.stt_model.clone(),
                            lang: self.prefs.voice_lang.clone(),
                            sarvam_key: self.prefs.sarvam_key.clone(),
                            seconds: if self.overlays.call_mode_open { 6 } else { 4 },
                        });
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
                        "live_attach" => {
                            self.send_rpc(RpcCmd::LiveSendFile { path });
                        }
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

}
