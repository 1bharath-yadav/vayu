//! Minimal floating Live voice dock anchored at the bottom of the Chat space.
//! Matches a calm dark-slate radial glow rising from the bottom with:
//! - Centered floating Mic/Live button
//! - Left: `+` (Live settings) + model selector pill (`gemini-4-live ↕`)
//! - Right: Speaker mute toggle + solid white `×` close button.

use rune::{Color, El, col, el, icon, row};
use serde_json::Value;

use crate::icons::{
    IC_CHEVRON_DOWN, IC_CLOSE, IC_MIC, IC_PLUS, IC_VOLUME, IC_VOLUME_OFF,
};
use crate::models::{ActiveTab, SettingsSubTab};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{accent, border, ink, lbl, lbl_b, muted, surface_alt, text_col, white};
use crate::ui_overlays::{SelectOption, SelectRequest};

pub const LIVE_MODEL_PRESETS: &[(&str, &str, &str)] = &[
    ("gemini-4-live", "4-live", "Gemini 4 Live · GoAway auto-resume"),
    ("gemini-3.8-live", "3.8-live", "Gemini 3.8 Live · low latency"),
    ("gemini-3.1-flash-live-preview", "3.1-flash", "Gemini 3.1 Flash Live Preview"),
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

fn live_model_options(s: &DesktopState) -> (String, Vec<SelectOption>) {
    let cur = s.live_config.get("model").and_then(Value::as_str).unwrap_or("gemini-4-live").trim().to_string();
    let mut opts: Vec<SelectOption> = LIVE_MODEL_PRESETS
        .iter()
        .map(|&(id, short, desc)| SelectOption::new(id, short, desc))
        .collect();
    if !cur.is_empty() && !opts.iter().any(|o| o.value == cur) {
        opts.insert(0, SelectOption::new(cur.clone(), short_live_model(&cur), "Configured Live model"));
    }
    (cur, opts)
}

fn close_live_dock(st: &mut DesktopState) {
    st.overlays.call_mode_open = false;
    if st.live_running {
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

pub fn render_call_mode(s: &DesktopState) -> El {
    if !s.overlays.call_mode_open {
        return el();
    }
    let level = s.mic_levels.last().copied().unwrap_or(0.0).clamp(0.0, 1.0);
    let (cur_model, model_opts) = live_model_options(s);
    let model_lbl = short_live_model(&cur_model);
    let glow = Color { r: 0.24, g: 0.36, b: 0.48, a: if s.live_running { 0.72 } else { 0.56 } };
    let dock_bg = Color { r: 0.16, g: 0.18, b: 0.20, a: 0.90 };
    let mic_bg = if s.live_running {
        Color { r: 0.22, g: 0.28, b: 0.34, a: 0.94 }
    } else {
        Color { r: 0.18, g: 0.20, b: 0.22, a: 0.92 }
    };
    let mic_ring = if s.live_running { accent().alpha(0.55 + level * 0.40) } else { border() };

    let status_hint = if !s.live_feature_ws {
        Some("Live WS unavailable on daemon — rebuild/restart with --features live-ws".to_string())
    } else if s.live_running {
        Some(format!("Live · {model_lbl}"))
    } else if !s.voice_status.is_empty() {
        Some(s.voice_status.clone())
    } else {
        None
    };

    let controls = row()
        .w_full()
        .px(18.0)
        .pb(18.0)
        .pt(8.0)
        .center_y()
        .gap(10.0)
        .child(
            el().key("live-dock-plus")
                .role("button")
                .w(42.0)
                .h(42.0)
                .radius(21.0)
                .fill(dock_bg)
                .border(1.0, border())
                .center()
                .child(icon(&IC_PLUS, 19.0).color(text_col()))
                .on_press(|st: &mut DesktopState| {
                    st.overlays.call_mode_open = false;
                    st.active_tab = ActiveTab::Settings;
                    st.settings_tab = SettingsSubTab::Live;
                    st.send_rpc(RpcCmd::GetLiveConfig);
                }),
        )
        .child(
            row().key("live-dock-model")
                .role("button")
                .h(42.0)
                .px(14.0)
                .gap(7.0)
                .radius(21.0)
                .fill(dock_bg)
                .border(1.0, border())
                .center_y()
                .child(lbl_b(model_lbl, 13.0, white()))
                .child(icon(&IC_CHEVRON_DOWN, 14.0).color(muted()))
                .on_press(move |st: &mut DesktopState| {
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
        .child(
            el().key("live-dock-speaker")
                .role("button")
                .w(42.0)
                .h(42.0)
                .radius(21.0)
                .fill(if s.prefs.ambient_sounds { dock_bg } else { surface_alt() })
                .border(1.0, border())
                .center()
                .child(icon(
                    if s.prefs.ambient_sounds { &IC_VOLUME } else { &IC_VOLUME_OFF },
                    18.5,
                ).color(if s.prefs.ambient_sounds { text_col() } else { muted() }))
                .on_press(|st: &mut DesktopState| {
                    st.prefs.ambient_sounds = !st.prefs.ambient_sounds;
                    st.prefs.save();
                }),
        )
        .child(
            el().key("live-dock-close")
                .role("button")
                .w(42.0)
                .h(42.0)
                .radius(21.0)
                .fill(white())
                .center()
                .child(icon(&IC_CLOSE, 19.0).color(ink()))
                .on_press(close_live_dock),
        );

    let mut dock = col()
        .key("live-dock")
        .w_full()
        .pt(56.0)
        .radial_gradient([0.5, 0.92], 320.0, [(0.0, glow), (0.58, glow.alpha(0.24)), (1.0, Color::TRANSPARENT)])
        .center()
        .gap(14.0);

    if let Some(hint) = status_hint {
        dock = dock.child(
            el().px(12.0).py(4.0).radius(999.0).fill(dock_bg)
                .child(lbl(hint, 11.4, if s.live_running { white() } else { muted() })),
        );
    }

    dock.child(
        el().key("live-dock-mic")
            .role("button")
            .w(58.0)
            .h(58.0)
            .radius(29.0)
            .fill(mic_bg)
            .border(1.5, mic_ring)
            .center()
            .child(icon(&IC_MIC, 22.0).color(if s.live_running { white() } else { text_col() }))
            .on_press(|st: &mut DesktopState| {
                if st.live_running {
                    st.send_rpc(RpcCmd::LiveStop);
                    play_cue(st, "done");
                } else {
                    play_cue(st, "listen");
                    st.send_rpc(RpcCmd::LiveStart);
                }
            }),
    )
    .child(controls)
}
