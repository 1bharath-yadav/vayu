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

pub fn default_live_tools() -> Vec<(String, String, Value)> {
    vec![
        (
            "point_at".into(),
            "Highlight a normalized [0..1000] screen coordinate with a pulsing pointer.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "x": { "type": "NUMBER" },
                    "y": { "type": "NUMBER" },
                    "label": { "type": "STRING" },
                    "ttl_ms": { "type": "INTEGER" }
                },
                "required": ["x", "y"]
            }),
        ),
        (
            "draw_annotation".into(),
            "Draw box, circle, arrow, underline, text, or badge in normalized [0..1000] coords.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "kind": { "type": "STRING" },
                    "x": { "type": "NUMBER" },
                    "y": { "type": "NUMBER" },
                    "w": { "type": "NUMBER" },
                    "h": { "type": "NUMBER" },
                    "label": { "type": "STRING" },
                    "color": { "type": "STRING" },
                    "id": { "type": "STRING" },
                    "ttl_ms": { "type": "INTEGER" }
                },
                "required": ["kind", "x", "y"]
            }),
        ),
        (
            "clear_overlay".into(),
            "Clear one annotation by id, or all annotations when id is omitted.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "id": { "type": "STRING" } }
            }),
        ),
        (
            "inspect_screen".into(),
            "Capture and send a fresh full-display screenshot immediately.".into(),
            json!({ "type": "OBJECT", "properties": {} }),
        ),
        (
            "inspect_camera".into(),
            "Capture and send a fresh camera/webcam frame (Linux V4L2/libcamera, Windows dshow, Android front/back). Pass optional device ('front'/'back'/'/dev/videoN') or enable:true/false.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "device": { "type": "STRING" },
                    "enable": { "type": "BOOLEAN" }
                }
            }),
        ),
        (
            "zoom_region".into(),
            "Crop a native-resolution patch of a y-first [ymin, xmin, ymax, xmax] [0..1000] region with full-screen [0..1000] coordinate rulers burned onto the borders. Read click coordinates directly from the labels.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "ymin": { "type": "NUMBER" },
                    "xmin": { "type": "NUMBER" },
                    "ymax": { "type": "NUMBER" },
                    "xmax": { "type": "NUMBER" }
                },
                "required": ["ymin", "xmin", "ymax", "xmax"]
            }),
        ),
        (
            "click_text".into(),
            "Preferred click tool for ANY visible button, tab, menu, toggle, or label. Snaps via local AX/OCR exact-match to pixel center at any scale. If ambiguous:true is returned with candidates, re-call with near_y/near_x in [0..1000] to pick the exact one.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "label": { "type": "STRING" },
                    "near_y": { "type": "NUMBER" },
                    "near_x": { "type": "NUMBER" },
                    "button": { "type": "STRING" }
                },
                "required": ["label"]
            }),
        ),
        (
            "delegate_task".into(),
            "Offload a multi-step coding/build/file task asynchronously to an agent CLI.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "prompt": { "type": "STRING" },
                    "agent": { "type": "STRING" }
                },
                "required": ["prompt"]
            }),
        ),
        (
            "click".into(),
            "Click a target using y-first [0..1000] full-screen coordinates (prefer ymin/xmin/ymax/xmax box center for small icons, or y/x). For labeled text/buttons, prefer click_text.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "y": { "type": "NUMBER" },
                    "x": { "type": "NUMBER" },
                    "ymin": { "type": "NUMBER" },
                    "xmin": { "type": "NUMBER" },
                    "ymax": { "type": "NUMBER" },
                    "xmax": { "type": "NUMBER" },
                    "button": { "type": "STRING" }
                }
            }),
        ),
        (
            "type_text".into(),
            "Type literal text into the focused window (safety-gated).".into(),
            json!({
                "type": "OBJECT",
                "properties": { "text": { "type": "STRING" } },
                "required": ["text"]
            }),
        ),
        (
            "press_key".into(),
            "Press a single key or shortcut chord (safety-gated).".into(),
            json!({
                "type": "OBJECT",
                "properties": { "key": { "type": "STRING" } },
                "required": ["key"]
            }),
        ),
        (
            "scroll".into(),
            "Scroll at y-first [0..1000] full-screen coordinates (safety-gated).".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "y": { "type": "NUMBER" },
                    "x": { "type": "NUMBER" },
                    "dx": { "type": "INTEGER" },
                    "dy": { "type": "INTEGER" }
                },
                "required": ["dy"]
            }),
        ),
        (
            "open_app".into(),
            "Focus a running app, launch an app by name (e.g. 'chrome'), or open an http(s):// / mailto: URL. Waits up to 1.5s for focus and returns updated open windows.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "target": { "type": "STRING" } },
                "required": ["target"]
            }),
        ),
        (
            "focus_window".into(),
            "List open windows when target is omitted/'list', or fuzzy-focus a matching window and return updated window list.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "target": { "type": "STRING" } }
            }),
        ),
        (
            "switch_workspace".into(),
            "Switch to a workspace/desktop by number or name and return updated open windows.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "target": { "type": "STRING" } },
                "required": ["target"]
            }),
        ),
        (
            "run_command".into(),
            "Run a shell command. Simple read-only argv commands execute immediately (secret-scrubbed, 2000-char cap, 15s timeout); mutating or chained commands ask user confirmation.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "cmd": { "type": "STRING" },
                    "cwd": { "type": "STRING" },
                    "timeout_sec": { "type": "INTEGER" }
                },
                "required": ["cmd"]
            }),
        ),
    ]
}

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
        });
        rx
    };
    match tokio::time::timeout(timeout, rx).await {
        Ok(Ok(approved)) => approved,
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
                (out, None)
            }
            "focus_window" => {
                let target = args.get("target").and_then(Value::as_str).unwrap_or("").trim().to_string();
                let res = tokio::task::spawn_blocking(move || {
                    let be = vayu_platform::default_backend();
                    let wins = be.list_windows().unwrap_or_default();
                    if target.is_empty() || target.eq_ignore_ascii_case("list") {
                        return Ok::<_, VayuError>(crate::live_context::window_snapshot_json(&wins));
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
                (out, None)
            }
            "switch_workspace" => {
                let target = args.get("target").and_then(Value::as_str).unwrap_or("").trim().to_string();
                let res = tokio::task::spawn_blocking(move || {
                    let be = vayu_platform::default_backend();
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
                (out, None)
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
                let parsed = crate::live_context::split_argv_no_shell(&raw_cmd).ok();
                let safe_ro = parsed.as_deref().is_some_and(crate::live_context::is_safe_readonly_argv);
                if !safe_ro {
                    let ok = request_confirmation(
                        &state,
                        format!("Run shell command: {raw_cmd}"),
                        "Not in strict read-only allowlist".into(),
                        Duration::from_secs(CONFIRM_TIMEOUT_SEC),
                    )
                    .await;
                    if !ok {
                        return (json!({ "ok": false, "denied": true, "reason": "user denied or timed out" }), None);
                    }
                }
                let out = tokio::task::spawn_blocking(move || {
                    if safe_ro && let Some(argv) = parsed {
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
            let (action, reason) = evaluate_input_gate(&cfg, name, arg_text);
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
                    "type_text" => {
                        let t = args_clone.get("text").and_then(Value::as_str).unwrap_or("");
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
            (payload, verify_frame)
        }
    }
}

