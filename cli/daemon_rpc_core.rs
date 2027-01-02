//! Core RPC handlers: status, swarm, listen, sessions, catalog, projects, skills, agent/swarm config.

use serde_json::{Value, json};
use vayu_core::{HudEvent, RpcRequest, RpcResponse};
use crate::daemon::DaemonState;
use crate::daemon_config::*;

pub fn handle(state: &mut DaemonState, req: &RpcRequest) -> Option<RpcResponse> {
    let resp = match req.method.as_str() {
        "ping" => RpcResponse::ok(&req.id, json!({ "pong": true, "platform": state.platform.name() })),
        "state" => RpcResponse::ok(&req.id, state.snapshot_json()),
        "pair_code" => match crate::daemon_auth::issue_pair_code() {
            Ok((code, expires_in_sec)) => {
                RpcResponse::ok(&req.id, json!({ "code": code, "expires_in_sec": expires_in_sec }))
            }
            Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
        },
        "pair_exchange" => {
            let code = req.params.get("code").and_then(Value::as_str).unwrap_or("");
            if !crate::daemon_auth::consume_pair_code(code) {
                return Some(RpcResponse::err(&req.id, "invalid_code", "Invalid or expired 6-digit pairing code", None));
            }
            let tok = if !state.cfg.daemon.auth_token.trim().is_empty() {
                state.cfg.daemon.auth_token.trim().to_string()
            } else {
                let mut next = state.cfg.clone();
                let minted = match crate::daemon_auth::mint_bearer_token() {
                    Ok(t) => t,
                    Err(e) => return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None)),
                };
                next.daemon.auth_token = minted.clone();
                if let Err(e) = next.save() {
                    return Some(RpcResponse::err(&req.id, "io_error", format!("failed to persist token: {e}"), None));
                }
                state.cfg = next;
                minted
            };
            RpcResponse::ok(&req.id, json!({ "paired": true, "token": tok, "platform": state.platform.name() }))
        }
        "swarm" => {
            let all = req.params.get("all").and_then(Value::as_bool).unwrap_or(false);
            let filter_sid = req
                .params
                .get("session_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let scope = if all { None } else { Some(filter_sid.unwrap_or(&state.session)) };
            let workers = load_swarm_nodes_detail(&state.cfg, scope);
            let links: Vec<Value> = state
                .swarm_links
                .iter()
                .map(|(from, to, seq)| json!({ "from": from, "to": to, "seq": seq }))
                .collect();
            RpcResponse::ok(
                &req.id,
                json!({
                    "session_id": scope.unwrap_or(""),
                    "workers": workers,
                    "count": workers.len(),
                    "global_worker_count": count_active_swarm_workers(),
                    "links": links,
                    "link_seq": state.swarm_link_seq,
                }),
            )
        }
        "swarm_worker_session" => {
            let wid = req.params.get("id").and_then(Value::as_str).unwrap_or("").trim();
            if wid.is_empty() {
                return Some(RpcResponse::err(&req.id, "invalid_args", "missing worker id", None));
            }
            let mut reg = vayu_swarm::SwarmRegistry::load_default().ok();
            if let Some(r) = reg.as_mut() {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                r.refresh_stalls(now, state.cfg.swarm.stall_sec);
            }
            let rec = reg.as_ref().and_then(|r| r.get(wid)).cloned();
            let Some(w) = rec else {
                return Some(RpcResponse::err(&req.id, "not_found", format!("worker '{wid}' not found"), None));
            };
            // Prefer dedicated worker session JSON when it exists; otherwise expose live pane output.
            let worker_sid = format!("swarm-{wid}");
            let saved = crate::sessions::load_session(&worker_sid)
                .or_else(|| (!w.session_id.is_empty() && w.session_id != state.session).then(|| crate::sessions::load_session(&w.session_id)).flatten());
            let peek = vayu_swarm::SwarmManager::new(state.cfg.swarm.clone())
                .ok()
                .and_then(|m| m.peek(wid, 80).ok())
                .unwrap_or_default();
            let history: Vec<(String, String)> = saved.as_ref().map(|s| s.history.clone()).unwrap_or_default();
            let messages = crate::swarm_transcript::load_worker_messages(&w, &history, &state.swarm_links);
            RpcResponse::ok(
                &req.id,
                json!({
                    "id": w.id,
                    "agent": w.agent,
                    "status": if w.stalled { "stalled" } else { w.status.as_str() },
                    "task": w.task,
                    "branch": w.branch,
                    "parent_id": w.parent_id,
                    "session_id": saved.as_ref().map(|s| s.id.as_str()).unwrap_or(&worker_sid),
                    "history": history,
                    "messages": messages,
                    "output": peek,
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
                "turn_meta": state.turn_meta,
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
                    state.turn_meta = rec.turn_meta;
                    state.swarm_links.clear();
                    state.last_text = state.session_title.clone();
                    state.hub_seq += 1;
                    let workers = load_swarm_nodes_for_session(&state.cfg, &state.session);
                    let _ = state.tx.send(HudEvent::Swarm { workers });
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
                        "turn_meta": state.turn_meta,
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
        "agent_login" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase();
            let Some((bin, args)) = crate::agent_auth::login_command(&id) else {
                return Some(RpcResponse::err(&req.id, "invalid_args", "login is only supported for codex, claude, and agy", None));
            };
            if !vayu_core::env::has_binary(bin) {
                return Some(RpcResponse::err(&req.id, "not_found", format!("{bin} is not installed"), None));
            }
            let jid = state.jobs.next_id();
            match state.jobs.start(
                jid,
                "agent_auth".into(),
                id.clone(),
                format!("Sign in {id}"),
                bin.into(),
                args.iter().map(|s| (*s).to_string()).collect(),
                "lines".into(),
                String::new(),
                None,
            ) {
                Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "self_update" => {
            if !vayu_core::env::has_binary("mise") {
                return Some(RpcResponse::err(
                    &req.id,
                    "not_found",
                    "mise not found — copy the `mise use -g` or install script command below",
                    None,
                ));
            }
            let jid = state.jobs.next_id();
            match state.jobs.start(
                jid,
                "self_update".into(),
                "vayu".into(),
                "Update vayu via mise".into(),
                "mise".into(),
                vec!["upgrade".into(), "github:1bharath-yadav/vayu".into()],
                "lines".into(),
                String::new(),
                None,
            ) {
                Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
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
        "list_agent_models" => {
            let agent = req
                .params
                .get("agent")
                .and_then(Value::as_str)
                .unwrap_or(&state.cfg.voice.default_backend)
                .trim()
                .to_ascii_lowercase();
            let models = crate::agent_models::list_agent_models(&agent);
            RpcResponse::ok(&req.id, json!({ "agent": agent, "models": models, "count": models.len() }))
        }
        "get_agent_config" => {
            let installed: Vec<&str> = crate::agent::SUPPORTED_AGENTS
                .iter()
                .copied()
                .filter(|a| vayu_core::env::find_binary(a).is_some())
                .collect();
            RpcResponse::ok(
                &req.id,
                json!({
                    "default_backend": state.cfg.voice.default_backend,
                    "supported_agents": crate::agent::SUPPORTED_AGENTS,
                    "installed_agents": installed,
                    "agents": state.cfg.agents,
                }),
            )
        }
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
            crate::agent_pool::sync_pinned_and_warm(&state.cfg);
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
        "list_dots" => {
            let base = vayu_core::config::dots_dir();
            let _ = crate::dots::ensure_firstmate_dot(&state.cfg.swarm.default_agent);
            let dots = crate::dots::list_dots_at(&base);
            RpcResponse::ok(&req.id, json!({ "count": dots.len(), "dots": dots }))
        }
        "get_dot" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let base = vayu_core::config::dots_dir();
            match crate::dots::get_dot_at(&base, id) {
                Some(p) => {
                    let mem_count = crate::dot_memory::active_memory_count_at(&base, &p.id);
                    RpcResponse::ok(&req.id, json!({ "dot": p, "mem_count": mem_count }))
                }
                None => RpcResponse::err(&req.id, "not_found", format!("dot '{id}' not found"), None),
            }
        }
        "create_dot" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let name = req.params.get("name").and_then(Value::as_str);
            let role = req.params.get("role").and_then(Value::as_str);
            let agent = req.params.get("agent").and_then(Value::as_str).unwrap_or(&state.cfg.swarm.default_agent);
            let projects: Vec<String> = req.params.get("projects").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
            let skills: Vec<String> = req.params.get("allowed_skills").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
            let base = vayu_core::config::dots_dir();
            match crate::dots::create_dot_at(&base, id, name, role, agent, &projects, &skills) {
                Ok((p, created)) => RpcResponse::ok(&req.id, json!({ "dot": p, "created": created })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "update_dot" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let patch: crate::dots::DotPatch = match serde_json::from_value(req.params.clone()) {
                Ok(p) => p,
                Err(e) => return Some(RpcResponse::err(&req.id, "invalid_args", format!("invalid dot patch: {e}"), None)),
            };
            let base = vayu_core::config::dots_dir();
            match crate::dots::update_dot_at(&base, id, &patch) {
                Ok(p) => {
                    let mem_count = crate::dot_memory::active_memory_count_at(&base, &p.id);
                    RpcResponse::ok(&req.id, json!({ "dot": p, "mem_count": mem_count }))
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "delete_dot" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::dots::delete_dot_at(&vayu_core::config::dots_dir(), id) {
                Ok(deleted) => RpcResponse::ok(&req.id, json!({ "id": id, "deleted": deleted })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "bind_dot_project" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let pid = req.params.get("project_id").and_then(Value::as_str).unwrap_or("");
            match crate::dots::bind_project_at(&vayu_core::config::dots_dir(), id, pid) {
                Ok(p) => RpcResponse::ok(&req.id, json!({ "dot": p })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "unbind_dot_project" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let pid = req.params.get("project_id").and_then(Value::as_str).unwrap_or("");
            match crate::dots::unbind_project_at(&vayu_core::config::dots_dir(), id, pid) {
                Ok(p) => RpcResponse::ok(&req.id, json!({ "dot": p })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "dot_mem_ls" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("firstmate");
            let query = req.params.get("query").and_then(Value::as_str).unwrap_or("");
            let pinned = req.params.get("pinned").and_then(Value::as_bool).unwrap_or(false);
            let limit = req.params.get("limit").and_then(Value::as_u64).unwrap_or(20) as usize;
            let rows = crate::dot_memory::search_memory_at(&vayu_core::config::dots_dir(), id, query, pinned, limit);
            RpcResponse::ok(&req.id, json!({ "dot": id, "count": rows.len(), "memories": rows }))
        }
        "dot_mem_add" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("firstmate");
            let text = req.params.get("text").and_then(Value::as_str).unwrap_or("");
            let kind = req.params.get("kind").and_then(Value::as_str).unwrap_or("fact");
            let source = req.params.get("source").and_then(Value::as_str).unwrap_or("rpc");
            let pinned = req.params.get("pinned").and_then(Value::as_bool).unwrap_or(false);
            let supersedes = req.params.get("supersedes").and_then(Value::as_str).map(String::from);
            match crate::dot_memory::append_memory_at(&vayu_core::config::dots_dir(), id, text, kind, source, pinned, supersedes) {
                Ok(res) => RpcResponse::ok(&req.id, json!({ "record": res.record, "redacted": res.redacted })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "dot_mem_forget" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("firstmate");
            let mem_id = req.params.get("mem_id").and_then(Value::as_str).unwrap_or("");
            match crate::dot_memory::forget_memory_at(&vayu_core::config::dots_dir(), id, mem_id) {
                Ok(forgotten) => RpcResponse::ok(&req.id, json!({ "dot": id, "mem_id": mem_id, "forgotten": forgotten })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "dot_mem_rebuild" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("firstmate");
            match crate::dot_memory::rebuild_summary_at(&vayu_core::config::dots_dir(), id) {
                Ok(p) => RpcResponse::ok(&req.id, json!({ "dot": id, "summary_path": p.display().to_string() })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "route_status" => RpcResponse::ok(
            &req.id,
            json!({
                "mic_stt_target": state.cfg.route.mic_target,
                "mic_grace_ms": state.cfg.route.mic_grace_ms,
                "mic_speak_reply": state.cfg.route.mic_speak_reply,
                "speech_live_provider": state.cfg.live.provider,
                "speech_live_model": state.cfg.live.model,
                "live_strict_fail_loud": state.cfg.route.live_strict_fail_loud,
            }),
        ),
        "set_route_config" => {
            let mut next = state.cfg.clone();
            if let Some(t) = req.params.get("mic_target").or_else(|| req.params.get("mic_stt_target")).and_then(Value::as_str)
                && !t.trim().is_empty()
            {
                next.route.mic_target = t.trim().to_string();
            }
            if let Some(g) = req.params.get("mic_grace_ms").and_then(Value::as_u64) {
                next.route.mic_grace_ms = g.min(5000);
            }
            if let Some(sp) = req.params.get("mic_speak_reply").and_then(Value::as_bool) {
                next.route.mic_speak_reply = sp;
            }
            if let Some(fl) = req.params.get("live_strict_fail_loud").and_then(Value::as_bool) {
                next.route.live_strict_fail_loud = fl;
            }
            if let Err(e) = next.save() {
                return Some(RpcResponse::err(&req.id, "io_error", format!("failed to save config.toml: {e}"), None));
            }
            state.cfg = next;
            RpcResponse::ok(
                &req.id,
                json!({
                    "saved": true,
                    "mic_stt_target": state.cfg.route.mic_target,
                    "mic_grace_ms": state.cfg.route.mic_grace_ms,
                    "mic_speak_reply": state.cfg.route.mic_speak_reply,
                    "speech_live_provider": state.cfg.live.provider,
                    "speech_live_model": state.cfg.live.model,
                    "live_strict_fail_loud": state.cfg.route.live_strict_fail_loud,
                }),
            )
        }
        _ => return None,
    };
    Some(resp)
}
