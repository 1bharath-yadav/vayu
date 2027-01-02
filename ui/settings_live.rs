//! Settings → Live Providers & dedicated API Keys view using flat hairline rows,
//! sliding capsule switches, and right-aligned segmented controls.

use rune::{El, TextEdit, col, el, row};
use serde_json::{Value, json};

use crate::components::{
    confirm_pill, group_heading, page_header, segmented_groove, segmented_item, settings_group,
    settings_row, settings_switch_row, status_badge, tone_ok,
};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, green, input_box, mint, muted, secondary_pill, surface_alt,
    text_col,
};

const GEMINI_MODELS: &[&str] = &[
    "gemini-4-live",
    "gemini-3.8-live",
    "gemini-3.1-flash-live-preview",
];
const OLLAMA_MODELS: &[&str] = &[
    "qwen3-vl:4b-instruct",
    "lfm3-omni:latest",
    "gemma4:e2b",
];
const OPENAI_MODELS: &[&str] = &[
    "gpt-realtime-2.1",
    "gpt-realtime-2.1-mini",
    "gpt-realtime-1.5",
];
const THINKING_LEVELS: &[&str] = &["minimal", "low", "medium", "high"];
const LIVE_AGENTS: &[&str] = &["codex", "claude", "opencode", "omp", "agy"];
const AGENT_EFFORTS: &[(&str, &str)] = &[
    ("", "inherit"),
    ("minimal", "minimal"),
    ("low", "low"),
    ("medium", "medium"),
    ("high", "high"),
];
// gpt-6-luna rejects `--effort minimal` (HTTP 400); offer its supported low-latency value instead.
const CODEX_AGENT_EFFORTS: &[(&str, &str)] = &[
    ("", "inherit"),
    ("none", "none"),
    ("low", "low"),
    ("medium", "medium"),
    ("high", "high"),
];
const API_KEYS: &[(&str, &str, &str)] = &[
    ("GEMINI_API_KEY", "Gemini Live (primary)", "Used by models/gemini-4-live & fallbacks"),
    ("VAYU_LIVE_API_KEY", "Live API key override", "Optional override taking priority over GEMINI_API_KEY"),
    ("OPENAI_API_KEY", "OpenAI Realtime", "Used by gpt-realtime-2.1 & gpt-realtime-2.1-mini"),
    ("SARVAM_API_KEY", "Sarvam Voice (STT/TTS)", "Used when Sarvam is selected in Voice"),
];
const BASE_URLS: &[(&str, &str, &str, &str)] = &[
    ("GEMINI_BASE_URL", "Gemini Live base URL", "Optional wss:// proxy or custom Bidi endpoint", "wss://generativelanguage.googleapis.com"),
    ("OPENAI_BASE_URL", "OpenAI Realtime base URL", "Optional wss:// endpoint override", "wss://api.openai.com/v1/realtime"),
    ("OLLAMA_HOST", "Ollama base URL", "Local or LAN Ollama server URL", "http://127.0.0.1:11434"),
    ("SARVAM_BASE_URL", "Sarvam base URL", "Optional https:// endpoint override", "https://api.sarvam.ai"),
];

fn live_str(s: &DesktopState, key: &str, default: &str) -> String {
    s.live_config.get(key).and_then(Value::as_str).unwrap_or(default).to_string()
}

fn live_bool(s: &DesktopState, key: &str, default: bool) -> bool {
    s.live_config.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn set_live(st: &mut DesktopState, key: &str, val: Value) {
    st.live_edits_dirty = true;
    if !st.live_config.is_object() {
        st.live_config = json!({});
    }
    if let Some(m) = st.live_config.as_object_mut() {
        m.insert(key.to_string(), val);
    }
    if key == "model"
        && let Some(s) = st.live_config.get("model").and_then(Value::as_str)
    {
        st.live_edits.insert("model".into(), TextEdit::new(s));
    }
}

fn agent_prof_field<'a>(s: &'a DesktopState, agent: &str, field: &str) -> Option<&'a Value> {
    s.live_config
        .get("agent_profiles")
        .and_then(Value::as_object)
        .and_then(|m| m.get(agent))
        .and_then(Value::as_object)
        .and_then(|o| o.get(field))
}

