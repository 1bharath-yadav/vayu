//! Floating HUD orb, annotation overlay windows, and system tray shell.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::{
    App, AppHandle, Availability, Cursor, Cx, DisplayTarget, El, ExclusiveZone,
    OverlayHandle, OverlayInput, OverlayOptions, OverlayPlacement, OverlaySpec, Phase,
    Tx, WaylandLayer, col, el, row, text,
};
#[cfg(not(target_os = "android"))]
use rune::{Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

use crate::annotate::{self, SharedAnnotate};
use crate::hud::{self, HAlign, ORB_BOX, compute_hud_layout, has_displayable_pill};
use crate::hud_ipc::{send_daemon_fire_and_forget, send_daemon_live_toggle, spawn_hud_listener};
use crate::models::{self};
use crate::rpc::{self, RpcClient, RpcCmd};
use crate::state::DesktopState;
use crate::swarm_view::{LinkPulse, WorkerNode};

pub(super) const MAX_LEVELS: usize = 96;

#[derive(Debug, Clone)]
pub(super) struct ConfirmPrompt {
    pub(super) req_id: String,
    pub(super) summary: String,
    pub(super) reason: String,
    pub(super) confirm_id: Option<String>,
    pub(super) tool: Option<String>,
    pub(super) target: Option<String>,
    pub(super) kind: Option<String>,
    pub(super) options: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SharedHud {
    pub(super) voice: String,
    pub(super) user_text: String,
    pub(super) reply_text: String,
    pub(super) hidden: bool,
    pub(super) workers: Vec<WorkerNode>,
    pub(super) pulses: Vec<LinkPulse>,
    pub(super) levels: Vec<f32>,
    pub(super) level_seq: u64,
    pub(super) confirm: Option<ConfirmPrompt>,
    pub(super) clock: f64,
}

impl SharedHud {
    pub fn demo() -> Self {
        Self {
            voice: "SPEAKING".into(),
            user_text: "Summarize the latest benchmark run".into(),
            reply_text: "Fast AX 19 ms · OCR 420 ms · 89 tests passing.".into(),
            hidden: false,
            workers: vec![
                WorkerNode { id: "arch-01".into(), agent: "omp".into(), status: "working".into(), session_id: String::new(), parent_id: String::new(), task: String::new(), stalled: false },
                WorkerNode { id: "test-02".into(), agent: "codex".into(), status: "done".into(), session_id: String::new(), parent_id: String::new(), task: String::new(), stalled: false },
            ],
            pulses: vec![LinkPulse { from: "parent".into(), to: "arch-01".into(), started_at: 0.0 }],
            levels: vec![0.18, 0.42, 0.78, 0.55, 0.90, 0.64, 0.38, 0.60, 0.28],
            level_seq: 1,
            confirm: None,
            clock: 0.4,
        }
    }

    pub fn live_default() -> Self {
        Self {
            voice: "IDLE".into(),
            user_text: String::new(),
            reply_text: String::new(),
            hidden: false,
            workers: Vec::new(),
            pulses: Vec::new(),
            levels: Vec::new(),
            level_seq: 0,
            confirm: None,
            clock: 0.0,
        }
    }
}

pub(super) type HudSig = (String, String, String, bool, usize, usize, u64, bool);

pub struct AnnotateState {
    pub shared: Arc<Mutex<SharedAnnotate>>,
    pub handle: Option<OverlayHandle<AnnotateState>>,
    pub bounds: (f32, f32),
    pub last_seq: u64,
    pub was_shown: bool,
}

pub fn annotate_view(st: &AnnotateState, _: &mut Cx<AnnotateState>) -> El {
    let snap = st.shared.lock().unwrap_or_else(|e| e.into_inner()).clone();
    annotate::render_annotations(&snap.items, st.bounds.0, st.bounds.1, snap.suspended)
}

fn annotate_poll(st: &mut AnnotateState, t: f64, tx: &mut Tx) -> bool {
    let (changed, should_show, ack_id) = {
        let mut g = st.shared.lock().unwrap_or_else(|e| e.into_inner());
        let expired = g.prune_expired(t);
        let ack = g.take_pending_ack();
        let show = g.should_show();
        let seq_changed = g.seq != st.last_seq;
        st.last_seq = g.seq;
        (expired || seq_changed, show, ack)
    };
    if let Some(h) = &st.handle {
        if should_show && !st.was_shown {
            h.show();
            st.was_shown = true;
        } else if !should_show && st.was_shown {
            h.hide();
            st.was_shown = false;
        }
    }
    if let Some(id) = ack_id {
        // Give Wayland ~1 frame (16 ms) to commit the hidden surface before grim captures.
        send_daemon_fire_and_forget("overlay_suspended", serde_json::json!({ "ack_id": id }), 16);
    }
    tx.wake_after(Duration::from_millis(if should_show { 50 } else { 300 }));
    changed
}

pub(super) fn attach_annotate_overlays<S: 'static>(
    app: &mut App<S>,
    shared: Arc<Mutex<SharedAnnotate>>,
    displays: &[rune::Display],
) -> Vec<OverlayHandle<AnnotateState>> {
    let mut handles = Vec::new();
    for d in displays {
        let s = d.scale.max(0.5) as f32;
        let bounds = (d.size.0 as f32 / s, d.size.1 as f32 / s);
        let ov = app.overlay(
            OverlaySpec::new("vayu-annotate", bounds, annotate_view)
                .wayland_layer(WaylandLayer::Overlay)
                .exclusive_zone(ExclusiveZone::None)
                .options(OverlayOptions {
                    placement: Some(OverlayPlacement::FullScreen),
                    display: d.id.clone().map_or(DisplayTarget::Primary, DisplayTarget::Id),
                    input: OverlayInput::None,
                    exclude_from_capture: !cfg!(target_os = "linux"),
                    ..Default::default()
                })
                .poll(annotate_poll),
            AnnotateState {
                shared: shared.clone(),
                handle: None,
                bounds,
                last_seq: 0,
                was_shown: false,
            },
        );
        let ov_ref = ov.clone();
        ov.update(move |st, _| st.handle = Some(ov_ref));
        ov.hide();
        handles.push(ov);
    }
    handles
}

const CLICK_DRAG_PX: f32 = 6.0;

fn orb_toggle_live_method(voice: &str) -> &'static str {
    if hud::is_active_voice(voice) { "live_stop" } else { "live_start" }
}

