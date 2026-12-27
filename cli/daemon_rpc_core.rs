//! Core RPC handlers: status, swarm, listen, sessions, catalog, projects, skills, agent/swarm config.

use serde_json::{Value, json};
use vayu_core::{RpcRequest, RpcResponse};
use crate::daemon::DaemonState;
use crate::daemon_config::*;

pub fn handle(state: &mut DaemonState, req: &RpcRequest) -> Option<RpcResponse> {
    let resp = match req.method.as_str() {
        "ping" => RpcResponse::ok(&req.id, json!({ "pong": true, "platform": state.platform.name() })),
        "state" => RpcResponse::ok(&req.id, state.snapshot_json()),
        "swarm" => {
            let workers = load_swarm_nodes_detail(&state.cfg);
            let links: Vec<Value> = state
                .swarm_links
                .iter()
                .map(|(from, to, seq)| json!({ "from": from, "to": to, "seq": seq }))
                .collect();
            RpcResponse::ok(
                &req.id,
                json!({
                    "workers": workers,
                    "count": workers.len(),
                    "links": links,
                    "link_seq": state.swarm_link_seq,
                }),
            )
        }
        "listen" => {
            let provider = state.cfg.voice.stt_provider.clone();
            let has_mic = crate::voice_io::has_mic_recorder();
            let msg = if has_mic {
                format!("Mic ready ({provider}); pass {{\"record\":true}} to capture & transcribe")
            } else {
                format!("Client mic handles STT ({provider}); daemon accepts prompt text")
            };
            let mut snap = state.snapshot_json();
            snap["mic_available"] = json!(has_mic);
            snap["stt_provider"] = json!(provider);
            snap["text"] = json!(msg);
            snap["hint"] = json!("Pass {\"record\":true,\"seconds\":4} for desktop mic STT or send {\"method\":\"prompt\",\"params\":{\"text\":\"...\"}}.");
            RpcResponse::ok(&req.id, snap)
        }
        "get_history" => RpcResponse::ok(
            &req.id,
            json!({
                "session": state.session,
                "title": state.session_title,
                "project_id": state.project_id,
                "turns": state.history.len(),
                "history": state.history,
            }),
        ),
        "list_sessions" => {
            let pf = req.params.get("project_id").and_then(Value::as_str);
            let rows = crate::sessions::list_sessions(pf);
            RpcResponse::ok(&req.id, json!({ "sessions": rows, "count": rows.len() }))
        }
        "switch_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            match crate::sessions::load_session(id) {
                Some(rec) => {
                    state.session = rec.id;
                    state.session_title = rec.title;
                    state.project_id = rec.project_id;
                    state.history = rec.history;
                    state.last_text = state.session_title.clone();
                    state.hub_seq += 1;
                    state.save_session();
                    state.emit_state();
                    RpcResponse::ok(&req.id, json!({
                        "session": state.session,
                        "title": state.session_title,
                        "project_id": state.project_id,
                        "pinned": rec.pinned,
                        "summary": rec.summary,
                        "notes": rec.notes,
                        "turns": state.history.len(),
                        "history": state.history,
                    }))
                }
                None => RpcResponse::err(&req.id, "not_found", format!("session '{id}' not found"), None),
            }
        }
        "delete_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            match crate::sessions::delete_session(id) {
                Ok(deleted) => RpcResponse::ok(&req.id, json!({ "deleted": deleted, "id": id })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "rename_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            let title = req.params.get("title").and_then(Value::as_str).unwrap_or("");
            match crate::sessions::rename_session(id, title) {
                Ok(rec) => {
                    if state.session == rec.id { state.session_title = rec.title.clone(); }
                    RpcResponse::ok(&req.id, json!({ "session": rec }))
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "pin_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            let pinned = req.params.get("pinned").and_then(Value::as_bool).unwrap_or(true);
            match crate::sessions::pin_session(id, pinned) {
                Ok(rec) => RpcResponse::ok(&req.id, json!({ "session": rec })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "update_session_memory" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            let summary = req.params.get("summary").and_then(Value::as_str);
            let add_note = req.params.get("add_note").and_then(Value::as_str);
            let rm_idx = req.params.get("remove_note_idx").and_then(Value::as_u64).map(|n| n as usize);
            match crate::sessions::update_session_memory(id, summary, add_note, rm_idx) {
                Ok(rec) => RpcResponse::ok(&req.id, json!({ "session": rec })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "search_sessions" => {
            let q = req.params.get("query").and_then(Value::as_str).unwrap_or("");
            let rows = crate::sessions::search_sessions(q);
            RpcResponse::ok(&req.id, json!({ "sessions": rows, "count": rows.len() }))
        }
        "export_session" => {
            let id = req.params.get("id").or_else(|| req.params.get("session_id")).and_then(Value::as_str).unwrap_or("");
            match crate::sessions::export_session_markdown(id) {
                Ok(markdown) => RpcResponse::ok(&req.id, json!({ "id": id, "markdown": markdown })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "get_catalog" => {
            let plat = req.params.get("platform").and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| crate::catalog::current_platform_key());
            RpcResponse::ok(&req.id, crate::catalog::get_catalog_payload(plat))
        }
        "install_catalog_item" => {
            let item_id = req.params.get("id").and_then(Value::as_str).unwrap_or("").trim();
            let plat = crate::catalog::current_platform_key();
            if cfg!(windows) {
                return Some(RpcResponse::err(&req.id, "unsupported", "automatic sh install is unsupported on stock Windows", None));
            }
            match crate::catalog::resolve_catalog_install_cmd(item_id, plat) {
                Ok((label, script)) => {
                    let jid = state.jobs.next_id();
                    match state.jobs.start(
                        jid,
                        "catalog".into(),
                        item_id.into(),
                        format!("Install {label}"),
                        "sh".into(),
                        vec!["-c".into(), script],
                        "lines".into(),
                        String::new(),
                        None,
                    ) {
                        Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                        Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
                    }
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "list_projects" => {
            let rows = crate::sessions::list_project_summaries();
            RpcResponse::ok(&req.id, json!({ "projects": rows, "count": rows.len() }))
        }
        "get_project" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::sessions::get_project_detail(id) {
                Some((project, sessions)) => {
                    RpcResponse::ok(&req.id, json!({ "project": project, "sessions": sessions }))
                }
                None => RpcResponse::err(&req.id, "not_found", format!("project '{id}' not found"), None),
            }
        }
        "create_project" => {
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or("");
            let cwd = req.params.get("cwd").and_then(Value::as_str).unwrap_or("");
            let instructions = req.params.get("instructions").and_then(Value::as_str).unwrap_or("");
            let default_agent = req.params.get("default_agent").and_then(Value::as_str).unwrap_or("");
            match crate::sessions::create_project(name, cwd, instructions, default_agent) {
                Ok(proj) => RpcResponse::ok(&req.id, json!({ "project": proj })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "update_project" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let patch = crate::sessions::ProjectPatch {
                name: req.params.get("name").and_then(Value::as_str).map(String::from),
                cwd: req.params.get("cwd").and_then(Value::as_str).map(String::from),
                instructions: req.params.get("instructions").and_then(Value::as_str).map(String::from),
                default_agent: req.params.get("default_agent").and_then(Value::as_str).map(String::from),
            };
            match crate::sessions::update_project(id, patch) {
                Ok(proj) => RpcResponse::ok(&req.id, json!({ "project": proj })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "delete_project" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::sessions::delete_project(id) {
                Ok(res) => {
                    if res.deleted && state.project_id == res.id {
                        state.project_id.clear();
                        state.hub_seq += 1;
                        state.save_session();
                        state.emit_state();
                    }
                    RpcResponse::ok(&req.id, json!(res))
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "list_skills" => {
            let rows = crate::skills::list_skills(state.platform.name());
            RpcResponse::ok(&req.id, json!({ "skills": rows, "count": rows.len() }))
        }
        "toggle_skill" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let enabled = req.params.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            match crate::skills::set_skill_enabled(state.platform.name(), id, enabled) {
                Ok(skill) => RpcResponse::ok(&req.id, json!({ "skill": skill })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "install_skill" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or(id);
            let desc = req.params.get("description").and_then(Value::as_str).unwrap_or("");
            let source = req.params.get("source").and_then(Value::as_str).unwrap_or("local");
            let origin = req.params.get("origin").and_then(Value::as_str).unwrap_or("");
            let content = req.params.get("content").and_then(Value::as_str).unwrap_or("");
            match crate::skills::install_skill(id, name, desc, source, origin, content) {
                Ok(skill) => RpcResponse::ok(&req.id, json!({ "skill": skill })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "delete_skill" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::skills::delete_skill(state.platform.name(), id) {
                Ok(deleted) => RpcResponse::ok(&req.id, json!({ "deleted": deleted, "id": id })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "get_agent_config" => RpcResponse::ok(
            &req.id,
            json!({
                "default_backend": state.cfg.voice.default_backend,
                "supported_agents": crate::agent::SUPPORTED_AGENTS,
                "agents": state.cfg.agents,
            }),
        ),
        "set_agent_config" => {
            let mut next = state.cfg.clone();
            if let Err(e) = apply_agent_config_patch(&mut next, &req.params) {
                return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None));
            }
            if let Err(e) = next.save() {
                return Some(RpcResponse::err(
                    &req.id,
                    "io_error",
                    format!("failed to save config.toml: {e}"),
                    None,
                ));
            }
            state.cfg = next;
            RpcResponse::ok(
                &req.id,
                json!({
                    "saved": true,
                    "default_backend": state.cfg.voice.default_backend,
                    "supported_agents": crate::agent::SUPPORTED_AGENTS,
                    "agents": state.cfg.agents,
                }),
            )
        }
        "get_swarm_config" => RpcResponse::ok(
            &req.id,
            json!({
                "swarm": state.cfg.swarm,
                "supported_agents": crate::agent::SUPPORTED_AGENTS,
            }),
        ),
        "set_swarm_config" => {
            let mut next = state.cfg.clone();
            if let Err(e) = apply_swarm_config_patch(&mut next, &req.params) {
                return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None));
            }
            if let Err(e) = next.save() {
                return Some(RpcResponse::err(
                    &req.id,
                    "io_error",
                    format!("failed to save config.toml: {e}"),
                    None,
                ));
            }
            state.cfg = next;
            RpcResponse::ok(
                &req.id,
                json!({
                    "saved": true,
                    "swarm": state.cfg.swarm,
                    "supported_agents": crate::agent::SUPPORTED_AGENTS,
                }),
            )
        }
        _ => return None,
    };
    Some(resp)
}
