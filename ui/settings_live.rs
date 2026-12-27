//! Settings → Live Providers view: provider selection (`gemini` active, `openai` reserved),
//! `[live]` streaming/overlay configuration saved to `~/.config/vayu/config.toml`, and
//! `0600` API key management saved to `~/.config/vayu/env` (values are never echoed back).

use rune::{El, TextEdit, col, el, row};
use serde_json::{Value, json};

use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, bg, green, mint, muted, red, surface_alt, text_col, white, card, chip_row, hairline,
    input_box, lbl, lbl_b, pill_badge, primary_pill, secondary_pill,
    setting_section, status_dot, tab_chip, toggle_row,
};

const GEMINI_MODELS: &[&str] = &[
    "gemini-4-live",
    "gemini-3.8-live",
    "gemini-3.1-flash-live-preview",
    "gemini-3.5-transcribe-live",
];
const THINKING_LEVELS: &[&str] = &["minimal", "low", "medium", "high"];
const API_KEYS: &[(&str, &str, &str)] = &[
    ("GEMINI_API_KEY", "Gemini Live (primary)", "Used by models/gemini-4-live & fallbacks"),
    ("VAYU_LIVE_API_KEY", "Live API key override", "Optional override taking priority over GEMINI_API_KEY"),
    ("OPENAI_API_KEY", "OpenAI Realtime (reserved)", "Saved for future OpenAI Realtime adapter"),
    ("SARVAM_API_KEY", "Sarvam Voice (STT/TTS)", "Used when Sarvam is selected in Voice & Audio"),
];

fn live_str(s: &DesktopState, key: &str, default: &str) -> String {
    s.live_config.get(key).and_then(Value::as_str).unwrap_or(default).to_string()
}