pub struct HudState {
    shared: Arc<Mutex<SharedHud>>,
    handle: Option<OverlayHandle<HudState>>,
    last_sig: HudSig,
    orb_pos: (f32, f32),
    bounds: (f32, f32),
    last_rect: (f32, f32, f32, f32),
    drag_grab: Option<(f32, f32)>,
    drag_moved: bool,
    now: f64,
}

impl HudState {
    pub fn new(shared: Arc<Mutex<SharedHud>>, orb_pos: (f32, f32), bounds: (f32, f32), now: f64) -> Self {
        let layout = compute_hud_layout(orb_pos, bounds, false, false);
        Self {
            shared,
            handle: None,
            last_sig: HudSig::default(),
            orb_pos,
            bounds,
            last_rect: (layout.rect_x, layout.rect_y, layout.rect_w, layout.rect_h),
            drag_grab: None,
            drag_moved: false,
            now,
        }
    }

    fn clamp_orb(&self, x: f32, y: f32) -> (f32, f32) {
        let max_x = (self.bounds.0 - ORB_BOX).max(0.0);
        let max_y = (self.bounds.1 - ORB_BOX).max(0.0);
        (x.clamp(0.0, max_x), y.clamp(0.0, max_y))
    }

    fn sync_overlay_rect(&mut self, has_pill: bool, has_workers: bool) {
        let l = compute_hud_layout(self.orb_pos, self.bounds, has_pill, has_workers);
        let next = (l.rect_x, l.rect_y, l.rect_w, l.rect_h);
        if (next.0 - self.last_rect.0).abs() >= 0.5
            || (next.1 - self.last_rect.1).abs() >= 0.5
            || (next.2 - self.last_rect.2).abs() >= 0.5
            || (next.3 - self.last_rect.3).abs() >= 0.5
        {
            self.last_rect = next;
            if let Some(handle) = &self.handle {
                handle.set_placement(Some(OverlayPlacement::Rect {
                    x: next.0,
                    y: next.1,
                    width: next.2,
                    height: next.3,
                }));
            }
        }
    }
}