fn set_agent_prof(st: &mut DesktopState, agent: &str, field: &str, val: Value) {
    st.live_edits_dirty = true;
    if !st.live_config.is_object() {
        st.live_config = json!({});
    }
    let root = st.live_config.as_object_mut().expect("object");
    let profiles = root
        .entry("agent_profiles".to_string())
        .or_insert_with(|| json!({}));
    if !profiles.is_object() {
        *profiles = json!({});
    }
    let pmap = profiles.as_object_mut().expect("profiles object");
    let entry = pmap
        .entry(agent.to_string())
        .or_insert_with(|| json!({ "model": "", "effort": "", "fast": false, "extra_args": [] }));
    if !entry.is_object() {
        *entry = json!({ "model": "", "effort": "", "fast": false, "extra_args": [] });
    }
    if let Some(o) = entry.as_object_mut() {
        o.insert(field.to_string(), val);
    }
}

fn key_badge(status: &str) -> El {
    match status {
        "env" => status_badge("Env", green(), tone_ok()),
        "env_file" => status_badge("Saved 0600", mint(), tone_ok()),
        _ => status_badge("Not set", muted(), surface_alt()),
    }
}

pub(crate) fn save_live_config_now(st: &mut DesktopState) {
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
        let profiles = m
            .entry("agent_profiles".to_string())
            .or_insert_with(|| json!({}));
        if !profiles.is_object() {
            *profiles = json!({});
        }
        if let Some(pmap) = profiles.as_object_mut() {
            for &ag in LIVE_AGENTS {
                let model_ed = st.live_edits.get(&format!("agent_model_{ag}")).map(|e| e.text.trim().to_string());
                let extra_ed = st.live_edits.get(&format!("agent_extra_{ag}")).map(|e| {
                    split_quoted_args(&e.text)
                });
                if model_ed.is_some() || extra_ed.is_some() {
                    let entry = pmap
                        .entry(ag.to_string())
                        .or_insert_with(|| json!({ "model": "", "effort": "", "fast": false, "extra_args": [] }));
                    if let Some(obj) = entry.as_object_mut() {
                        if let Some(mv) = model_ed {
                            obj.insert("model".into(), json!(mv));
                        }
                        if let Some(ev) = extra_ed {
                            obj.insert("extra_args".into(), json!(ev));
                        }
                    }
                }
            }
        }
    }
    st.live_config = cfg.clone();
    st.send_rpc(RpcCmd::SaveLiveConfig(cfg));
}

fn split_quoted_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if matches!(ch, '\'' | '"') => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            None => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn compact_num_input(s: &DesktopState, key: &str, label: &str, placeholder: &str, width: f32) -> El {
    let k = key.to_string();
    let field = if let Some(ed) = s.live_edits.get(key) {
        input_box(ed, format!("lv-in-{key}"), label, placeholder).on_edit(move |st: &mut DesktopState| {
            st.live_edits_dirty = true;
            st.schedule_autosave("live");
            st.live_edits.entry(k.clone()).or_insert_with(|| TextEdit::new(""))
        })
    } else {
        let tmp = TextEdit::new("");
        input_box(&tmp, format!("lv-in-{key}"), label, placeholder).on_edit(move |st: &mut DesktopState| {
            st.live_edits_dirty = true;
            st.schedule_autosave("live");
            st.live_edits.entry(k.clone()).or_insert_with(|| TextEdit::new(""))
        })
    };
    el().w(width).child(field)
}

