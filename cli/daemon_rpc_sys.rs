//! Safety, overlay, Live, system config, attachment staging, and file-list RPC handlers.

use serde_json::{Value, json};
use std::path::PathBuf;
use vayu_core::{HudEvent, OverlayKind, OverlayShape, RpcRequest, RpcResponse, SafetyPolicy};
use crate::daemon::DaemonState;
use crate::daemon_config::*;

pub fn handle(state: &mut DaemonState, req: &RpcRequest) -> Option<RpcResponse> {
    let resp = match req.method.as_str() {
        "safety_status" => RpcResponse::ok(
            &req.id,
            json!({
                "mode": state.cfg.gate.mode,
                "aborted": state.aborted,
                "steer_queued": state.steer_queue.len(),
                "deny_apps": state.cfg.gate.deny_apps.len(),
                "patterns": state.cfg.gate.patterns.len(),
            }),
        ),
        "windows" => match state.platform.list_windows() {
            Ok(list) => RpcResponse::ok(&req.id, json!({ "windows": list })),
            Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
        },
        "safety_check" => {
            let pol = SafetyPolicy::new(state.cfg.gate.clone());
            let app = req.params.get("app").and_then(Value::as_str).unwrap_or("");
            let title = req.params.get("title").and_then(Value::as_str).unwrap_or("");
            let cmd = req.params.get("cmd").and_then(Value::as_str).unwrap_or("");
            let text = req.params.get("text").and_then(Value::as_str).unwrap_or("");
            let d = pol.evaluate(app, title, cmd, text);
            RpcResponse::ok(&req.id, serde_json::to_value(d).unwrap_or(Value::Null))
        }
        "draw" => {
            let kind = match req.params.get("kind").and_then(Value::as_str) {
                Some(raw) => match OverlayKind::parse(raw) {
                    Some(k) => k,
                    None => {
                        return Some(RpcResponse::err(
                            &req.id,
                            "invalid_args",
                            format!("unknown overlay kind '{raw}'"),
                            Some("Valid kinds: box, circle, arrow, underline, text, badge, pointer".into()),
                        ));
                    }
                },
                None => OverlayKind::Box,
            };
            let coord = |key: &str, default: f32| -> std::result::Result<f32, RpcResponse> {
                let v = req.params.get(key).and_then(Value::as_f64).unwrap_or(default as f64) as f32;
                if !v.is_finite() {
                    return Err(RpcResponse::err(&req.id, "invalid_args", format!("'{key}' must be finite"), None));
                }
                Ok(v.clamp(0.0, 1000.0))
            };
            let (x, y, w, h) = match (coord("x", 100.0), coord("y", 100.0), coord("w", 200.0), coord("h", 80.0)) {
                (Ok(x), Ok(y), Ok(w), Ok(h)) => (x, y, w, h),
                (Err(e), _, _, _) | (_, Err(e), _, _) | (_, _, Err(e), _) | (_, _, _, Err(e)) => return Some(e),
            };
            let id = req
                .params
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("ann-{}", crate::sessions::now_ms()));
            let explicit_ttl = req.params.get("ttl_ms").and_then(Value::as_u64);
            let ttl_ms = crate::reflex::resolve_overlay_ttl_ms(&state.cfg, explicit_ttl);
            let shape = OverlayShape {
                id: id.clone(),
                kind,
                x,
                y,
                w,
                h,
                label: req.params.get("label").and_then(Value::as_str).unwrap_or("").to_string(),
                color: req.params.get("color").and_then(Value::as_str).unwrap_or("#D97757").to_string(),
                ttl_ms,
            };
            state.track_annotation(&shape);
            let active_count = state.active_annotations.len();
            let _ = state.tx.send(HudEvent::DrawOverlay(shape));
            RpcResponse::ok(
                &req.id,
                json!({
                    "ok": true,
                    "id": id,
                    "kind": kind.as_str(),
                    "ttl_ms": ttl_ms,
                    "active_count": active_count,
                }),
            )
        }
        "clear_overlay" => {
            let id = req
                .params
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let cleared = state.clear_annotations(id.as_deref());
            let active_count = state.active_annotations.len();
            let _ = state.tx.send(HudEvent::ClearOverlay { id: id.clone() });
            RpcResponse::ok(
                &req.id,
                json!({ "ok": true, "id": id, "cleared": cleared, "active_count": active_count }),
            )
        }
        "overlay_status" => {
            state.prune_expired_annotations();
            RpcResponse::ok(
                &req.id,
                json!({
                    "active_count": state.active_annotations.len(),
                    "suspend_ack_seq": state.suspend_ack_seq,
                }),
            )
        }
        "overlay_suspended" => {
            let ack_id = req.params.get("ack_id").and_then(Value::as_u64).unwrap_or(0);
            let matched = if let Some(tx) = state.pending_suspend_acks.remove(&ack_id) {
                let _ = tx.send(());
                true
            } else {
                false
            };
            RpcResponse::ok(&req.id, json!({ "ok": true, "ack_id": ack_id, "matched": matched }))
        }
        "resume_overlay" => {
            let _ = state.tx.send(HudEvent::ResumeOverlay);
            RpcResponse::ok(&req.id, json!({ "ok": true }))
        }
        "confirm_reply" => {
            let req_id = req.params.get("req_id").and_then(Value::as_str).unwrap_or("").to_string();
            let confirm_id = req.params.get("confirm_id").and_then(Value::as_str).unwrap_or("").to_string();
            let device_id = req.params.get("device_id").and_then(Value::as_str).unwrap_or("local").to_string();
            let approved_in = req.params.get("approved").and_then(Value::as_bool).unwrap_or(false);
            let decision_in = req.params.get("decision").and_then(Value::as_str);
            let answer_in = req.params.get("answer").and_then(Value::as_str).map(String::from);
            let parsed = crate::agent_permissions::PermissionDecision::from_wire(
                decision_in,
                approved_in,
                answer_in.as_deref(),
            );
            let approved = parsed.is_allowed();
            let dec_str = parsed.as_str().to_string();
            let key = if !confirm_id.is_empty() { confirm_id.as_str() } else { req_id.as_str() };
            let outcome = state.broker.resolve_confirm_decision(
                key,
                approved,
                &dec_str,
                &device_id,
                crate::sessions::now_ms(),
            );
            let (final_approved, final_dec, resolved_by, already_resolved, expired, rule_meta) = match outcome {
                crate::daemon_broker::ConfirmOutcome::Resolved {
                    approved: prev_ok,
                    decision,
                    resolved_by_device,
                    already_resolved,
                    tool,
                    target,
                } => (prev_ok, decision, Some(resolved_by_device), already_resolved, false, (tool, target)),
                crate::daemon_broker::ConfirmOutcome::Expired => {
                    (false, "deny".into(), Some("timeout".into()), false, true, (None, None))
                }
                crate::daemon_broker::ConfirmOutcome::NotFound => {
                    (approved, dec_str.clone(), Some(device_id.clone()), false, false, (None, None))
                }
            };
            if !already_resolved
                && final_dec == "allow_always"
                && let (Some(tool), Some(target)) = rule_meta
                && !tool.trim().is_empty()
                && !target.trim().is_empty()
            {
                let _ = crate::agent_permissions::record_allow_always(&tool, &target);
            }
            let pending_id = if !confirm_id.is_empty() {
                confirm_id.clone()
            } else {
                state.pending_confirm_reqs.remove(&req_id).unwrap_or_default()
            };
            let matched = if !already_resolved && let Some(tx) = state.pending_confirms.remove(&pending_id) {
                state.pending_confirm_reqs.retain(|_, v| v != &pending_id);
                let _ = tx.send(crate::daemon_broker::ConfirmReply {
                    approved: final_approved,
                    decision: final_dec.clone(),
                    answer: answer_in,
                });
                true
            } else {
                false
            };
            state.emit_event(HudEvent::ConfirmResolved {
                req_id: req_id.clone(),
                approved: final_approved,
                confirm_id: (!confirm_id.is_empty()).then_some(confirm_id.clone()),
                resolved_by_device: resolved_by.clone(),
                decision: Some(final_dec.clone()),
            });
            RpcResponse::ok(
                &req.id,
                json!({
                    "ok": true,
                    "req_id": req_id,
                    "confirm_id": confirm_id,
                    "approved": final_approved,
                    "decision": final_dec,
                    "matched": matched,
                    "already_resolved": already_resolved,
                    "expired": expired,
                    "resolved_by_device": resolved_by,
                }),
            )
        }
        "list_permission_rules" => {
            let rules = crate::agent_permissions::list_rules();
            RpcResponse::ok(&req.id, json!({ "rules": rules, "count": rules.len() }))
        }
        "delete_permission_rule" => {
            let Some(idx) = req.params.get("index").and_then(Value::as_u64).map(|v| v as usize) else {
                return Some(RpcResponse::err(&req.id, "invalid_args", "index is required", None));
            };
            match crate::agent_permissions::delete_rule(idx) {
                Ok(removed) => RpcResponse::ok(&req.id, json!({ "ok": true, "removed": removed })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "cancel_grace" => {
            let job_id = req.params.get("job_id").and_then(Value::as_str).unwrap_or("").trim();
            if job_id.is_empty() {
                return Some(RpcResponse::err(&req.id, "invalid_args", "job_id is required", None));
            }
            let canceled = state.broker.cancel_grace(job_id);
            RpcResponse::ok(&req.id, json!({
                "ok": true,
                "job_id": job_id,
                "canceled": canceled,
                "state": if canceled { "canceled" } else { "not_pending" },
            }))
        }
        "server_status" => {
            let auth_set = !state.cfg.daemon.auth_token.trim().is_empty();
            RpcResponse::ok(
                &req.id,
                json!({
                    "online": true,
                    "bind_addr": state.cfg.server.bind_addr,
                    "tcp_bind": state.cfg.daemon.tcp_bind,
                    "auth_mode": if auth_set { "bearer" } else { "open" },
                    "token_ready": auth_set || vayu_core::config::server_token_path().is_file(),
                    "nodes_count": state.broker.list_nodes().len(),
                    "seq": state.broker.current_seq(),
                }),
            )
        }
        "set_daemon_auth" => {
            let rotate = req.params.get("rotate").and_then(Value::as_bool).unwrap_or(false);
            let mut next = state.cfg.clone();
            let minted = if rotate {
                match crate::daemon_auth::mint_bearer_token() {
                    Ok(t) => {
                        next.daemon.auth_token = t.clone();
                        Some(t)
                    }
                    Err(e) => return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None)),
                }
            } else {
                let raw = req.params.get("token").and_then(Value::as_str).unwrap_or("").trim();
                next.daemon.auth_token = raw.to_string();
                None
            };
            if let Err(e) = next.save() {
                return Some(RpcResponse::err(&req.id, "io_error", format!("failed to save config.toml: {e}"), None));
            }
            let auth_set = !next.daemon.auth_token.trim().is_empty();
            state.cfg = next;
            let mut out = json!({
                "ok": true,
                "auth_mode": if auth_set { "bearer" } else { "open" },
                "token_ready": auth_set,
            });
            if let Some(tok) = minted {
                out["token"] = json!(tok);
            }
            RpcResponse::ok(&req.id, out)
        }
        "server_nodes" => {
            let nodes = state.broker.list_nodes();
            RpcResponse::ok(&req.id, json!({ "count": nodes.len(), "nodes": nodes }))
        }
        "resume_from_seq" => {
            let since_seq = req.params.get("since_seq").or_else(|| req.params.get("seq")).and_then(Value::as_u64).unwrap_or(0);
            let (events, evicted) = state.broker.events_since(since_seq);
            RpcResponse::ok(
                &req.id,
                json!({
                    "current_seq": state.broker.current_seq(),
                    "evicted": evicted,
                    "events": events,
                }),
            )
        }
        "live_status" => RpcResponse::ok(&req.id, crate::live_runner::live_status_json(state)),
        "live_stop" => RpcResponse::ok(&req.id, crate::live_runner::stop_live_session(state)),
        "live_camera" => {
            let enabled = req.params.get("enabled").and_then(Value::as_bool).unwrap_or(!state.live_camera_on);
            state.live_camera_on = enabled;
            let mut out = live_config_snapshot_json(state);
            out["ok"] = json!(true);
            out["camera_on"] = json!(state.live_camera_on);
            RpcResponse::ok(&req.id, out)
        }
        "live_push_frame" => {
            if !state.live_running {
                return Some(RpcResponse::err(&req.id, "not_running", "live session not running", None));
            }
            let b64 = req.params.get("jpeg_b64").and_then(Value::as_str).unwrap_or("").trim();
            if b64.is_empty() || b64.len() > 240_000 {
                return Some(RpcResponse::err(&req.id, "invalid_args", "invalid or oversized jpeg_b64 frame", None));
            }
            let bytes = match crate::attachments::decode_base64(b64) {
                Ok(b) if b.len() >= 128 && b.starts_with(&[0xFF, 0xD8]) => b,
                Ok(_) => return Some(RpcResponse::err(&req.id, "invalid_args", "frame is not valid JPEG data", None)),
                Err(e) => return Some(RpcResponse::err(&req.id, "invalid_args", format!("bad base64 frame: {e}"), None)),
            };
            let len = bytes.len();
            let sent = state.live_frame_tx.as_ref().is_some_and(|tx| tx.send(bytes).is_ok());
            RpcResponse::ok(&req.id, json!({ "ok": sent, "bytes": len }))
        }
        "live_send_file" => {
            let raw_path = req.params.get("path").and_then(Value::as_str).unwrap_or("").trim();
            if raw_path.is_empty() {
                return Some(RpcResponse::err(&req.id, "invalid_args", "path is required", None));
            }
            if !state.live_running {
                return Some(RpcResponse::err(&req.id, "not_running", "start Live mode first to share files", None));
            }
            let p = PathBuf::from(raw_path);
            match crate::live_camera::prepare_live_file_payload(&p) {
                Ok(crate::live_camera::LiveFilePayload::Image { name, jpeg }) => {
                    let bytes = jpeg.len();
                    let sent = state.live_frame_tx.as_ref().is_some_and(|tx| tx.send(jpeg).is_ok());
                    if sent && let Some(ctx_tx) = &state.live_ctx_tx {
                        let _ = ctx_tx.send(format!("[User shared image: {name} ({bytes} bytes)]"));
                    }
                    RpcResponse::ok(&req.id, json!({ "ok": sent, "kind": "image", "name": name, "bytes": bytes }))
                }
                Ok(crate::live_camera::LiveFilePayload::Text { name, content, truncated }) => {
                    let note = if truncated {
                        format!("[User shared file: {name} (truncated to first 4000 chars)]\n{content}")
                    } else {
                        format!("[User shared file: {name}]\n{content}")
                    };
                    let sent = state.live_ctx_tx.as_ref().is_some_and(|tx| tx.send(note).is_ok());
                    RpcResponse::ok(&req.id, json!({ "ok": sent, "kind": "text", "name": name, "truncated": truncated }))
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "get_live_config" => RpcResponse::ok(&req.id, live_config_snapshot_json(state)),
        "set_live_config" => {
            let mut next = state.cfg.clone();
            if let Err(e) = apply_live_config_patch(&mut next, &req.params) {
                return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None));
            }
            if let Err(e) = next.save() {
                return Some(RpcResponse::err(&req.id, "io_error", format!("failed to save config.toml: {e}"), None));
            }
            state.cfg = next;
            crate::agent_pool::sync_pinned_and_warm(&state.cfg);
            let mut out = live_config_snapshot_json(state);
            out["saved"] = json!(true);
            RpcResponse::ok(&req.id, out)
        }
        "set_api_key" => {
            let name = req.params.get("name").and_then(Value::as_str).unwrap_or("").trim();
            let is_base_url = ALLOWED_BASE_URLS.contains(&name);
            if !ALLOWED_API_KEYS.contains(&name) && !is_base_url {
                let mut allowed = ALLOWED_API_KEYS.to_vec();
                allowed.extend_from_slice(ALLOWED_BASE_URLS);
                return Some(RpcResponse::err(
                    &req.id,
                    "invalid_args",
                    format!("unsupported API key or base URL '{name}'"),
                    Some(format!("Allowed: {}", allowed.join(", "))),
                ));
            }
            let clear = req.params.get("clear").and_then(Value::as_bool).unwrap_or(false);
            let value = if clear {
                None
            } else {
                req.params.get("value").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
            };
            if is_base_url
                && let Some(v) = value
                && let Err(e) = validate_base_url(name, v)
            {
                return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None));
            }
            let path = vayu_core::config::env_file_path();
            if let Err(e) = vayu_core::config::set_env_file_key_at(&path, name, value) {
                return Some(RpcResponse::err(&req.id, "io_error", format!("failed to save env file: {e}"), None));
            }
            let mut out = live_config_snapshot_json(state);
            out["saved"] = json!(true);
            out["name"] = json!(name);
            out["status"] = json!(vayu_core::config::api_key_status(name));
            RpcResponse::ok(&req.id, out)
        }
        "get_system_info" => RpcResponse::ok(
            &req.id,
            crate::sys_rpc::system_info_json(&state.cfg, state.platform.name()),
        ),
        "check_readiness" => {
            let refresh = req.params.get("refresh").and_then(Value::as_bool).unwrap_or(false);
            if !refresh && let Some(cached) = &state.readiness_cache {
                return Some(RpcResponse::ok(&req.id, cached.clone()));
            }
            let res = crate::sys_rpc::probe_readiness(&state.cfg);
            state.readiness_cache = Some(res.clone());
            RpcResponse::ok(&req.id, res)
        }
        "get_app_config" => RpcResponse::ok(&req.id, crate::sys_rpc::app_config_json(&state.cfg)),
        "set_app_config" => {
            let mut next = state.cfg.clone();
            if let Err(e) = crate::sys_rpc::apply_app_config_patch(&mut next, &req.params) {
                return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None));
            }
            if let Err(e) = next.save() {
                return Some(RpcResponse::err(&req.id, "io_error", format!("failed to save config.toml: {e}"), None));
            }
            state.cfg = next;
            let mut out = crate::sys_rpc::app_config_json(&state.cfg);
            out["saved"] = json!(true);
            RpcResponse::ok(&req.id, out)
        }
        "get_autostart" => RpcResponse::ok(&req.id, crate::sys_rpc::get_autostart_json()),
        "set_autostart" => {
            let enabled = req.params.get("enabled").and_then(Value::as_bool).unwrap_or(false);
            match crate::sys_rpc::set_autostart(enabled) {
                Ok(v) => RpcResponse::ok(&req.id, v),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "export_config" => RpcResponse::ok(&req.id, crate::sys_rpc::export_redacted_config_json(&state.cfg)),
        "stage_attachment" => {
            let kind = req.params.get("kind").and_then(Value::as_str).unwrap_or("large_text");
            let session_id = req.params.get("session_id").and_then(Value::as_str).unwrap_or(&state.session);
            let res = match kind {
                "clipboard_image" => crate::attachments::stage_clipboard_image(),
                "screen_capture" => crate::attachments::stage_screen_capture(),
                "upload" => {
                    let name = req.params.get("name").and_then(Value::as_str).unwrap_or("file.bin");
                    let mime = req.params.get("mime").and_then(Value::as_str).unwrap_or("application/octet-stream");
                    let data = req.params.get("data_b64").and_then(Value::as_str).unwrap_or("");
                    crate::attachments::stage_upload_bytes(session_id, name, mime, data)
                }
                _ => {
                    let text = req.params.get("text").and_then(Value::as_str).unwrap_or("");
                    let name = req.params.get("name").and_then(Value::as_str);
                    crate::attachments::stage_large_text(session_id, text, name)
                }
            };
            match res {
                Ok(att) => RpcResponse::ok(&req.id, json!({ "attachment": att })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "list_files" => {
            let query = req.params.get("query").and_then(Value::as_str).unwrap_or("");
            let pid = req.params.get("project_id").and_then(Value::as_str).unwrap_or(&state.project_id);
            let cwd = if pid.is_empty() {
                None
            } else {
                crate::sessions::get_project(pid)
                    .filter(|p| !p.cwd.is_empty())
                    .map(|p| PathBuf::from(p.cwd))
            };
            RpcResponse::ok(&req.id, crate::attachments::list_workspace_files(cwd.as_deref(), query))
        }
        _ => return None,
    };
    Some(resp)
}

#[cfg(test)]
mod confirmation_correlation_tests {
    use super::*;
    use crate::daemon::DaemonState;
    use serde_json::json;
    use vayu_core::{Config, RpcRequest};

    #[test]
    fn confirm_id_routes_reply_to_matching_waiter_even_when_req_ids_collide() {
        let mut state = DaemonState::new(Config::default());
        let first = state.broker.open_confirm_with_meta("same-ms-id", 60, None, None);
        state.broker.record_event(vayu_core::HudEvent::Level { value: 0.0 });
        let second = state.broker.open_confirm_with_meta("same-ms-id", 60, None, None);
        assert_ne!(first.confirm_id, second.confirm_id);

        let (first_tx, mut first_rx) = tokio::sync::oneshot::channel();
        let (second_tx, mut second_rx) = tokio::sync::oneshot::channel();
        state.pending_confirms.insert(first.confirm_id.clone(), first_tx);
        state.pending_confirms.insert(second.confirm_id.clone(), second_tx);
        state.pending_confirm_reqs.insert("same-ms-id".into(), second.confirm_id.clone());

        let req = RpcRequest {
            id: "reply-2".into(),
            method: "confirm_reply".into(),
            params: json!({
                "req_id": "same-ms-id",
                "confirm_id": second.confirm_id,
                "approved": true,
                "decision": "allow_once"
            }),
            token: None,
        };
        let resp = handle(&mut state, &req).unwrap();
        assert!(resp.ok);
        assert_eq!(resp.result.unwrap()["matched"], true);
        assert!(second_rx.try_recv().unwrap().approved);
        assert!(matches!(first_rx.try_recv(), Err(tokio::sync::oneshot::error::TryRecvError::Empty)));
    }
}