fn resolve_orb_pos(bounds: (f32, f32)) -> (f32, f32) {
    let prefs = models::UiPrefs::load();
    let max_x = (bounds.0 - ORB_BOX).max(0.0);
    let max_y = (bounds.1 - ORB_BOX).max(0.0);
    let def_x = max_x * 0.5;
    let def_y = 8.0;
    let x = prefs.hud_x.unwrap_or(def_x).clamp(0.0, max_x);
    let y = prefs.hud_y.unwrap_or(def_y).clamp(0.0, max_y);
    (x, y)
}

fn on_hud_availability(h: &mut HudState, availability: Availability, _: &mut Tx) {
    if matches!(availability, Availability::Unavailable) {
        let reason = h.handle.as_ref().and_then(OverlayHandle::failure).unwrap_or_else(|| "unknown".into());
        eprintln!("vayu-hud: overlay unavailable ({reason})");
    }
}

pub fn attach_hud_overlay<S: 'static>(
    app: &mut App<S>,
    shared_levels: Arc<Mutex<Vec<f32>>>,
    ui_ev_tx: Option<std::sync::mpsc::Sender<rpc::UiEvent>>,
    displays: &[rune::Display],
    bounds: (f32, f32),
) -> OverlayHandle<HudState> {
    let shared = Arc::new(Mutex::new(SharedHud::live_default()));
    let shared_ann = Arc::new(Mutex::new(SharedAnnotate::default()));
    let init_orb = resolve_orb_pos(bounds);
    let overlay = app.overlay(
        OverlaySpec::new("Vayu HUD", (ORB_BOX, ORB_BOX), hud_view)
            .wayland_layer(WaylandLayer::Overlay)
            .exclusive_zone(ExclusiveZone::None)
            .options(OverlayOptions {
                placement: Some(OverlayPlacement::Rect {
                    x: init_orb.0,
                    y: init_orb.1,
                    width: ORB_BOX,
                    height: ORB_BOX,
                }),
                input: OverlayInput::Regions,
                ..Default::default()
            })
            .on_availability(on_hud_availability)
            .poll(hud_poll),
        HudState::new(shared.clone(), init_orb, bounds, 0.0),
    );
    let overlay_ref = overlay.clone();
    overlay.update(move |h, _| h.handle = Some(overlay_ref));
    overlay.show();
    let ann_handles = attach_annotate_overlays(app, shared_ann.clone(), displays);
    spawn_hud_listener(shared, shared_ann, shared_levels, ui_ev_tx, Some(overlay.clone()), ann_handles);
    overlay
}

#[cfg(not(target_os = "android"))]
pub fn spawn_system_tray(app_handle: AppHandle<DesktopState>, rpc: RpcClient) -> Option<Tray> {
    // Use transparent Chakra-only PNG pixmap without `.icon_name(...)` so SNI hosts
    // (quickshell/Waybar/KDE) draw the crisp Vayu emblem instead of a boxed or stale theme icon.
    let icon = TrayIcon::from_png(include_bytes!("../packaging/icons/vayu-tray-64.png"))
        .or_else(|_| TrayIcon::from_png(include_bytes!("../packaging/icons/vayu-tray-32.png")))
        .unwrap_or_else(|_| {
            let mut px = Vec::with_capacity(16 * 16 * 4);
            for _ in 0..256 {
                px.extend_from_slice(&[0x10, 0xA3, 0x7F, 0xFF]);
            }
            TrayIcon::rgba(16, 16, px)
        });
    let spec = TraySpec::new("dev.vayu.desktop", "Vayu", icon)
        .tooltip("Vayu — click to open")
        .menu(vec![
            TrayItem::action("open", "Open Vayu"),
            TrayItem::action("hud", "Toggle HUD"),
            TrayItem::Separator,
            TrayItem::action("quit", "Quit Vayu"),
        ]);
    let prefs = models::UiPrefs::load();
    let ep = prefs.endpoint;
    let tok = prefs.token;
    match Tray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => app_handle.open(),
        TrayEvent::Menu(id) => match id.as_str() {
            "open" => app_handle.open(),
            "hud" => rpc.send(&ep, &tok, RpcCmd::ToggleHud),
            "quit" => app_handle.quit(),
            _ => {}
        },
        _ => {}
    }) {
        Ok(tray) => Some(tray),
        Err(e) => {
            eprintln!("vayu-ui: tray unavailable ({e})");
            None
        }
    }
}

