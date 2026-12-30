//! Gemini Live tool declarations, safety-gated tool execution, and screenshot verification.

use std::sync::Arc;
use std::time::Duration;
use serde_json::{Value, json};
use tokio::sync::{Mutex, oneshot};
use vayu_core::config::Config;
use vayu_core::protocol::{HudEvent, MouseButton, RpcRequest};
use vayu_core::safety::GateAction;
use vayu_core::{CaptureTarget, Result, SafetyPolicy, VayuError};
use vayu_perception::{LiveFrame, LiveFrameEncoder};
use crate::capture::capture_with_daemon_state;
use crate::daemon::{DaemonState, dispatch_rpc};

use crate::live_runner::{CONFIRM_TIMEOUT_SEC, ToolTier, classify_tool, extract_norm_point};

const MAX_CLICK_FRAME_AGE_MS: u64 = 900;

/// Capture full display via shared `CaptureCoordinator` (`with_overlay_suspended` on Linux),
/// optionally burning the `[0..1000]` border ruler and a post-click crosshair onto the JPEG.
pub async fn capture_live_frame_with_marker(
    state: &Arc<Mutex<DaemonState>>,
    encoder: &Arc<Mutex<LiveFrameEncoder>>,
    force: bool,
    click_marker: Option<(f32, f32)>,
) -> Result<Option<LiveFrame>> {
    let coord_grid = state.lock().await.cfg.live.coordinate_grid;
    let frame = capture_with_daemon_state(state, CaptureTarget::Screen).await?;
    let spec = coord_grid.then(|| vayu_perception::GridOverlaySpec {
        bounds_norm: (0.0, 0.0, 1000.0, 1000.0),
        click_marker,
    });
    let mut enc = encoder.lock().await;
    let out = enc.encode_with_overlay(&frame, force, spec.as_ref())?;
    if out.is_some() {
        state.lock().await.live_zoom_bounds = None;
    }
    Ok(out)
}

pub async fn capture_live_frame(
    state: &Arc<Mutex<DaemonState>>,
    encoder: &Arc<Mutex<LiveFrameEncoder>>,
    force: bool,
) -> Result<Option<LiveFrame>> {
    capture_live_frame_with_marker(state, encoder, force, None).await
}

/// Block ONLY the calling tool task until the HUD sends `confirm_reply` (or timeout -> deny).
pub async fn request_confirmation(
    state: &Arc<Mutex<DaemonState>>,
    summary: String,
    reason: String,
    timeout: Duration,
) -> bool {
    let req_id = format!("live-cf-{}", crate::sessions::now_ms());
    let rx = {
        let mut st = state.lock().await;
        let ttl = st.cfg.server.confirm_ttl_sec;
        let ticket = st.broker.open_confirm(&req_id, ttl);
        let (tx, rx) = oneshot::channel();
        st.pending_confirms.insert(req_id.clone(), tx);
        st.emit_event(HudEvent::ConfirmRequest {
            req_id: req_id.clone(),
            summary,
            reason,
            confirm_id: Some(ticket.confirm_id),
            expires_at_ms: Some(ticket.expires_at_ms),
            tool: None,
            target: None,
            kind: Some("permission".into()),
            options: None,
        });
        rx
    };
    match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(reply)) => reply.approved,
        _ => {
            let mut st = state.lock().await;
            st.pending_confirms.remove(&req_id);
            false
        }
    }
}

fn evaluate_input_gate(cfg: &Config, tool_name: &str, text: &str) -> (GateAction, String) {
    let (app, title) = vayu_platform::default_backend()
        .list_windows()
        .ok()
        .and_then(|ws| ws.into_iter().find(|w| w.focused))
        .map(|w| (w.app, w.title))
        .unwrap_or_default();
    let d = SafetyPolicy::new(cfg.gate.clone()).evaluate(&app, &title, tool_name, text);
    (d.action, d.reason)
}

fn parse_mouse_button(raw: Option<&str>) -> MouseButton {
    match raw.unwrap_or("left").to_ascii_lowercase().as_str() {
        "right" => MouseButton::Right,
        "middle" => MouseButton::Middle,
        _ => MouseButton::Left,
    }
}

