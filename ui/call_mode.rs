//! Full-page Live voice & vision mode (replaces chat canvas cleanly with zero overlap).
//! Uses the pure app theme palette (`bg`/`surface`/`accent`/`mint`), a decibel-reactive
//! concentric Chakra dot-wave aura inspired by the pairing screen + OpenCode motion,
//! live capsule waveform driven by real mic & agent dBFS, and a `+` popover for sending
//! files/images or toggling live camera sharing.

use rune::{Color, El, Shape, col, el, icon, row};
use serde_json::Value;

use crate::hud::render_chakra_orb;
use crate::icons::{
    IC_CAMERA, IC_CHEVRON_DOWN, IC_CLOSE, IC_FILE, IC_MIC, IC_PLUS, IC_SETTINGS, IC_VOLUME,
    IC_VOLUME_OFF,
};
use crate::models::{ActiveTab, SettingsSubTab};
use crate::opencode_anim::activity_shimmer;
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, bg, border, divider, ink, lbl, lbl_b, mint, muted, surface, surface_alt, text_col,
    white,
};
use crate::ui_overlays::{SelectOption, SelectRequest};

pub const LIVE_MODEL_PRESETS: &[(&str, &str, &str)] = &[
    ("gemini-4-live", "4-live", "Gemini 4 Live · GoAway auto-resume"),
    ("gemini-3.8-live", "3.8-live", "Gemini 3.8 Live · low latency"),
    ("gemini-3.1-flash-live-preview", "3.1-flash", "Gemini 3.1 Flash Live Preview"),
    ("qwen3-vl:4b-instruct", "qwen3-vl:4b", "Ollama · Qwen3-VL 4B Instruct (local)"),
    ("lfm3-omni:latest", "lfm3-omni", "Ollama · LFM3 Omni (local VLM + STT/TTS hooks)"),
    ("gemma4:e2b", "gemma4:e2b", "Ollama · Gemma 4 E2B (local VLM + STT/TTS hooks)"),
    ("gpt-realtime-2.1", "gpt-rt-2.1", "OpenAI · GPT Realtime 2.1 (GA WS)"),
    ("gpt-realtime-2.1-mini", "gpt-rt-mini", "OpenAI · GPT Realtime 2.1 Mini (GA WS)"),
];

pub fn short_live_model(model: &str) -> String {
    for &(id, short, _) in LIVE_MODEL_PRESETS {
        if model == id {
            return short.to_string();
        }
    }
    let trimmed = model.trim().trim_start_matches("models/");
    if trimmed.is_empty() { "4-live".into() } else { trimmed.to_string() }
}

pub fn play_cue(s: &DesktopState, cue: &str) {
    if !s.prefs.ambient_sounds {
        return;
    }
    #[cfg(target_os = "android")]
    {
        let pay = serde_json::json!({ "cue": cue }).to_string();
        let _ = crate::android_jni::dispatch_android_cmd("ambient_cue", &pay);
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = cue;
    }
}

fn lerp_c(a: Color, b: Color, t: f32) -> Color {
    let k = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * k,
        g: a.g + (b.g - a.g) * k,
        b: a.b + (b.b - a.b) * k,
        a: a.a + (b.a - a.a) * k,
    }
}

/// Smoothed RMS level envelope from recent dBFS samples (`[0.0, 1.0]`).
fn live_energy(levels: &[f32]) -> f32 {
    if levels.is_empty() {
        return 0.0;
    }
    let take_n = levels.len().min(6);
    let tail = &levels[levels.len() - take_n..];
    let avg = tail.iter().copied().sum::<f32>() / take_n as f32;
    let peak = tail.iter().copied().fold(0.0_f32, f32::max);
    (avg * 0.45 + peak * 0.55).clamp(0.0, 1.0)
}