#[cfg(target_os = "android")]
pub fn spawn_system_tray(_app_handle: AppHandle<DesktopState>, _rpc: RpcClient) -> Option<()> {
    None
}

pub fn hud_view(state: &HudState, _: &mut Cx<HudState>) -> El {
    let snap = state.shared.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let Some((orb_row, pill)) = hud::render_hud_parts(
        &snap.voice,
        &snap.user_text,
        &snap.reply_text,
        &snap.workers,
        &snap.pulses,
        &snap.levels,
        state.now,
        snap.hidden,
    ) else {
        return el().w_full().h_full();
    };
    let confirm_card = snap.confirm.as_ref().map(|c| {
        let is_question = c.kind.as_deref() == Some("question") && !c.options.is_empty();
        let can_always = !is_question && c.tool.as_deref().is_some_and(|t| !t.is_empty()) && c.target.as_deref().is_some_and(|t| !t.is_empty());
        let mut btns = row().gap(6.0);
        if is_question {
            for opt in c.options.iter().take(4) {
                let rq = c.req_id.clone();
                let cid = c.confirm_id.clone();
                let ans = opt.clone();
                let lbl_txt = opt.clone();
                btns = btns.child(
                    el().px(10.0).py(5.0).radius(8.0).fill(hud::ACCENT).hit()
                        .cursor(Cursor::Pointer)
                        .on_press(move |h: &mut HudState, tx: &mut Tx| {
                            if let Ok(mut st) = h.shared.lock() { st.confirm = None; }
                            let mut p = serde_json::json!({ "req_id": rq, "approved": true, "decision": "answer", "answer": ans });
                            if let Some(c) = &cid { p["confirm_id"] = serde_json::json!(c); }
                            send_daemon_fire_and_forget("confirm_reply", p, 0);
                            tx.instant();
                        })
                        .child(text(lbl_txt).color(rune::Color::WHITE)),
                );
            }
        } else {
            let rq_allow = c.req_id.clone();
            let cid_allow = c.confirm_id.clone();
            btns = btns.child(
                el().px(10.0).py(5.0).radius(8.0).fill(hud::GREEN).hit()
                    .cursor(Cursor::Pointer)
                    .on_press(move |h: &mut HudState, tx: &mut Tx| {
                        if let Ok(mut st) = h.shared.lock() { st.confirm = None; }
                        let mut p = serde_json::json!({ "req_id": rq_allow, "approved": true, "decision": "allow_once" });
                        if let Some(c) = &cid_allow { p["confirm_id"] = serde_json::json!(c); }
                        send_daemon_fire_and_forget("confirm_reply", p, 0);
                        tx.instant();
                    })
                    .child(text(if can_always { "Once" } else { "Allow" }).color(rune::Color::WHITE)),
            );
            if can_always {
                let rq_aw = c.req_id.clone();
                let cid_aw = c.confirm_id.clone();
                btns = btns.child(
                    el().px(10.0).py(5.0).radius(8.0).fill(hud::ACCENT).hit()
                        .cursor(Cursor::Pointer)
                        .on_press(move |h: &mut HudState, tx: &mut Tx| {
                            if let Ok(mut st) = h.shared.lock() { st.confirm = None; }
                            let mut p = serde_json::json!({ "req_id": rq_aw, "approved": true, "decision": "allow_always" });
                            if let Some(c) = &cid_aw { p["confirm_id"] = serde_json::json!(c); }
                            send_daemon_fire_and_forget("confirm_reply", p, 0);
                            tx.instant();
                        })
                        .child(text("Always").color(rune::Color::WHITE)),
                );
            }
        }
        let rq_deny = c.req_id.clone();
        let cid_deny = c.confirm_id.clone();
        btns = btns.child(
            el().px(10.0).py(5.0).radius(8.0).fill(hud::RED).hit()
                .cursor(Cursor::Pointer)
                .on_press(move |h: &mut HudState, tx: &mut Tx| {
                    if let Ok(mut st) = h.shared.lock() { st.confirm = None; }
                    let mut p = serde_json::json!({ "req_id": rq_deny, "approved": false, "decision": "deny" });
                    if let Some(c) = &cid_deny { p["confirm_id"] = serde_json::json!(c); }
                    send_daemon_fire_and_forget("confirm_reply", p, 0);
                    tx.instant();
                })
                .child(text("Deny").color(rune::Color::WHITE)),
        );
        let mut card = col()
            .max_w(380.0)
            .gap(6.0)
            .padding(10.0)
            .radius(14.0)
            .fill(hud::SURFACE_GLASS)
            .border(1.2, hud::ACCENT.alpha(0.75))
            .child(text(c.summary.clone()).color(hud::TEXT).wrap())
            .child(text(c.reason.clone()).color(hud::MUTED).wrap());
        if !is_question {
            let (tool, target, target_missing) = confirmation_operation_details(
                c.tool.as_deref(),
                c.target.as_deref(),
            );
            let target_color = if target_missing { hud::RED } else { hud::TEXT };
            card = card.child(
                col()
                    .gap(2.0)
                    .child(text(tool).color(hud::TEXT).wrap())
                    .child(text(target).color(target_color).wrap()),
            );
        }
        card.child(btns)
    });
    let has_confirm = confirm_card.is_some();
    let has_pill = pill.is_some() || has_confirm;
    let has_workers = !snap.workers.is_empty();
    let layout = compute_hud_layout(state.orb_pos, state.bounds, has_pill, has_workers);

    let orb_drag = orb_row
        .key("vayu-hud-orb")
        .hit()
        .cursor(Cursor::Pointer)
        .on_drag(|h: &mut HudState, drag, tx| {
            tx.instant();
            match drag.phase {
                Phase::Down => {
                    h.drag_grab = Some((drag.window[0], drag.window[1]));
                    h.drag_moved = false;
                }
                Phase::Move => {
                    if let Some(grab) = h.drag_grab {
                        // Surface-local delta against current `orb_pos` prevents Wayland margin oscillation.
                        let dx = drag.window[0] - grab.0;
                        let dy = drag.window[1] - grab.1;
                        if !h.drag_moved && dx.hypot(dy) < CLICK_DRAG_PX {
                            return;
                        }
                        h.drag_moved = true;
                        let (nx, ny) = h.clamp_orb(h.orb_pos.0 + dx, h.orb_pos.1 + dy);
                        if (nx - h.orb_pos.0).abs() >= 0.5 || (ny - h.orb_pos.1).abs() >= 0.5 {
                            h.orb_pos = (nx, ny);
                            let (hp, hw) = h.shared.lock()
                                .map(|st| (has_displayable_pill(&st.user_text, &st.reply_text), !st.workers.is_empty()))
                                .unwrap_or((false, false));
                            h.sync_overlay_rect(hp, hw);
                        }
                    }
                }
                Phase::Up => {
                    if h.drag_grab.take().is_some() {
                        if h.drag_moved {
                            let mut prefs = models::UiPrefs::load();
                            prefs.hud_x = Some(h.orb_pos.0);
                            prefs.hud_y = Some(h.orb_pos.1);
                            let _ = prefs.save();
                        } else {
                            let method = {
                                let mut st = h.shared.lock().unwrap_or_else(|e| e.into_inner());
                                let m = orb_toggle_live_method(&st.voice);
                                st.reply_text = if m == "live_start" { "Starting live…".into() } else { "Stopping live…".into() };
                                m
                            };
                            send_daemon_live_toggle(h.shared.clone(), method);
                        }
                        h.drag_moved = false;
                    }
                }
            }
        });

    if !has_pill && !has_workers {
        return el().w_full().h_full().center().child(orb_drag);
    }

    let orb_slot = el()
        .w_full()
        .child(
            match layout.h_align {
                HAlign::Start => row().w_full().child(orb_drag).child(el().grow(1.0)),
                HAlign::End => row().w_full().child(el().grow(1.0)).child(orb_drag),
                HAlign::Center => row().w_full().center().child(orb_drag),
            },
        );

    let mut stack = col().w_full().h_full().gap(6.0);
    let active_pill = confirm_card.or(pill);
    if !layout.pill_below {
        stack = stack.child(el().grow(1.0));
        if let Some(p) = active_pill {
            let aligned = match layout.h_align {
                HAlign::Start => row().w_full().child(p.hit()).child(el().grow(1.0)),
                HAlign::End => row().w_full().child(el().grow(1.0)).child(p.hit()),
                HAlign::Center => row().w_full().center().child(p.hit()),
            };
            stack = stack.child(aligned);
        }
        stack = stack.child(orb_slot);
    } else {
        stack = stack.child(orb_slot);
        if let Some(p) = active_pill {
            let aligned = match layout.h_align {
                HAlign::Start => row().w_full().child(p.hit()).child(el().grow(1.0)),
                HAlign::End => row().w_full().child(el().grow(1.0)).child(p.hit()),
                HAlign::Center => row().w_full().center().child(p.hit()),
            };
            stack = stack.child(aligned);
        }
        stack = stack.child(el().grow(1.0));
    }
    stack
}

