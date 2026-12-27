//! Dot, Voice Routing (`[route]`), and Server Status RPC handlers (split from `rpc_handlers.rs`).

use std::sync::mpsc::Sender;

use serde_json::{Value, json};

use crate::rpc::{RpcCmd, UiEvent, rpc_call};

pub(super) fn handle_dot_cmd(ep: &str, tok: &str, cmd: RpcCmd, ev_tx: &Sender<UiEvent>) -> Option<RpcCmd> {
    match cmd {
        RpcCmd::CancelGrace { job_id } => {
            let _ = rpc_call(ep, tok, "cancel_grace", json!({ "job_id": job_id }));
        }
        RpcCmd::ListDots => {
            if let Ok(r) = rpc_call(ep, tok, "list_dots", json!({})) {
                let dots = r.get("dots").and_then(Value::as_array).cloned().unwrap_or_default();
                let _ = ev_tx.send(UiEvent::Dots(dots));
            }
        }
        RpcCmd::GetDot(id) => {
            if let Ok(r) = rpc_call(ep, tok, "get_dot", json!({ "id": id }))
                && let Some(d) = r.get("dot").cloned()
            {
                let _ = ev_tx.send(UiEvent::DotDetail(d));
            }
        }
        RpcCmd::CreateDot { id, name, role, agent } => {
            match rpc_call(ep, tok, "create_dot", json!({ "id": id, "name": name, "role": role, "agent": agent })) {
                Ok(r) => {
                    if let Some(d) = r.get("dot").cloned() { let _ = ev_tx.send(UiEvent::DotDetail(d)); }
                    let _ = ev_tx.send(UiEvent::Toast(format!("Created Dot '{id}'")));
                    let _ = handle_dot_cmd(ep, tok, RpcCmd::ListDots, ev_tx);
                    let _ = handle_dot_cmd(ep, tok, RpcCmd::DotMemLs { id, query: String::new() }, ev_tx);
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Create Dot error: {e}"))); }
            }
        }
        RpcCmd::UpdateDot(patch) => {
            match rpc_call(ep, tok, "update_dot", patch) {
                Ok(r) => {
                    if let Some(d) = r.get("dot").cloned() { let _ = ev_tx.send(UiEvent::DotDetail(d)); }
                    let _ = ev_tx.send(UiEvent::Toast("Saved Dot profile".into()));
                    let _ = handle_dot_cmd(ep, tok, RpcCmd::ListDots, ev_tx);
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Save Dot error: {e}"))); }
            }
        }
        RpcCmd::DeleteDot(id) => {
            match rpc_call(ep, tok, "delete_dot", json!({ "id": id })) {
                Ok(_) => {
                    let _ = ev_tx.send(UiEvent::Toast(format!("Deleted Dot '{id}'")));
                    let _ = handle_dot_cmd(ep, tok, RpcCmd::ListDots, ev_tx);
                    let _ = handle_dot_cmd(ep, tok, RpcCmd::GetDot("firstmate".into()), ev_tx);
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Delete Dot error: {e}"))); }
            }
        }
        RpcCmd::BindDotProject { dot_id, project_id } => {
            match rpc_call(ep, tok, "bind_dot_project", json!({ "id": dot_id, "project_id": project_id })) {
                Ok(r) => {
                    if let Some(d) = r.get("dot").cloned() { let _ = ev_tx.send(UiEvent::DotDetail(d)); }
                    let _ = handle_dot_cmd(ep, tok, RpcCmd::ListDots, ev_tx);
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Bind project error: {e}"))); }
            }
        }
        RpcCmd::UnbindDotProject { dot_id, project_id } => {
            match rpc_call(ep, tok, "unbind_dot_project", json!({ "id": dot_id, "project_id": project_id })) {
                Ok(r) => {
                    if let Some(d) = r.get("dot").cloned() { let _ = ev_tx.send(UiEvent::DotDetail(d)); }
                    let _ = handle_dot_cmd(ep, tok, RpcCmd::ListDots, ev_tx);
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Unbind project error: {e}"))); }
            }
        }
        RpcCmd::DotMemLs { id, query } => {
            if let Ok(r) = rpc_call(ep, tok, "dot_mem_ls", json!({ "id": id, "query": query, "limit": 40 })) {
                let rows = r.get("memories").and_then(Value::as_array).cloned().unwrap_or_default();
                let _ = ev_tx.send(UiEvent::DotMemList(rows));
            }
        }
        RpcCmd::DotMemAdd { id, text, kind, pinned } => {
            match rpc_call(ep, tok, "dot_mem_add", json!({ "id": id, "text": text, "kind": kind, "pinned": pinned, "source": "ui" })) {
                Ok(r) => {
                    let red = r.get("redacted").and_then(Value::as_bool).unwrap_or(false);
                    let _ = ev_tx.send(UiEvent::Toast(if red { "Saved memory (secret redacted)".into() } else { "Saved memory".into() }));
                    let _ = handle_dot_cmd(ep, tok, RpcCmd::DotMemLs { id, query: String::new() }, ev_tx);
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Memory add error: {e}"))); }
            }
        }
        RpcCmd::DotMemForget { id, mem_id } => {
            match rpc_call(ep, tok, "dot_mem_forget", json!({ "id": id, "mem_id": mem_id })) {
                Ok(_) => {
                    let _ = ev_tx.send(UiEvent::Toast("Memory forgotten".into()));
                    let _ = handle_dot_cmd(ep, tok, RpcCmd::DotMemLs { id, query: String::new() }, ev_tx);
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Forget error: {e}"))); }
            }
        }
        RpcCmd::DotMemRebuild(id) => {
            match rpc_call(ep, tok, "dot_mem_rebuild", json!({ "id": id })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Rebuilt summary.md".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Rebuild error: {e}"))); }
            }
        }
        RpcCmd::GetRouteConfig => {
            if let Ok(r) = rpc_call(ep, tok, "route_status", json!({})) {
                let _ = ev_tx.send(UiEvent::RouteConfig(r));
            }
        }
        RpcCmd::SaveRouteConfig { mic_target, mic_grace_ms, mic_speak_reply, live_strict_fail_loud } => {
            match rpc_call(ep, tok, "set_route_config", json!({
                "mic_target": mic_target,
                "mic_grace_ms": mic_grace_ms,
                "mic_speak_reply": mic_speak_reply,
                "live_strict_fail_loud": live_strict_fail_loud,
            })) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::RouteConfig(r));
                    let _ = ev_tx.send(UiEvent::Toast("Saved voice routing config".into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Save route error: {e}"))); }
            }
        }
        RpcCmd::GetServerStatus => {
            if let Ok(r) = rpc_call(ep, tok, "server_status", json!({})) {
                let _ = ev_tx.send(UiEvent::ServerStatus(r));
            }
        }
        other => return Some(other),
    }
    None
}