fn live_model_options(s: &DesktopState) -> (String, Vec<SelectOption>) {
    let prov = s.live_config.get("provider").and_then(Value::as_str).unwrap_or("gemini");
    let model = s.live_config.get("model").and_then(Value::as_str).unwrap_or("gemini-4-live").trim().to_string();
    let ag = s.live_config.get("agent").and_then(Value::as_str).unwrap_or("codex").trim().to_string();
    let cur = if prov == "agent" {
        format!("agent:{ag}")
    } else {
        model.clone()
    };
    let mut opts: Vec<SelectOption> = LIVE_MODEL_PRESETS
        .iter()
        .map(|&(id, short, desc)| SelectOption::new(id, short, desc))
        .collect();
    if !model.is_empty() && !LIVE_MODEL_PRESETS.iter().any(|&(id, _, _)| id == model) {
        opts.insert(0, SelectOption::new(model.clone(), short_live_model(&model), "Configured Live model"));
    }
    for &agent_id in crate::state::AGENTS {
        opts.push(SelectOption::new(
            format!("agent:{agent_id}"),
            format!("agent: {agent_id}"),
            format!("Live Agent · {agent_id} over Voice STT/TTS"),
        ));
    }
    (cur, opts)
}

fn set_live_camera(st: &mut DesktopState, enabled: bool) {
    #[cfg(target_os = "android")]
    {
        if enabled {
            if !crate::android_jni::dispatch_android_cmd("live_camera_start", r#"{"facing":"front"}"#) {
                st.live_camera_on = false;
                return;
            }
            st.live_camera_on = true;
        } else {
            let _ = crate::android_jni::dispatch_android_cmd("live_camera_stop", "{}");
            st.live_camera_on = false;
        }
        return;
    }
    #[cfg(not(target_os = "android"))]
    {
        st.live_camera_on = enabled;
        st.send_rpc(RpcCmd::LiveCamera { enabled });
    }
}

pub fn close_live_mode(st: &mut DesktopState) {
    st.overlays.call_mode_open = false;
    st.overlays.live_menu_open = false;
    if st.live_camera_on {
        set_live_camera(st, false);
    }
    if st.live_running || st.voice_state.eq_ignore_ascii_case("CONNECTING") {
        st.voice_state = "IDLE".into();
        st.send_rpc(RpcCmd::LiveStop);
    }
    if st.voice_busy {
        st.voice_busy = false;
        st.mic_levels.clear();
        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
        #[cfg(target_os = "android")]
        let _ = crate::android_jni::dispatch_android_cmd("voice_stop", "{}");
    }
    play_cue(st, "done");
}

