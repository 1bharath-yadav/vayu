//! Vayu desktop app & overlay HUD built with `anomalyco/rune` (Linux & Windows).
//!
//! Modes:
//! - `vayu-ui` (default): single-process desktop app + floating top HUD overlay (matching `anomalyco/hex`).
//! - `vayu-ui --no-hud`: main desktop window only, without spawning the overlay HUD.
//! - `vayu-ui --hud-only`: floating top HUD overlay only (`zwlr_layer_shell_v1` / desktop overlay).
//! - `vayu-ui --window main --snap /tmp/vayu.png --size 1180x780 --tab <tab>`: headless visual check.

#![forbid(unsafe_code)]

mod artifact_panel;
mod artifacts_view;
mod chat_view;
mod hud;
mod models;
mod plugins_view;
mod projects_view;
mod rpc;
mod settings_agents;
mod settings_setup;
mod settings_swarm;
mod settings_view;
mod settings_voice;
mod sidebar;
mod state;
mod swarm_view;
mod theme;

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::{
    App, AppHandle, AppSpec, Availability, Cursor, Cx, El, ExclusiveZone, OverlayHandle,
    OverlayInput, OverlayOptions, OverlayPlacement, OverlaySpec, Phase, RunOptions, Tray, TrayEvent,
    TrayIcon, TrayItem, TraySpec, Tx, WaylandLayer, WindowOptions, WindowSpec, col, el, row,
};
use serde::Deserialize;

use hud::{HAlign, ORB_BOX, compute_hud_layout, has_displayable_pill};
use models::ActiveTab;
use rpc::{RpcClient, RpcCmd, spawn_rpc};
use state::DesktopState;
use swarm_view::{LinkPulse, WorkerNode};
use theme::{bg, ink, white};

const MAX_LEVELS: usize = 96;

#[derive(Debug, Clone)]
struct SharedHud {
    voice: String,
    user_text: String,
    reply_text: String,
    hidden: bool,
    workers: Vec<WorkerNode>,
    pulses: Vec<LinkPulse>,
    levels: Vec<f32>,
    level_seq: u64,
    clock: f64,
}

impl SharedHud {
    fn demo() -> Self {
        Self {
            voice: "SPEAKING".into(),
            user_text: "Summarize the latest benchmark run".into(),
            reply_text: "Fast AX 19 ms · OCR 420 ms · 89 tests passing.".into(),
            hidden: false,
            workers: vec![
                WorkerNode { id: "arch-01".into(), agent: "omp".into(), status: "working".into() },
                WorkerNode { id: "test-02".into(), agent: "codex".into(), status: "done".into() },
            ],
            pulses: vec![LinkPulse { from: "parent".into(), to: "arch-01".into(), started_at: 0.0 }],
            levels: vec![0.18, 0.42, 0.78, 0.55, 0.90, 0.64, 0.38, 0.60, 0.28],
            level_seq: 1,
            clock: 0.4,
        }
    }

    fn live_default() -> Self {
        Self {
            voice: "IDLE".into(),
            user_text: String::new(),
            reply_text: String::new(),
            hidden: false,
            workers: Vec::new(),
            pulses: Vec::new(),
            levels: Vec::new(),
            level_seq: 0,
            clock: 0.0,
        }
    }
}

type HudSig = (String, String, String, bool, usize, usize, u64);

struct HudState {
    shared: Arc<Mutex<SharedHud>>,
    handle: Option<OverlayHandle<HudState>>,
    last_sig: HudSig,
    orb_pos: (f32, f32),
    bounds: (f32, f32),
    last_rect: (f32, f32, f32, f32),
    drag_grab: Option<(f32, f32)>,
    now: f64,
}

