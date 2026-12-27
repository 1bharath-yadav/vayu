//! Settings → Voice & Audio view using flat hairline rows and direct Inference Artifact pointers.

use rune::{El, col, el, row};

use crate::components::{
    group_heading, page_header, settings_group, settings_row, status_badge, tone_ok, tone_warn,
};
use crate::models::{ActiveTab, SettingsSubTab};
use crate::platform_ui::UiContext;
use crate::rpc::RpcCmd;
use crate::select::select_trigger;
use crate::state::DesktopState;
use crate::theme::{accent, green, input_box, mint, muted, primary_pill, secondary_pill, surface_alt, text_col};
use crate::ui_overlays::SelectOption;

fn default_pointer(role: &str, provider: &str) -> (&'static str, &'static str) {
    match (role, provider) {
        ("stt", "sherpa-onnx") => ("sherpa-onnx-studio", "parakeet-stt"),
        ("stt", "ollama") => ("ollama-studio", "stt"),
        ("stt", "whisper-cli") => ("whisper-cpp-studio", "whisper-stt"),
        ("tts", "sherpa-onnx") => ("sherpa-onnx-studio", "kokoro-tts"),
        ("tts", "ollama") => ("ollama-studio", "tts"),
        ("vad", "silero-vad-v5") => ("sherpa-onnx-studio", "silero-vad"),
        _ => ("", ""),
    }
}

fn jump_to_artifact(st: &mut DesktopState, art_id: &str, concept_id: &str) {
    if art_id.is_empty() {
        return;
    }
    if !st.artifacts.iter().any(|a| a.id == art_id) {
        st.send_rpc(RpcCmd::SyncAll);
        st.show_toast(format!("Loading artifact {art_id}…"));
    }
    st.active_tab = ActiveTab::Artifacts;
    st.open_artifact(art_id);
    if !concept_id.is_empty() {
        st.open_concept(concept_id);
    }
}

fn pointer_action(id: &str, art_id: &str, concept_id: &str, loaded: bool) -> El {
    let a = art_id.to_string();
    let c = concept_id.to_string();
    row().center_y().gap(8.0)
        .child(status_badge(
            if loaded { "Artifact" } else { "Not loaded" },
            if loaded { green() } else { muted() },
            if loaded { tone_ok() } else { surface_alt() },
        ))
        .child(secondary_pill(id.to_string(), "Configure →", text_col()).on_press(
            move |st: &mut DesktopState| jump_to_artifact(st, &a, &c),
        ))
}

