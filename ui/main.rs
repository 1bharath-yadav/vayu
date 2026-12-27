//! Vayu desktop app & overlay HUD entrypoint built on `vayu_ui` (`anomalyco/rune`).

#![deny(unsafe_code)]

use std::sync::{Arc, Mutex};

use rune::{App, AppSpec, RunOptions, WindowOptions, WindowSpec};
use vayu_ui::{
    AnnotateState, DesktopState, HudState, ORB_BOX, RpcCmd, SharedAnnotate, SharedHud, UiPrefs,
    annotate_view, attach_hud_overlay, display_logical_bounds, hud_poll, hud_view, main_poll,
    main_view, spawn_rpc, spawn_system_tray,
};

fn arg_val(flag: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn main() {
    rune::set_app_id("vayu-ui");
    let args: Vec<String> = std::env::args().collect();
    let is_headless = args.iter().any(|a| {
        matches!(
            a.as_str(),
            "--snap" | "--trace" | "--tree" | "--frames" | "--strip" | "--first-pixels" | "--list-scenes" | "--list-windows"
        )
    });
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
                WindowSpec::new(
                    format!("overlay-{i}"),
                    AppSpec {
                        poll: Some(hud_poll),
                        ..AppSpec::new(
                            "Vayu HUD",
                            (640.0, 220.0),
                            || HudState::new(Arc::new(Mutex::new(SharedHud::live_default())), (0.0, 0.0), (1280.0, 720.0), 0.0),
                            hud_view,
                        )
                    },
                )
                .state(s)
                .options(WindowOptions::overlay(d))
            }).collect::<Vec<_>>()
        });
        return;
    }

    if hud_only {
        rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
            let bounds = display_logical_bounds(displays);
            let spec = AppSpec {
                poll: Some(hud_poll),
                ..AppSpec::new(
                    "Vayu HUD",
                    (ORB_BOX, ORB_BOX),
                    || HudState::new(Arc::new(Mutex::new(SharedHud::live_default())), (0.0, 0.0), (1280.0, 720.0), 0.0),
                    hud_view,
                )
            };
            let mut app = App::new(spec).windowless();
            attach_hud_overlay(&mut app, Arc::new(Mutex::new(Vec::new())), None, displays, bounds);
            vec![WindowSpec::from_app("vayu-hud", app)]
        });
        return;
    }

    let (rpc, ev_tx, ev_rx) = spawn_rpc();
    if demo_tab.is_none() {
        let p = UiPrefs::load();
        rpc.send(&p.endpoint, &p.token, RpcCmd::SyncAll);
    }
    let st_arc = Arc::new(Mutex::new(Some(DesktopState::new_with_tx(rpc.clone(), ev_rx, ev_tx))));
    let theme_arg = arg_val("--theme");
    if let Ok(mut g) = st_arc.lock()
        && let Some(st) = g.as_mut()
    {
        if let Some(tab) = demo_tab {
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