impl HudState {
    fn new(shared: Arc<Mutex<SharedHud>>, orb_pos: (f32, f32), bounds: (f32, f32), now: f64) -> Self {
        let layout = compute_hud_layout(orb_pos, bounds, false, false);
        Self {
            shared,
            handle: None,
            last_sig: HudSig::default(),
            orb_pos,
            bounds,
            last_rect: (layout.rect_x, layout.rect_y, layout.rect_w, layout.rect_h),
            drag_grab: None,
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

fn attach_hud_overlay<S: 'static>(
    app: &mut App<S>,
    shared_levels: Arc<Mutex<Vec<f32>>>,
    bounds: (f32, f32),
) -> OverlayHandle<HudState> {
    let shared = Arc::new(Mutex::new(SharedHud::live_default()));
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
    spawn_hud_listener(shared, shared_levels, Some(overlay.clone()));
    overlay
}

fn spawn_system_tray(app_handle: AppHandle<DesktopState>, rpc: RpcClient) -> Option<Tray> {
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

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum IncomingEvent {
    State { voice: String, #[serde(default)] text: String, #[serde(default)] user_text: String },
    Swarm { workers: Vec<WorkerNode> },
    SwarmLink { from: String, to: String },
    HudHidden { hide: bool },
    Level { value: f32 },
    #[serde(other)]
    Other,
}

#[cfg(unix)]
fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("vayu.sock")
}

#[cfg(unix)]
fn spawn_hud_listener(
    shared: Arc<Mutex<SharedHud>>,
    shared_levels: Arc<Mutex<Vec<f32>>>,
    overlay_handle: Option<OverlayHandle<HudState>>,
) {
    use std::os::unix::net::UnixStream;
    std::thread::spawn(move || loop {
        if let Ok(mut stream) = UnixStream::connect(socket_path())
            && stream.write_all(b"{\"id\":\"ui\",\"method\":\"subscribe\",\"params\":{}}\n").is_ok()
        {
            let _ = stream.flush();
            for line in BufReader::new(stream).lines().map_while(|r| r.ok()) {
                if let Ok(ev) = serde_json::from_str::<IncomingEvent>(line.trim()) {
                    let mut hide_change = None;
                    let mut clear_levels = false;
                    let mut push_level = None;
                    if let Ok(mut st) = shared.lock() {
                        match ev {
                            IncomingEvent::State { voice, text, user_text } => {
                                st.voice = voice;
                                if hud::is_displayable_pill_text(&user_text) { st.user_text = user_text; }
                                if hud::is_displayable_pill_text(&text) { st.reply_text = text; }
                                else if !hud::is_active_voice(&st.voice) { st.user_text.clear(); st.reply_text.clear(); }
                                if !hud::is_active_voice(&st.voice) && !st.levels.is_empty() {
                                    st.levels.clear();
                                    st.level_seq += 1;
                                    clear_levels = true;
                                }
                            }
                            IncomingEvent::Swarm { workers } => st.workers = workers,
                            IncomingEvent::SwarmLink { from, to } => {
                                let t = st.clock;
                                st.pulses.push(LinkPulse { from, to, started_at: t });
                                st.pulses.retain(|p| (t - p.started_at) < 2.2);
                            }
                            IncomingEvent::HudHidden { hide } => if st.hidden != hide { st.hidden = hide; hide_change = Some(hide); },
                            IncomingEvent::Level { value } => {
                                let v = value.clamp(0.0, 1.0);
                                st.levels.push(v);
                                if st.levels.len() > MAX_LEVELS {
                                    let drop_n = st.levels.len() - MAX_LEVELS;
                                    st.levels.drain(..drop_n);
                                }
                                st.level_seq += 1;
                                push_level = Some(v);
                            }
                            IncomingEvent::Other => {}
                        }
                    }
                    if clear_levels && let Ok(mut lv) = shared_levels.lock() {
                        lv.clear();
                    }
                    if let Some(v) = push_level && let Ok(mut lv) = shared_levels.lock() {
                        lv.push(v);
                        if lv.len() > MAX_LEVELS {
                            let drop_n = lv.len() - MAX_LEVELS;
                            lv.drain(..drop_n);
                        }
                    }
                    if let Some(handle) = &overlay_handle {
                        match hide_change {
                            Some(true) => {
                                eprintln!("vayu-hud: hidden by daemon state (run `vayu hud show` to reveal)");
                                handle.hide();
                            }
                            Some(false) => handle.show(),
                            None => handle.update(|_, tx| tx.animated()),
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    });
}

#[cfg(not(unix))]
fn spawn_hud_listener(_: Arc<Mutex<SharedHud>>, _: Arc<Mutex<Vec<f32>>>, _: Option<OverlayHandle<HudState>>) {}

fn hud_view(state: &HudState, _: &mut Cx<HudState>) -> El {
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
    let has_pill = pill.is_some();
    let has_workers = !snap.workers.is_empty();
    let layout = compute_hud_layout(state.orb_pos, state.bounds, has_pill, has_workers);

    let orb_drag = orb_row
        .key("vayu-hud-orb")
        .hit()
        .cursor(Cursor::Grab)
        .on_drag(|h: &mut HudState, drag, tx| {
            tx.instant();
            match drag.phase {
                Phase::Down => {
                    h.drag_grab = Some((drag.window[0], drag.window[1]));
                }
                Phase::Move => {
                    if let Some(grab) = h.drag_grab {
                        // Surface-local delta against current `orb_pos` prevents Wayland margin oscillation.
                        let dx = drag.window[0] - grab.0;
                        let dy = drag.window[1] - grab.1;
                        if dx.abs() >= 0.5 || dy.abs() >= 0.5 {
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
                }
                Phase::Up => {
                    if h.drag_grab.take().is_some() {
                        let mut prefs = models::UiPrefs::load();
                        prefs.hud_x = Some(h.orb_pos.0);
                        prefs.hud_y = Some(h.orb_pos.1);
                        let _ = prefs.save();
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
    if !layout.pill_below {
        stack = stack.child(el().grow(1.0));
        if let Some(p) = pill {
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
        if let Some(p) = pill {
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

fn hud_poll(state: &mut HudState, t: f64, tx: &mut Tx) -> bool {
    state.now = t;
    let (animating, sig, has_pill, has_workers) = {
        let mut st = state.shared.lock().unwrap_or_else(|e| e.into_inner());
        st.clock = t;
        st.pulses.retain(|p| (t - p.started_at) < 2.2);
        let anim = !st.hidden && (hud::is_active_voice(&st.voice) || !st.pulses.is_empty());
        let hp = has_displayable_pill(&st.user_text, &st.reply_text);
        let hw = !st.workers.is_empty();
        let sig = (
            st.voice.clone(),
            st.user_text.clone(),
            st.reply_text.clone(),
            st.hidden,
            st.workers.len(),
            st.pulses.len(),
            st.level_seq,
        );
        (anim, sig, hp, hw)
    };
    state.sync_overlay_rect(has_pill, has_workers);
    let changed = sig != state.last_sig;
    state.last_sig = sig;
    tx.wake_after(Duration::from_millis(if animating { 16 } else { 250 }));
    changed || animating || state.drag_grab.is_some()
}

fn main_view(s: &DesktopState, cx: &mut Cx<DesktopState>) -> El {
    theme::apply_theme(&s.prefs.theme, cx.system_dark());
    let content = match s.active_tab {
        ActiveTab::Chat => chat_view::render_chat_view(s),
        ActiveTab::Projects => projects_view::render_projects_view(s),
        ActiveTab::Plugins => plugins_view::render_plugins_view(s),
        ActiveTab::Artifacts => artifacts_view::render_artifacts_view(s),
        ActiveTab::Settings => settings_view::render_settings_view(s),
    };
    let mut shell = row().w_full().h_full().fill(bg());
    if s.sidebar_open {
        shell = shell.child(sidebar::render_sidebar(s));
    }
    shell = shell.child(el().grow(1.0).min_w(0.0).h_full().child(content));

    if !s.toast.is_empty() && s.now < s.toast_until {
        let msg: String = s.toast.chars().take(160).collect();
        let toast_pill = el()
            .max_w(640.0).px(16.0).py(8.0).radius(18.0).fill(white())
            .child(crate::theme::lbl_b(msg, 12.5, ink()).wrap());
        return el().w_full().h_full().fill(bg())
            .child(shell)
            .child(
                el().pin(None, Some(0.0), Some(14.0), Some(0.0))
                    .center()
                    .child(toast_pill),
            );
    }
    shell
}

fn main_poll(s: &mut DesktopState, t: f64, tx: &mut Tx) -> bool {
    s.now = t;
    let mut dirty = s.drain_events(tx);
    if s.voice_busy && let Ok(lv) = s.shared_levels.lock() && !lv.is_empty() && *lv != s.mic_levels {
        s.mic_levels.clone_from(&lv);
        dirty = true;
    }
    if !s.toast.is_empty() && t >= s.toast_until {
        s.toast.clear();
        dirty = true;
    }
    if t - s.last_ping > 6.0 {
        s.last_ping = t;
        s.send_rpc(RpcCmd::Ping);
    }
    let job_running = s.active_job.as_ref().is_some_and(|j| j.status == "running");
    if let Some(j) = &s.active_job
        && j.status == "running"
        && t - s.last_job_poll > 0.35
    {
        s.last_job_poll = t;
        s.send_rpc(RpcCmd::PollJob(j.id.clone()));
    }
    let busy = s.prompt_busy || s.voice_busy || s.formats_loading || job_running;
    let delay = if s.voice_busy { 30 } else if busy { 120 } else { 300 };
    tx.wake_after(Duration::from_millis(delay));
    dirty || busy
}

fn display_logical_bounds(displays: &[rune::Display]) -> (f32, f32) {
    if let Some(d) = displays.iter().find(|d| d.primary).or_else(|| displays.first()) {
        let s = d.scale.max(0.5) as f32;
        return (d.size.0 as f32 / s, d.size.1 as f32 / s);
    }
    (1280.0, 720.0)
}

fn arg_val(flag: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn main() {
    rune::set_app_id("vayu-ui");
    let args: Vec<String> = std::env::args().collect();
    let is_headless = args.iter().any(|a| matches!(a.as_str(), "--snap" | "--trace" | "--tree" | "--frames" | "--strip" | "--first-pixels" | "--list-scenes" | "--list-windows"));
    let hud_only = args.iter().any(|a| a == "--hud-only");
    let no_hud = args.iter().any(|a| a == "--no-hud");
    let demo_tab = arg_val("--tab");

    if is_headless && hud_only {
        let shared = Arc::new(Mutex::new(SharedHud::demo()));
        rune::run_windows(move |displays| {
            let bounds = display_logical_bounds(displays);
            displays.iter().enumerate().map(|(i, d)| {
                let s = HudState::new(shared.clone(), ((bounds.0 - ORB_BOX) * 0.5, 16.0), bounds, 0.4);
                WindowSpec::new(format!("overlay-{i}"), AppSpec { poll: Some(hud_poll), ..AppSpec::new("Vayu HUD", (640.0, 220.0), || HudState::new(Arc::new(Mutex::new(SharedHud::live_default())), (0.0, 0.0), (1280.0, 720.0), 0.0), hud_view) })
                    .state(s).options(WindowOptions::overlay(d))
            }).collect::<Vec<_>>()
        });
        return;
    }

    if hud_only {
        rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
            let bounds = display_logical_bounds(displays);
            let spec = AppSpec { poll: Some(hud_poll), ..AppSpec::new("Vayu HUD", (ORB_BOX, ORB_BOX), || HudState::new(Arc::new(Mutex::new(SharedHud::live_default())), (0.0, 0.0), (1280.0, 720.0), 0.0), hud_view) };
            let mut app = App::new(spec).windowless();
            attach_hud_overlay(&mut app, Arc::new(Mutex::new(Vec::new())), bounds);
            vec![WindowSpec::from_app("vayu-hud", app)]
        });
        return;
    }

    let (rpc, ev_rx) = spawn_rpc();
    if demo_tab.is_none() {
        let p = models::UiPrefs::load();
        rpc.send(&p.endpoint, &p.token, RpcCmd::SyncAll);
    }
    let st_arc = Arc::new(Mutex::new(Some(DesktopState::new(rpc.clone(), ev_rx))));
    let theme_arg = arg_val("--theme");
    if let Ok(mut g) = st_arc.lock()
        && let Some(st) = g.as_mut()
    {
        if let Some(tab) = demo_tab.clone() {
            st.seed_demo(&tab);
        }
        if let Some(th) = theme_arg {
            st.prefs.theme = th;
        }
    }

    rune::run_windows(move |displays| {
        let bounds = display_logical_bounds(displays);
        let mut init = st_arc.lock().ok().and_then(|mut g| g.take()).unwrap_or_else(|| {
            let (r, rx) = spawn_rpc();
            DesktopState::new(r, rx)
        });
        let shared_levels = init.shared_levels.clone();
        let spec = AppSpec {
            poll: Some(main_poll),
            ..AppSpec::new("Vayu", (1180.0, 780.0), move || {
                let (r, rx) = spawn_rpc();
                DesktopState::new(r, rx)
            }, main_view)
        };
        init.last_ping = 0.0;
        let mut app = App::new(spec).with_state(init);
        if !is_headless {
            // Keep process + HUD overlay alive when closing the main window (hex close-to-tray pattern).
            app = app.keep_running();
            if !no_hud {
                let _ = attach_hud_overlay(&mut app, shared_levels, bounds);
            }
            if let Some(tray) = spawn_system_tray(app.handle(), rpc.clone()) {
                let _ = Box::leak(Box::new(tray));
            }
        }
        vec![WindowSpec::from_app("main", app)]
    });
}