fn confirmation_operation_details(tool: Option<&str>, target: Option<&str>) -> (String, String, bool) {
    let tool = tool.filter(|v| !v.trim().is_empty()).unwrap_or("not provided");
    let target_missing = target.is_none_or(|v| v.trim().is_empty());
    let target = target.filter(|v| !v.trim().is_empty()).unwrap_or("not provided");
    (
        format!("Tool: {tool}"),
        format!("Target: {target}"),
        target_missing,
    )
}

#[cfg(test)]
mod confirm_details_tests {
    use super::{confirmation_operation_details, orb_toggle_live_method};

    #[test]
    fn orb_click_toggles_live_start_and_stop() {
        assert_eq!(orb_toggle_live_method("IDLE"), "live_start");
        assert_eq!(orb_toggle_live_method("ERROR"), "live_start");
        assert_eq!(orb_toggle_live_method("LISTENING"), "live_stop");
        assert_eq!(orb_toggle_live_method("THINKING"), "live_stop");
        assert_eq!(orb_toggle_live_method("SPEAKING"), "live_stop");
    }

    #[test]
    fn missing_operation_target_is_explicit() {
        let (tool, target, missing) = confirmation_operation_details(Some("click"), None);
        assert_eq!(tool, "Tool: click");
        assert_eq!(target, "Target: not provided");
        assert!(missing);
    }

