//! Artifact, preset, job, and runtime control RPC handlers.

use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use vayu_core::{HudEvent, RpcRequest, RpcResponse, VoicePhase};
use crate::daemon::DaemonState;

pub fn handle(state: &mut DaemonState, req: &RpcRequest) -> Option<RpcResponse> {
    let resp = match req.method.as_str() {
        "list_artifacts" => {
            let plat = req.params.get("platform").and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| crate::catalog::current_platform_key());
            RpcResponse::ok(&req.id, crate::artifacts::list_artifacts_payload_for(plat))
        }
        "get_artifact" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            let plat = req.params.get("platform").and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| crate::catalog::current_platform_key());
            match crate::artifacts::get_artifact_for_platform(id, plat) {
                Ok((m, html)) => {
                    let bins = crate::artifacts::bin_status_map(&m);
                    let versions = crate::artifacts::bin_version_map(&m);
                    let saved = crate::artifacts::load_saved_presets(&m.id);
                    let http_url = m.has_html.then(|| crate::artifact_http::artifact_http_url(&m.id, &state.artifact_http_token));
                    RpcResponse::ok(
                        &req.id,
                        json!({
                            "manifest": m,
                            "html": html,
                            "bin_status": bins,
                            "bin_versions": versions,
                            "saved_presets": saved,
                            "http_url": http_url,
                        }),
                    )
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "install_artifact" => {
            let manifest_raw = req
                .params
                .get("manifest")
                .map(|v| {
                    if let Some(s) = v.as_str() {
                        s.to_string()
                    } else {
                        serde_json::to_string(v).unwrap_or_default()
                    }
                })
                .unwrap_or_default();
            let html = req.params.get("html").and_then(Value::as_str);
            let source = req.params.get("source").and_then(Value::as_str).unwrap_or("local");
            let origin = req.params.get("origin").and_then(Value::as_str).unwrap_or("");
            let assets = req.params.get("assets").and_then(Value::as_object).map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect::<std::collections::BTreeMap<String, String>>()
            });
            match crate::artifacts::install_artifact_bundle(&manifest_raw, html, assets.as_ref(), source, origin) {
                Ok(m) => {
                    let bins = crate::artifacts::bin_status_map(&m);
                    RpcResponse::ok(&req.id, json!({ "manifest": m, "bin_status": bins }))
                }
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "discover_artifacts" => {
            let plat = req.params.get("platform").and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| crate::catalog::current_platform_key());
            RpcResponse::ok(&req.id, crate::artifact_discover::discover_artifacts_payload(plat))
        }
        "install_discovered_artifact" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::artifact_discover::install_discovered_artifact(id) {
                Ok(v) => RpcResponse::ok(&req.id, v),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "delete_artifact" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match crate::artifacts::delete_artifact(id) {
                Ok(deleted) => RpcResponse::ok(&req.id, json!({ "deleted": deleted, "id": id })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "save_artifact_preset" => {
            let aid = req.params.get("artifact_id").and_then(Value::as_str).unwrap_or("");
            let concept_id = req.params.get("concept_id").and_then(Value::as_str).unwrap_or("").to_string();
            let label = req.params.get("label").and_then(Value::as_str).unwrap_or("").to_string();
            let description = req.params.get("description").and_then(Value::as_str).unwrap_or("").to_string();
            let action = req.params.get("action").and_then(Value::as_str).unwrap_or("").to_string();
            let mut values = std::collections::BTreeMap::new();
            if let Some(obj) = req.params.get("values").and_then(Value::as_object) {
                for (k, v) in obj {
                    let s = v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string());
                    if !s.trim().is_empty() {
                        values.insert(k.clone(), s.trim().to_string());
                    }
                }
            }
            let sp = crate::artifacts::SavedPreset {
                id: req.params.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                concept_id,
                label,
                description,
                action,
                values,
            };
            match crate::artifacts::save_preset(aid, sp) {
                Ok(list) => RpcResponse::ok(&req.id, json!({ "saved_presets": list })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "delete_artifact_preset" => {
            let aid = req.params.get("artifact_id").and_then(Value::as_str).unwrap_or("");
            let cid = req.params.get("concept_id").and_then(Value::as_str).unwrap_or("");
            let pid = req.params.get("preset_id").and_then(Value::as_str).unwrap_or("");
            match crate::artifacts::delete_preset(aid, cid, pid) {
                Ok(deleted) => RpcResponse::ok(&req.id, json!({ "deleted": deleted })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "preview_artifact_job" | "run_artifact_job" => {
            let aid = req.params.get("artifact_id").and_then(Value::as_str).unwrap_or("");
            let (manifest, _) = match crate::artifacts::get_artifact_for_platform(aid, crate::catalog::current_platform_key()) {
                Ok(pair) => pair,
                Err(e) => return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None)),
            };
            let is_preview = req.method == "preview_artifact_job";
            let job_id = if is_preview { "preview".into() } else { state.jobs.next_id() };
            let resolved = match crate::artifacts::resolve_invocation(&manifest, &req.params, &job_id) {
                Ok(r) => r,
                Err(e) => return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None)),
            };
            match resolved {
                crate::artifacts::ResolvedInvocation::Batch { action, first_argv, steps } => {
                    let first_preview = format!("{} {}", action.bin, first_argv.join(" "));
                    if is_preview {
                        let preview = if steps.len() > 1 {
                            format!("# {} files (showing 1/{}):\n{first_preview}", steps.len(), steps.len())
                        } else {
                            first_preview
                        };
                        return Some(RpcResponse::ok(&req.id, json!({
                            "bin": action.bin, "argv": first_argv, "preview": preview,
                            "count": steps.len(), "installed": vayu_core::env::has_binary(&action.bin),
                        })));
                    }
                    if !vayu_core::env::has_binary(&action.bin) {
                        return Some(RpcResponse::err(
                            &req.id, "not_found", format!("binary '{}' is not installed on PATH", action.bin),
                            (!manifest.requires.install_hint.is_empty()).then(|| manifest.requires.install_hint.clone()),
                        ));
                    }
                    let label = if steps.len() > 1 { format!("{} ({} files)", action.label, steps.len()) } else { action.label.clone() };
                    match state.jobs.start_batch(job_id, manifest.id, action.id, label, steps, action.progress, None) {
                        Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                        Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
                    }
                }
                crate::artifacts::ResolvedInvocation::Single { action, argv, out_path, cwd } => {
                    if is_preview {
                        let preview = format!("{} {}", action.bin, argv.join(" "));
                        return Some(RpcResponse::ok(&req.id, json!({
                            "bin": action.bin, "argv": argv, "preview": preview,
                            "installed": vayu_core::env::has_binary(&action.bin),
                        })));
                    }
                    if !vayu_core::env::has_binary(&action.bin) {
                        return Some(RpcResponse::err(
                            &req.id, "not_found", format!("binary '{}' is not installed on PATH", action.bin),
                            (!manifest.requires.install_hint.is_empty()).then(|| manifest.requires.install_hint.clone()),
                        ));
                    }
                    match state.jobs.start(job_id, manifest.id, action.id, action.label, action.bin, argv, action.progress, out_path, cwd) {
                        Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                        Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
                    }
                }
            }
        }
        "install_artifact_dep" => {
            let aid = req.params.get("artifact_id").and_then(Value::as_str).unwrap_or("");
            let bin = req.params.get("bin").and_then(Value::as_str);
            let (manifest, _) = match crate::artifacts::get_artifact_for_platform(aid, crate::catalog::current_platform_key()) {
                Ok(pair) => pair,
                Err(e) => return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None)),
            };
            let (label, script) = match crate::artifacts::resolve_install_script(&manifest, bin) {
                Ok(pair) => pair,
                Err(e) => return Some(RpcResponse::err(&req.id, e.code(), e.to_string(), None)),
            };
            if !vayu_core::env::has_binary("sh") {
                return Some(RpcResponse::err(&req.id, "unsupported", "POSIX 'sh' not found on PATH for running artifact install script", None));
            }
            let job_id = state.jobs.next_id();
            match state.jobs.start(
                job_id,
                manifest.id,
                "install-dep".into(),
                label,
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
        "artifact_storage" => RpcResponse::ok(&req.id, crate::artifacts::artifact_storage_stats()),
        "clean_artifact_storage" => {
            let include_shared = req.params.get("include_shared").and_then(Value::as_bool).unwrap_or(false);
            RpcResponse::ok(&req.id, crate::artifacts::clean_artifact_temp(include_shared))
        }
        "list_jobs" => {
            let jobs = state.jobs.list();
            state.jobs.persist();
            RpcResponse::ok(&req.id, json!({ "jobs": jobs, "count": jobs.len() }))
        }
        "get_job" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match state.jobs.get(id) {
                Some(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                None => RpcResponse::err(&req.id, "not_found", format!("job '{id}' not found"), None),
            }
        }
        "cancel_job" => {
            let id = req.params.get("id").and_then(Value::as_str).unwrap_or("");
            match state.jobs.cancel(id) {
                Ok(job) => RpcResponse::ok(&req.id, json!({ "job": job })),
                Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
            }
        }
        "reset_session" => {
            let custom = req.params.get("session").and_then(Value::as_str);
            let proj = req.params.get("project_id").and_then(Value::as_str);
            if let Some(pid) = proj.map(str::trim).filter(|s| !s.is_empty())
                && crate::sessions::get_project(pid).is_none()
            {
                return Some(RpcResponse::err(&req.id, "not_found", format!("project '{pid}' not found"), None));
            }
            state.reset_session_in_project(custom, proj);
            RpcResponse::ok(&req.id, state.snapshot_json())
        }
        "stop" => {
            let _ = state
                .fsm
                .transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), "Ready");
            state.last_text = "Ready".into();
            state.hub_seq += 1;
            state.emit_state();
            RpcResponse::ok(&req.id, state.snapshot_json())
        }
        "hide" => {
            state.hud_hidden = true;
            let _ = state.tx.send(HudEvent::HudHidden { hide: true });
            RpcResponse::ok(&req.id, json!({ "hud_hidden": true }))
        }
        "show" => {
            state.hud_hidden = false;
            let _ = state.tx.send(HudEvent::HudHidden { hide: false });
            RpcResponse::ok(&req.id, json!({ "hud_hidden": false }))
        }
        "toggle_hud" => {
            state.hud_hidden = !state.hud_hidden;
            let _ = state
                .tx
                .send(HudEvent::HudHidden { hide: state.hud_hidden });
            RpcResponse::ok(&req.id, json!({ "hud_hidden": state.hud_hidden }))
        }
        "swarm_link" => {
            let from = req
                .params
                .get("from")
                .and_then(Value::as_str)
                .unwrap_or("parent")
                .to_string();
            let to = req
                .params
                .get("to")
                .and_then(Value::as_str)
                .unwrap_or("worker")
                .to_string();
            let seq = state.record_swarm_link(from.clone(), to.clone());
            RpcResponse::ok(&req.id, json!({ "from": from, "to": to, "seq": seq }))
        }
        "abort" => {
            state.aborted = true;
            state.abort_signal.store(true, Ordering::Relaxed);
            for (_, tx) in state.pending_confirms.drain() {
                let _ = tx.send(crate::daemon_broker::ConfirmReply::deny());
            }
            let _ = state.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), "Aborted");
            state.last_text = "Aborted".into();
            state.hub_seq += 1;
            state.emit_state();
            let _ = state.tx.send(HudEvent::Audit { op: "abort".into(), ctx: "user".into() });
            RpcResponse::ok(&req.id, json!({ "ok": true, "aborted": true }))
        }
        "interrupt" => {
            state.aborted = false;
            state.abort_signal.store(false, Ordering::Relaxed);
            let _ = state.fsm.transition(vayu_core::VoiceState::Listening, Some(VoicePhase::Listening), "Interrupted");
            state.last_text = "Interrupted".into();
            state.hub_seq += 1;
            state.emit_state();
            RpcResponse::ok(&req.id, json!({ "ok": true, "interrupted": true }))
        }
        "steer" => {
            let note = req
                .params
                .get("note")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if note.is_empty() {
                return Some(RpcResponse::err(&req.id, "invalid_args", "steer note is required", None));
            }
            state.steer_queue.push(note.clone());
            let _ = state.tx.send(HudEvent::Audit { op: "steer".into(), ctx: note.clone() });
            RpcResponse::ok(&req.id, json!({ "ok": true, "queued": state.steer_queue.len(), "note": note }))
        }
        _ => return None,
    };
    Some(resp)
}