fn live_bool(s: &DesktopState, key: &str, default: bool) -> bool {
    s.live_config.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn set_live(st: &mut DesktopState, key: &str, val: Value) {
    if !st.live_config.is_object() {
        st.live_config = json!({});
    }
    if let Some(m) = st.live_config.as_object_mut() {
        m.insert(key.to_string(), val);
    }
}

fn live_input(s: &DesktopState, key: &str, label: &str, placeholder: &str) -> El {
    let k = key.to_string();
    let k2 = key.to_string();
    let field = if let Some(ed) = s.live_edits.get(key) {
        input_box(ed, format!("lv-in-{key}"), label, placeholder)
            .on_edit(move |st: &mut DesktopState| {
                st.live_edits.entry(k.clone()).or_insert_with(|| TextEdit::new(""))
            })
    } else {
        let tmp = TextEdit::new("");
        input_box(&tmp, format!("lv-in-{k2}"), label, placeholder)
            .on_edit(move |st: &mut DesktopState| {
                st.live_edits.entry(k.clone()).or_insert_with(|| TextEdit::new(""))
            })
    };
    col().w_full().gap(4.0).child(lbl(label.to_string(), 11.5, muted())).child(field)
}

fn key_badge(status: &str) -> El {
    match status {
        "env" => pill_badge("Env", green(), bg()),
        "env_file" => pill_badge("Saved 0600", mint(), bg()),
        _ => pill_badge("Not set", muted(), surface_alt()),
    }
}

fn save_live_config(st: &mut DesktopState) {
    let mut cfg = if st.live_config.is_object() {
        st.live_config.clone()
    } else {
        json!({})
    };
    if let Some(m) = cfg.as_object_mut() {
        if let Some(ed) = st.live_edits.get("model") {
            let v = ed.text.trim();
            if !v.is_empty() {
                m.insert("model".into(), json!(v));
            }
        }
        for (k, min, max) in [
            ("max_frame_edge", 256u64, 4096u64),
            ("jpeg_quality", 30, 100),
            ("default_ttl_ms", 0, 600_000),
            ("post_action_delay_ms", 0, 5000),
        ] {
            if let Some(ed) = st.live_edits.get(k)
                && let Ok(n) = ed.text.trim().parse::<u64>()
            {
                m.insert(k.into(), json!(n.clamp(min, max)));
            }
        }
    }
    st.live_config = cfg.clone();
    st.send_rpc(RpcCmd::SaveLiveConfig(cfg));
    st.show_toast("Saving live provider configuration…");
}

pub fn render_live(s: &DesktopState) -> El {
    let provider = live_str(s, "provider", "gemini");
    let model = live_str(s, "model", "gemini-4-live");
    let thinking = live_str(s, "thinking_level", "minimal");
    let duplex = live_str(s, "duplex_mode", "half_duplex");
    let enabled = live_bool(s, "enabled", false);
    let proactive = live_bool(s, "proactive_video", false);
    let coord_grid = live_bool(s, "coordinate_grid", true);

    // 1. Live Session Status card
    let status_card = card().child(
        row().w_full().center_y().gap(10.0)
            .child(status_dot(if s.live_running { green() } else { muted() }, 9.0))
            .child(
                col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(
                        row().center_y().gap(6.0)
                            .child(lbl_b(
                                if s.live_running { "Live Session Running" } else { "Live Session Idle" },
                                14.2,
                                white(),
                            ))
                            .child(if s.live_feature_ws {
                                pill_badge("live-ws", green(), bg())
                            } else {
                                pill_badge("no live-ws", red(), bg())
                            }),
                    )
                    .child(lbl(format!("{provider} · {model} · thinking={thinking}"), 11.4, muted())),
            )
            .child(secondary_pill("lv-refresh", "Refresh", text_col()).on_press(|st: &mut DesktopState| {
                st.send_rpc(RpcCmd::GetLiveConfig);
            }))
            .child(if s.live_running {
                secondary_pill("lv-stop", "Stop", red()).on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::LiveStop);
                })
            } else {
                primary_pill("lv-start", "Start").on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::LiveStart);
                })
            }),
    );

    // 2. Provider Selection card
    let mut prov_row = chip_row();
    for (id, label) in [("gemini", "Gemini Live (active)"), ("openai", "OpenAI Realtime (reserved)")] {
        let v = id.to_string();
        prov_row = prov_row.child(tab_chip(format!("lv-prov-{id}"), label, provider == id).on_press(
            move |st: &mut DesktopState| set_live(st, "provider", Value::String(v.clone())),
        ));
    }
    let provider_card = card()
        .child(prov_row)
        .child(lbl(
            if provider == "openai" {
                "OpenAI Realtime adapter is reserved behind RealtimeSession; Gemini Live is active today."
            } else {
                "Verified on models/gemini-4-live via rustls WebSocket (GoAway auto-resume + minimal thinking)."
            },
            11.2,
            muted(),
        ));

    // 3. Model & Streaming Config card
    let mut model_chips = chip_row();
    for &m in GEMINI_MODELS {
        let val = m.to_string();
        model_chips = model_chips.child(tab_chip(format!("lv-mod-{m}"), m, model == m).on_press(
            move |st: &mut DesktopState| {
                set_live(st, "model", Value::String(val.clone()));
                st.live_edits.insert("model".into(), TextEdit::new(&val));
            },
        ));
    }
    let mut think_chips = chip_row();
    for &tl in THINKING_LEVELS {
        let val = tl.to_string();
        think_chips = think_chips.child(tab_chip(format!("lv-th-{tl}"), tl, thinking == tl).on_press(
            move |st: &mut DesktopState| set_live(st, "thinking_level", Value::String(val.clone())),
        ));
    }

    let mut duplex_chips = chip_row();
    for (id, label) in [("half_duplex", "Half-duplex (safe default)"), ("full_duplex", "Full-duplex (headphones/AEC)")] {
        let val = id.to_string();
        duplex_chips = duplex_chips.child(tab_chip(format!("lv-dup-{id}"), label, duplex == id).on_press(
            move |st: &mut DesktopState| set_live(st, "duplex_mode", Value::String(val.clone())),
        ));
    }

    let config_card = card()
        .child(
            toggle_row(
                "lv-enabled",
                "Enable Live Reflex mode",
                "Opt-in alongside offline sherpa-onnx / ollama / sarvam voice engines",
                enabled,
                false,
            )
            .on_press(|st: &mut DesktopState| {
                let next = !live_bool(st, "enabled", false);
                set_live(st, "enabled", Value::Bool(next));
            }),
        )
        .child(hairline())
        .child(col().w_full().gap(6.0).child(lbl("Model presets", 11.5, muted())).child(model_chips))
        .child(live_input(s, "model", "Active model ID", "gemini-4-live"))
        .child(col().w_full().gap(6.0).child(lbl("Thinking level", 11.5, muted())).child(think_chips))
        .child(col().w_full().gap(6.0).child(lbl("Audio duplex mode", 11.5, muted())).child(duplex_chips))
        .child(hairline())
        .child(
            toggle_row(
                "lv-proactive",
                "Proactive video (watch mode)",
                "Off = speech-gated frames only (lowest cost). On = idle dirty-gated 1 FPS",
                proactive,
                false,
            )
            .on_press(|st: &mut DesktopState| {
                let next = !live_bool(st, "proactive_video", false);
                set_live(st, "proactive_video", Value::Bool(next));
            }),
        )
        .child(
            toggle_row(
                "lv-coord-grid",
                "Coordinate grid overlay (0–1000)",
                "Burn border ruler & post-click crosshair onto every live frame and zoom patch",
                coord_grid,
                false,
            )
            .on_press(|st: &mut DesktopState| {
                let next = !live_bool(st, "coordinate_grid", true);
                set_live(st, "coordinate_grid", Value::Bool(next));
            }),
        )
        .child(
            row().w_full().gap(10.0)
                .child(el().grow(1.0).min_w(0.0).child(live_input(s, "max_frame_edge", "Max frame edge (px)", "1024")))
                .child(el().grow(1.0).min_w(0.0).child(live_input(s, "jpeg_quality", "JPEG quality (30–100)", "75"))),
        )
        .child(
            row().w_full().gap(10.0)
                .child(el().grow(1.0).min_w(0.0).child(live_input(s, "default_ttl_ms", "Overlay TTL ms (0 = persist)", "5000")))
                .child(el().grow(1.0).min_w(0.0).child(live_input(s, "post_action_delay_ms", "Post-action frame delay (ms)", "200"))),
        )
        .child(
            row().w_full().pt(4.0)
                .child(primary_pill("lv-save-cfg", "Save Configuration").on_press(save_live_config)),
        );

    // 4. API Key Setup card (`0600` ~/.config/vayu/env, never written to config.toml)
    let mut keys_card = card().child(lbl(
        "Keys save to ~/.config/vayu/env (mode 0600) — never config.toml, logs, or RPC responses.",
        11.2,
        muted(),
    ));
    for (idx, &(name, title, desc)) in API_KEYS.iter().enumerate() {
        if idx > 0 {
            keys_card = keys_card.child(hairline());
        }
        let status = s.live_keys.get(name).and_then(Value::as_str).unwrap_or("unset");
        let n_edit = name.to_string();
        let n_save = name.to_string();
        let n_clear = name.to_string();
        let tmp = TextEdit::new("").secure();
        let ed_ref = s.live_key_in.get(name).unwrap_or(&tmp);
        let input = input_box(ed_ref, format!("lv-key-{name}"), title, "Paste API key…")
            .grow(1.0)
            .on_edit(move |st: &mut DesktopState| {
                st.live_key_in.entry(n_edit.clone()).or_insert_with(|| TextEdit::new("").secure())
            });
        keys_card = keys_card.child(
            col().w_full().gap(6.0).py(2.0)
                .child(
                    row().w_full().center_y().gap(8.0)
                        .child(
                            col().grow(1.0).min_w(0.0).gap(1.0)
                                .child(lbl_b(format!("{title} ({name})"), 12.6, white()))
                                .child(lbl(desc, 11.0, muted())),
                        )
                        .child(key_badge(status)),
                )
                .child(
                    row().w_full().center_y().gap(8.0)
                        .child(input)
                        .child(secondary_pill(format!("lv-ksave-{name}"), "Save", accent()).on_press(
                            move |st: &mut DesktopState| {
                                let val = st.live_key_in.get(&n_save).map(|e| e.text.trim().to_string()).unwrap_or_default();
                                if val.is_empty() {
                                    st.show_toast(format!("Paste a value for {n_save} first"));
                                    return;
                                }
                                st.send_rpc(RpcCmd::SetApiKey { name: n_save.clone(), value: val });
                                st.live_key_in.insert(n_save.clone(), TextEdit::new("").secure());
                            },
                        ))
                        .child(secondary_pill(format!("lv-kclr-{name}"), "Clear", muted()).on_press(
                            move |st: &mut DesktopState| {
                                st.send_rpc(RpcCmd::SetApiKey { name: n_clear.clone(), value: String::new() });
                                st.live_key_in.insert(n_clear.clone(), TextEdit::new("").secure());
                            },
                        )),
                ),
        );
    }

    col().w_full().gap(12.0)
        .child(status_card)
        .child(setting_section("Provider"))
        .child(provider_card)
        .child(setting_section("Model & Streaming"))
        .child(config_card)
        .child(setting_section("API Keys"))
        .child(keys_card)
}
