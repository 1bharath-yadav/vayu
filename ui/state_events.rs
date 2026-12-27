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

}
