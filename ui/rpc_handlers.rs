//! Daemon JSON-line RPC command handlers (split from `rpc.rs`).

use std::sync::mpsc::Sender;
use std::time::Duration;

use serde_json::{Value, json};

use crate::models::{
    AttachmentRef, parse_artifacts, parse_catalog, parse_job, parse_projects, parse_sessions,
    parse_skills, parse_workers,
};
use crate::rpc::{RpcCmd, UiEvent, pick_native_path, rpc_call, rpc_call_stream};

fn parse_permission_rules(r: &Value) -> Vec<(String, String, bool)> {
    r.get("rules")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let tool = x.get("tool").and_then(Value::as_str)?.to_string();
                    let target = x.get("target").and_then(Value::as_str)?.to_string();
                    let allow = x.get("allow").and_then(Value::as_bool).unwrap_or(true);
                    Some((tool, target, allow))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn handle_cmd(ep: &str, tok: &str, cmd: RpcCmd, ev_tx: &Sender<UiEvent>) {
    let Some(cmd) = crate::rpc_dots::handle_dot_cmd(ep, tok, cmd, ev_tx) else {
        return;
    };
    match cmd {
        RpcCmd::Ping => match rpc_call(ep, tok, "state", json!({})) {
            Ok(res) => {
                let voice = res.get("voice").and_then(Value::as_str).unwrap_or("IDLE").to_string();
                let workers = parse_workers(&res);
                let links = res.get("links").and_then(Value::as_array).map(|arr| {
                    arr.iter().filter_map(|l| {
                        Some((
                            l.get("from")?.as_str()?.to_string(),
                            l.get("to")?.as_str()?.to_string(),
                            l.get("seq")?.as_u64()?,
                        ))
                    }).collect()
                }).unwrap_or_default();
                let hud_hidden = res.get("hud_hidden").and_then(Value::as_bool);
                let live_running = res.get("live_running").and_then(Value::as_bool);
                let _ = ev_tx.send(UiEvent::Status { online: true, voice, workers, links, note: "Connected".into(), hud_hidden, live_running });
            }
            Err(e) => {
                let _ = ev_tx.send(UiEvent::Status { online: false, voice: "OFFLINE".into(), workers: Vec::new(), links: Vec::new(), note: e, hud_hidden: None, live_running: Some(false) });
            }
        },
        RpcCmd::SyncAll => {
            handle_cmd(ep, tok, RpcCmd::Ping, ev_tx);
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "list_projects", json!({})) { let _ = ev_tx.send(UiEvent::Projects(parse_projects(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "list_skills", json!({})) { let _ = ev_tx.send(UiEvent::Skills(parse_skills(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "discover_artifacts", json!({}))
                && let Some(arr) = r.get("artifacts").and_then(Value::as_array)
            {
                let _ = ev_tx.send(UiEvent::DiscoverArtifacts(arr.clone()));
            }
            if let Ok(r) = rpc_call(ep, tok, "get_agent_config", json!({})) {
                let db = r.get("default_backend").and_then(Value::as_str).unwrap_or("codex").to_string();
                let ag = r.get("agents").cloned().unwrap_or(json!({}));
                let installed: Vec<String> = r
                    .get("installed_agents")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default();
                let _ = ev_tx.send(UiEvent::AgentConfig { default_backend: db, installed_agents: installed, agents: ag });
            }
            if let Ok(r) = rpc_call(ep, tok, "get_swarm_config", json!({})) {
                let _ = ev_tx.send(UiEvent::SwarmConfig(r.get("swarm").cloned().unwrap_or(json!({}))));
            }
            if let Ok(r) = rpc_call(ep, tok, "get_live_config", json!({})) {
                let _ = ev_tx.send(UiEvent::LiveConfig {
                    live: r.get("live").cloned().unwrap_or(json!({})),
                    keys: r.get("keys").cloned().unwrap_or(json!({})),
                    base_urls: r.get("base_urls").cloned().unwrap_or(json!({})),
                    running: r.get("running").and_then(Value::as_bool).unwrap_or(false),
                    camera_on: r.get("camera_on").and_then(Value::as_bool).unwrap_or(false),
                    feature_live_ws: r.get("feature_live_ws").and_then(Value::as_bool).unwrap_or(false),
                });
            }
            if let Ok(r) = rpc_call(ep, tok, "get_catalog", json!({})) {
                let _ = ev_tx.send(UiEvent::Catalog(parse_catalog(&r)));
            }
            if let Ok(r) = rpc_call(ep, tok, "get_app_config", json!({})) {
                let _ = ev_tx.send(UiEvent::AppConfig(r));
            }
            if let Ok(r) = rpc_call(ep, tok, "get_system_info", json!({})) {
                let _ = ev_tx.send(UiEvent::SystemInfo(r));
            }
            if let Ok(r) = rpc_call(ep, tok, "artifact_storage", json!({})) {
                let _ = ev_tx.send(UiEvent::ArtifactStorage(r));
            }
            if let Ok(r) = rpc_call(ep, tok, "list_dots", json!({})) {
                let dots = r.get("dots").and_then(Value::as_array).cloned().unwrap_or_default();
                let _ = ev_tx.send(UiEvent::Dots(dots));
            }
            if let Ok(r) = rpc_call(ep, tok, "server_status", json!({})) {
                let _ = ev_tx.send(UiEvent::ServerStatus(r));
            }
            if let Ok(r) = rpc_call(ep, tok, "list_jobs", json!({})) {
                let jobs = r.get("jobs").and_then(Value::as_array)
                    .map(|a| a.iter().map(parse_job).collect()).unwrap_or_default();
                let _ = ev_tx.send(UiEvent::JobsList(jobs));
            }
            if let Ok(r) = rpc_call(ep, tok, "list_permission_rules", json!({})) {
                let _ = ev_tx.send(UiEvent::PermissionRules(parse_permission_rules(&r)));
            }
        }
        RpcCmd::SendPrompt { text, agent, project_id, attachments, dot_id, grace_ms, job_id, ui_plugin } => {
            let mut p = json!({ "prompt": text, "stream": true });
            if !agent.is_empty() { p["agent"] = json!(agent); }
            if !project_id.is_empty() { p["project_id"] = json!(project_id); }
            if !attachments.is_empty() { p["attachments"] = json!(attachments); }
            if !dot_id.is_empty() { p["dot_id"] = json!(dot_id); }
            if grace_ms > 0 { p["grace_ms"] = json!(grace_ms); }
            if !job_id.is_empty() { p["job_id"] = json!(job_id); }
            if let Some(up) = ui_plugin.filter(|s| !s.is_empty()) { p["ui_plugin"] = json!(up); }
            let tx_ev = ev_tx.clone();
            match rpc_call_stream(ep, tok, "prompt", p, move |kind, v| match kind {
                "chunk" => {
                    if let Some(txt) = v.get("text").and_then(Value::as_str) {
                        let _ = tx_ev.send(UiEvent::PromptChunk { text: txt.to_string() });
                    }
                }
                "thought" => {
                    if let Some(txt) = v.get("text").and_then(Value::as_str) {
                        let _ = tx_ev.send(UiEvent::PromptThought { text: txt.to_string() });
                    }
                }
                "tool_call" => {
                    let id = v.get("tool_id").and_then(Value::as_str).unwrap_or("tool").to_string();
                    let title = v.get("title").and_then(Value::as_str).unwrap_or("tool").to_string();
                    let status = v.get("status").and_then(Value::as_str).unwrap_or("running").to_string();
                    let _ = tx_ev.send(UiEvent::PromptToolCall { id, title, status });
                }
                "usage" => {
                    let out = v.get("output_tokens").and_then(Value::as_u64).unwrap_or(0);
                    let tok = if out > 0 {
                        out
                    } else {
                        v.get("total_tokens").and_then(Value::as_u64).unwrap_or(0)
                    };
                    if tok > 0 {
                        let _ = tx_ev.send(UiEvent::PromptUsage { total_tokens: tok });
                    }
                }
                "confirm_request" => {
                    let req_id = v.get("req_id").and_then(Value::as_str).unwrap_or("").to_string();
                    if !req_id.is_empty() {
                        let summary = v.get("summary").and_then(Value::as_str).unwrap_or("").to_string();
                        let reason = v.get("reason").and_then(Value::as_str).unwrap_or("").to_string();
                        let confirm_id = v.get("confirm_id").and_then(Value::as_str).map(String::from);
                        let tool = v.get("tool").and_then(Value::as_str).map(String::from);
                        let target = v.get("target").and_then(Value::as_str).map(String::from);
                        let kind = v.get("kind").and_then(Value::as_str).map(String::from);
                        let options = v.get("options")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                            .unwrap_or_default();
                        let _ = tx_ev.send(UiEvent::ConfirmRequest {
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
                }
                "confirm_resolved" => {
                    if let Some(req_id) = v.get("req_id").and_then(Value::as_str) {
                        let _ = tx_ev.send(UiEvent::ConfirmResolved { req_id: req_id.to_string() });
                    }
                }
                _ => {}
            }) {
                Ok(r) => {
                    let canceled = r.get("canceled").and_then(Value::as_bool).unwrap_or(false);
                    let reply = r.get("reply").and_then(Value::as_str).unwrap_or("").to_string();
                    let ag = r.get("agent").and_then(Value::as_str).unwrap_or(&agent).to_string();
                    let _ = ev_tx.send(UiEvent::PromptReply { ok: true, canceled, agent: ag, text: reply, err: String::new() });
                }
                Err(e) => {
                    let _ = ev_tx.send(UiEvent::PromptReply { ok: false, canceled: false, agent, text: String::new(), err: e });
                }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::NewSession { project_id } => {
            let mut p = json!({});
            if !project_id.is_empty() { p["project_id"] = json!(project_id); }
            let _ = rpc_call(ep, tok, "reset_session", p);
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::SwitchSession(id) => {
            if let Ok(r) = rpc_call(ep, tok, "switch_session", json!({ "session_id": id })) {
                let turns = r.get("history").and_then(Value::as_array).map(|a| {
                    a.iter().filter_map(|p| {
                        let arr = p.as_array()?;
                        Some((arr.first()?.as_str()?.to_string(), arr.get(1)?.as_str().unwrap_or("").to_string()))
                    }).collect()
                }).unwrap_or_default();
                let title = r.get("title").and_then(Value::as_str).unwrap_or("").to_string();
                let pinned = r.get("pinned").and_then(Value::as_bool).unwrap_or(false);
                let summary = r.get("summary").and_then(Value::as_str).unwrap_or("").to_string();
                let notes = r.get("notes").and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default();
                let turn_meta = parse_turn_meta(&r);
                let _ = ev_tx.send(UiEvent::SessionHistory { session_id: id, title, pinned, summary, notes, turns, turn_meta });
            }
        }
        RpcCmd::DeleteSession(id) => {
            let _ = rpc_call(ep, tok, "delete_session", json!({ "session_id": id }));
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::RenameSession { id, title } => {
            match rpc_call(ep, tok, "rename_session", json!({ "session_id": id, "title": title })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Session renamed".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Rename failed: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::PinSession { id, pinned } => {
            match rpc_call(ep, tok, "pin_session", json!({ "session_id": id, "pinned": pinned })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast(if pinned { "Pinned session" } else { "Unpinned session" }.into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Pin failed: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::UpdateSessionMemory { id, summary, add_note, remove_note_idx } => {
            let mut p = json!({ "session_id": id });
            if let Some(s) = summary { p["summary"] = json!(s); }
            if let Some(n) = add_note { p["add_note"] = json!(n); }
            if let Some(idx) = remove_note_idx { p["remove_note_idx"] = json!(idx); }
            match rpc_call(ep, tok, "update_session_memory", p) {
                Ok(r) => {
                    if let Some(rec) = r.get("session") {
                        let sid = rec.get("id").and_then(Value::as_str).unwrap_or(&id).to_string();
                        let title = rec.get("title").and_then(Value::as_str).unwrap_or("").to_string();
                        let pinned = rec.get("pinned").and_then(Value::as_bool).unwrap_or(false);
                        let sum = rec.get("summary").and_then(Value::as_str).unwrap_or("").to_string();
                        let notes = rec.get("notes").and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                            .unwrap_or_default();
                        let turns = rec.get("history").and_then(Value::as_array).map(|a| {
                            a.iter().filter_map(|p| {
                                let arr = p.as_array()?;
                                Some((arr.first()?.as_str()?.to_string(), arr.get(1)?.as_str().unwrap_or("").to_string()))
                            }).collect()
                        }).unwrap_or_default();
                        let turn_meta = parse_turn_meta(&rec);
                        let _ = ev_tx.send(UiEvent::SessionHistory { session_id: sid, title, pinned, summary: sum, notes, turns, turn_meta });
                    }
                    let _ = ev_tx.send(UiEvent::Toast("Memory updated".into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Memory error: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::ExportSession(id) => {
            match rpc_call(ep, tok, "export_session", json!({ "session_id": id })) {
                Ok(r) => {
                    let md = r.get("markdown").and_then(Value::as_str).unwrap_or("").to_string();
                    let _ = ev_tx.send(UiEvent::SessionExported { markdown: md });
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Export failed: {e}"))); }
            }
        }
        RpcCmd::GetLiveConfig => {
            match rpc_call(ep, tok, "get_live_config", json!({})) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::LiveConfig {
                        live: r.get("live").cloned().unwrap_or(json!({})),
                        keys: r.get("keys").cloned().unwrap_or(json!({})),
                        base_urls: r.get("base_urls").cloned().unwrap_or(json!({})),
                        running: r.get("running").and_then(Value::as_bool).unwrap_or(false),
                        camera_on: r.get("camera_on").and_then(Value::as_bool).unwrap_or(false),
                        feature_live_ws: r.get("feature_live_ws").and_then(Value::as_bool).unwrap_or(false),
                    });
                }
                Err(e) => {
                    let _ = ev_tx.send(UiEvent::Status { online: false, voice: "OFFLINE".into(), workers: Vec::new(), links: Vec::new(), note: e.clone(), hud_hidden: None, live_running: Some(false) });
                    let _ = ev_tx.send(UiEvent::Toast(format!("Live config error: {e}")));
                }
            }
        }
        RpcCmd::SaveLiveConfig(live) => {
            match rpc_call(ep, tok, "set_live_config", json!({ "live": live })) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::LiveConfig {
                        live: r.get("live").cloned().unwrap_or(json!({})),
                        keys: r.get("keys").cloned().unwrap_or(json!({})),
                        base_urls: r.get("base_urls").cloned().unwrap_or(json!({})),
                        running: r.get("running").and_then(Value::as_bool).unwrap_or(false),
                        camera_on: r.get("camera_on").and_then(Value::as_bool).unwrap_or(false),
                        feature_live_ws: r.get("feature_live_ws").and_then(Value::as_bool).unwrap_or(false),
                    });
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Save live failed: {e}"))); }
            }
        }
        RpcCmd::SetApiKey { name, value } => {
            let clear = value.trim().is_empty();
            let params = if clear {
                json!({ "name": name, "clear": true })
            } else {
                json!({ "name": name, "value": value })
            };
            match rpc_call(ep, tok, "set_api_key", params) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::LiveConfig {
                        live: r.get("live").cloned().unwrap_or(json!({})),
                        keys: r.get("keys").cloned().unwrap_or(json!({})),
                        base_urls: r.get("base_urls").cloned().unwrap_or(json!({})),
                        running: r.get("running").and_then(Value::as_bool).unwrap_or(false),
                        camera_on: r.get("camera_on").and_then(Value::as_bool).unwrap_or(false),
                        feature_live_ws: r.get("feature_live_ws").and_then(Value::as_bool).unwrap_or(false),
                    });
                    let _ = ev_tx.send(UiEvent::Toast(if clear {
                        format!("Cleared {name}")
                    } else {
                        format!("Saved {name} to ~/.config/vayu/env (0600)")
                    }));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("API key error: {e}"))); }
            }
        }
        RpcCmd::LiveStart => {
            match rpc_call(ep, tok, "live_start", json!({})) {
                Ok(r) => {
                    let audio_ok = r.get("audio_connected").and_then(Value::as_bool).unwrap_or(true);
                    let prov = r.get("provider").and_then(Value::as_str).unwrap_or("gemini");
                    let model = r.get("model").and_then(Value::as_str).unwrap_or("");
                    let agent = r.get("agent").and_then(Value::as_str).unwrap_or("codex");
                    let label = match prov {
                        "ollama" => "Ollama Live",
                        "openai" => "OpenAI Realtime",
                        "agent" => "Live Agent",
                        "gemini" => "Gemini Live",
                        _ => "Live",
                    };
                    let detail = if prov == "agent" { agent } else { model };
                    let msg = if !audio_ok {
                        format!("{label} connected — audio bridge (:7880) unavailable")
                    } else if !detail.is_empty() {
                        format!("{label} active ({detail})")
                    } else {
                        format!("{label} active")
                    };
                    let _ = ev_tx.send(UiEvent::Toast(msg.into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Live start: {e}"))); }
            }
            handle_cmd(ep, tok, RpcCmd::GetLiveConfig, ev_tx);
        }
        RpcCmd::LiveStop => {
            match rpc_call(ep, tok, "live_stop", json!({})) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Live session stopped".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Live stop: {e}"))); }
            }
            handle_cmd(ep, tok, RpcCmd::GetLiveConfig, ev_tx);
        }
        RpcCmd::LiveCamera { enabled } => {
            match rpc_call(ep, tok, "live_camera", json!({ "enabled": enabled })) {
                Ok(r) => {
                    let on = r.get("camera_on").and_then(Value::as_bool).unwrap_or(enabled);
                    let _ = ev_tx.send(UiEvent::LiveConfig {
                        live: r.get("live").cloned().unwrap_or(json!({})),
                        keys: r.get("keys").cloned().unwrap_or(json!({})),
                        base_urls: r.get("base_urls").cloned().unwrap_or(json!({})),
                        running: r.get("running").and_then(Value::as_bool).unwrap_or(false),
                        camera_on: on,
                        feature_live_ws: r.get("feature_live_ws").and_then(Value::as_bool).unwrap_or(false),
                    });
                    let _ = ev_tx.send(UiEvent::Toast(if on { "Camera shared with Live" } else { "Camera stopped" }.into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Camera error: {e}"))); }
            }
        }
        RpcCmd::LivePushFrame { jpeg_b64 } => {
            let _ = rpc_call(ep, tok, "live_push_frame", json!({ "jpeg_b64": jpeg_b64, "source": "camera" }));
        }
        RpcCmd::LiveSendFile { path } => {
            match rpc_call(ep, tok, "live_send_file", json!({ "path": path })) {
                Ok(r) => {
                    let name = r.get("name").and_then(Value::as_str).unwrap_or("file");
                    let kind = r.get("kind").and_then(Value::as_str).unwrap_or("file");
                    let _ = ev_tx.send(UiEvent::Toast(format!("Sent {kind} to Live: {name}")));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Send to Live failed: {e}"))); }
            }
        }
        RpcCmd::GetCatalog => {
            match rpc_call(ep, tok, "get_catalog", json!({})) {
                Ok(r) => { let _ = ev_tx.send(UiEvent::Catalog(parse_catalog(&r))); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Catalog error: {e}"))); }
            }
        }
        RpcCmd::InstallCatalogItem(id) => {
            match rpc_call(ep, tok, "install_catalog_item", json!({ "id": id })) {
                Ok(r) => {
                    if let Some(j) = r.get("job") { let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j))); }
                    let _ = ev_tx.send(UiEvent::Toast(format!("Installing {id}…")));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Install error: {e}"))); }
            }
        }
        RpcCmd::AgentLogin(id) => {
            match rpc_call(ep, tok, "agent_login", json!({ "id": id })) {
                Ok(r) => {
                    if let Some(j) = r.get("job") { let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j))); }
                    let _ = ev_tx.send(UiEvent::Toast(format!("Opening browser sign-in for {id}…")));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Sign-in error: {e}"))); }
            }
        }
        RpcCmd::ToggleHud => {
            match rpc_call(ep, tok, "toggle_hud", json!({})) {
                Ok(r) => {
                    let hidden = r.get("hud_hidden").and_then(Value::as_bool).unwrap_or(false);
                    let _ = ev_tx.send(UiEvent::HudHidden(hidden));
                    let _ = ev_tx.send(UiEvent::Toast(if hidden { "HUD overlay hidden" } else { "HUD overlay shown" }.into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("HUD error: {e}"))); }
            }
        }
        RpcCmd::VoiceListen { target, stt_provider, stt_model, lang, sarvam_key, seconds } => {
            #[cfg(target_os = "android")]
            if stt_provider.is_empty() || matches!(stt_provider.to_ascii_lowercase().as_str(), "android" | "termux") {
                let pay = json!({ "target": target, "lang": lang }).to_string();
                if !crate::android_jni::dispatch_android_cmd("voice_listen", &pay) {
                    let _ = ev_tx.send(UiEvent::VoiceTranscript { target, ok: false, text: String::new(), err: "Android voice bridge unavailable".into(), keep_listening: false });
                }
                return;
            }
            let mut p = json!({ "record": true, "seconds": seconds, "stt_provider": stt_provider, "lang": lang });
            if !stt_model.trim().is_empty() { p["stt_model"] = json!(stt_model.trim()); }
            if !sarvam_key.trim().is_empty() { p["sarvam_key"] = json!(sarvam_key.trim()); }
            match rpc_call(ep, tok, "listen", p) {
                Ok(r) => {
                    let txt = r.get("transcript").or_else(|| r.get("text")).and_then(Value::as_str).unwrap_or("").trim().to_string();
                    let keep = matches!(target.as_str(), "composer" | "speech_send");
                    let _ = ev_tx.send(UiEvent::VoiceTranscript { target, ok: true, text: txt, err: String::new(), keep_listening: keep });
                }
                Err(e) => {
                    let _ = ev_tx.send(UiEvent::VoiceTranscript { target, ok: false, text: String::new(), err: e, keep_listening: false });
                }
            }
        }
        RpcCmd::VoiceSpeak { text, tts_provider, tts_model, tts_voice, lang, sarvam_key } => {
            #[cfg(target_os = "android")]
            if tts_provider.is_empty() || matches!(tts_provider.to_ascii_lowercase().as_str(), "android" | "termux") {
                let pay = json!({ "text": text, "tts_provider": tts_provider, "lang": lang }).to_string();
                let ok = crate::android_jni::dispatch_android_cmd("voice_speak", &pay);
                let err = if ok { String::new() } else { "Android TTS bridge unavailable".into() };
                let _ = ev_tx.send(UiEvent::VoiceSpeakDone { ok, text: if ok { text } else { String::new() }, err });
                return;
            }
            let mut p = json!({ "text": text, "tts_provider": tts_provider, "lang": lang });
            if !tts_model.trim().is_empty() { p["tts_model"] = json!(tts_model.trim()); }
            if !tts_voice.trim().is_empty() { p["tts_voice"] = json!(tts_voice.trim()); }
            if !sarvam_key.trim().is_empty() { p["sarvam_key"] = json!(sarvam_key.trim()); }
            match rpc_call(ep, tok, "speak", p) {
                Ok(_) => {
                    let _ = ev_tx.send(UiEvent::VoiceSpeakDone { ok: true, text, err: String::new() });
                }
                Err(e) => {
                    let _ = ev_tx.send(UiEvent::VoiceSpeakDone { ok: false, text: String::new(), err: e });
                }
            }
        }
        RpcCmd::CreateProject { name, cwd, instructions, agent } => {
            let _ = rpc_call(ep, tok, "create_project", json!({ "name": name, "cwd": cwd, "instructions": instructions, "default_agent": agent }));
            if let Ok(r) = rpc_call(ep, tok, "list_projects", json!({})) { let _ = ev_tx.send(UiEvent::Projects(parse_projects(&r))); }
            let _ = ev_tx.send(UiEvent::Toast("Project created".into()));
        }
        RpcCmd::DeleteProject(id) => {
            let _ = rpc_call(ep, tok, "delete_project", json!({ "project_id": id }));
            if let Ok(r) = rpc_call(ep, tok, "list_projects", json!({})) { let _ = ev_tx.send(UiEvent::Projects(parse_projects(&r))); }
        }
        RpcCmd::ToggleSkill { id, enabled } => {
            let _ = rpc_call(ep, tok, "toggle_skill", json!({ "id": id, "enabled": enabled }));
            if let Ok(r) = rpc_call(ep, tok, "list_skills", json!({})) { let _ = ev_tx.send(UiEvent::Skills(parse_skills(&r))); }
        }
        RpcCmd::DeleteSkill(id) => {
            let _ = rpc_call(ep, tok, "delete_skill", json!({ "id": id }));
            if let Ok(r) = rpc_call(ep, tok, "list_skills", json!({})) { let _ = ev_tx.send(UiEvent::Skills(parse_skills(&r))); }
        }
        RpcCmd::InstallSkill { id, name, description, content } => {
            match rpc_call(ep, tok, "install_skill", json!({ "id": id, "name": name, "description": description, "content": content, "source": "local" })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Skill installed".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Skill error: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_skills", json!({})) { let _ = ev_tx.send(UiEvent::Skills(parse_skills(&r))); }
        }
        RpcCmd::ListAgentModels(agent) => {
            if let Ok(r) = rpc_call(ep, tok, "list_agent_models", json!({ "agent": agent })) {
                let models = r
                    .get("models")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|m| {
                                let id = m.get("id").and_then(Value::as_str)?;
                                let label = m.get("label").and_then(Value::as_str).unwrap_or(id);
                                Some((id.to_string(), label.to_string()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let _ = ev_tx.send(UiEvent::AgentModels { agent, models });
            }
        }
        RpcCmd::SaveAgentConfig { default_backend, agents } => {
            if let Err(e) = rpc_call(ep, tok, "set_agent_config", json!({ "default_backend": default_backend, "agents": agents })) {
                let _ = ev_tx.send(UiEvent::Toast(format!("Save failed: {e}")));
            }
        }
        RpcCmd::SaveSwarmConfig(cfg) => {
            if let Err(e) = rpc_call(ep, tok, "set_swarm_config", json!({ "swarm": cfg })) {
                let _ = ev_tx.send(UiEvent::Toast(format!("Save failed: {e}")));
            }
        }
        RpcCmd::OpenSwarmWorker { id } => {
            match rpc_call(ep, tok, "swarm_worker_session", json!({ "id": id })) {
                Ok(r) => {
                    let worker = crate::swarm_view::WorkerNode {
                        id: r.get("id").and_then(Value::as_str).unwrap_or(&id).to_string(),
                        agent: r.get("agent").and_then(Value::as_str).unwrap_or("").to_string(),
                        status: r.get("status").and_then(Value::as_str).unwrap_or("").to_string(),
                        session_id: r.get("session_id").and_then(Value::as_str).unwrap_or("").to_string(),
                        parent_id: r.get("parent_id").and_then(Value::as_str).unwrap_or("").to_string(),
                        task: r.get("task").and_then(Value::as_str).unwrap_or("").to_string(),
                        stalled: r.get("status").and_then(Value::as_str) == Some("stalled"),
                    };
                    let messages = r.get("messages").and_then(Value::as_array).map(|a| {
                        a.iter().map(|m| {
                            let tools = m.get("tools").and_then(Value::as_array).map(|ta| {
                                ta.iter().filter_map(|t| {
                                    let arr = t.as_array()?;
                                    Some((
                                        arr.first()?.as_str()?.to_string(),
                                        arr.get(1)?.as_str().unwrap_or("").to_string(),
                                        arr.get(2)?.as_str().unwrap_or("completed").to_string(),
                                    ))
                                }).collect()
                            }).unwrap_or_default();
                            crate::models::ChatMessage {
                                from_user: m.get("from_user").and_then(Value::as_bool).unwrap_or(false),
                                sender: m.get("sender").and_then(Value::as_str).unwrap_or("").to_string(),
                                text: m.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
                                meta: m.get("meta").and_then(Value::as_str).unwrap_or("").to_string(),
                                turn_id: 0,
                                attachments: Vec::new(),
                                tools,
                                thought: m.get("thought").and_then(Value::as_str).unwrap_or("").to_string(),
                                duration_ms: m.get("duration_ms").and_then(Value::as_u64).unwrap_or(0),
                                out_tokens: 0,
                            }
                        }).collect()
                    }).unwrap_or_default();
                    let turns = r.get("history").and_then(Value::as_array).map(|a| {
                        a.iter().filter_map(|p| {
                            let arr = p.as_array()?;
                            Some((arr.first()?.as_str()?.to_string(), arr.get(1)?.as_str().unwrap_or("").to_string()))
                        }).collect()
                    }).unwrap_or_default();
                    let output = r.get("output").and_then(Value::as_str).unwrap_or("").to_string();
                    let _ = ev_tx.send(UiEvent::SwarmWorkerSession { worker, messages, turns, output });
                }
                Err(e) => {
                    let _ = ev_tx.send(UiEvent::Toast(format!("Could not load worker '{id}': {e}")));
                }
            }
        }
        RpcCmd::GetArtifact(id) => {
            if let Ok(r) = rpc_call(ep, tok, "get_artifact", json!({ "id": id }))
                && let Some(u) = r.get("http_url").and_then(Value::as_str)
            {
                let _ = ev_tx.send(UiEvent::ArtifactHttpUrl { id, url: u.to_string() });
            }
        }
        RpcCmd::DiscoverArtifacts => {
            match rpc_call(ep, tok, "discover_artifacts", json!({})) {
                Ok(r) => {
                    let arr = r.get("artifacts").and_then(Value::as_array).cloned().unwrap_or_default();
                    let _ = ev_tx.send(UiEvent::DiscoverArtifacts(arr));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Discover error: {e}"))); }
            }
        }
        RpcCmd::InstallDiscoveredArtifact(id) => {
            match rpc_call(ep, tok, "install_discovered_artifact", json!({ "id": id })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast(format!("Installed {id}"))); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Install error: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "discover_artifacts", json!({}))
                && let Some(arr) = r.get("artifacts").and_then(Value::as_array)
            {
                let _ = ev_tx.send(UiEvent::DiscoverArtifacts(arr.clone()));
            }
        }
        RpcCmd::InstallArtifact { manifest_json, html } => {
            match rpc_call(ep, tok, "install_artifact", json!({ "manifest": manifest_json, "html": html })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Artifact imported".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Import error: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
        }
        RpcCmd::DeleteArtifact(id) => {
            let _ = rpc_call(ep, tok, "delete_artifact", json!({ "id": id }));
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "discover_artifacts", json!({}))
                && let Some(arr) = r.get("artifacts").and_then(Value::as_array)
            {
                let _ = ev_tx.send(UiEvent::DiscoverArtifacts(arr.clone()));
            }
        }
        RpcCmd::InstallArtifactDep { artifact_id, bin } => {
            let mut p = json!({ "artifact_id": artifact_id });
            if let Some(b) = bin { p["bin"] = json!(b); }
            match rpc_call(ep, tok, "install_artifact_dep", p) {
                Ok(r) => if let Some(j) = r.get("job") { let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j))); },
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Install error: {e}"))); }
            }
        }
        RpcCmd::SaveArtifactPreset { artifact_id, concept_id, label, description, action, values } => {
            match rpc_call(ep, tok, "save_artifact_preset", json!({
                "artifact_id": artifact_id, "concept_id": concept_id, "label": label,
                "description": description, "action": action, "values": values
            })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast(format!("Saved preset '{label}'"))); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Preset error: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
        }
        RpcCmd::DeleteArtifactPreset { artifact_id, concept_id, preset_id } => {
            let _ = rpc_call(ep, tok, "delete_artifact_preset", json!({ "artifact_id": artifact_id, "concept_id": concept_id, "preset_id": preset_id }));
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
        }
        RpcCmd::PreviewArtifact { artifact_id, action_id, concept_id, params, output_dir, rename_template, preset_id } => {
            match rpc_call(ep, tok, "preview_artifact_job", json!({
                "artifact_id": artifact_id, "action_id": action_id, "concept_id": concept_id,
                "params": params, "output_dir": output_dir, "rename_template": rename_template, "preset_id": preset_id
            })) {
                Ok(r) => { let _ = ev_tx.send(UiEvent::PreviewCmd { ok: true, cmd: r.get("preview").and_then(Value::as_str).unwrap_or("").into(), err: String::new() }); }
                Err(e) => { let _ = ev_tx.send(UiEvent::PreviewCmd { ok: false, cmd: String::new(), err: e }); }
            }
        }
        RpcCmd::RunArtifact { artifact_id, action_id, concept_id, params, output_dir, rename_template, preset_id } => {
            match rpc_call(ep, tok, "run_artifact_job", json!({
                "artifact_id": artifact_id, "action_id": action_id, "concept_id": concept_id,
                "params": params, "output_dir": output_dir, "rename_template": rename_template, "preset_id": preset_id
            })) {
                Ok(r) => if let Some(j) = r.get("job") { let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j))); },
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Run error: {e}"))); }
            }
        }
        RpcCmd::FetchFormats { artifact_id, url } => {
            let started = rpc_call(ep, tok, "run_artifact_job", json!({
                "artifact_id": artifact_id, "action_id": "list-formats", "params": { "url": url }
            }));
            let jid = match started.ok().and_then(|r| r.pointer("/job/id").and_then(Value::as_str).map(String::from)) {
                Some(id) => id,
                None => { let _ = ev_tx.send(UiEvent::FormatsLoaded { ok: false, data: Value::Null, err: "Could not start format probe".into() }); return; }
            };
            for _ in 0..90 {
                std::thread::sleep(Duration::from_millis(250));
                if let Ok(r) = rpc_call(ep, tok, "get_job", json!({ "id": jid }))
                    && let Some(jv) = r.get("job")
                {
                    let job = parse_job(jv);
                    if job.status != "running" {
                        if job.status == "done" {
                            let raw = job.logs.join("\n");
                            if let Ok(d) = serde_json::from_str::<Value>(&raw) {
                                let _ = ev_tx.send(UiEvent::FormatsLoaded { ok: true, data: d, err: String::new() });
                                return;
                            }
                        }
                        let _ = ev_tx.send(UiEvent::FormatsLoaded { ok: false, data: Value::Null, err: job.logs.last().cloned().unwrap_or(job.status_line) });
                        return;
                    }
                }
            }
            let _ = ev_tx.send(UiEvent::FormatsLoaded { ok: false, data: Value::Null, err: "Format probe timed out".into() });
        }
        RpcCmd::PollJob(id) => {
            if let Ok(r) = rpc_call(ep, tok, "get_job", json!({ "id": id }))
                && let Some(j) = r.get("job")
            {
                let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j)));
            }
        }
        RpcCmd::CancelJob(id) => {
            if let Ok(r) = rpc_call(ep, tok, "cancel_job", json!({ "id": id }))
                && let Some(j) = r.get("job")
            {
                let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j)));
            }
        }
        RpcCmd::PickFolder { target } => {
            if let Some(p) = pick_native_path(true) {
                let _ = ev_tx.send(UiEvent::PickedPath { target, path: p });
            }
        }
        RpcCmd::SearchSessions(query) => {
            if let Ok(r) = rpc_call(ep, tok, "search_sessions", json!({ "query": query })) {
                let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r)));
            }
        }
        RpcCmd::AbortRun => {
            match rpc_call(ep, tok, "abort", json!({})) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Aborted active run".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Abort failed: {e}"))); }
            }
        }
        RpcCmd::UpdateProject { id, name, cwd, instructions, agent } => {
            match rpc_call(ep, tok, "update_project", json!({
                "id": id, "name": name, "cwd": cwd, "instructions": instructions, "default_agent": agent
            })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Project updated".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Update failed: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_projects", json!({})) { let _ = ev_tx.send(UiEvent::Projects(parse_projects(&r))); }
        }
        RpcCmd::GetSystemInfo => {
            if let Ok(r) = rpc_call(ep, tok, "get_system_info", json!({})) {
                let _ = ev_tx.send(UiEvent::SystemInfo(r));
            }
        }
        RpcCmd::CheckReadiness { refresh } => {
            match rpc_call(ep, tok, "check_readiness", json!({ "refresh": refresh })) {
                Ok(r) => { let _ = ev_tx.send(UiEvent::Readiness(r)); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Readiness check failed: {e}"))); }
            }
        }
        RpcCmd::GetAppConfig => {
            if let Ok(r) = rpc_call(ep, tok, "get_app_config", json!({})) {
                let _ = ev_tx.send(UiEvent::AppConfig(r));
            }
        }
        RpcCmd::SaveAppConfig(patch) => {
            match rpc_call(ep, tok, "set_app_config", patch) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::AppConfig(r));
                    let _ = ev_tx.send(UiEvent::Toast("Saved safety & runtime settings".into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Save failed: {e}"))); }
            }
        }
        RpcCmd::SetAutostart(enabled) => {
            match rpc_call(ep, tok, "set_autostart", json!({ "enabled": enabled })) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::Autostart(r));
                    let _ = ev_tx.send(UiEvent::Toast(if enabled { "Autostart enabled" } else { "Autostart disabled" }.into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Autostart error: {e}"))); }
            }
        }
        RpcCmd::SelfUpdate => {
            match rpc_call(ep, tok, "self_update", json!({})) {
                Ok(r) => {
                    if let Some(j) = r.get("job") { let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j))); }
                    let _ = ev_tx.send(UiEvent::Toast("Running mise upgrade…".into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Update: {e}"))); }
            }
        }
        RpcCmd::ExportDiagnostics => {
            match rpc_call(ep, tok, "export_config", json!({})) {
                Ok(r) => {
                    let pretty = serde_json::to_string_pretty(&r).unwrap_or_default();
                    let _ = ev_tx.send(UiEvent::DiagnosticsExported(pretty));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Export failed: {e}"))); }
            }
        }
        RpcCmd::GetArtifactStorage => {
            if let Ok(r) = rpc_call(ep, tok, "artifact_storage", json!({})) {
                let _ = ev_tx.send(UiEvent::ArtifactStorage(r));
            }
        }
        RpcCmd::CleanArtifactStorage => {
            match rpc_call(ep, tok, "clean_artifact_storage", json!({})) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Cleaned temporary artifact cache".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Cleanup failed: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "artifact_storage", json!({})) {
                let _ = ev_tx.send(UiEvent::ArtifactStorage(r));
            }
        }
        RpcCmd::ListJobs => {
            if let Ok(r) = rpc_call(ep, tok, "list_jobs", json!({})) {
                let jobs = r.get("jobs").and_then(Value::as_array)
                    .map(|a| a.iter().map(parse_job).collect()).unwrap_or_default();
                let _ = ev_tx.send(UiEvent::JobsList(jobs));
            }
        }
        RpcCmd::ListPermissionRules => {
            if let Ok(r) = rpc_call(ep, tok, "list_permission_rules", json!({})) {
                let _ = ev_tx.send(UiEvent::PermissionRules(parse_permission_rules(&r)));
            }
        }
        RpcCmd::DeletePermissionRule(idx) => {
            let _ = rpc_call(ep, tok, "delete_permission_rule", json!({ "index": idx }));
            if let Ok(r) = rpc_call(ep, tok, "list_permission_rules", json!({})) {
                let _ = ev_tx.send(UiEvent::PermissionRules(parse_permission_rules(&r)));
            }
        }
        RpcCmd::ConfirmReply { req_id, confirm_id, approved, decision, answer } => {
            let mut p = json!({
                "req_id": req_id,
                "approved": approved,
                "decision": decision,
                "device_id": "desktop",
            });
            if let Some(cid) = confirm_id { p["confirm_id"] = json!(cid); }
            if let Some(ans) = answer { p["answer"] = json!(ans); }
            let _ = rpc_call(ep, tok, "confirm_reply", p);
            let _ = ev_tx.send(UiEvent::ConfirmResolved { req_id });
        }
        RpcCmd::PickFile { target } => {
            if let Some(p) = pick_native_path(false) {
                let _ = ev_tx.send(UiEvent::PickedPath { target, path: p });
            }
        }
        RpcCmd::StageClipboardImage => {
            match rpc_call(ep, tok, "stage_attachment", json!({ "kind": "clipboard_image" })) {
                Ok(r) => {
                    if let Some(a) = r.get("attachment").and_then(|v| serde_json::from_value::<AttachmentRef>(v.clone()).ok()) {
                        let _ = ev_tx.send(UiEvent::AttachmentStaged(a));
                    } else {
                        let _ = ev_tx.send(UiEvent::Toast("Clipboard image unavailable".into()));
                    }
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Image paste: {e}"))); }
            }
        }
        RpcCmd::StageScreenCapture => {
            match rpc_call(ep, tok, "stage_attachment", json!({ "kind": "screen_capture" })) {
                Ok(r) => {
                    if let Some(a) = r.get("attachment").and_then(|v| serde_json::from_value::<AttachmentRef>(v.clone()).ok()) {
                        let _ = ev_tx.send(UiEvent::AttachmentStaged(a));
                    } else {
                        let _ = ev_tx.send(UiEvent::Toast("Screen capture failed".into()));
                    }
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Capture: {e}"))); }
            }
        }
        RpcCmd::StageLargeText { text, name } => {
            let mut params = json!({ "kind": "large_text", "text": text });
            if let Some(n) = name {
                params["name"] = Value::String(n);
            }
            match rpc_call(ep, tok, "stage_attachment", params) {
                Ok(r) => {
                    if let Some(a) = r.get("attachment").and_then(|v| serde_json::from_value::<AttachmentRef>(v.clone()).ok()) {
                        let _ = ev_tx.send(UiEvent::AttachmentStaged(a));
                    }
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Stage text failed: {e}"))); }
            }
        }
        RpcCmd::ListFiles { query, project_id } => {
            if let Ok(r) = rpc_call(ep, tok, "list_files", json!({ "query": query, "project_id": project_id })) {
                let files = r
                    .get("files")
                    .and_then(Value::as_array)
                    .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default();
                let _ = ev_tx.send(UiEvent::MentionFiles(files));
            }
        }
        RpcCmd::PairExchange { code } => match rpc_call(ep, tok, "pair_exchange", json!({ "code": code })) {
            Ok(r) => {
                let token = r.get("token").and_then(Value::as_str).unwrap_or("").to_string();
                let _ = ev_tx.send(UiEvent::PairResult { ok: !token.is_empty(), token, err: String::new() });
            }
            Err(e) => {
                let _ = ev_tx.send(UiEvent::PairResult { ok: false, token: String::new(), err: e });
            }
        },
        RpcCmd::VerifyManualServer => match rpc_call(ep, tok, "ping", json!({})) {
            Ok(_) => {
                let _ = ev_tx.send(UiEvent::ManualVerifyResult { ok: true, err: String::new() });
            }
            Err(e) => {
                let _ = ev_tx.send(UiEvent::ManualVerifyResult { ok: false, err: e });
            }
        },
        RpcCmd::RequestPairCode => match rpc_call(ep, tok, "pair_code", json!({})) {
            Ok(r) => {
                let code = r.get("code").and_then(Value::as_str).unwrap_or("").to_string();
                let exp = r.get("expires_in_sec").and_then(Value::as_u64).unwrap_or(300);
                let _ = ev_tx.send(UiEvent::PairCodeIssued { code, expires_in_sec: exp });
            }
            Err(e) => {
                let _ = ev_tx.send(UiEvent::Toast(format!("Pairing code error: {e}")));
            }
        },
        RpcCmd::SetDaemonAuth { token, rotate } => {
            let params = if rotate { json!({ "rotate": true }) } else { json!({ "token": token }) };
            match rpc_call(ep, tok, "set_daemon_auth", params) {
                Ok(r) => {
                    let mode = r.get("auth_mode").and_then(Value::as_str).unwrap_or("open").to_string();
                    let new_tok = r.get("token").and_then(Value::as_str).map(String::from).or_else(|| (!rotate).then_some(token));
                    let _ = ev_tx.send(UiEvent::DaemonAuthUpdated { ok: true, auth_mode: mode, token: new_tok, err: String::new() });
                }
                Err(e) => {
                    let _ = ev_tx.send(UiEvent::DaemonAuthUpdated { ok: false, auth_mode: String::new(), token: None, err: e });
                }
            }
        }
        _ => {}
    }
}


/// Per-turn provider/model labels; empty for daemons or sessions that predate them.
fn parse_turn_meta(record: &Value) -> Vec<String> {
    record
        .get("turn_meta")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|v| v.as_str().unwrap_or_default().to_string()).collect())
        .unwrap_or_default()
}