/// Decibel-reactive concentric dot-wave aura (evolved from pairing `render_chakra_aura` + OpenCode feel).
fn render_live_aura(s: &DesktopState, energy: f32) -> El {
    let speaking = s.voice_state.eq_ignore_ascii_case("SPEAKING");
    let is_err = s.voice_state.eq_ignore_ascii_case("ERROR");
    let active = s.live_running || s.voice_busy;
    let pulse_age = (s.now - s.overlays.aura_pulse_at) as f32;
    let pulsing = (0.0..0.85).contains(&pulse_age);
    let ripple_r = 40.0 + pulse_age * 165.0;
    let fade = if pulsing { 1.0 - pulse_age / 0.85 } else { 0.0 };

    let primary = if is_err {
        Color { r: 0.75, g: 0.12, b: 0.12, a: 1.0 }
    } else if speaking {
        accent()
    } else if active {
        mint()
    } else {
        muted()
    };
    let secondary = if speaking {
        Color { r: 0.88, g: 0.48, b: 0.14, a: 1.0 }
    } else if active {
        Color { r: 0.28, g: 0.68, b: 0.54, a: 1.0 }
    } else {
        border()
    };
    let peak_tint = if speaking {
        Color { r: 0.99, g: 0.89, b: 0.72, a: 1.0 }
    } else {
        white()
    };

    let stage_w = 340.0_f32;
    let stage_h = 310.0_f32;
    let cx = stage_w * 0.5;
    let cy = stage_h * 0.5;
    let mut stage = el()
        .key("live-aura")
        .role("button")
        .w(stage_w)
        .h(stage_h)
        .center()
        .radial_gradient(
            [0.5, 0.5],
            148.0 + energy * 34.0,
            [
                (0.0, primary.alpha(if active { 0.14 + energy * 0.20 } else { 0.05 })),
                (0.55, secondary.alpha(if active { 0.06 + energy * 0.09 } else { 0.02 })),
                (1.0, Color::TRANSPARENT),
            ],
        )
        .on_press(|st: &mut DesktopState| {
            st.overlays.aura_pulse_at = st.now;
            st.overlays.live_menu_open = false;
        });

    let speed = if active { 0.34 + energy * 0.85 } else { 0.12 };
    let rings: &[(f32, usize, f32, Color, f32)] = &[
        (60.0, 14, 3.6, primary, 18.0),
        (86.0, 22, 3.1, secondary, 24.0),
        (112.0, 30, 2.7, lerp_c(primary, white(), 0.30), 28.0),
        (138.0, 38, 2.3, lerp_c(secondary, muted(), 0.35), 22.0),
    ];

    for (r_idx, &(base_r, count, base_sz, base_col, expand)) in rings.iter().enumerate() {
        let dir = if r_idx % 2 == 0 { 1.0 } else { -0.72 };
        let spin = (s.now * speed as f64 * dir) as f32;
        for i in 0..count {
            let angle = (i as f32 / count as f32) * std::f32::consts::TAU + spin;
            let wave_speed = if active { 3.6 + energy as f64 * 4.2 } else { 1.9 };
            let wave = ((s.now * wave_speed - r_idx as f64 * 0.72 + i as f64 * 0.31).sin() * 0.5 + 0.5) as f32;
            let radius = base_r + energy * expand + wave * (1.5 + energy * 6.5);
            let burst = if pulsing {
                (1.0 - (radius - ripple_r).abs() / 36.0).max(0.0) * fade
            } else {
                0.0
            };
            let dot_sz = base_sz + wave * (0.7 + energy * 1.4) + energy * 2.4 + burst * 2.6;
            let base_a = if active { 0.20 + energy * 0.36 } else { 0.10 };
            let alpha = ((base_a + wave * 0.44) * (1.0 - r_idx as f32 * 0.13) + burst * 0.75).min(1.0);
            let c = lerp_c(base_col, peak_tint, (wave * 0.20 + energy * 0.45 + burst * 0.70).min(1.0)).alpha(alpha);
            let x = cx + angle.cos() * radius - dot_sz * 0.5;
            let y = cy + angle.sin() * radius - dot_sz * 0.5;
            stage = stage.child(
                el().pin(Some(x), Some(y), None, None)
                    .w(dot_sz)
                    .h(dot_sz)
                    .radius(dot_sz * 0.5)
                    .fill(c),
            );
        }
    }

    let orb_mode = if is_err {
        "ERROR"
    } else if speaking {
        "SPEAKING"
    } else if active {
        "LISTENING"
    } else {
        "IDLE"
    };
    let bounce = if pulsing {
        (pulse_age * std::f32::consts::PI * 3.0).sin() * (-pulse_age * 5.0).exp() * 12.0
    } else {
        0.0
    };
    let orb_sz = (72.0 + energy * 22.0 + bounce).clamp(58.0, 108.0);
    stage.child(render_chakra_orb(orb_mode, s.now, orb_sz))
}

