//! Reusable OpenCode-inspired Select / Dropdown control:
//! compact trigger with chevron-down + adaptive bottom sheet (Compact) or floating modal (Desktop).

use rune::{Color, El, ScrollSpec, col, el, icon, row, text_input};

use crate::icons::{IC_CHECK, IC_CHEVRON_DOWN, IC_CLOSE, IC_SEARCH};
use crate::models::SettingsSubTab;
use crate::platform_ui::{UiContext, WindowSizeClass};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{accent, divider, lbl, lbl_b, muted, search_bg, surface, surface_alt, text_col, white};
use crate::ui_overlays::{SelectOption, SelectRequest};

/// Compact bordered trigger button showing the active value and a chevron-down icon.
pub fn select_trigger(
    key: impl Into<String>,
    title: impl Into<String>,
    selected: impl Into<String>,
    display: impl Into<String>,
    options: Vec<SelectOption>,
    full_width: bool,
    min_h: f32,
) -> El {
    let k = key.into();
    let t = title.into();
    let sel = selected.into();
    let disp = display.into();
    let id = k.clone();
    let mut btn = row()
        .key(k)
        .role("button")
        .h(min_h.max(34.0))
        .px(12.0)
        .gap(8.0)
        .radius(9.0)
        .fill(surface_alt())
        .border(1.0, divider())
        .center_y()
        .child(lbl_b(disp, 12.6, text_col()).grow(if full_width { 1.0 } else { 0.0 }))
        .child(icon(&IC_CHEVRON_DOWN, 14.0).color(muted()))
        .on_press(move |st: &mut DesktopState| {
            st.overlays.select = Some(SelectRequest {
                id: id.clone(),
                title: t.clone(),
                selected: sel.clone(),
                options: options.clone(),
                search: rune::TextEdit::new(""),
            });
        });
    if full_width {
        btn = btn.w_full();
    } else {
        btn = btn.min_w(148.0);
    }
    btn
}

fn apply_select_value(st: &mut DesktopState, id: &str, val: &str) {
    match id {
        "voice-stt" => {
            if st.prefs.stt_provider != val {
                st.prefs.stt_provider = val.into();
                st.prefs.stt_model.clear();
                st.prefs.save();
                st.send_rpc(RpcCmd::GetCatalog);
            }
        }
        "voice-stt-model" => {
            st.prefs.stt_model = val.into();
            st.prefs.save();
        }
        "voice-tts" => {
            if st.prefs.tts_provider != val {
                st.prefs.tts_provider = val.into();
                st.prefs.tts_model.clear();
                st.prefs.tts_voice.clear();
                st.prefs.save();
                st.send_rpc(RpcCmd::GetCatalog);
            }
        }
        "voice-tts-model" => {
            st.prefs.tts_model = val.into();
            st.prefs.save();
        }
        "voice-lang" => {
            st.prefs.voice_lang = val.into();
            st.prefs.save();
        }
        "voice-vad" => {
            st.prefs.vad_provider = val.into();
            st.prefs.save();
        }
        "live-model" => {
            if !st.live_config.is_object() {
                st.live_config = serde_json::json!({});
            }
            if let Some(agent_id) = val.strip_prefix("agent:") {
                if let Some(m) = st.live_config.as_object_mut() {
                    m.insert("provider".into(), serde_json::Value::String("agent".into()));
                    m.insert("agent".into(), serde_json::Value::String(agent_id.into()));
                }
            } else {
                if let Some(m) = st.live_config.as_object_mut() {
                    let prov = if val.starts_with("gemini-") || val.starts_with("models/gemini-") {
                        "gemini"
                    } else if val.starts_with("gpt-") {
                        "openai"
                    } else if val.contains(':') {
                        "ollama"
                    } else {
                        m.get("provider").and_then(serde_json::Value::as_str).unwrap_or("gemini")
                    };
                    m.insert("provider".into(), serde_json::Value::String(prov.into()));
                    m.insert("model".into(), serde_json::Value::String(val.into()));
                }
                st.live_edits.insert("model".into(), rune::TextEdit::new(val));
            }
            st.send_rpc(RpcCmd::SaveLiveConfig(st.live_config.clone()));
            if st.live_running {
                st.send_rpc(RpcCmd::LiveStop);
                st.send_rpc(RpcCmd::LiveStart);
            }
        }
        "safe-gate" => {
            st.send_rpc(RpcCmd::SaveAppConfig(serde_json::json!({ "gate": { "mode": val } })));
        }
        "safe-speed" => {
            st.send_rpc(RpcCmd::SaveAppConfig(serde_json::json!({ "execution": { "action_speed": val } })));
        }
        other if other.starts_with("ag-sel:") => {
            let field = other.trim_start_matches("ag-sel:");
            st.set_agent_field_value(field, serde_json::Value::String(val.into()));
        }
        "jump-settings" => {
            if let Some(tab) = match val {
                "appearance" => Some(SettingsSubTab::Appearance),
                "voice" => Some(SettingsSubTab::Voice),
                "live" => Some(SettingsSubTab::Live),
                "agents" => Some(SettingsSubTab::Agents),
                "device" => Some(SettingsSubTab::Device),
                "safety" => Some(SettingsSubTab::Safety),
                "setup" => Some(SettingsSubTab::Setup),
                "readiness" => Some(SettingsSubTab::Readiness),
                "about" => Some(SettingsSubTab::About),
                _ => None,
            } {
                st.settings_tab = tab;
            }
        }
        _ => {}
    }
}