pub fn render_api_keys_pane(s: &DesktopState) -> El {
    let mut rows = Vec::new();
    for &(name, title, desc) in API_KEYS {
        let status = s.live_keys.get(name).and_then(Value::as_str).unwrap_or("unset");
        let armed = s.confirm_state.is_armed(&format!("clr-key-{name}"), s.now);
        let n_edit = name.to_string();
        let n_save = name.to_string();
        let n_clear = name.to_string();
        let n_arm = format!("clr-key-{name}");
        let tmp = TextEdit::new("").secure();
        let ed_ref = s.live_key_in.get(name).unwrap_or(&tmp);
        let input = input_box(ed_ref, format!("lv-key-{name}"), title, "Paste key…")
            .on_edit(move |st: &mut DesktopState| {
                st.live_key_in.entry(n_edit.clone()).or_insert_with(|| TextEdit::new("").secure())
            });
        rows.push(
            col().w_full().py(12.0).gap(8.0)
                .child(
                    row().w_full().center_y().gap(10.0)
                        .child(
                            col().grow(1.0).min_w(0.0).gap(2.0)
                                .child(crate::theme::lbl_b(format!("{title} ({name})"), 13.2, text_col()))
                                .child(crate::theme::lbl(desc, 11.4, muted())),
                        )
                        .child(key_badge(status)),
                )
                .child(
                    row().w_full().center_y().gap(8.0)
                        .child(input.grow(1.0))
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
                        .child(confirm_pill(format!("lv-kclr-{name}"), "Clear", "Confirm?", armed).on_press(
                            move |st: &mut DesktopState, tx: &mut rune::Tx| {
                                if st.confirm_state.press(&n_arm, st.now, tx) {
                                    st.send_rpc(RpcCmd::SetApiKey { name: n_clear.clone(), value: String::new() });
                                    st.live_key_in.insert(n_clear.clone(), TextEdit::new("").secure());
                                }
                            },
                        )),
                ),
        );
    }

    let mut url_rows = Vec::new();
    for &(name, title, desc, placeholder) in BASE_URLS {
        let info = s.live_base_urls.get(name);
        let status = info.and_then(|v| v.get("status")).and_then(Value::as_str).unwrap_or("unset");
        let armed = s.confirm_state.is_armed(&format!("clr-url-{name}"), s.now);
        let n_edit = name.to_string();
        let n_save = name.to_string();
        let n_clear = name.to_string();
        let n_arm = format!("clr-url-{name}");
        let tmp = TextEdit::new("");
        let ed_ref = s.live_base_url_in.get(name).unwrap_or(&tmp);
        let input = input_box(ed_ref, format!("lv-url-{name}"), title, placeholder)
            .on_edit(move |st: &mut DesktopState| {
                st.live_base_url_in.entry(n_edit.clone()).or_insert_with(|| TextEdit::new(""))
            });
        url_rows.push(
            col().w_full().py(12.0).gap(8.0)
                .child(
                    row().w_full().center_y().gap(10.0)
                        .child(
                            col().grow(1.0).min_w(0.0).gap(2.0)
                                .child(crate::theme::lbl_b(format!("{title} ({name})"), 13.2, text_col()))
                                .child(crate::theme::lbl(desc, 11.4, muted())),
                        )
                        .child(key_badge(status)),
                )
                .child(
                    row().w_full().center_y().gap(8.0)
                        .child(input.grow(1.0))
                        .child(secondary_pill(format!("lv-usave-{name}"), "Save", accent()).on_press(
                            move |st: &mut DesktopState| {
                                let val = st.live_base_url_in.get(&n_save).map(|e| e.text.trim().to_string()).unwrap_or_default();
                                if val.is_empty() {
                                    st.show_toast(format!("Enter a URL for {n_save} or use Clear"));
                                    return;
                                }
                                st.send_rpc(RpcCmd::SetApiKey { name: n_save.clone(), value: val });
                            },
                        ))
                        .child(confirm_pill(format!("lv-uclr-{name}"), "Clear", "Confirm?", armed).on_press(
                            move |st: &mut DesktopState, tx: &mut rune::Tx| {
                                if st.confirm_state.press(&n_arm, st.now, tx) {
                                    st.send_rpc(RpcCmd::SetApiKey { name: n_clear.clone(), value: String::new() });
                                    st.live_base_url_in.insert(n_clear.clone(), TextEdit::new(""));
                                }
                            },
                        )),
                ),
        );
    }

    col()
        .w_full()
        .gap(18.0)
        .child(page_header(
            "Keys",
            None,
            vec![secondary_pill("keys-refresh", "Refresh", text_col()).on_press(|st: &mut DesktopState| {
                st.live_base_url_in.clear();
                st.send_rpc(RpcCmd::GetLiveConfig);
            })],
        ))
        .child(col().w_full().child(group_heading("Secrets")).child(settings_group(rows)))
        .child(col().w_full().child(group_heading("Base URLs (optional)")).child(settings_group(url_rows)))
}

