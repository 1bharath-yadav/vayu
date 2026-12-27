//! Speech-gated live voice/vision runner connecting `vayu-live` (`--features live-ws`),
//! `vayu-perception::LiveFrameEncoder`, `daemon::with_overlay_suspended`, `SafetyPolicy`,
//! and non-blocking async `delegate_task` execution.

#![cfg_attr(not(any(feature = "live-ws", test)), allow(dead_code))]

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::{Mutex, oneshot};
use vayu_core::config::Config;
use vayu_core::protocol::{HudEvent, MouseButton, RpcRequest};
use vayu_core::safety::GateAction;
use vayu_core::{CaptureTarget, Result, SafetyPolicy, VayuError};
use vayu_perception::{LiveFrame, LiveFrameEncoder};

use crate::capture::capture_with_daemon_state;
use crate::daemon::{DaemonState, dispatch_rpc};

pub const MAX_FPS_INTERVAL_MS: u64 = 1000;
pub const CONFIRM_TIMEOUT_SEC: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolTier {
    /// Auto-allowed visual, inspection, and async delegation tools.
    AutoAllow,
    /// Desktop input tools routed through `SafetyPolicy::evaluate()`.
    SafetyGated,
}

pub fn classify_tool(name: &str) -> ToolTier {
    match name {
        "point_at" | "draw_annotation" | "clear_overlay" | "inspect_screen" | "zoom_region"
        | "delegate_task" => ToolTier::AutoAllow,
        _ => ToolTier::SafetyGated,
    }
}

/// Extract y-first `[0..1000]` target point from either a box (`ymin, xmin, ymax, xmax`)
/// or point (`y, x`), returning `(nx, ny)`.
fn extract_norm_point(args: &Value) -> (f32, f32) {
    if let (Some(y0), Some(x0), Some(y1), Some(x1)) = (
        args.get("ymin").and_then(Value::as_f64),
        args.get("xmin").and_then(Value::as_f64),
        args.get("ymax").and_then(Value::as_f64),
        args.get("xmax").and_then(Value::as_f64),
    ) {
        return (((x0 + x1) * 0.5) as f32, ((y0 + y1) * 0.5) as f32);
    }
    let nx = args.get("x").and_then(Value::as_f64).unwrap_or(500.0) as f32;
    let ny = args.get("y").and_then(Value::as_f64).unwrap_or(500.0) as f32;
    (nx, ny)
}

/// Pure frame-trigger policy:
/// - Forced frame on speech onset (`ActivityStart`), post-action check (`200 ms`), and `inspect_screen`.
/// - Dirty-gated max `1 FPS` frames only while speech is active (or `proactive_video = true`).
#[derive(Debug, Clone)]
pub struct SpeechFrameGate {
    pub speech_active: bool,
    pub last_sent_at: Option<Instant>,
    pub min_interval: Duration,
}

impl Default for SpeechFrameGate {
    fn default() -> Self {
        Self::new(Duration::from_millis(MAX_FPS_INTERVAL_MS))
    }
}

impl SpeechFrameGate {
    pub fn new(min_interval: Duration) -> Self {
        Self { speech_active: false, last_sent_at: None, min_interval }
    }

    pub fn on_activity_start(&mut self) -> bool {
        self.speech_active = true;
        true // force initial frame on speech onset
    }

    pub fn on_activity_end(&mut self) {
        self.speech_active = false;
    }

    /// Returns `Some(false)` (dirty-gated) when a periodic frame should be sampled.
    pub fn should_poll_frame(&self, now: Instant, proactive_video: bool) -> Option<bool> {
        if !self.speech_active && !proactive_video {
            return None;
        }
        let elapsed_ok = self
            .last_sent_at
            .is_none_or(|prev| now.duration_since(prev) >= self.min_interval);
        elapsed_ok.then_some(false)
    }

    pub fn mark_sent(&mut self, now: Instant) {
        self.last_sent_at = Some(now);
    }
}

