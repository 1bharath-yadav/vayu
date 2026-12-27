//! Vayu desktop app & overlay HUD built with `anomalyco/rune` (Linux & Windows).
//!
//! Modes:
//! - `vayu-ui` (default): single-process desktop app + floating top HUD overlay (matching `anomalyco/hex`).
//! - `vayu-ui --no-hud`: main desktop window only, without spawning the overlay HUD.
//! - `vayu-ui --hud-only`: floating top HUD overlay only (`zwlr_layer_shell_v1` / desktop overlay).
//! - `vayu-ui --window main --snap /tmp/vayu.png --size 1180x780 --tab <tab>`: headless visual check.

#![forbid(unsafe_code)]

mod annotate;
mod artifact_panel;
mod artifact_runner;
mod artifacts_view;
mod chat_view;
mod components;
mod composer;
mod composer_cards;
mod composer_popovers;
mod hud;
mod hud_ipc;
mod hud_shell;
mod icons;
mod models;
mod palette;
mod plugins_view;
mod projects_view;
mod rpc;
mod rpc_handlers;
mod settings_agents;
mod settings_live;
mod settings_setup;
mod settings_swarm;
mod settings_panes;
mod settings_view;
mod settings_voice;
mod sidebar;
mod state;
mod state_demo;
mod state_events;
mod swarm_view;
mod theme;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::{
    App, AppSpec, Cx, El, RunOptions, Tx, WindowOptions, WindowSpec, el, row,
};

use annotate::SharedAnnotate;
use hud::ORB_BOX;
use hud_shell::{AnnotateState, HudState, SharedHud, annotate_view, attach_hud_overlay, hud_poll, hud_view, spawn_system_tray};
use models::ActiveTab;
use rpc::{RpcCmd, spawn_rpc};
use state::DesktopState;
use theme::{bg, ink, white};


fn main_view(s: &DesktopState, cx: &mut Cx<DesktopState>) -> El {
    theme::apply_theme(&s.prefs.theme, cx.system_dark());
    let win_w = cx.window_size().0;
    let content = match s.active_tab {
        ActiveTab::Chat => chat_view::render_chat_view(s),
        ActiveTab::Projects => projects_view::render_projects_view(s),
        ActiveTab::Plugins => plugins_view::render_plugins_view(s),
        ActiveTab::Artifacts => artifacts_view::render_artifacts_view(s),
        ActiveTab::Settings => settings_view::render_settings_view(s, win_w),
    };
    let mut shell = row().w_full().h_full().fill(bg());
    // Hide the outer app sidebar inside Settings so only one left rail appears (matching reference).
    if s.sidebar_open && s.active_tab != ActiveTab::Settings {
        shell = shell.child(sidebar::render_sidebar(s));
    }
    shell = shell.child(el().grow(1.0).min_w(0.0).h_full().child(content));

    let mut root = el().w_full().h_full().fill(bg()).child(shell);
    if s.palette_open {
        root = root.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .child(palette::render_palette(s)),
        );
    }
    if !s.toast.is_empty() && s.now < s.toast_until {
        let msg: String = s.toast.chars().take(160).collect();
        let toast_pill = el()
            .max_w(640.0).px(16.0).py(8.0).radius(18.0).fill(white())
            .child(crate::theme::lbl_b(msg, 12.5, ink()).wrap());
        root = root.child(
            el().pin(None, Some(0.0), Some(14.0), Some(0.0))
                .center()
                .child(toast_pill),
        );
    }
    root.on_key(|st: &mut DesktopState, ev: &rune::KeyEvent, _tx: &mut Tx| {
        if ev.key == rune::Key::Escape {
            if st.palette_open {
                st.palette_open = false;
                return true;
            }
            if st.composer_popover != crate::models::ComposerPopover::None {
                st.composer_popover = crate::models::ComposerPopover::None;
                return true;
            }
            if st.confirm_state.disarm() {
                return true;
            }
        }
        if (ev.mods.ctrl || ev.mods.cmd)
            && matches!(&ev.key, rune::Key::Text(c) if c.eq_ignore_ascii_case("k"))
        {
            st.palette_open = !st.palette_open;
            if st.palette_open {
                st.palette_query.clear();
            }
            return true;
        }
        false
    })
}