/// Centerline capsule waveform reflecting live mic & agent voice dBFS levels.
fn render_live_wave(levels: &[f32], active: bool, speaking: bool, now: f64) -> El {
    let bars = 32usize;
    let bar_w = 3.0_f32;
    let gap = 4.0_f32;
    let slot = bar_w + gap;
    let w = bars as f32 * slot;
    let h = 34.0_f32;
    let cy = h * 0.5;
    let start = levels.len().saturating_sub(bars);
    let pad = bars.saturating_sub(levels.len());
    let bar_col = if speaking { accent() } else if active { mint() } else { muted() };

    let mut shape = Shape::new().view_box(w, h);
    for i in 0..bars {
        let raw = if i < pad { 0.0 } else { levels[start + (i - pad)].clamp(0.0, 1.0) };
        let t = i as f32 / (bars - 1) as f32;
        let edge = (t * std::f32::consts::PI).sin().clamp(0.18, 1.0);
        let idle_breath = if active {
            0.05 + 0.05 * ((now * 2.8 + i as f64 * 0.35).sin().abs() as f32)
        } else {
            0.0
        };
        let amp = (raw.max(idle_breath) * edge).clamp(0.0, 1.0);
        let bh = (amp * (h - 4.0)).max(bar_w);
        let left = i as f32 * slot + gap * 0.5;
        let alpha = (0.28 + 0.72 * amp) * (0.35 + 0.65 * edge);
        shape = shape.rounded_rect([left, cy - bh * 0.5, bar_w, bh], bar_w * 0.5, bar_col.alpha(alpha));
    }
    el().key("live-wave").w(w).h(h).center().child(el().w(w).h(h).shape(shape))
}

fn render_plus_menu(s: &DesktopState) -> El {
    let cam_on = s.live_camera_on;
    let menu_item = |key: &'static str, ic: &'static rune::Icon, label: String, sub: &str, active: bool| -> El {
        row()
            .key(key)
            .role("button")
            .w_full()
            .px(12.0)
            .py(10.0)
            .gap(10.0)
            .radius(10.0)
            .fill(if active { mint().alpha(0.12) } else { Color::TRANSPARENT })
            .center_y()
            .child(icon(ic, 17.0).color(if active { mint() } else { text_col() }))
            .child(
                col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(lbl_b(label, 12.8, if active { white() } else { text_col() }))
                    .child(lbl(sub, 10.6, muted())),
            )
    };
    col()
        .key("live-plus-menu")
        .w(248.0)
        .padding(6.0)
        .gap(2.0)
        .radius(14.0)
        .fill(surface())
        .border(1.0, divider())
        .child(
            menu_item("live-menu-attach", &IC_FILE, "Send file or image".into(), "Share directly with Live", false)
                .on_press(|st: &mut DesktopState| {
                    st.overlays.live_menu_open = false;
                    if !st.live_running {
                        st.show_toast("Start Live session first");
                        return;
                    }
                    crate::file_picker::open_picker(st, crate::ui_overlays::FilePickerMode::File, "live_attach", None);
                }),
        )
        .child(
            menu_item(
                "live-menu-camera",
                &IC_CAMERA,
                if cam_on { "Camera: ON".into() } else { "Share camera".into() },
                if cam_on { "Tap to stop webcam stream" } else { "Stream 1 FPS frames to Live" },
                cam_on,
            )
            .on_press(|st: &mut DesktopState| {
                st.overlays.live_menu_open = false;
                if !st.live_running {
                    st.show_toast("Start Live session first");
                    return;
                }
                let next = !st.live_camera_on;
                set_live_camera(st, next);
            }),
        )
        .child(el().w_full().h(1.0).fill(divider()).my(2.0))
        .child(
            menu_item("live-menu-settings", &IC_SETTINGS, "Live settings".into(), "Model, API key, voice mode", false)
                .on_press(|st: &mut DesktopState| {
                    st.overlays.live_menu_open = false;
                    st.overlays.call_mode_open = false;
                    st.active_tab = ActiveTab::Settings;
                    st.settings_tab = SettingsSubTab::Live;
                    st.send_rpc(RpcCmd::GetLiveConfig);
                }),
        )
}