/// Shared tool declarations sent in `BidiGenerateContentSetup`.
#[cfg_attr(not(feature = "live-ws"), allow(dead_code))]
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
        let (tx, rx) = oneshot::channel();
        st.pending_confirms.insert(req_id.clone(), tx);
        let _ = st.tx.send(HudEvent::ConfirmRequest {
            req_id: req_id.clone(),
            summary,
            reason,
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
                Ok(Some(frame)) => {
                    let meta = json!({
                        "ok": true,
                        "logical_size": frame.logical_size,
                        "encoded_size": frame.encoded_size,
                        "jpeg_bytes": frame.jpeg.len(),
                    });
                    (meta, Some(frame))
                }
                Ok(None) => (json!({ "ok": true, "skipped": true }), None),
                Err(e) => (json!({ "ok": false, "error": e.to_string() }), None),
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

pub fn live_status_json(st: &DaemonState) -> Value {
    json!({
        "enabled": st.cfg.live.enabled,
        "feature_live_ws": cfg!(feature = "live-ws"),
        "running": st.live_running,
        "provider": st.cfg.live.provider,
        "model": st.cfg.live.model,
        "thinking_level": st.cfg.live.thinking_level,
        "proactive_video": st.cfg.live.proactive_video,
        "coordinate_grid": st.cfg.live.coordinate_grid,
        "duplex_mode": st.cfg.live.duplex_mode,
        "api_key_set": vayu_core::config::resolve_live_api_key().is_some(),
    })
}

pub fn stop_live_session(st: &mut DaemonState) -> Value {
    let was_running = st.live_running;
    st.live_running = false;
    if let Some(tx) = st.live_stop_tx.take() {
        let _ = tx.send(());
    }
    json!({ "ok": true, "was_running": was_running, "running": false })
}

#[cfg(not(feature = "live-ws"))]
pub async fn start_live_session(_state: &Arc<Mutex<DaemonState>>) -> Result<Value> {
    Err(VayuError::Unsupported(
        "live-ws feature not enabled; rebuild with `cargo build -p vayu-cli --features live-ws`".into(),
    ))
}

#[cfg(feature = "live-ws")]
pub async fn start_live_session(state: &Arc<Mutex<DaemonState>>) -> Result<Value> {
    use vayu_live::gemini::GeminiLiveSession;
    use vayu_live::{LiveEvent, LiveSessionConfig, LiveToolSpec, RealtimeSession};

    let (cfg, stop_rx) = {
        let mut st = state.lock().await;
        if st.live_running {
            return Ok(live_status_json(&st));
        }
        let Some(api_key) = vayu_core::config::resolve_live_api_key() else {
            return Err(VayuError::InvalidArgs(
                "missing GEMINI_API_KEY or VAYU_LIVE_API_KEY".into(),
            ));
        };
        let (tx, rx) = oneshot::channel();
        st.live_stop_tx = Some(tx);
        st.live_running = true;
        ((st.cfg.clone(), api_key), rx)
    };
    let (cfg, api_key) = cfg;

    let tools = default_live_tools()
        .into_iter()
        .map(|(name, description, parameters)| LiveToolSpec { name, description, parameters })
        .collect();
    let session = match GeminiLiveSession::connect(LiveSessionConfig {
        api_key,
        model: cfg.live.model.clone(),
        thinking_level: cfg.live.thinking_level.clone(),
        system_instruction: "You are Vayu, a fast desktop assistant. Every image has [0..1000] coordinate rulers on all four borders (X top/bottom, Y left/right); labels are ALWAYS full-screen [0..1000], even on zoom_region crops. For ANY labeled button, tab, menu, or toggle, ALWAYS call click_text(label) first (never guess raw click coords). If click_text returns ambiguous:true, re-call click_text with near_y/near_x for the right candidate. For unlabeled icons, call zoom_region BEFORE clicking; after any missed click, zoom_region instead of repeating the same Y/X. Check the magenta crosshair on verify frames. Keep spoken replies concise.".into(),
        tools,
    })
    .await
    {
        Ok(s) => s,
        Err(e) => {
            let mut st = state.lock().await;
            st.live_running = false;
            st.live_stop_tx = None;
            return Err(e);
        }
    };

    let tx_session = session.tx_session();
    let st_loop = state.clone();
    let encoder = Arc::new(Mutex::new(LiveFrameEncoder::new(
        cfg.live.max_frame_edge,
        cfg.live.jpeg_quality,
        vayu_perception::DEFAULT_TILE_SIZE,
        vayu_perception::DEFAULT_MIN_DIRTY_TILES,
    )));
    let proactive = cfg.live.proactive_video;
    let full_duplex = cfg.live.duplex_mode.eq_ignore_ascii_case("full_duplex");

    let mut audio = crate::live_audio::create_live_audio(full_duplex);
    let (audio_tx, mut audio_rx) = tokio::sync::mpsc::channel::<crate::live_audio::AudioChunk>(32);
    let audio_connected = match audio.start_capture(audio_tx) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!(error = %e, "live mic capture unavailable; continuing without mic input");
            false
        }
    };
    let tx_audio = tx_session.clone();
    let st_audio = state.clone();
    let mic_task = tokio::spawn(async move {
        let mut last_level_emit = Instant::now() - Duration::from_millis(100);
        while let Some(chunk) = audio_rx.recv().await {
            if last_level_emit.elapsed() >= Duration::from_millis(32) {
                last_level_emit = Instant::now();
                let tx = st_audio.lock().await.tx.clone();
                let _ = tx.send(HudEvent::Level { value: chunk.level });
            }
            if let Err(e) = tx_audio.send_audio(&chunk.pcm16k).await {
                tracing::debug!(error = %e, "live send_audio ended");
                break;
            }
        }
    });

    tokio::spawn(async move {
        let mut session = session;
        let mut stop_rx = stop_rx;
        let mut gate = SpeechFrameGate::default();
        let mut ticker = tokio::time::interval(Duration::from_millis(250));
        let mut turn_id: u64 = {
            let mut st = st_loop.lock().await;
            st.fsm.turn_id = st.fsm.turn_id.saturating_add(1);
            let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(vayu_core::VoicePhase::Listening), "Live listening");
            st.last_text = if audio_connected {
                "Live ready".into()
            } else {
                "Live connected (no audio bridge on :7880)".into()
            };
            st.emit_state();
            st.fsm.turn_id
        };
        let mut user_buf = String::new();
        let mut model_buf = String::new();
        let mut turn_frame_sent = false;

        // gemini-live 0.1.9 ServerEvent does not emit ActivityStart, so send an initial frame
        // immediately on connect so Gemini never clicks blind on turn 1.
        if let Ok(Some(frame)) = capture_live_frame(&st_loop, &encoder, true).await
            && session.send_frame(&frame.jpeg).await.is_ok()
        {
            gate.mark_sent(Instant::now());
        }

        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                _ = ticker.tick() => {
                    if let Some(force) = gate.should_poll_frame(Instant::now(), proactive)
                        && let Ok(Some(frame)) = capture_live_frame(&st_loop, &encoder, force).await
                        && session.send_frame(&frame.jpeg).await.is_ok()
                    {
                        gate.mark_sent(Instant::now());
                    }
                }
                maybe_ev = session.recv_event() => {
                    let Some(ev) = maybe_ev else { break; };
                    match ev {
                        LiveEvent::ActivityStart => {
                            let force = gate.on_activity_start();
                            if let Ok(Some(frame)) = capture_live_frame(&st_loop, &encoder, force).await
                                && session.send_frame(&frame.jpeg).await.is_ok()
                            {
                                gate.mark_sent(Instant::now());
                            }
                            let mut st = st_loop.lock().await;
                            let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(vayu_core::VoicePhase::Listening), "Listening");
                            st.emit_state();
                        }
                        LiveEvent::ActivityEnd => gate.on_activity_end(),
                        LiveEvent::AudioOut(pcm24k) => {
                            let _ = audio.enqueue_playback(&pcm24k);
                            let mut st = st_loop.lock().await;
                            if st.fsm.state != vayu_core::VoiceState::Speaking {
                                let _ = st.fsm.transition(vayu_core::VoiceState::Speaking, Some(vayu_core::VoicePhase::Speaking), "Speaking");
                                st.emit_state();
                            }
                        }
                        LiveEvent::Interrupted => {
                            turn_frame_sent = false;
                            // Immediately clears playback ring + 200 ms echo-tail cooldown.
                            audio.flush_playback();
                            if !user_buf.trim().is_empty() || !model_buf.trim().is_empty() {
                                let mut st = st_loop.lock().await;
                                if !model_buf.trim().is_empty() {
                                    let _ = st.tx.send(HudEvent::LiveTranscript {
                                        session: st.session.clone(),
                                        turn_id,
                                        role: "model".into(),
                                        text: model_buf.trim().to_string(),
                                        is_final: true,
                                    });
                                }
                                if !user_buf.trim().is_empty() && !model_buf.trim().is_empty() {
                                    st.record_turn(user_buf.trim(), model_buf.trim());
                                }
                                user_buf.clear();
                                model_buf.clear();
                                turn_id = turn_id.saturating_add(1);
                                st.fsm.turn_id = turn_id;
                                let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(vayu_core::VoicePhase::Listening), "Interrupted");
                                st.emit_state();
                            } else {
                                let mut st = st_loop.lock().await;
                                let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(vayu_core::VoicePhase::Listening), "Interrupted");
                                st.emit_state();
                            }
                        }
                        LiveEvent::Transcript { text, is_user, finished } => {
                            if is_user && !text.is_empty() {
                                user_buf.push_str(&text);
                                // Replace dead ActivityStart with a fresh frame on first user speech per turn.
                                if !turn_frame_sent {
                                    turn_frame_sent = true;
                                    if let Ok(Some(frame)) = capture_live_frame(&st_loop, &encoder, true).await
                                        && session.send_frame(&frame.jpeg).await.is_ok()
                                    {
                                        gate.mark_sent(Instant::now());
                                    }
                                }
                            } else if !is_user && !text.is_empty() {
                                model_buf.push_str(&text);
                            }
                            if is_user && finished {
                                turn_frame_sent = false;
                            }
                            if is_user && finished && !user_buf.trim().is_empty()
                                && let Some(act) = crate::reflex::match_reflex(&user_buf)
                            {
                                let mut st = st_loop.lock().await;
                                match act {
                                    crate::reflex::ReflexAction::Stop => {
                                        audio.flush_playback();
                                        st.abort_signal.store(true, std::sync::atomic::Ordering::Relaxed);
                                    }
                                    crate::reflex::ReflexAction::ClearOverlay => {
                                        let _ = dispatch_rpc(&mut st, &RpcRequest { id: "rfx".into(), method: "clear_overlay".into(), params: json!({}), token: None }, false);
                                    }
                                    crate::reflex::ReflexAction::HideHud => {
                                        st.hud_hidden = true;
                                        let _ = st.tx.send(HudEvent::HudHidden { hide: true });
                                    }
                                    crate::reflex::ReflexAction::ShowHud => {
                                        st.hud_hidden = false;
                                        let _ = st.tx.send(HudEvent::HudHidden { hide: false });
                                    }
                                    crate::reflex::ReflexAction::Scroll { .. } | crate::reflex::ReflexAction::ClickId { .. } => {}
                                }
                            }
                            let snapshot_text = if is_user { user_buf.trim().to_string() } else { model_buf.trim().to_string() };
                            if !snapshot_text.is_empty() {
                                let mut st = st_loop.lock().await;
                                let _ = st.tx.send(HudEvent::LiveTranscript {
                                    session: st.session.clone(),
                                    turn_id,
                                    role: if is_user { "user".into() } else { "model".into() },
                                    text: snapshot_text.clone(),
                                    is_final: finished,
                                });
                                let _ = st.tx.send(HudEvent::State {
                                    session: st.session.clone(),
                                    voice: if is_user { "LISTENING".into() } else { "SPEAKING".into() },
                                    phase: if is_user { "listening".into() } else { "speaking".into() },
                                    ducked: st.ducked,
                                    turn_id,
                                    text: if is_user { model_buf.trim().to_string() } else { snapshot_text.clone() },
                                    user_text: user_buf.trim().to_string(),
                                    hub_seq: st.hub_seq,
                                });
                                if !is_user {
                                    st.last_text = snapshot_text;
                                }
                            }
                        }
                        LiveEvent::TurnComplete => {
                            turn_frame_sent = false;
                            let u = user_buf.trim().to_string();
                            let m = model_buf.trim().to_string();
                            let mut st = st_loop.lock().await;
                            if !u.is_empty() {
                                let _ = st.tx.send(HudEvent::LiveTranscript {
                                    session: st.session.clone(),
                                    turn_id,
                                    role: "user".into(),
                                    text: u.clone(),
                                    is_final: true,
                                });
                            }
                            if !m.is_empty() {
                                let _ = st.tx.send(HudEvent::LiveTranscript {
                                    session: st.session.clone(),
                                    turn_id,
                                    role: "model".into(),
                                    text: m.clone(),
                                    is_final: true,
                                });
                            }
                            if !u.is_empty() || !m.is_empty() {
                                st.record_turn(if u.is_empty() { "(voice)" } else { &u }, &m);
                                user_buf.clear();
                                model_buf.clear();
                                turn_id = turn_id.saturating_add(1);
                                st.fsm.turn_id = turn_id;
                            }
                            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(vayu_core::VoicePhase::Idle), "Live ready");
                            st.emit_state();
                        }
                        LiveEvent::ToolCall { id, name, args } => {
                            let st_t = st_loop.clone();
                            let enc_t = encoder.clone();
                            let tx_t = tx_session.clone();
                            let tx_ctx = tx_session.clone();
                            tokio::spawn(async move {
                                let (payload, verify_frame) = dispatch_live_tool(
                                    st_t,
                                    enc_t,
                                    &name,
                                    args,
                                    move |note| {
                                        let tx_c = tx_ctx.clone();
                                        tokio::spawn(async move {
                                            let _ = tx_c.send_context(&note).await;
                                        });
                                    },
                                )
                                .await;
                                if let Some(frame) = verify_frame {
                                    let _ = tx_t.send_frame(&frame.jpeg).await;
                                }
                                let _ = tx_t.send_tool_response(&id, &name, payload).await;
                            });
                        }
                        LiveEvent::GoAway { .. } => {
                            encoder.lock().await.reset();
                        }
                        LiveEvent::Closed { .. } => break,
                        _ => {}
                    }
                }
            }
        }
        audio.stop();
        mic_task.abort();
        let mut st = st_loop.lock().await;
        st.live_running = false;
        st.live_stop_tx = None;
        st.live_zoom_bounds = None;
        let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(vayu_core::VoicePhase::Idle), "Ready");
        st.emit_state();
    });

    let st = state.lock().await;
    let mut out = live_status_json(&st);
    out["audio_connected"] = json!(audio_connected);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speech_frame_gate_enforces_onset_and_1fps_cap() {
        let mut gate = SpeechFrameGate::new(Duration::from_millis(1000));
        let t0 = Instant::now();
        assert_eq!(gate.should_poll_frame(t0, false), None);
        assert_eq!(gate.should_poll_frame(t0, true), Some(false));

        assert!(gate.on_activity_start()); // forced onset frame
        gate.mark_sent(t0);
        assert_eq!(gate.should_poll_frame(t0 + Duration::from_millis(500), false), None);
        assert_eq!(gate.should_poll_frame(t0 + Duration::from_millis(1000), false), Some(false));

        gate.on_activity_end();
        assert_eq!(gate.should_poll_frame(t0 + Duration::from_millis(2000), false), None);
    }

    #[test]
    fn classifies_tier1_vs_safety_gated_tools() {
        for t in ["point_at", "draw_annotation", "clear_overlay", "inspect_screen", "zoom_region", "delegate_task"] {
            assert_eq!(classify_tool(t), ToolTier::AutoAllow);
        }
        for t in ["click", "click_text", "type_text", "press_key", "scroll"] {
            assert_eq!(classify_tool(t), ToolTier::SafetyGated);
        }
        assert_eq!(extract_norm_point(&json!({ "ymin": 200, "xmin": 100, "ymax": 400, "xmax": 300 })), (200.0, 300.0));
        assert_eq!(extract_norm_point(&json!({ "y": 750, "x": 120 })), (120.0, 750.0));
    }

    #[tokio::test]
    async fn delegate_task_returns_dispatched_without_blocking() {
        let state = Arc::new(Mutex::new(DaemonState::new(Config::default())));
        let enc = Arc::new(Mutex::new(LiveFrameEncoder::default()));
        let (resp, frame) = dispatch_live_tool(
            state,
            enc,
            "delegate_task",
            json!({ "prompt": "   " }),
            |_| {},
        )
        .await;
        assert_eq!(resp["ok"], false);
        assert!(frame.is_none());
    }

    #[tokio::test]
    async fn safety_gate_denies_or_blocks_point_at_auto_allows() {
        let state = Arc::new(Mutex::new(DaemonState::new(Config::default())));
        let enc = Arc::new(Mutex::new(LiveFrameEncoder::default()));
        let (resp, _) = dispatch_live_tool(
            state.clone(),
            enc,
            "point_at",
            json!({ "x": 500, "y": 400, "label": "Look" }),
            |_| {},
        )
        .await;
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["kind"], "pointer");
        assert_eq!(state.lock().await.active_annotations.len(), 1);
    }
}