pub fn render_live(s: &DesktopState) -> El {
    let provider = live_str(s, "provider", "gemini");
    let model = live_str(s, "model", "gemini-4-live");
    let thinking = live_str(s, "thinking_level", "minimal");
    let duplex = live_str(s, "duplex_mode", "half_duplex");
    let proactive = live_bool(s, "proactive_video", false);
    let coord_grid = live_bool(s, "coordinate_grid", true);

    let live_agent = live_str(s, "agent", "codex");
    let ag_effort = agent_prof_field(s, &live_agent, "effort")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let ag_fast = agent_prof_field(s, &live_agent, "fast")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let prov_seg = segmented_groove(
        [
            ("gemini", "Gemini Live"),
            ("ollama", "Ollama"),
            ("openai", "OpenAI"),
            ("agent", "Agent"),
        ]
            .into_iter()
            .map(|(id, label)| {
                let v = id.to_string();
                segmented_item(format!("lv-prov-{id}"), label, provider == id).on_press(move |st: &mut DesktopState| {
                    set_live(st, "provider", Value::String(v.clone()));
                    let cur_model = live_str(st, "model", "");
                    if v == "ollama" && !OLLAMA_MODELS.contains(&cur_model.as_str()) {
                        set_live(st, "model", Value::String(OLLAMA_MODELS[0].into()));
                    } else if v == "openai" && !OPENAI_MODELS.contains(&cur_model.as_str()) {
                        set_live(st, "model", Value::String(OPENAI_MODELS[0].into()));
                    } else if v == "gemini" && !GEMINI_MODELS.contains(&cur_model.as_str()) {
                        set_live(st, "model", Value::String(GEMINI_MODELS[0].into()));
                    }
                    st.autosave_at.remove("live");
                    save_live_config_now(st);
                })
            })
            .collect(),
    );

    let agent_seg = segmented_groove(
        LIVE_AGENTS
            .iter()
            .map(|&ag| {
                let v = ag.to_string();
                segmented_item(format!("lv-ag-{ag}"), ag, live_agent == ag).on_press(move |st: &mut DesktopState| {
                    set_live(st, "agent", Value::String(v.clone()));
                    st.autosave_at.remove("live");
                    save_live_config_now(st);
                })
            })
            .collect(),
    );

    let efforts = if live_agent == "codex" { CODEX_AGENT_EFFORTS } else { AGENT_EFFORTS };
    let ag_effort_seg = segmented_groove(
        efforts
            .iter()
            .map(|&(val, label)| {
                let ag = live_agent.clone();
                let v = val.to_string();
                segmented_item(format!("lv-ageff-{label}"), label, ag_effort == val).on_press(move |st: &mut DesktopState| {
                    set_agent_prof(st, &ag, "effort", Value::String(v.clone()));
                    st.autosave_at.remove("live");
                    save_live_config_now(st);
                })
            })
            .collect(),
    );

    let think_seg = segmented_groove(
        THINKING_LEVELS
            .iter()
            .map(|&lv| {
                let v = lv.to_string();
                segmented_item(format!("lv-th-{lv}"), lv, thinking == lv).on_press(move |st: &mut DesktopState| {
                    set_live(st, "thinking_level", Value::String(v.clone()));
                    st.autosave_at.remove("live");
                    save_live_config_now(st);
                })
            })
            .collect(),
    );

    let duplex_seg = segmented_groove(
        [("half_duplex", "Half duplex"), ("full_duplex", "Full duplex")]
            .into_iter()
            .map(|(id, label)| {
                let v = id.to_string();
                segmented_item(format!("lv-dx-{id}"), label, duplex == id).on_press(move |st: &mut DesktopState| {
                    set_live(st, "duplex_mode", Value::String(v.clone()));
                    st.autosave_at.remove("live");
                    save_live_config_now(st);
                })
            })
            .collect(),
    );

    let active_models = match provider.as_str() {
        "ollama" => OLLAMA_MODELS,
        "openai" => OPENAI_MODELS,
        _ => GEMINI_MODELS,
    };
    let preset_seg = segmented_groove(
        active_models
            .iter()
            .map(|&m| {
                let short = m
                    .trim_start_matches("gemini-")
                    .trim_start_matches("gpt-realtime-")
                    .trim_end_matches("-preview")
                    .trim_end_matches(":latest");
                let v = m.to_string();
                segmented_item(format!("lv-mod-{m}"), short, model == m).on_press(move |st: &mut DesktopState| {
                    set_live(st, "model", Value::String(v.clone()));
                    st.autosave_at.remove("live");
                    save_live_config_now(st);
                })
            })
            .collect(),
    );

    col()
        .w_full()
        .gap(18.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(crate::theme::lbl_b("Live", 22.0, crate::theme::white()).grow(1.0).min_w(0.0))
                .child(secondary_pill("lv-refresh", "Refresh", text_col()).on_press(|st: &mut DesktopState| {
                    st.autosave_at.remove("live");
                    st.live_edits_dirty = false;
                    st.send_rpc(RpcCmd::GetLiveConfig);
                })),
        )
        .child(
            col().w_full().child(group_heading("Session")).child(settings_group(vec![
                settings_row(None, None, "Provider", "Pick realtime cloud WS, local vision+TTS, or CLI Agent (STT+TTS)", muted(), prov_seg),
                settings_row(None, None, "Audio duplex", "Half duplex prevents echo on speakers; full duplex enables barge-in", muted(), duplex_seg),
            ])),
        )
        .child(match provider.as_str() {
            "agent" => {
                let ag_for_fast = live_agent.clone();
                let mk = format!("agent_model_{live_agent}");
                let ek = format!("agent_extra_{live_agent}");
                col().w_full().child(group_heading("Agent Configuration (STT + TTS)")).child(settings_group(vec![
                    settings_row(
                        None,
                        None,
                        "Active agent",
                        "Connects Live directly to this agent via your Voice STT/TTS settings",
                        muted(),
                        agent_seg,
                    ),
                    settings_row(
                        None,
                        None,
                        "Model override",
                        format!("Blank inherits Settings → Agents for {live_agent}"),
                        muted(),
                        compact_num_input(s, &mk, "Model", "inherit", 180.0),
                    ),
                    settings_row(
                        None,
                        None,
                        "Effort / thinking",
                        if live_agent == "opencode" {
                            "opencode uses Fast toggle below to disable --thinking".into()
                        } else {
                            format!("Live-only reasoning override for {live_agent}")
                        },
                        muted(),
                        ag_effort_seg,
                    ),
                    settings_switch_row(
                        "lv-ag-fast",
                        None,
                        "Fast response mode",
                        "Applies low effort / fast tier on codex, agy, claude, omp, and opencode",
                        ag_fast,
                        false,
                    )
                    .on_press(move |st: &mut DesktopState| {
                        let next = !agent_prof_field(st, &ag_for_fast, "fast").and_then(Value::as_bool).unwrap_or(false);
                        set_agent_prof(st, &ag_for_fast, "fast", Value::Bool(next));
                        st.autosave_at.remove("live");
                        save_live_config_now(st);
                    }),
                    settings_row(
                        None,
                        None,
                        "Extra args",
                        format!("Optional CLI flags appended for {live_agent} live turns"),
                        muted(),
                        compact_num_input(s, &ek, "Extra args", "--ephemeral", 200.0),
                    ),
                    settings_row(
                        None,
                        None,
                        "Speech engines",
                        "Set Sarvam (fast cloud), sherpa-onnx (offline), or NeuTTS in Voice settings",
                        muted(),
                        secondary_pill("lv-ag-voice", "Voice settings →", accent()).on_press(|st: &mut DesktopState| {
                            st.settings_tab = crate::models::SettingsSubTab::Voice;
                        }),
                    ),
                ]))
            }
            "ollama" => col().w_full().child(group_heading("Ollama Local Live")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "Model",
                    "Local /api/chat with vision + tools and configured STT/TTS",
                    muted(),
                    preset_seg,
                ),
                settings_row(
                    None,
                    None,
                    "Speech engines",
                    "Choose sherpa-onnx (offline), Ollama audio, or Sarvam in Voice settings",
                    muted(),
                    secondary_pill("lv-ol-voice", "Voice settings →", accent()).on_press(|st: &mut DesktopState| {
                        st.settings_tab = crate::models::SettingsSubTab::Voice;
                    }),
                ),
            ])),
            "openai" => col().w_full().child(group_heading("OpenAI Realtime")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "Model",
                    "GA WebSocket (24 kHz PCM16, server VAD, response.cancel barge-in)",
                    muted(),
                    preset_seg,
                ),
            ])),
            _ => col().w_full().child(group_heading("Gemini Live")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "Model",
                    "gemini-4-live with context compression (64k→32k) & auto-resume",
                    muted(),
                    preset_seg,
                ),
                settings_row(None, None, "Thinking level", "Minimal keeps spoken latency lowest", muted(), think_seg),
            ])),
        })
        .child(if provider == "agent" {
            el()
        } else {
            col().w_full().child(group_heading("Vision & Overlay")).child(settings_group(vec![
                settings_switch_row(
                    "lv-coord-grid",
                    None,
                    "Coordinate grid overlay (0–1000)",
                    "Burn border rulers and post-click crosshairs onto live frames",
                    coord_grid,
                    false,
                )
                .on_press(|st: &mut DesktopState| {
                    let next = !live_bool(st, "coordinate_grid", true);
                    set_live(st, "coordinate_grid", Value::Bool(next));
                    st.autosave_at.remove("live");
                    save_live_config_now(st);
                }),
                settings_switch_row(
                    "lv-proactive",
                    None,
                    "Proactive video (watch mode)",
                    "Off sends frames only during speech; on streams dirty-gated 1 FPS",
                    proactive,
                    false,
                )
                .on_press(|st: &mut DesktopState| {
                    let next = !live_bool(st, "proactive_video", false);
                    set_live(st, "proactive_video", Value::Bool(next));
                    st.autosave_at.remove("live");
                    save_live_config_now(st);
                }),
                settings_row(None, None, "Max frame edge (px)", "Downscale target before JPEG encoding (256–4096)", muted(), compact_num_input(s, "max_frame_edge", "Max edge", "1024", 104.0)),
                settings_row(None, None, "JPEG quality", "Balance bandwidth and UI text sharpness (30–100)", muted(), compact_num_input(s, "jpeg_quality", "Quality", "75", 104.0)),
                settings_row(None, None, "Overlay TTL (ms)", "Auto-clear annotation shapes (0 = persistent)", muted(), compact_num_input(s, "default_ttl_ms", "TTL ms", "5000", 104.0)),
                settings_row(None, None, "Post-action delay (ms)", "Wait after click before capture verify frame", muted(), compact_num_input(s, "post_action_delay_ms", "Delay ms", "200", 104.0)),
            ]))
        })
        .child(
            row().w_full().center_y().gap(8.0)
                .child(secondary_pill("lv-goto-ctx", "Context", text_col()).on_press(|st: &mut DesktopState| {
                    st.open_html_direct("live-agent-studio");
                }))
                .child(secondary_pill("lv-goto-voice", "Voice (STT/TTS) →", text_col()).on_press(|st: &mut DesktopState| {
                    st.settings_tab = crate::models::SettingsSubTab::Voice;
                }))
                .child(secondary_pill("lv-goto-keys", "API keys →", accent()).on_press(|st: &mut DesktopState| {
                    st.settings_tab = crate::models::SettingsSubTab::ApiKeys;
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::split_quoted_args;

    #[test]
    fn split_quoted_args_preserves_quoted_values() {
        assert_eq!(
            split_quoted_args(r#"--ephemeral --append-system-prompt "be brief" 'two words'"#),
            vec!["--ephemeral", "--append-system-prompt", "be brief", "two words"]
        );
        assert!(split_quoted_args("   ").is_empty());
    }
}

