//! Vayu desktop overlay built with `anomalyco/rune`.
//! Headless verification: `cargo run --manifest-path ui/Cargo.toml -- --window overlay-0 --snap /tmp/vayu-hud.png --at 0.6`

#![forbid(unsafe_code)]

mod hud;
mod swarm_view;

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rune::{
    App, AppSpec, Cx, El, OverlayInput, OverlayOptions, OverlaySpec, RunOptions, ScreenEdge, Tx,
    WindowOptions, WindowSpec,
};
use serde::Deserialize;
use swarm_view::{LinkPulse, WorkerNode};

static HEADLESS: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone)]
struct SharedHud {
    voice: String,
    text: String,
    hidden: bool,
    workers: Vec<WorkerNode>,
    pulses: Vec<LinkPulse>,
    clock: f64,
}

impl SharedHud {
    fn demo() -> Self {
        Self {
            voice: "PROCESSING".into(),
            text: "Vayu swarm active · 2 workers".into(),
            hidden: false,
            workers: vec![
                WorkerNode { id: "arch-01".into(), agent: "omp".into(), status: "working".into() },
                WorkerNode { id: "test-02".into(), agent: "omp".into(), status: "done".into() },
            ],
            pulses: vec![
                LinkPulse { from: "parent".into(), to: "arch-01".into(), started_at: 0.0 },
                LinkPulse { from: "parent".into(), to: "test-02".into(), started_at: 0.2 },
            ],
            clock: 0.4,
        }
    }

    fn live_default() -> Self {
        Self {
            voice: "IDLE".into(),
            text: "Vayu Ready".into(),
            hidden: false,
            workers: Vec::new(),
            pulses: Vec::new(),
            clock: 0.0,
        }
    }
}

struct AppState {
    shared: Arc<Mutex<SharedHud>>,
    now: f64,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum IncomingEvent {
    State {
        voice: String,
        #[serde(default)]
        text: String,
    },
    Swarm {
        workers: Vec<WorkerNode>,
    },
    SwarmLink {
        from: String,
        to: String,
    },
    HudHidden {
        hide: bool,
    },
    #[serde(other)]
    Other,
}

#[cfg(unix)]
fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("vayu.sock")
}

#[cfg(unix)]
fn spawn_event_listener(shared: Arc<Mutex<SharedHud>>) {
    use std::os::unix::net::UnixStream;
    std::thread::spawn(move || loop {
        let sock = socket_path();
        if let Ok(mut stream) = UnixStream::connect(&sock) {
            let sub = "{\"id\":\"ui\",\"method\":\"subscribe\",\"params\":{}}\n";
            if stream.write_all(sub.as_bytes()).is_ok() {
                let _ = stream.flush();
                let reader = BufReader::new(stream);
                for line in reader.lines().map_while(|r| r.ok()) {
                    if let Ok(ev) = serde_json::from_str::<IncomingEvent>(line.trim()) {
                        let mut st = shared.lock().unwrap();
                        match ev {
                            IncomingEvent::State { voice, text } => {
                                st.voice = voice;
                                if !text.is_empty() {
                                    st.text = text;
                                }
                            }
                            IncomingEvent::Swarm { workers } => {
                                st.workers = workers;
                            }
                            IncomingEvent::SwarmLink { from, to } => {
                                let t = st.clock;
                                st.pulses.push(LinkPulse { from, to, started_at: t });
                                st.pulses.retain(|p| (t - p.started_at) < 2.0);
                            }
                            IncomingEvent::HudHidden { hide } => {
                                st.hidden = hide;
                            }
                            IncomingEvent::Other => {}
                        }
                    }
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    });
}

#[cfg(not(unix))]
fn spawn_event_listener(_shared: Arc<Mutex<SharedHud>>) {}

fn view(state: &AppState, _: &mut Cx<AppState>) -> El {
    let snap = state.shared.lock().unwrap().clone();
    hud::render_hud_overlay(
        &snap.voice,
        &snap.text,
        &snap.workers,
        &snap.pulses,
        state.now,
        snap.hidden,
    )
}

fn poll(state: &mut AppState, t: f64, _: &mut Tx) -> bool {
    state.now = t;
    if let Ok(mut st) = state.shared.lock() {
        st.clock = t;
    }
    true
}

fn default_state() -> AppState {
    AppState { shared: Arc::new(Mutex::new(SharedHud::live_default())), now: 0.4 }
}

fn make_spec() -> AppSpec<AppState> {
    AppSpec {
        poll: Some(poll),
        ..AppSpec::new("Vayu HUD", (1280.0, 220.0), default_state, view)
    }
}

fn main() {
    let is_headless = std::env::args().any(|a| {
        matches!(
            a.as_str(),
            "--snap" | "--trace" | "--tree" | "--frames" | "--strip" | "--first-pixels" | "--list-scenes" | "--list-windows"
        )
    });
    HEADLESS.store(is_headless, Ordering::Relaxed);

    let initial = if is_headless {
        SharedHud::demo()
    } else {
        SharedHud::live_default()
    };
    let shared = Arc::new(Mutex::new(initial));
    if !is_headless {
        spawn_event_listener(shared.clone());
    }

    if is_headless {
        rune::run_windows(move |displays| {
            displays
                .iter()
                .enumerate()
                .map(|(i, display)| {
                    let state = AppState { shared: shared.clone(), now: 0.4 };
                    WindowSpec::new(format!("overlay-{i}"), make_spec())
                        .state(state)
                        .options(WindowOptions::overlay(display))
                })
                .collect::<Vec<_>>()
        });
        return;
    }

    // Live desktop: true wlr-layer-shell overlay on Wayland, override-redirect on X11,
    // WS_EX_NOACTIVATE topmost tool window on Windows (no tiling, no focus steal, no blur).
    rune::run_windows_with(RunOptions { accessory: true }, move |_| {
        let mut app = App::new(make_spec()).windowless();
        let state = AppState { shared: shared.clone(), now: 0.0 };
        let overlay = app.overlay(
            OverlaySpec::new("Vayu HUD", (1100.0, 110.0), view)
                .edge(ScreenEdge::Top)
                .margin(10.0)
                .options(OverlayOptions {
                    input: OverlayInput::None,
                    ..Default::default()
                })
                .poll(poll),
            state,
        );
        overlay.show();
        vec![WindowSpec::from_app("vayu-hud", app)]
    });
}