pub fn render_voice(s: &DesktopState, ctx: UiContext) -> El {
    let full = ctx.metrics.segmented_full_width;
    let mh = ctx.metrics.min_tap_height;
    let active_vad = if s.prefs.vad_provider.is_empty() { "silero-vad-v5" } else { s.prefs.vad_provider.as_str() };

    let mut stt_opts = Vec::new();
    if ctx.caps.android_floating_bubble {
        stt_opts.push(SelectOption::new("android", "Android Speech", "Built-in SpeechRecognizer (zero download)"));
    }
    stt_opts.extend([
        SelectOption::new("sherpa-onnx", "Sherpa ONNX", "Local Parakeet / Whisper ONNX"),
        SelectOption::new("ollama", "Ollama", "Local Ollama audio endpoint"),
        SelectOption::new("whisper-cli", "whisper.cpp", "Local whisper-cli binary"),
        SelectOption::new("sarvam", "Sarvam AI", "Cloud REST STT (Indic & English)"),
    ]);
    let stt_disp = stt_opts.iter().find(|o| o.value == s.prefs.stt_provider).map(|o| o.label.clone()).unwrap_or_else(|| s.prefs.stt_provider.clone());
    let stt_seg = select_trigger("voice-stt", "Speech-to-Text Engine", &s.prefs.stt_provider, stt_disp, stt_opts, full, mh);

    let mut tts_opts = Vec::new();
    if ctx.caps.android_floating_bubble {
        tts_opts.push(SelectOption::new("android", "Android TTS", "Built-in system TextToSpeech"));
    }
    tts_opts.extend([
        SelectOption::new("sherpa-onnx", "Sherpa ONNX", "Local Kokoro TTS"),
        SelectOption::new("ollama", "Ollama", "Local Ollama voice endpoint"),
        SelectOption::new("sarvam", "Sarvam AI", "Cloud REST TTS (Bulbul)"),
    ]);
    let tts_disp = tts_opts.iter().find(|o| o.value == s.prefs.tts_provider).map(|o| o.label.clone()).unwrap_or_else(|| s.prefs.tts_provider.clone());
    let tts_seg = select_trigger("voice-tts", "Text-to-Speech Engine", &s.prefs.tts_provider, tts_disp, tts_opts, full, mh);

    let lang_opts = vec![
        SelectOption::new("auto", "Auto-detect", "Detect spoken language automatically"),
        SelectOption::new("en-US", "English (US)", "Standard US English"),
        SelectOption::new("en-IN", "English (India)", "Indian English"),
        SelectOption::new("te-IN", "Telugu (te-IN)", "Telugu speech & voice"),
        SelectOption::new("hi-IN", "Hindi (hi-IN)", "Hindi speech & voice"),
    ];
    let lang_disp = lang_opts.iter().find(|o| o.value == s.prefs.voice_lang).map(|o| o.label.clone()).unwrap_or_else(|| s.prefs.voice_lang.clone());
    let lang_seg = select_trigger("voice-lang", "Voice Language", &s.prefs.voice_lang, lang_disp, lang_opts, full, mh);

    let vad_opts = vec![
        SelectOption::new("silero-vad-v5", "Silero VAD v5", "Neural speech onset & silence detector"),
        SelectOption::new("energy", "Energy threshold", "Lightweight RMS volume gate"),
        SelectOption::new("off", "Off", "Disable automatic silence detection"),
    ];
    let vad_disp = vad_opts.iter().find(|o| o.value == active_vad).map(|o| o.label.clone()).unwrap_or_else(|| active_vad.to_string());
    let vad_seg = select_trigger("voice-vad", "Voice Activity Detector", active_vad, vad_disp, vad_opts, full, mh);

    let (def_stt_a, def_stt_c) = default_pointer("stt", &s.prefs.stt_provider);
    let stt_art = if !s.prefs.stt_artifact_id.is_empty() && s.prefs.stt_provider != "sarvam" {
        s.prefs.stt_artifact_id.as_str()
    } else {
        def_stt_a
    };
    let stt_con = if !s.prefs.stt_concept_id.is_empty() && s.prefs.stt_provider != "sarvam" {
        s.prefs.stt_concept_id.as_str()
    } else {
        def_stt_c
    };

    let (def_tts_a, def_tts_c) = default_pointer("tts", &s.prefs.tts_provider);
    let tts_art = if !s.prefs.tts_artifact_id.is_empty() && s.prefs.tts_provider != "sarvam" {
        s.prefs.tts_artifact_id.as_str()
    } else {
        def_tts_a
    };
    let tts_con = if !s.prefs.tts_concept_id.is_empty() && s.prefs.tts_provider != "sarvam" {
        s.prefs.tts_concept_id.as_str()
    } else {
        def_tts_c
    };

    let stt_ptr_row = if s.prefs.stt_provider == "sarvam" {
        settings_row(
            None,
            None,
            "Sarvam API key",
            "Configured under Settings → API keys",
            muted(),
            secondary_pill("voice-stt-keys", "API keys →", accent()).on_press(|st: &mut DesktopState| {
                st.settings_tab = SettingsSubTab::ApiKeys;
            }),
        )
    } else {
        let model_note = if s.prefs.stt_model.is_empty() { "default" } else { &s.prefs.stt_model };
        settings_row(
            None,
            None,
            format!("{stt_art} / {stt_con}"),
            format!("Active model: {model_note} · flags live in artifact"),
            muted(),
            pointer_action("voice-open-stt-art", stt_art, stt_con, s.artifacts.iter().any(|a| a.id == stt_art)),
        )
    };

    let tts_ptr_row = if s.prefs.tts_provider == "sarvam" {
        settings_row(
            None,
            None,
            "Sarvam API key",
            "Configured under Settings → API keys",
            muted(),
            secondary_pill("voice-tts-keys", "API keys →", accent()).on_press(|st: &mut DesktopState| {
                st.settings_tab = SettingsSubTab::ApiKeys;
            }),
        )
    } else {
        let model_note = if s.prefs.tts_model.is_empty() { "default" } else { &s.prefs.tts_model };
        let voice_note = if s.prefs.tts_voice.is_empty() { "default" } else { &s.prefs.tts_voice };
        settings_row(
            None,
            None,
            format!("{tts_art} / {tts_con}"),
            format!("Model: {model_note} · voice: {voice_note}"),
            muted(),
            pointer_action("voice-open-tts-art", tts_art, tts_con, s.artifacts.iter().any(|a| a.id == tts_art)),
        )
    };

    let mut pipeline_rows = vec![
        settings_row(None, None, "Speech-to-Text (STT)", "Active transcription engine", muted(), stt_seg),
        stt_ptr_row,
        settings_row(None, None, "Text-to-Speech (TTS)", "Active speech synthesis engine", muted(), tts_seg),
        tts_ptr_row,
        settings_row(None, None, "Language", "Preferred spoken & output locale", muted(), lang_seg),
    ];

    let mut proc_rows = vec![
        settings_row(None, None, "Voice Activity (VAD)", "Speech onset & silence detector", muted(), vad_seg),
        settings_row(
            None,
            None,
            "Audio Denoise (GTCRN)",
            "Speech enhancement ONNX & FFmpeg filters live in artifact",
            muted(),
            pointer_action("voice-open-denoise-art", "audio-cleaner", "gtcrn", s.artifacts.iter().any(|a| a.id == "audio-cleaner")),
        ),
        crate::components::settings_switch_row(
            "voice-ambient",
            None,
            "Ambient sound cues",
            "Play subtle cues when listening, completing, or encountering errors",
            s.prefs.ambient_sounds,
            false,
        )
        .on_press(|st: &mut DesktopState| {
            st.prefs.ambient_sounds = !st.prefs.ambient_sounds;
            st.prefs.save();
        }),
        settings_row(
            None,
            None,
            "Live Speech Call Mode",
            "Full-screen RMS-reactive orb with duplex & ambient cues",
            muted(),
            secondary_pill("voice-open-call", "Open Call UI", accent()).on_press(|st: &mut DesktopState| {
                st.overlays.call_mode_open = true;
            }),
        ),
        settings_row(
            None,
            None,
            "Live Reflex (gemini-4-live)",
            "Streaming audio/vision, duplex mode & grid overlay",
            muted(),
            row().center_y().gap(8.0)
                .child(status_badge("Opt-in", accent(), tone_warn()))
                .child(secondary_pill("voice-open-live", "Configure →", text_col()).on_press(|st: &mut DesktopState| {
                    st.settings_tab = SettingsSubTab::Live;
                    st.send_rpc(RpcCmd::GetLiveConfig);
                })),
        ),
    ];
    if active_vad == "silero-vad-v5" {
        proc_rows.insert(
            1,
            settings_row(
                None,
                None,
                "sherpa-onnx-studio / silero-vad",
                "Thresholds, silence window & threads live in artifact",
                muted(),
                pointer_action("voice-open-vad-art", "sherpa-onnx-studio", "silero-vad", s.artifacts.iter().any(|a| a.id == "sherpa-onnx-studio")),
            ),
        );
    }

    let test_sub = if s.voice_status.is_empty() {
        "Verify microphone capture and spoken playback".to_string()
    } else {
        s.voice_status.clone()
    };
    let test_sub_c = if s.voice_status.is_empty() { muted() } else { mint() };
    let _ = &mut pipeline_rows;

    col()
        .w_full()
        .gap(16.0)
        .child(page_header(
            "Voice",
            None,
            vec![secondary_pill("voice-cat-sync", "Refresh", text_col()).on_press(|st: &mut DesktopState| {
                st.send_rpc(RpcCmd::GetCatalog);
                st.send_rpc(RpcCmd::SyncAll);
                st.show_toast("Refreshing inference artifacts & catalog");
            })],
        ))
        .child(col().w_full().child(group_heading("Speech Pipeline")).child(settings_group(pipeline_rows)))
        .child(col().w_full().child(group_heading("Detection, Denoise & Live")).child(settings_group(proc_rows)))
        .child(
            col().w_full().child(group_heading("Voice Check")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "Test speech & mic",
                    test_sub,
                    test_sub_c,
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
                        .child(secondary_pill("voice-test-mic", if s.voice_busy { "Listening…" } else { "Test Mic" }, if s.voice_busy { accent() } else { text_col() }).on_press(|st: &mut DesktopState| {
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