pub fn render_call_mode(s: &DesktopState) -> El {
    let energy = live_energy(&s.mic_levels);
    let speaking = s.voice_state.eq_ignore_ascii_case("SPEAKING");
    let (cur_model, model_opts) = live_model_options(s);
    let prov = s.live_config.get("provider").and_then(Value::as_str).unwrap_or("gemini");
    let model_lbl = if prov == "agent" {
        let ag = s.live_config.get("agent").and_then(Value::as_str).unwrap_or("codex");
        format!("agent: {ag}")
    } else {
        short_live_model(&cur_model)
    };

    let connecting = s.voice_state.eq_ignore_ascii_case("CONNECTING");
    let status_el = if connecting {
        activity_shimmer("Connecting", s.now)
    } else if s.online && !s.live_feature_ws {
        lbl("Live unavailable — update daemon", 12.2, muted())
    } else if s.live_running && speaking {
        activity_shimmer("Speaking", s.now)
    } else if s.live_running {
        activity_shimmer("Listening", s.now)
    } else {
        lbl("Paused · tap mic to resume", 12.2, muted())
    };

    let caption = s
        .messages
        .iter()
        .rev()
        .find(|m| m.turn_id > 0 && !m.text.trim().is_empty())
        .map(|m| {
            let t = m.text.trim();
            if t.chars().count() > 140 {
                let mut s2: String = t.chars().take(139).collect();
                s2.push('…');
                s2
            } else {
                t.to_string()
            }
        });

    let top_bar = row()
        .w_full()
        .h(56.0)
        .px(18.0)
        .center_y()
        .gap(10.0)
        .child(
            row()
                .h(34.0)
                .px(12.0)
                .gap(7.0)
                .radius(17.0)
                .fill(surface())
                .border(1.0, divider())
                .center_y()
                .child(el().w(7.0).h(7.0).radius(3.5).fill(if s.live_running {
                    if speaking { accent() } else { mint() }
                } else {
                    muted()
                }))
                .child(lbl_b("Live", 12.5, white())),
        )
        .child(
            row()
                .key("live-dock-model")
                .role("button")
                .h(34.0)
                .px(12.0)
                .gap(6.0)
                .radius(17.0)
                .fill(surface())
                .border(1.0, divider())
                .center_y()
                .child(lbl_b(model_lbl, 12.2, text_col()))
                .child(icon(&IC_CHEVRON_DOWN, 13.0).color(muted()))
                .on_press(move |st: &mut DesktopState| {
                    st.overlays.live_menu_open = false;
                    st.overlays.select = Some(SelectRequest {
                        id: "live-model".into(),
                        title: "Live Model".into(),
                        selected: cur_model.clone(),
                        options: model_opts.clone(),
                        search: rune::TextEdit::new(""),
                    });
                }),
        )
        .child(el().grow(1.0).min_w(0.0))
        .child(if s.live_camera_on {
            row()
                .key("live-cam-badge")
                .role("button")
                .h(32.0)
                .px(11.0)
                .gap(6.0)
                .radius(16.0)
                .fill(mint().alpha(0.14))
                .border(1.0, mint().alpha(0.42))
                .center_y()
                .child(icon(&IC_CAMERA, 14.0).color(mint()))
                .child(lbl_b("Cam ON", 11.4, mint()))
                .on_press(|st: &mut DesktopState| {
                    set_live_camera(st, false);
                })
        } else {
            el()
        });

    let center = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(14.0)
        .px(24.0)
        .child(render_live_aura(s, energy))
        .child(render_live_wave(&s.mic_levels, s.live_running, speaking, s.now))
        .child(status_el)
        .child(if let Some(txt) = caption {
            el().max_w(520.0).pt(4.0).center().child(lbl(txt, 13.0, muted()))
        } else {
            el().h(20.0)
        });

    let controls = row()
        .w_full()
        .px(24.0)
        .pb(24.0)
        .pt(12.0)
        .center_y()
        .gap(14.0)
        .child(
            el().key("live-dock-plus")
                .role("button")
                .w(46.0)
                .h(46.0)
                .radius(23.0)
                .fill(if s.overlays.live_menu_open { surface_alt() } else { surface() })
                .border(1.0, if s.overlays.live_menu_open { white().alpha(0.35) } else { divider() })
                .center()
                .child(icon(&IC_PLUS, 20.0).color(white()))
                .on_press(|st: &mut DesktopState| {
                    st.overlays.live_menu_open = !st.overlays.live_menu_open;
                }),
        )
        .child(
            el().key("live-dock-cam-btn")
                .role("button")
                .w(46.0)
                .h(46.0)
                .radius(23.0)
                .fill(if s.live_camera_on { mint().alpha(0.18) } else { surface() })
                .border(1.0, if s.live_camera_on { mint().alpha(0.55) } else { divider() })
                .center()
                .child(icon(&IC_CAMERA, 19.0).color(if s.live_camera_on { mint() } else { text_col() }))
                .on_press(|st: &mut DesktopState| {
                    st.overlays.live_menu_open = false;
                    if !st.live_running {
                        st.show_toast("Start Live session first");
                        return;
                    }
                    let next = !st.live_camera_on;
                    set_live_camera(st, next);
                }),
        )
        .child(el().grow(1.0).min_w(0.0))
        .child(
            el().key("live-dock-mic")
                .role("button")
                .w(64.0)
                .h(64.0)
                .radius(32.0)
                .fill(if s.live_running {
                    if speaking { accent().alpha(0.22) } else { mint().alpha(0.18) }
                } else {
                    surface()
                })
                .border(
                    1.6,
                    if s.live_running {
                        (if speaking { accent() } else { mint() }).alpha(0.65 + energy * 0.35)
                    } else {
                        divider()
                    },
                )
                .center()
                .child(icon(&IC_MIC, 24.0).color(if s.live_running { white() } else { muted() }))
                .on_press(|st: &mut DesktopState| {
                    st.overlays.live_menu_open = false;
                    if st.live_running {
                        st.voice_state = "IDLE".into();
                        st.send_rpc(RpcCmd::LiveStop);
                        play_cue(st, "done");
                    } else {
                        #[cfg(target_os = "android")]
                        let _ = crate::android_jni::dispatch_android_cmd("request_permissions", r#"{"only":"mic"}"#);
                        st.voice_state = "CONNECTING".into();
                        play_cue(st, "listen");
                        st.send_rpc(RpcCmd::LiveStart);
                    }
                }),
        )
        .child(el().grow(1.0).min_w(0.0))
        .child(
            el().key("live-dock-speaker")
                .role("button")
                .w(46.0)
                .h(46.0)
                .radius(23.0)
                .fill(if s.prefs.ambient_sounds { surface() } else { surface_alt() })
                .border(1.0, divider())
                .center()
                .child(icon(
                    if s.prefs.ambient_sounds { &IC_VOLUME } else { &IC_VOLUME_OFF },
                    19.0,
                ).color(if s.prefs.ambient_sounds { text_col() } else { muted() }))
                .on_press(|st: &mut DesktopState| {
                    st.prefs.ambient_sounds = !st.prefs.ambient_sounds;
                    st.prefs.save();
                }),
        )
        .child(
            el().key("live-dock-close")
                .role("button")
                .w(46.0)
                .h(46.0)
                .radius(23.0)
                .fill(white())
                .center()
                .child(icon(&IC_CLOSE, 20.0).color(ink()))
                .on_press(close_live_mode),
        );

    let mut page = el()
        .key("live-page")
        .w_full()
        .h_full()
        .fill(bg())
        .child(
            col()
                .w_full()
                .h_full()
                .fill(bg())
                .child(top_bar)
                .child(center)
                .child(controls),
        );

    if s.overlays.live_menu_open {
        page = page.child(
            el().key("live-menu-backdrop")
                .role("button")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .on_press(|st: &mut DesktopState| st.overlays.live_menu_open = false),
        );
        page = page.child(
            el().pin(Some(24.0), None, None, Some(82.0))
                .child(render_plus_menu(s)),
        );
    }

    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_energy_smooths_and_clamps_levels() {
        assert_eq!(live_energy(&[]), 0.0);
        assert_eq!(live_energy(&[0.0, 0.0, 0.0]), 0.0);
        let e = live_energy(&[0.1, 0.2, 0.8]);
        assert!(e > 0.4 && e < 0.85, "unexpected energy {e}");
        assert_eq!(live_energy(&[2.0, 3.0]), 1.0);
    }
}
