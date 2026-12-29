//! Minimal Settings → Voice view: left label + right inference selector + dynamic model selector.
//! Advanced tuning (flags, presets, VAD, denoise) lives in the Voice artifacts.

use rune::{El, col, el, row};

use crate::components::{group_heading, page_header, settings_group, settings_row};
use crate::models::{ActiveTab, SettingsSubTab};
use crate::platform_ui::UiContext;
use crate::rpc::RpcCmd;
use crate::select::select_trigger;
use crate::state::DesktopState;
use crate::theme::{accent, input_box, mint, muted, primary_pill, secondary_pill, text_col};
use crate::ui_overlays::SelectOption;

fn default_pointer(provider: &str, role: &str) -> (&'static str, &'static str) {
    match (provider, role) {
        ("sherpa-onnx", "stt") => ("sherpa-onnx-studio", "parakeet-stt"),
        ("ollama", "stt") => ("ollama-studio", "stt"),
        ("whisper-cli", "stt") => ("whisper-cpp-studio", "whisper-stt"),
        ("sherpa-onnx", "tts") => ("sherpa-onnx-studio", "kokoro-tts"),
        ("ollama", "tts") => ("ollama-studio", "tts"),
        _ => ("sherpa-onnx-studio", ""),
    }
}

fn jump_to_artifact(st: &mut DesktopState, art_id: &str, concept_id: &str) {
    if !st.artifacts.iter().any(|a| a.id == art_id) {
        st.send_rpc(RpcCmd::SyncAll);
    }
    st.active_tab = ActiveTab::Artifacts;
    st.open_artifact(art_id);
    if !concept_id.is_empty() {
        st.open_concept(concept_id);
    }
}

fn models_for_provider(s: &DesktopState, provider: &str, role: &str) -> Vec<SelectOption> {
    let mut opts: Vec<SelectOption> = s
        .catalog
        .models
        .iter()
        .filter(|m| m.runtime.eq_ignore_ascii_case(provider) && m.kind.to_ascii_lowercase().contains(role))
        .map(|m| SelectOption::new(m.id.clone(), m.label.clone(), if m.installed { "Installed" } else { m.size.as_str() }))
        .collect();
    if opts.is_empty() {
        let fallback = match (provider, role) {
            ("android", _) => vec![SelectOption::new("", "System default", "")],
            ("sarvam", "stt") => vec![
                SelectOption::new("saaras:v4", "saaras:v4", ""),
                SelectOption::new("saaras:v3", "saaras:v3", ""),
            ],
            ("sarvam", "tts") => vec![
                SelectOption::new("bulbul:v4-flash", "bulbul:v4-flash", ""),
                SelectOption::new("bulbul:v3", "bulbul:v3", ""),
            ],
            ("neutts", "tts") => vec![
                SelectOption::new("neutts-mini-1", "NeuTTS Mini 1 (80 MB, 9 langs, CPU)", ""),
            ],
            ("ollama", _) => vec![SelectOption::new("lfm3-omni:latest", "LFM3 Omni (latest)", "")],
            ("sherpa-onnx", "stt") => vec![SelectOption::new("parakeet-tdt-0.6b-v3", "Parakeet TDT 0.6B v3", "")],
            ("sherpa-onnx", "tts") => vec![SelectOption::new("kokoro-82m-int8", "Kokoro 82M int8", "")],
            ("whisper-cli", "stt") => vec![SelectOption::new("ggml-tiny.bin", "ggml-tiny.bin", "")],
            _ => vec![SelectOption::new("", "Default", "")],
        };
        opts.extend(fallback);
    }
    opts
}

fn compact_row(label: &str, control: El) -> El {
    settings_row(None, None, label, "", muted(), control)
}

