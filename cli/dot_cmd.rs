//! AXI-compliant CLI handlers for `vayu dot`, `vayu server`, and `vayu route`.
//!
//! Defaults to compact TOON output, minimal list schemas, pre-computed counts,
//! definitive empty states, idempotent mutations, structured stdout errors, and zero prompts.

use serde_json::{Value, json};
use vayu_core::config::{Config, dots_dir, ensure_server_token, server_token_path};
use vayu_core::{Result, VayuError};

use crate::cli_args::{DotCmd, DotMemCmd, RouteCmd, ServerCmd};
use crate::dot_memory::{
    active_records_at, append_memory_at, forget_memory_at, rebuild_summary_at, search_memory_at,
};
use crate::dots::{
    bind_project_at, create_dot_at, delete_dot_at, ensure_firstmate_dot, get_dot_at, list_dots_at,
    unbind_project_at,
};
use crate::daemon;

const MEM_PREVIEW_CHARS: usize = 500;

fn truncate_preview(s: &str, max_chars: usize) -> (String, bool) {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        return (s.to_string(), false);
    }
    let cut: String = chars[..max_chars].iter().collect();
    (format!("{cut}... (truncated, {} chars total)", chars.len()), true)
}

pub fn handle_dot(cmd: DotCmd, cfg: &Config) -> Result<(Value, Vec<String>)> {
    let base = dots_dir();
    let _ = ensure_firstmate_dot(&cfg.swarm.default_agent);

    match cmd {
        DotCmd::Ls { fields } => {
            let rows = list_dots_at(&base);
            if rows.is_empty() {
                return Ok((
                    json!({ "count": 0, "dots": [], "message": "0 dots configured" }),
                    vec!["Run `vayu dot create --id \"<id>\" --agent codex`".into()],
                ));
            }
            let keep: Vec<&str> = fields
                .as_deref()
                .map(|f| f.split(',').map(str::trim).filter(|s| !s.is_empty()).collect())
                .unwrap_or_default();
            let list: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let full = json!({
                        "id": r.id,
                        "name": r.name,
                        "role": r.role,
                        "agent": r.agent,
                        "mem_count": r.mem_count,
                        "projects": r.projects.join(","),
                        "builtin": r.builtin,
                    });
                    if keep.is_empty() {
                        json!({
                            "id": full["id"],
                            "agent": full["agent"],
                            "mem_count": full["mem_count"],
                            "projects": full["projects"],
                        })
                    } else {
                        let mut m = serde_json::Map::new();
                        for k in &keep {
                            if let Some(v) = full.get(*k) {
                                m.insert((*k).to_string(), v.clone());
                            }
                        }
                        Value::Object(m)
                    }
                })
                .collect();
            let count = list.len();
            Ok((
                json!({ "count": count, "dots": list }),
                vec!["Run `vayu dot show <id>` for details".into()],
            ))
        }
        DotCmd::Create { id, name, role, agent, project, skill } => {
            let ag = agent.as_deref().unwrap_or(&cfg.swarm.default_agent);
            let (profile, created) = create_dot_at(&base, &id, name.as_deref(), role.as_deref(), ag, &project, &skill)?;
            Ok((
                json!({
                    "id": profile.id,
                    "agent": profile.default_agent,
                    "created": created,
                    "status": if created { "created" } else { "already exists (no-op)" },
                }),
                vec![format!("Run `vayu dot mem ls {}` to inspect memory", profile.id)],
            ))
        }
        DotCmd::Show { id } => {
            let p = get_dot_at(&base, &id)
                .ok_or_else(|| VayuError::NotFound(format!("dot '{id}' not found")))?;
            let mem_count = active_records_at(&base, &p.id).len();
            Ok((
                json!({
                    "id": p.id,
                    "name": p.name,
                    "role": p.role,
                    "agent": p.default_agent,
                    "effort": p.effort,
                    "projects": p.projects,
                    "allowed_skills": p.allowed_skills,
                    "allowed_actuators": p.allowed_actuators,
                    "mem_count": mem_count,
                }),
                vec![],
            ))
        }
        DotCmd::Delete { id } => {
            let deleted = delete_dot_at(&base, &id)?;
            Ok((
                json!({
                    "id": id,
                    "deleted": deleted,
                    "status": if deleted { "deleted" } else { "already absent (no-op)" },
                }),
                vec![],
            ))
        }
        DotCmd::Bind { id, project } => {
            let p = bind_project_at(&base, &id, &project)?;
            Ok((json!({ "id": p.id, "projects": p.projects }), vec![]))
        }
        DotCmd::Unbind { id, project } => {
            let p = unbind_project_at(&base, &id, &project)?;
            Ok((json!({ "id": p.id, "projects": p.projects }), vec![]))
        }
        DotCmd::Mem { action } => handle_dot_mem(&base, action),
    }
}