fn main_poll(s: &mut DesktopState, t: f64, tx: &mut Tx) -> bool {
    s.now = t;
    let mut dirty = s.drain_events(tx);
    s.check_composer_triggers();
    if s.voice_busy && let Ok(lv) = s.shared_levels.lock() && !lv.is_empty() && *lv != s.mic_levels {
        s.mic_levels.clone_from(&lv);
        dirty = true;
    }
    if s.confirm_state.has_active() && s.confirm_state.tick(t) {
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
    let busy = s.prompt_busy || s.voice_busy || s.live_running || s.staging_count > 0 || s.formats_loading || job_running;
    let delay = if s.voice_busy { 30 } else if s.live_running || s.staging_count > 0 { 60 } else if busy { 120 } else { 300 };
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
    let annotate_demo = args.iter().any(|a| a == "--annotate-demo");
    let demo_tab = arg_val("--tab");

    if is_headless && annotate_demo {
        let shared = Arc::new(Mutex::new(SharedAnnotate::demo()));
        rune::run_windows(move |displays| {
            let bounds = display_logical_bounds(displays);
            displays.iter().enumerate().map(|(i, d)| {
                let s = AnnotateState {
                    shared: shared.clone(),
                    handle: None,
                    bounds,
                    last_seq: 0,
                    was_shown: true,
                };
                WindowSpec::new(
                    format!("annotate-{i}"),
                    AppSpec::new("vayu-annotate", bounds, || AnnotateState {
                        shared: Arc::new(Mutex::new(SharedAnnotate::demo())),
                        handle: None,
                        bounds: (1280.0, 720.0),
                        last_seq: 0,
                        was_shown: true,
                    }, annotate_view),
                )
                .state(s)
                .options(WindowOptions::overlay(d))
            }).collect::<Vec<_>>()
        });
        return;
    }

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
            attach_hud_overlay(&mut app, Arc::new(Mutex::new(Vec::new())), None, displays, bounds);
            vec![WindowSpec::from_app("vayu-hud", app)]
        });
        return;
    }

    let (rpc, ev_tx, ev_rx) = spawn_rpc();
    if demo_tab.is_none() {
        let p = models::UiPrefs::load();
        rpc.send(&p.endpoint, &p.token, RpcCmd::SyncAll);
    }
    let st_arc = Arc::new(Mutex::new(Some(DesktopState::new_with_tx(rpc.clone(), ev_rx, ev_tx))));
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
            let (r, tx, rx) = spawn_rpc();
            DesktopState::new_with_tx(r, rx, tx)
        });
        let shared_levels = init.shared_levels.clone();
        let ui_ev_tx = init.ui_ev_tx.clone();
        let spec = AppSpec {
            poll: Some(main_poll),
            ..AppSpec::new("Vayu", (1180.0, 780.0), move || {
                let (r, tx, rx) = spawn_rpc();
                DesktopState::new_with_tx(r, rx, tx)
            }, main_view)
        };
        init.last_ping = 0.0;
        let mut app = App::new(spec).with_state(init);
        if !is_headless {
            // Keep process + HUD overlay alive when closing the main window (hex close-to-tray pattern).
            app = app.keep_running();
            if !no_hud {
                let _ = attach_hud_overlay(&mut app, shared_levels, Some(ui_ev_tx), displays, bounds);
            }
            if let Some(tray) = spawn_system_tray(app.handle(), rpc.clone()) {
                let _ = Box::leak(Box::new(tray));
            }
        }
        vec![WindowSpec::from_app("main", app)]
    });
}