    #[test]
    fn complete_operation_details_are_preserved() {
        let (tool, target, missing) =
            confirmation_operation_details(Some("type"), Some("Editor: Search field"));
        assert_eq!(tool, "Tool: type");
        assert_eq!(target, "Target: Editor: Search field");
        assert!(!missing);
    }
}

pub fn hud_poll(state: &mut HudState, t: f64, tx: &mut Tx) -> bool {
    state.now = t;
    let (animating, sig, has_pill, has_workers) = {
        let mut st = state.shared.lock().unwrap_or_else(|e| e.into_inner());
        st.clock = t;
        st.pulses.retain(|p| (t - p.started_at) < 2.2);
        let anim = !st.hidden && (hud::is_active_voice(&st.voice) || !st.pulses.is_empty());
        let hp = has_displayable_pill(&st.user_text, &st.reply_text) || st.confirm.is_some();
        let hw = !st.workers.is_empty();
        let sig = (
            st.voice.clone(),
            st.user_text.clone(),
            st.reply_text.clone(),
            st.hidden,
            st.workers.len(),
            st.pulses.len(),
            st.level_seq,
            st.confirm.is_some(),
        );
        (anim, sig, hp, hw)
    };
    state.sync_overlay_rect(has_pill, has_workers);
    let changed = sig != state.last_sig;
    state.last_sig = sig;
    tx.wake_after(Duration::from_millis(if animating { 16 } else { 250 }));
    changed || animating || state.drag_grab.is_some()
}