fn handle_dot_mem(base: &std::path::Path, action: DotMemCmd) -> Result<(Value, Vec<String>)> {
    match action {
        DotMemCmd::Ls { id, query, pinned, limit, full } => {
            if get_dot_at(base, &id).is_none() {
                return Err(VayuError::NotFound(format!("dot '{id}' not found")));
            }
            let total = active_records_at(base, &id).len();
            let rows = search_memory_at(base, &id, query.as_deref().unwrap_or(""), pinned, limit);
            if rows.is_empty() {
                return Ok((
                    json!({ "dot": id, "total": total, "memories": [], "message": "0 matching memories" }),
                    vec![format!("Run `vayu dot mem add {id} --text \"<fact>\"`")],
                ));
            }
            let mut any_trunc = false;
            let items: Vec<Value> = rows
                .into_iter()
                .map(|r| {
                    let (txt, tr) = if full { (r.text, false) } else { truncate_preview(&r.text, MEM_PREVIEW_CHARS) };
                    any_trunc |= tr;
                    json!({
                        "id": r.id,
                        "kind": r.kind,
                        "pinned": r.pinned,
                        "review": r.needs_review,
                        "text": txt,
                    })
                })
                .collect();
            let shown = items.len();
            let mut helps = Vec::new();
            if any_trunc {
                helps.push(format!("Run `vayu dot mem ls {id} --full` to see complete text"));
            }
            Ok((json!({ "dot": id, "count": format!("{shown} of {total}"), "memories": items }), helps))
        }
        DotMemCmd::Add { id, text, kind, source, pin } => {
            if get_dot_at(base, &id).is_none() {
                return Err(VayuError::NotFound(format!("dot '{id}' not found")));
            }
            let res = append_memory_at(base, &id, &text, &kind, &source, pin, None)?;
            Ok((
                json!({
                    "dot": id,
                    "id": res.record.id,
                    "redacted": res.redacted,
                    "needs_review": res.record.needs_review,
                }),
                vec![],
            ))
        }
        DotMemCmd::Forget { id, mem_id } => {
            let forgotten = forget_memory_at(base, &id, &mem_id)?;
            Ok((
                json!({
                    "dot": id,
                    "mem_id": mem_id,
                    "forgotten": forgotten,
                    "status": if forgotten { "tombstone appended" } else { "already absent (no-op)" },
                }),
                vec![],
            ))
        }
        DotMemCmd::Rebuild { id } => {
            let path = rebuild_summary_at(base, &id)?;
            Ok((json!({ "dot": id, "summary_path": path.display().to_string() }), vec![]))
        }
    }
}

pub fn handle_server(cmd: ServerCmd, cfg: &Config) -> Result<(Value, Vec<String>)> {
    match cmd {
        ServerCmd::Init => {
            let tok = ensure_server_token()?;
            let _ = ensure_firstmate_dot(&cfg.swarm.default_agent)?;
            Ok((
                json!({
                    "token_path": server_token_path().display().to_string(),
                    "token_len": tok.len(),
                    "bind_addr": cfg.server.bind_addr,
                    "firstmate_ready": true,
                }),
                vec![format!("Run `tailscale serve --bg http://{}` to expose privately over Tailscale", cfg.server.bind_addr)],
            ))
        }
        ServerCmd::Status => {
            let live = daemon::call_daemon("server_status", json!({}), None).ok().and_then(|r| r.result);
            let token_exists = server_token_path().is_file();
            Ok((
                live.unwrap_or_else(|| {
                    json!({
                        "online": false,
                        "bind_addr": cfg.server.bind_addr,
                        "token_ready": token_exists,
                        "nodes_count": 0,
                        "seq": 0,
                    })
                }),
                vec!["Run `vayu server serve-hint` for Tailscale Serve setup".into()],
            ))
        }
        ServerCmd::Nodes => {
            let live = daemon::call_daemon("server_nodes", json!({}), None).ok().and_then(|r| r.result);
            Ok((live.unwrap_or_else(|| json!({ "count": 0, "nodes": [], "message": "0 connected edge nodes" })), vec![]))
        }
        ServerCmd::ServeHint => Ok((
            json!({
                "tcp_cmd": format!("tailscale serve --bg http://{}", cfg.server.bind_addr),
                "unix_cmd": "sudo tailscale serve --bg unix:/run/vayu/vayu.sock",
                "auth_note": "Always pass Authorization: Bearer <server.token> on TCP upgrades; Tailscale-Funnel-Request is rejected.",
            }),
            vec![],
        )),
    }
}

pub fn handle_route(cmd: RouteCmd, mut cfg: Config) -> Result<(Value, Vec<String>)> {
    match cmd {
        RouteCmd::Status => Ok((
            json!({
                "mic_stt_target": cfg.route.mic_target,
                "mic_grace_ms": cfg.route.mic_grace_ms,
                "mic_speak_reply": cfg.route.mic_speak_reply,
                "speech_live_provider": cfg.live.provider,
                "speech_live_model": cfg.live.model,
                "live_strict_fail_loud": cfg.route.live_strict_fail_loud,
            }),
            vec![],
        )),
        RouteCmd::Set { mic_target, grace_ms, speak_reply } => {
            if let Some(t) = mic_target {
                cfg.route.mic_target = t.trim().to_string();
            }
            if let Some(g) = grace_ms {
                cfg.route.mic_grace_ms = g.min(5000);
            }
            if let Some(sp) = speak_reply {
                cfg.route.mic_speak_reply = sp;
            }
            cfg.save()?;
            Ok((
                json!({
                    "mic_stt_target": cfg.route.mic_target,
                    "mic_grace_ms": cfg.route.mic_grace_ms,
                    "mic_speak_reply": cfg.route.mic_speak_reply,
                }),
                vec![],
            ))
        }
    }
}