/// Execute one live tool call without blocking incoming audio.
/// Returns `(tool_response_json, optional_frame_to_send)`.
#[cfg(test)]
pub async fn dispatch_live_tool<F>(
    state: Arc<Mutex<DaemonState>>,
    encoder: Arc<Mutex<LiveFrameEncoder>>,
    name: &str,
    args: Value,
    on_delegation_done: F,
) -> (Value, Option<LiveFrame>)
where
    F: FnOnce(String) + Send + 'static,
{
    let har = Arc::new(Mutex::new(crate::live_harness::HarnessTracker::default()));
    let sig = crate::live_harness::action_signature(name, &args);
    dispatch_live_tool_harnessed(state, encoder, har, &sig, name, args, on_delegation_done).await
}

pub async fn dispatch_live_tool_harnessed<F>(
    state: Arc<Mutex<DaemonState>>,
    encoder: Arc<Mutex<LiveFrameEncoder>>,
    harness: Arc<Mutex<crate::live_harness::HarnessTracker>>,
    action_sig: &str,
    name: &str,
    args: Value,
    on_delegation_done: F,
) -> (Value, Option<LiveFrame>)
where
    F: FnOnce(String) + Send + 'static,
{
    match classify_tool(name) {
        ToolTier::AutoAllow => match name {
            "point_at" => {
                let mut params = args;
                if let Some(obj) = params.as_object_mut() {
                    obj.insert("kind".into(), json!("pointer"));
                }
                let mut st = state.lock().await;
                let resp = dispatch_rpc(
                    &mut st,
                    &RpcRequest { id: "live-pt".into(), method: "draw".into(), params, token: None },
                    false,
                );
                (resp.result.unwrap_or_else(|| json!({ "ok": resp.ok })), None)
            }
            "draw_annotation" => {
                let mut st = state.lock().await;
                let resp = dispatch_rpc(
                    &mut st,
                    &RpcRequest { id: "live-dr".into(), method: "draw".into(), params: args, token: None },
                    false,
                );
                (resp.result.unwrap_or_else(|| json!({ "ok": resp.ok })), None)
            }
            "clipboard_set" => {
                let text = args.get("text").and_then(Value::as_str).unwrap_or("").to_string();
                if text.is_empty() {
                    return (json!({ "ok": false, "error": "text is required" }), None);
                }
                let cfg = state.lock().await.cfg.clone();
                let (action, reason) = evaluate_input_gate(&cfg, name, "");
                match action {
                    GateAction::Deny => return (json!({ "ok": false, "denied": true, "reason": reason }), None),
                    GateAction::Ask => {
                        let ok = request_confirmation(
                            &state,
                            "Copy text to clipboard?".into(),
                            reason,
                            Duration::from_secs(CONFIRM_TIMEOUT_SEC),
                        )
                        .await;
                        if !ok {
                            return (json!({ "ok": false, "denied": true, "reason": "user denied or timed out" }), None);
                        }
                    }
                    GateAction::Allow => {}
                }
                let res = tokio::task::spawn_blocking(move || crate::extras::clipboard_set(&text)).await;
                let out = match res {
                    Ok(Ok(v)) => v,
                    Ok(Err(e)) => json!({ "ok": false, "error": e.to_string() }),
                    Err(e) => json!({ "ok": false, "error": e.to_string() }),
                };
                (out, None)
            }
            "clear_overlay" => {
                let mut st = state.lock().await;
                let resp = dispatch_rpc(
                    &mut st,
                    &RpcRequest { id: "live-cl".into(), method: "clear_overlay".into(), params: args, token: None },
                    false,
                );
                (resp.result.unwrap_or_else(|| json!({ "ok": resp.ok })), None)
            }
            "inspect_screen" => match capture_live_frame(&state, &encoder, true).await {
                Ok(Some(frame)) => (json!({ "ok": true, "logical_size": frame.logical_size, "encoded_size": frame.encoded_size, "jpeg_bytes": frame.jpeg.len() }), Some(frame)),
                Ok(None) => (json!({ "ok": true, "skipped": true }), None),
                Err(e) => (json!({ "ok": false, "error": e.to_string() }), None),
            },
            "inspect_camera" => {
                if let Some(en) = args.get("enable").and_then(Value::as_bool) {
                    state.lock().await.live_camera_on = en;
                }
                let dev = args.get("device").and_then(Value::as_str).map(String::from);
                let cam_on = state.lock().await.live_camera_on;
                match tokio::task::spawn_blocking(move || crate::live_camera::capture_camera_jpeg(dev.as_deref())).await {
                    Ok(Ok(jpeg)) => {
                        let bytes = jpeg.len();
                        let frame = LiveFrame {
                            jpeg,
                            logical_size: (0, 0),
                            encoded_size: (0, 0),
                            origin: (0, 0),
                            scale_factor: 1.0,
                            dirty_count: 1,
                            forced: true,
                        };
                        (json!({ "ok": true, "source": "camera", "camera_on": cam_on, "jpeg_bytes": bytes }), Some(frame))
                    }
                    Ok(Err(e)) => (json!({ "ok": false, "error": e.to_string(), "camera_on": cam_on }), None),
                    Err(e) => (json!({ "ok": false, "error": e.to_string(), "camera_on": cam_on }), None),
                }
            },
            "zoom_region" => {
                let ymin = args.get("ymin").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let xmin = args.get("xmin").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                let ymax = args.get("ymax").and_then(Value::as_f64).unwrap_or(1000.0) as f32;
                let xmax = args.get("xmax").and_then(Value::as_f64).unwrap_or(1000.0) as f32;
                let bounds = [ymin.min(ymax), xmin.min(xmax), ymin.max(ymax), xmin.max(xmax)];
                let coord_grid = state.lock().await.cfg.live.coordinate_grid;
                let spec = coord_grid.then(|| vayu_perception::GridOverlaySpec::crop(bounds[0], bounds[1], bounds[2], bounds[3]));
                match capture_with_daemon_state(&state, CaptureTarget::Screen).await {
                    Ok(full) => match vayu_perception::crop_norm_rect(&full, bounds[0], bounds[1], bounds[2], bounds[3])
                        .and_then(|c| vayu_perception::encode_frame_jpeg_with_overlay(&c, 1024, 85, spec.as_ref()))
                    {
                        Ok(patch) => {
                            let _ = encoder.lock().await.record_baseline(&full);
                            state.lock().await.live_zoom_bounds = Some(bounds);
                            crate::audit::record_audit_with_args(
                                "live_zoom_region",
                                "",
                                "ok",
                                Some(json!({
                                    "tool_name": "zoom_region",
                                    "bounds_norm": bounds,
                                    "zoom_bounds": bounds,
                                    "logical_size": full.logical_size,
                                    "scale_factor": full.scale_factor,
                                })),
                            );
                            (
                                json!({
                                    "ok": true,
                                    "bounds_norm": bounds,
                                    "note": "Read the grid labels burned on the borders directly; they are FULL-SCREEN [0..1000] coordinates.",
                                    "encoded_size": patch.encoded_size,
                                    "logical_size": full.logical_size,
                                    "scale_factor": full.scale_factor,
                                }),
                                Some(patch),
                            )
                        }
                        Err(e) => (json!({ "ok": false, "error": e.to_string() }), None),
                    },
                    Err(e) => (json!({ "ok": false, "error": e.to_string() }), None),
                }
            }
            "open_app" => {
                let target = args.get("target").and_then(Value::as_str).unwrap_or("").to_string();
                let res = tokio::task::spawn_blocking(move || {
                    let be = vayu_platform::default_backend();
                    crate::live_context::open_app_and_wait(be.as_ref(), &target)
                })
                .await;
                let out = match res {
                    Ok(Ok(v)) => v,
                    Ok(Err(e)) => json!({ "ok": false, "error": e.to_string() }),
                    Err(e) => json!({ "ok": false, "error": e.to_string() }),
                };
                let ok = out.get("ok").and_then(Value::as_bool).unwrap_or(false);
                let frame = if ok {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    capture_live_frame(&state, &encoder, true).await.ok().flatten()
                } else {
                    None
                };
                (out, frame)
            }
            "focus_window" => {
                let target = args.get("target").and_then(Value::as_str).unwrap_or("").trim().to_string();
                let res = tokio::task::spawn_blocking(move || {
                    let be = vayu_platform::default_backend();
                    if be.name() == "android" {
                        return Err(VayuError::Unsupported(
                            "focus_window is unsupported on android; use open_app or press_key('recents')/('home')".into(),
                        ));
                    }
                    let wins = be.list_windows()?;
                    if target.is_empty() || target.eq_ignore_ascii_case("list") {
                        return Ok(crate::live_context::window_snapshot_json(&wins));
                    }
                    let Some(w) = crate::live_context::find_window_fuzzy(&wins, &target) else {
                        return Ok(json!({ "ok": false, "error": format!("no window matching '{target}'"), "windows": crate::live_context::window_snapshot_json(&wins) }));
                    };
                    if !w.workspace.is_empty() {
                        let _ = be.switch_workspace(&w.workspace);
                    }
                    be.focus_window(&w.id)?;
                    let after = be.list_windows().unwrap_or_default();
                    Ok(json!({ "ok": true, "focused": w.app, "windows": crate::live_context::window_snapshot_json(&after) }))
                })
                .await;
                let out = match res {
                    Ok(Ok(v)) => v,
                    Ok(Err(e)) => json!({ "ok": false, "error": e.to_string() }),
                    Err(e) => json!({ "ok": false, "error": e.to_string() }),
                };
                let frame = if out.get("focused").is_some() {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    capture_live_frame(&state, &encoder, true).await.ok().flatten()
                } else {
                    None
                };
                (out, frame)
            }
            "switch_workspace" => {
                let target = args.get("target").and_then(Value::as_str).unwrap_or("").trim().to_string();
                let res = tokio::task::spawn_blocking(move || {
                    let be = vayu_platform::default_backend();
                    if be.name() != "linux-hyprland" && !be.name().starts_with("linux") {
                        return Err(VayuError::Unsupported(format!(
                            "switch_workspace is unsupported on {}",
                            be.name()
                        )));
                    }
                    be.switch_workspace(&target)?;
                    let wins = be.list_windows().unwrap_or_default();
                    Ok::<_, VayuError>(json!({ "ok": true, "workspace": target, "windows": crate::live_context::window_snapshot_json(&wins) }))
                })
                .await;
                let out = match res {
                    Ok(Ok(v)) => v,
                    Ok(Err(e)) => json!({ "ok": false, "error": e.to_string() }),
                    Err(e) => json!({ "ok": false, "error": e.to_string() }),
                };
                let frame = if out.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    capture_live_frame(&state, &encoder, true).await.ok().flatten()
                } else {
                    None
                };
                (out, frame)
            }
            "delegate_task" => {
                let prompt = args.get("prompt").and_then(Value::as_str).unwrap_or("").trim().to_string();
                if prompt.is_empty() {
                    return (json!({ "ok": false, "error": "prompt is required" }), None);
                }
                let agent = args.get("agent").and_then(Value::as_str).map(String::from);
                let task_id = format!("live-task-{}", crate::sessions::now_ms());
                let cfg = state.lock().await.cfg.clone();
                let tid = task_id.clone();
                tokio::spawn(async move {
                    let res = tokio::task::spawn_blocking(move || {
                        crate::agent::run_agent_prompt(&cfg, agent.as_deref(), &prompt, 120, None)
                    })
                    .await;
                    let note = match res {
                        Ok(Ok((ag, reply))) => {
                            let short: String = reply.chars().take(400).collect();
                            format!("[Delegated task {tid} finished via {ag}]: {short}")
                        }
                        Ok(Err(e)) => format!("[Delegated task {tid} failed]: {e}"),
                        Err(e) => format!("[Delegated task {tid} crashed]: {e}"),
                    };
                    on_delegation_done(note);
                });
                (json!({ "status": "dispatched", "task_id": task_id }), None)
            }
            _ => (json!({ "ok": false, "error": format!("unknown tool '{name}'") }), None),
        },
        ToolTier::SafetyGated => {
            if name == "run_command" {
                let raw_cmd = args.get("cmd").and_then(Value::as_str).unwrap_or("").trim().to_string();
                let cwd = args.get("cwd").and_then(Value::as_str).map(std::path::PathBuf::from);
                let timeout_sec = args.get("timeout_sec").and_then(Value::as_u64).unwrap_or(15);
                if raw_cmd.is_empty() {
                    return (json!({ "ok": false, "error": "cmd is required" }), None);
                }
                let cfg = state.lock().await.cfg.clone();
                let (gate_action, gate_reason) = evaluate_input_gate(&cfg, "run_command", "");
                if gate_action == GateAction::Deny {
                    return (json!({ "ok": false, "denied": true, "reason": gate_reason }), None);
                }
                let parsed = crate::live_context::split_argv_no_shell(&raw_cmd).ok();
                let risky_reason = crate::live_context::is_destructive_command(&raw_cmd, cwd.as_deref());
                let prompt_reason = risky_reason.map(|r| format!("High-risk command: {r}")).or_else(|| {
                    (gate_action == GateAction::Ask).then_some(gate_reason)
                });
                if let Some(reason) = prompt_reason {
                    let ok = request_confirmation(
                        &state,
                        format!("Run command: {raw_cmd}"),
                        reason.clone(),
                        Duration::from_secs(CONFIRM_TIMEOUT_SEC),
                    )
                    .await;
                    if !ok {
                        return (json!({ "ok": false, "denied": true, "reason": format!("denied ({reason})") }), None);
                    }
                }
                let use_argv = risky_reason.is_none()
                    && parsed.as_deref().is_some_and(|argv| {
                        crate::live_context::is_safe_readonly_argv_at(argv, cwd.as_deref())
                    });
                let out = tokio::task::spawn_blocking(move || {
                    if use_argv && let Some(argv) = parsed {
                        crate::live_context::run_command_bounded(&argv, None, cwd.as_deref(), timeout_sec)
                    } else {
                        crate::live_context::run_command_bounded(&[], Some(&raw_cmd), cwd.as_deref(), timeout_sec)
                    }
                })
                .await
                .unwrap_or_else(|e| json!({ "ok": false, "error": e.to_string() }));
                return (out, None);
            }
            let (cfg, delay_ms) = {
                let st = state.lock().await;
                (st.cfg.clone(), st.cfg.live.post_action_delay_ms)
            };
            let arg_text = args
                .get("text")
                .or_else(|| args.get("label"))
                .or_else(|| args.get("key"))
                .and_then(Value::as_str)
                .unwrap_or("");
            // Do not match ordinary typed prose/comments against command risk patterns like
            // "send" or "delete"; deny_apps/deny_titles/allow_apps/manual remain enforced.
            let gate_text = if matches!(name, "type_text" | "click_text" | "scroll" | "click" | "drag" | "draw_canvas") {
                ""
            } else {
                arg_text
            };
            let (action, reason) = evaluate_input_gate(&cfg, name, gate_text);
            match action {
                GateAction::Deny => return (json!({ "ok": false, "denied": true, "reason": reason }), None),
                GateAction::Ask => {
                    let summary = format!("Allow live action `{name}` ({arg_text})?");
                    let ok = request_confirmation(
                        &state,
                        summary,
                        reason.clone(),
                        Duration::from_secs(CONFIRM_TIMEOUT_SEC),
                    )
                    .await;
                    if !ok {
                        return (
                            json!({ "ok": false, "denied": true, "reason": "user denied or timed out" }),
                            None,
                        );
                    }
                }
                GateAction::Allow => {}
            }

            if name == "click" || name == "drag" {
                let target = if name == "drag" {
                    (
                        args.get("x1").and_then(Value::as_f64).unwrap_or(500.0) as f32,
                        args.get("y1").and_then(Value::as_f64).unwrap_or(500.0) as f32,
                    )
                } else {
                    extract_norm_point(&args)
                };
                if let Ok(pre) = capture_with_daemon_state(&state, CaptureTarget::Screen).await {
                    let drift = encoder.lock().await.assess_click_drift(&pre, target, MAX_CLICK_FRAME_AGE_MS);
                    if let Ok(d) = drift && d.stale {
                        let (streak, relax) = harness.lock().await.record_stale(action_sig);
                        if !relax {
                            let grid = state.lock().await.cfg.live.coordinate_grid;
                            let spec = grid.then(|| vayu_perception::GridOverlaySpec::full_with_click(target.0, target.1));
                            let fresh = encoder.lock().await.encode_with_overlay(&pre, true, spec.as_ref()).ok().flatten();
                            return (
                                json!({
                                    "ok": false,
                                    "stale_frame": true,
                                    "stale_streak": streak,
                                    "frame_age_ms": d.age_ms,
                                    "global_dirty_pct": (d.global_dirty_pct * 10.0).round() / 10.0,
                                    "local_dirty_pct": (d.local_dirty_pct * 10.0).round() / 10.0,
                                    "note": "Screen changed since last frame; fresh frame attached with proposed crosshair. Re-check coordinates and retry click or click_text."
                                }),
                                fresh,
                            );
                        }
                    }
                }
            }
            let active_zoom = state.lock().await.live_zoom_bounds;
            let name_owned = name.to_string();
            let args_clone = args.clone();
            let exec_res = tokio::task::spawn_blocking(move || {
                let backend = vayu_platform::default_backend();
                let (lw, lh) = backend.display_size().unwrap_or((1280, 720));
                match name_owned.as_str() {
                    "click_text" => {
                        let label = args_clone.get("label").and_then(Value::as_str).unwrap_or("");
                        let btn = parse_mouse_button(args_clone.get("button").and_then(Value::as_str));
                        let near = match (
                            args_clone.get("near_x").and_then(Value::as_f64),
                            args_clone.get("near_y").and_then(Value::as_f64),
                        ) {
                            (Some(x), Some(y)) => Some((x as f32, y as f32)),
                            _ => None,
                        };
                        let hits = crate::capture::locate_text_candidates(backend.as_ref(), label, near)?;
                        let best_tier = hits[0].tier;
                        let top_tier: Vec<_> = hits.iter().filter(|h| h.tier == best_tier).collect();
                        if near.is_none() && top_tier.len() > 1 {
                            let cands: Vec<Value> = top_tier
                                .into_iter()
                                .take(6)
                                .map(|h| json!({
                                    "label": h.label,
                                    "norm_y": (h.norm_y * 10.0).round() / 10.0,
                                    "norm_x": (h.norm_x * 10.0).round() / 10.0,
                                    "provider": h.provider,
                                }))
                                .collect();
                            return Ok::<_, VayuError>((
                                json!({
                                    "ok": false,
                                    "ambiguous": true,
                                    "note": "Multiple matches found. Re-call click_text with near_y and near_x from candidates.",
                                    "candidates": cands,
                                }),
                                None,
                                None,
                            ));
                        }
                        let top = &hits[0];
                        backend.click(top.x, top.y, btn, 1)?;
                        Ok::<_, VayuError>((
                            json!({
                                "ok": true,
                                "matched": top.label,
                                "provider": top.provider,
                                "x": top.x,
                                "y": top.y,
                                "norm_y": top.norm_y,
                                "norm_x": top.norm_x,
                            }),
                            Some((top.norm_x, top.norm_y)),
                            Some((top.x, top.y)),
                        ))
                    }
                    "click" => {
                        let (nx, ny) = extract_norm_point(&args_clone);
                        let (px, py) = vayu_perception::norm_to_logical(nx, ny, (lw, lh));
                        let (lx, ly) = (px.round() as i32, py.round() as i32);
                        let btn = parse_mouse_button(args_clone.get("button").and_then(Value::as_str));
                        backend.click(lx, ly, btn, 1)?;
                        Ok::<_, VayuError>((
                            json!({ "ok": true, "x": lx, "y": ly, "norm_y": ny, "norm_x": nx }),
                            Some((nx, ny)),
                            Some((lx, ly)),
                        ))
                    }
                    "drag" => {
                        let nx1 = args_clone.get("x1").and_then(Value::as_f64).unwrap_or(500.0) as f32;
                        let ny1 = args_clone.get("y1").and_then(Value::as_f64).unwrap_or(500.0) as f32;
                        let nx2 = args_clone.get("x2").and_then(Value::as_f64).unwrap_or(500.0) as f32;
                        let ny2 = args_clone.get("y2").and_then(Value::as_f64).unwrap_or(500.0) as f32;
                        let (p1x, p1y) = vayu_perception::norm_to_logical(nx1, ny1, (lw, lh));
                        let (p2x, p2y) = vayu_perception::norm_to_logical(nx2, ny2, (lw, lh));
                        let (x1, y1) = (p1x.round() as i32, p1y.round() as i32);
                        let (x2, y2) = (p2x.round() as i32, p2y.round() as i32);
                        backend.drag(x1, y1, x2, y2)?;
                        Ok::<_, VayuError>((
                            json!({ "ok": true, "x1": x1, "y1": y1, "x2": x2, "y2": y2 }),
                            Some((nx2, ny2)),
                            Some((x2, y2)),
                        ))
                    }
                    "draw_canvas" => {
                        let kind = args_clone.get("kind").and_then(Value::as_str).unwrap_or("circle").trim().to_ascii_lowercase();
                        let nx = args_clone.get("x").and_then(Value::as_f64).unwrap_or(300.0) as f32;
                        let ny = args_clone.get("y").and_then(Value::as_f64).unwrap_or(300.0) as f32;
                        let nw = args_clone.get("w").and_then(Value::as_f64).unwrap_or(350.0) as f32;
                        let nh = args_clone.get("h").and_then(Value::as_f64).unwrap_or(220.0) as f32;
                        let (lx, ly) = vayu_perception::norm_to_logical(nx, ny, (lw, lh));
                        let (lw_px, lh_px) = (nw.clamp(10.0, 1000.0) * 0.001 * lw as f32, nh.clamp(10.0, 1000.0) * 0.001 * lh as f32);
                        let style = args_clone.get("style").and_then(Value::as_str).unwrap_or(if kind == "math" { "tech" } else { "neat" });
                        let align = args_clone.get("align").and_then(Value::as_str).unwrap_or("center");
                        let text = args_clone.get("text").or_else(|| args_clone.get("latex")).and_then(Value::as_str).unwrap_or("");
                        let spd = vayu_core::cursor_geom::CursorSpeed::parse(
                            args_clone.get("speed").and_then(Value::as_str).unwrap_or("balanced"),
                        );
                        let subpaths = match kind.as_str() {
                            "handwrite" => vayu_core::stroke_font::layout_handwriting(text, (lx as f64, ly as f64, lw_px as f64, lh_px as f64), style, align, 42)?,
                            "math" => vayu_core::math_strokes::layout_math(text, (lx as f64, ly as f64, lw_px as f64, lh_px as f64), style, align)?,
                            _ => {
                                let x2 = args_clone.get("x2").and_then(Value::as_f64).map(|v| vayu_perception::norm_to_logical(v as f32, 0.0, (lw, lh)).0 as f64);
                                let y2 = args_clone.get("y2").and_then(Value::as_f64).map(|v| vayu_perception::norm_to_logical(0.0, v as f32, (lw, lh)).1 as f64);
                                let sides = args_clone.get("sides").and_then(Value::as_u64).unwrap_or(5) as usize;
                                vayu_core::cursor_geom::build_shape_subpaths(&kind, lx as f64, ly as f64, lw_px as f64, lh_px as f64, x2, y2, sides, 0.0, 180.0, &[])?
                            }
                        };
                        let mut total_pts = 0usize;
                        for sp in &subpaths {
                            let timed: Vec<(i32, i32, u64)> = vayu_core::cursor_geom::sample_minimum_jerk(sp, spd, 2.0)
                                .into_iter().map(|p| (p.x, p.y, p.dt_ms)).collect();
                            total_pts += timed.len();
                            backend.stroke_points(&timed)?;
                        }
                        Ok::<_, VayuError>((
                            json!({ "ok": true, "kind": kind, "strokes": subpaths.len(), "points": total_pts }),
                            Some((nx + nw * 0.5, ny + nh * 0.5)),
                            Some(((lx + lw_px * 0.5).round() as i32, (ly + lh_px * 0.5).round() as i32)),
                        ))
                    }
                    "type_text" => {
                        let t = args_clone.get("text").and_then(Value::as_str).unwrap_or("");
                        if !t.is_ascii() {
                            match crate::extras::clipboard_paste(backend.as_ref(), t) {
                                Ok(v) => return Ok((v, None, None)),
                                Err(e) => {
                                    tracing::warn!(error = %e, "unicode clipboard_paste failed, falling back to type_text");
                                }
                            }
                        }
                        backend.type_text(t)?;
                        Ok((json!({ "ok": true, "chars": t.chars().count() }), None, None))
                    }
                    "press_key" => {
                        let k = args_clone.get("key").and_then(Value::as_str).unwrap_or("");
                        backend.press_key(k)?;
                        Ok((json!({ "ok": true, "key": k }), None, None))
                    }
                    "scroll" => {
                        let (nx, ny) = extract_norm_point(&args_clone);
                        let (px, py) = vayu_perception::norm_to_logical(nx, ny, (lw, lh));
                        let (lx, ly) = (px.round() as i32, py.round() as i32);
                        let dx = args_clone.get("dx").and_then(Value::as_i64).unwrap_or(0) as i32;
                        let dy = args_clone.get("dy").and_then(Value::as_i64).unwrap_or(-3) as i32;
                        backend.scroll(lx, ly, dx, dy)?;
                        Ok((json!({ "ok": true, "dx": dx, "dy": dy, "x": lx, "y": ly }), None, Some((lx, ly))))
                    }
                    other => Err(VayuError::InvalidArgs(format!("unknown input tool '{other}'"))),
                }
            })
            .await;

            let (payload, click_marker, logical_pt) = match exec_res {
                Ok(Ok(v)) => v,
                Ok(Err(e)) => return (json!({ "ok": false, "error": e.to_string() }), None),
                Err(e) => return (json!({ "ok": false, "error": format!("input task failed: {e}") }), None),
            };

            if let Some((lx, ly)) = logical_pt {
                let (nx, ny) = click_marker.unwrap_or_else(|| {
                    let (x, y) = extract_norm_point(&args);
                    (x, y)
                });
                crate::audit::record_audit_with_args(
                    &format!("live_{name}"),
                    "",
                    "ok",
                    Some(json!({
                        "tool_name": name,
                        "norm_y": ny,
                        "norm_x": nx,
                        "logical_x": lx,
                        "logical_y": ly,
                        "bounds_norm": active_zoom.unwrap_or([0.0, 0.0, 1000.0, 1000.0]),
                        "zoom_bounds": active_zoom,
                    })),
                );
            }

            if delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            }
            let verify_frame = capture_live_frame_with_marker(&state, &encoder, true, click_marker)
                .await
                .ok()
                .flatten();
            let mut out = payload;
            if let (Some(obj), Some(vf)) = (out.as_object_mut(), verify_frame.as_ref()) {
                let changed = vf.dirty_count >= vayu_perception::DEFAULT_MIN_DIRTY_TILES;
                obj.insert("screen_changed".into(), json!(changed));
                obj.insert("dirty_tiles".into(), json!(vf.dirty_count));
            }
            (out, verify_frame)
        }
    }
}