pub fn render_select_overlay(s: &DesktopState, window_w: f32, ui_ctx: UiContext) -> El {
    let Some(req) = &s.overlays.select else {
        return el();
    };
    let compact = ui_ctx.size_class == WindowSizeClass::Compact;
    let q = req.search.text.trim().to_ascii_lowercase();
    let show_search = req.options.len() >= 5;
    let row_h = if compact { 52.0 } else { 40.0 };

    let mut list = col().w_full().gap(2.0).px(8.0).py(8.0);
    let mut matched = 0usize;
    for opt in &req.options {
        if !q.is_empty()
            && !opt.label.to_ascii_lowercase().contains(&q)
            && !opt.desc.to_ascii_lowercase().contains(&q)
            && !opt.value.to_ascii_lowercase().contains(&q)
        {
            continue;
        }
        matched += 1;
        let is_on = opt.value == req.selected;
        let req_id = req.id.clone();
        let val = opt.value.clone();
        let mut copy = col().grow(1.0).min_w(0.0).gap(1.0)
            .child(lbl_b(opt.label.clone(), if compact { 14.0 } else { 12.8 }, if is_on { white() } else { text_col() }));
        if !opt.desc.is_empty() {
            copy = copy.child(lbl(opt.desc.clone(), if compact { 11.8 } else { 11.0 }, muted()).wrap());
        }
        list = list.child(
            row()
                .key(format!("sel-opt-{}-{val}", req.id))
                .role("button")
                .w_full()
                .min_h(row_h)
                .px(12.0)
                .py(8.0)
                .gap(10.0)
                .radius(10.0)
                .fill(if is_on { surface_alt() } else { surface() })
                .center_y()
                .child(copy)
                .child(if is_on { icon(&IC_CHECK, 16.0).color(accent()) } else { el().w(16.0) })
                .on_press(move |st: &mut DesktopState| {
                    apply_select_value(st, &req_id, &val);
                    st.overlays.select = None;
                }),
        );
    }
    if matched == 0 {
        list = list.child(el().py(18.0).center().child(lbl("No matching options", 12.5, muted())));
    }

    let header = row()
        .w_full()
        .h(if compact { 52.0 } else { 44.0 })
        .px(14.0)
        .gap(8.0)
        .center_y()
        .child(lbl_b(req.title.clone(), if compact { 16.0 } else { 14.0 }, white()).grow(1.0))
        .child(
            el().key("sel-close")
                .role("button")
                .w(if compact { 36.0 } else { 28.0 })
                .h(if compact { 36.0 } else { 28.0 })
                .radius(8.0)
                .fill(surface_alt())
                .center()
                .child(icon(&IC_CLOSE, 14.0).color(muted()))
                .on_press(|st: &mut DesktopState| st.overlays.select = None),
        );

    let mut card = col().w_full().fill(surface()).border(1.0, divider());
    if compact {
        card = card
            .radius(18.0)
            .child(el().w_full().pt(8.0).center().child(el().w(36.0).h(4.0).radius(2.0).fill(divider())));
    } else {
        let cw = if window_w > 0.0 { (window_w - 32.0).clamp(280.0, 420.0) } else { 380.0 };
        card = card.w(cw).radius(14.0);
    }
    card = card.child(header).child(el().w_full().h(1.0).fill(divider()));
    if show_search {
        card = card.child(
            el().w_full().px(10.0).py(8.0).child(
                row().w_full().h(if compact { 42.0 } else { 34.0 }).px(10.0).gap(7.0).radius(8.0).fill(search_bg()).center_y()
                    .child(icon(&IC_SEARCH, 14.0).color(muted()))
                    .child(
                        text_input(&req.search, rune::tok::type_::BODY)
                            .key("sel-search")
                            .single_line()
                            .py(5.0)
                            .label("Filter options")
                            .placeholder("Filter…", muted())
                            .color(text_col())
                            .grow(1.0)
                            .on_edit(|st: &mut DesktopState| {
                                st.overlays.select.as_mut().map(|r| &mut r.search).expect("select open")
                            }),
                    ),
            ),
        );
    }
    card = card.child(
        col()
            .key("sel-list-scroll")
            .w_full()
            .max_h(if compact { 380.0 } else { 320.0 })
            .scroll(ScrollSpec { stick_bottom: false })
            .child(list),
    );

    if compact {
        col()
            .key("sel-backdrop")
            .w_full()
            .h_full()
            .fill(Color::BLACK.alpha(0.5))
            .child(el().grow(1.0).w_full().on_press(|st: &mut DesktopState| st.overlays.select = None))
            .child(el().w_full().px(8.0).pb(8.0).child(card))
    } else {
        el().key("sel-backdrop")
            .w_full()
            .h_full()
            .fill(Color::BLACK.alpha(0.4))
            .center()
            .child(card)
            .on_press(|st: &mut DesktopState| st.overlays.select = None)
    }
}
