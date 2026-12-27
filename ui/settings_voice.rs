//! Settings → Voice & Audio view using flat hairline rows and direct Inference Artifact pointers.

use rune::{El, col, el, row};

use crate::components::{
    group_heading, page_header, segmented_groove, segmented_item, settings_group, settings_row,
    status_badge, tone_ok, tone_warn,
};
use crate::models::{ActiveTab, SettingsSubTab};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{accent, green, input_box, mint, muted, primary_pill, secondary_pill, surface_alt, text_col};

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

pub fn render_voice(s: &DesktopState) -> El {
    let stts = ["sherpa-onnx", "ollama", "whisper-cli", "sarvam"];
    let ttss = ["sherpa-onnx", "ollama", "sarvam"];
    let vads = [("silero-vad-v5", "Silero v5"), ("energy", "Energy"), ("off", "Off")];
    let langs = ["auto", "en-US", "en-IN", "te-IN", "hi-IN"];
    let active_vad = if s.prefs.vad_provider.is_empty() { "silero-vad-v5" } else { s.prefs.vad_provider.as_str() };

    let stt_seg = segmented_groove(
        stts.into_iter().map(|p| {
            let v = p.to_string();
            segmented_item(format!("stt-{p}"), p, s.prefs.stt_provider == p).on_press(move |st: &mut DesktopState| {
                if st.prefs.stt_provider != v {
                    st.prefs.stt_provider = v.clone();
                    st.prefs.stt_model.clear();
                    let (aid, cid) = default_pointer("stt", &v);
                    st.prefs.stt_artifact_id = aid.into();
                    st.prefs.stt_concept_id = cid.into();
                    st.prefs.save();
                    if v == "ollama" {
                        st.send_rpc(RpcCmd::GetCatalog);
                    }
                }
            })
        }).collect(),
    );

    let tts_seg = segmented_groove(
        ttss.into_iter().map(|p| {
            let v = p.to_string();
            segmented_item(format!("tts-{p}"), p, s.prefs.tts_provider == p).on_press(move |st: &mut DesktopState| {
                if st.prefs.tts_provider != v {
                    st.prefs.tts_provider = v.clone();
                    st.prefs.tts_model.clear();
                    st.prefs.tts_voice.clear();
                    let (aid, cid) = default_pointer("tts", &v);
                    st.prefs.tts_artifact_id = aid.into();
                    st.prefs.tts_concept_id = cid.into();
                    st.prefs.save();
                    if v == "ollama" {
                        st.send_rpc(RpcCmd::GetCatalog);
                    }
                }
            })
        }).collect(),
    );

    let lang_seg = segmented_groove(
        langs.into_iter().map(|l| {
            let v = l.to_string();
            segmented_item(format!("lang-{l}"), l, s.prefs.voice_lang == l).on_press(move |st: &mut DesktopState| {
                st.prefs.voice_lang = v.clone();
                st.prefs.save();
            })
        }).collect(),
    );

    let vad_seg = segmented_groove(
        vads.into_iter().map(|(id, label)| {
            let v = id.to_string();
            segmented_item(format!("vad-{id}"), label, active_vad == id).on_press(move |st: &mut DesktopState| {
                st.prefs.vad_provider = v.clone();
                let (aid, cid) = default_pointer("vad", &v);
                st.prefs.vad_artifact_id = aid.into();
                st.prefs.vad_concept_id = cid.into();
                st.prefs.save();
            })
        }).collect(),
    );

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
            "Voice & Audio",
            Some("Select active STT, TTS, VAD, and denoise engines; deep tuning lives in Inference Artifacts"),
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
                    row().gap(8.0).center_y()
                        .child(el().w(200.0).child(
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