pub fn render_voice(s: &DesktopState, ctx: UiContext) -> El {
    let full = ctx.metrics.segmented_full_width;
    let mh = ctx.metrics.min_tap_height;

    let mut stt_opts = Vec::new();
    if ctx.caps.android_floating_bubble {
        stt_opts.push(SelectOption::new("android", "Android", ""));
    }
    stt_opts.extend([
        SelectOption::new("sherpa-onnx", "Sherpa ONNX", ""),
        SelectOption::new("ollama", "Ollama", ""),
        SelectOption::new("whisper-cli", "whisper.cpp", ""),
        SelectOption::new("sarvam", "Sarvam AI", ""),
    ]);
    let stt_disp = stt_opts.iter().find(|o| o.value == s.prefs.stt_provider).map(|o| o.label.clone()).unwrap_or_else(|| s.prefs.stt_provider.clone());
    let stt_sel = select_trigger("voice-stt", "STT", &s.prefs.stt_provider, stt_disp, stt_opts, full, mh);

    let stt_models = models_for_provider(s, &s.prefs.stt_provider, "stt");
    let stt_model_cur = if s.prefs.stt_model.is_empty() {
        stt_models.first().map(|o| o.value.clone()).unwrap_or_default()
    } else {
        s.prefs.stt_model.clone()
    };
    let stt_model_disp = stt_models.iter().find(|o| o.value == stt_model_cur).map(|o| o.label.clone()).unwrap_or_else(|| stt_model_cur.clone());
    let stt_model_sel = select_trigger("voice-stt-model", "STT Model", &stt_model_cur, stt_model_disp, stt_models, full, mh);

    let mut tts_opts = Vec::new();
    if ctx.caps.android_floating_bubble {
        tts_opts.push(SelectOption::new("android", "Android", ""));
    }
    tts_opts.extend([
        SelectOption::new("sherpa-onnx", "Sherpa ONNX", ""),
        SelectOption::new("neutts", "NeuTTS (local CPU)", ""),
        SelectOption::new("ollama", "Ollama", ""),
        SelectOption::new("sarvam", "Sarvam AI", ""),
    ]);
    let tts_disp = tts_opts.iter().find(|o| o.value == s.prefs.tts_provider).map(|o| o.label.clone()).unwrap_or_else(|| s.prefs.tts_provider.clone());
    let tts_sel = select_trigger("voice-tts", "TTS", &s.prefs.tts_provider, tts_disp, tts_opts, full, mh);

    let tts_models = models_for_provider(s, &s.prefs.tts_provider, "tts");
    let tts_model_cur = if s.prefs.tts_model.is_empty() {
        tts_models.first().map(|o| o.value.clone()).unwrap_or_default()
    } else {
        s.prefs.tts_model.clone()
    };
    let tts_model_disp = tts_models.iter().find(|o| o.value == tts_model_cur).map(|o| o.label.clone()).unwrap_or_else(|| tts_model_cur.clone());
    let tts_model_sel = select_trigger("voice-tts-model", "TTS Model", &tts_model_cur, tts_model_disp, tts_models, full, mh);

    let lang_opts = vec![
        SelectOption::new("auto", "Auto", ""),
        SelectOption::new("en-US", "English (US)", ""),
        SelectOption::new("en-IN", "English (IN)", ""),
        SelectOption::new("te-IN", "Telugu", ""),
        SelectOption::new("hi-IN", "Hindi", ""),
    ];
    let lang_disp = lang_opts.iter().find(|o| o.value == s.prefs.voice_lang).map(|o| o.label.clone()).unwrap_or_else(|| s.prefs.voice_lang.clone());
    let lang_sel = select_trigger("voice-lang", "Language", &s.prefs.voice_lang, lang_disp, lang_opts, full, mh);

    let mut rows = vec![
        compact_row("STT", stt_sel),
        compact_row("STT Model", stt_model_sel),
        compact_row("TTS", tts_sel),
        compact_row("TTS Model", tts_model_sel),
        compact_row("Language", lang_sel),
    ];

    if s.prefs.stt_provider == "sarvam" || s.prefs.tts_provider == "sarvam" {
        rows.push(settings_row(
            None,
            None,
            "Sarvam key",
            "",
            muted(),
            secondary_pill("voice-keys", "Keys →", accent()).on_press(|st: &mut DesktopState| {
                st.settings_tab = SettingsSubTab::ApiKeys;
            }),
        ));
    }

    let (stt_art, stt_con) = default_pointer(&s.prefs.stt_provider, "stt");
    let (tts_art, tts_con) = default_pointer(&s.prefs.tts_provider, "tts");
    let test_sub = if s.voice_status.is_empty() { "" } else { s.voice_status.as_str() };
    let test_c = if s.voice_status.is_empty() { muted() } else { mint() };

    col()
        .w_full()
        .gap(16.0)
        .child(page_header(
            "Voice",
            None,
            vec![secondary_pill("voice-cat-sync", "Refresh", text_col()).on_press(|st: &mut DesktopState| {
                st.send_rpc(RpcCmd::GetCatalog);
                st.send_rpc(RpcCmd::SyncAll);
            })],
        ))
        .child(settings_group(rows))
        .child(
            col().w_full().child(group_heading("Artifacts")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "STT / VAD",
                    "",
                    muted(),
                    secondary_pill("voice-open-stt", "Open →", text_col()).on_press(move |st: &mut DesktopState| {
                        jump_to_artifact(st, stt_art, stt_con);
                    }),
                ),
                settings_row(
                    None,
                    None,
                    "TTS",
                    "",
                    muted(),
                    secondary_pill("voice-open-tts", "Open →", text_col()).on_press(move |st: &mut DesktopState| {
                        jump_to_artifact(st, tts_art, tts_con);
                    }),
                ),
                settings_row(
                    None,
                    None,
                    "Denoise",
                    "",
                    muted(),
                    secondary_pill("voice-open-denoise", "Open →", text_col()).on_press(|st: &mut DesktopState| {
                        jump_to_artifact(st, "audio-cleaner", "gtcrn");
                    }),
                ),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Test")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "Check",
                    test_sub,
                    test_c,
                    row().w_full().flex_wrap().gap(8.0).center_y()
                        .child(el().grow(1.0).min_w(160.0).child(
                            input_box(&s.voice_test_in, "voice-test-in", "Voice test", "Text to speak…")
                                .on_edit(|st: &mut DesktopState| &mut st.voice_test_in),
                        ))
                        .child(primary_pill("voice-test-tts", "Speak").on_press(|st: &mut DesktopState| {
                            let typed = st.voice_test_in.text.trim().to_string();
                            let sample = if typed.is_empty() { "Vayu voice ready.".to_string() } else { typed };
                            st.voice_status = format!("Speaking via {}…", st.prefs.tts_provider);
                            st.send_rpc(RpcCmd::VoiceSpeak {
                                text: sample,
                                tts_provider: st.prefs.tts_provider.clone(),
                                tts_model: st.prefs.tts_model.clone(),
                                tts_voice: st.prefs.tts_voice.clone(),
                                lang: st.prefs.voice_lang.clone(),
                                sarvam_key: st.prefs.sarvam_key.clone(),
                            });
                        }))
                        .child(secondary_pill("voice-test-mic", if s.voice_busy { "Listening…" } else { "Mic" }, if s.voice_busy { accent() } else { text_col() }).on_press(|st: &mut DesktopState| {
                            if st.voice_busy { return; }
                            st.voice_busy = true;
                            st.voice_status = "Listening for 4s…".into();
                            st.send_rpc(RpcCmd::VoiceListen {
                                target: "voice_test".into(),
                                stt_provider: st.prefs.stt_provider.clone(),
                                stt_model: st.prefs.stt_model.clone(),
                                lang: st.prefs.voice_lang.clone(),
                                sarvam_key: st.prefs.sarvam_key.clone(),
                                seconds: 4,
                            });
                        })),
                ),
            ])),
        )
}
