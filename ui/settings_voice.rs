//! Settings → Voice & Audio pointer view.
//! All runtime- and model-specific flags, presets, and custom profiles live inside dedicated
//! Inference Artifacts (`sherpa-onnx-studio`, `ollama-studio`, `whisper-cpp-studio`, `audio-cleaner`).
//! Settings only selects the active engine and points directly to its artifact.

use rune::{El, col, el, row};

use crate::models::{ActiveTab, SettingsSubTab};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, bg, green, mint, muted, text_col, white, card, chip_row, hairline, input_box, lbl, lbl_b,
    pill_badge, primary_pill, secondary_pill, section_label, setting_section, tab_chip,
};

fn default_pointer(role: &str, provider: &str) -> (&'static str, &'static str) {
    match (role, provider) {
        ("stt", "ollama") => ("ollama-studio", "stt"),
        ("stt", "whisper-cli") => ("whisper-cpp-studio", "transcribe"),
        ("stt", "sherpa-onnx") => ("sherpa-onnx-studio", "parakeet-stt"),
        ("tts", "ollama") => ("ollama-studio", "tts"),
        ("tts", "sherpa-onnx") => ("sherpa-onnx-studio", "kokoro-tts"),
        ("vad", "silero-vad-v5") => ("sherpa-onnx-studio", "silero-vad"),
        ("denoise", _) => ("audio-cleaner", "gtcrn"),
        _ => ("", ""),
    }
}

fn jump_to_artifact(st: &mut DesktopState, art_id: &str, concept_id: &str) {
    if art_id.is_empty() {
        return;
    }
    if !st.artifacts.iter().any(|a| a.id == art_id) {
        st.show_toast(format!("Artifact '{art_id}' not loaded — reconnect daemon"));
        return;
    }
    st.active_tab = ActiveTab::Artifacts;
    st.open_artifact(art_id);
    if !concept_id.is_empty() {
        st.open_concept(concept_id);
    }
}

fn render_pointer_row(
    id: &str,
    label: String,
    subtitle: String,
    art_id: &str,
    concept_id: &str,
    loaded: bool,
) -> El {
    let a = art_id.to_string();
    let c = concept_id.to_string();
    row().w_full().center_y().gap(10.0).py(4.0)
        .child(
            col().grow(1.0).min_w(0.0).gap(2.0)
                .child(
                    row().center_y().gap(6.0)
                        .child(lbl_b(label, 12.8, white()))
                        .child(if loaded {
                            pill_badge("Artifact", accent(), bg())
                        } else {
                            pill_badge("Not loaded", muted(), bg())
                        }),
                )
                .child(lbl(subtitle, 11.2, muted())),
        )
        .child(secondary_pill(id.to_string(), "Configure →", text_col()).on_press(
            move |st: &mut DesktopState| jump_to_artifact(st, &a, &c),
        ))
}

pub fn render_voice(s: &DesktopState) -> El {
    let stts = ["sherpa-onnx", "ollama", "whisper-cli", "sarvam"];
    let ttss = ["sherpa-onnx", "ollama", "sarvam"];
    let vads = [("silero-vad-v5", "Silero VAD v5"), ("energy", "Energy Gate"), ("off", "Off")];
    let langs = ["auto", "en-US", "en-IN", "te-IN", "hi-IN"];

    let active_vad = if s.prefs.vad_provider.is_empty() { "silero-vad-v5" } else { s.prefs.vad_provider.as_str() };
    let vad_label = vads.iter().find(|(k, _)| *k == active_vad).map(|(_, l)| *l).unwrap_or("Silero VAD v5");

    let header_card = card().child(
        row().w_full().center_y().gap(8.0)
            .child(
                col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(lbl_b("Voice & Audio", 14.5, white()))
                    .child(lbl(format!("STT {} · TTS {} · VAD {}", s.prefs.stt_provider, s.prefs.tts_provider, vad_label), 11.4, muted())),
            )
            .child(secondary_pill("voice-cat-sync", "Refresh", text_col()).on_press(|st: &mut DesktopState| {
                st.send_rpc(RpcCmd::GetCatalog);
                st.send_rpc(RpcCmd::SyncAll);
                st.show_toast("Refreshing inference artifacts & catalog");
            })),
    );

    // STT pointer card
    let mut stt_row = chip_row();
    for p in stts {
        let v = p.to_string();
        stt_row = stt_row.child(tab_chip(format!("stt-{p}"), p, s.prefs.stt_provider == p).on_press(
            move |st: &mut DesktopState| {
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
            },
        ));
    }
    let mut lang_row = chip_row();
    for l in langs {
        let v = l.to_string();
        lang_row = lang_row.child(tab_chip(format!("lang-{l}"), l, s.prefs.voice_lang == l).on_press(
            move |st: &mut DesktopState| {
                st.prefs.voice_lang = v.clone();
                st.prefs.save();
            },
        ));
    }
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
    let stt_pointer_el = if s.prefs.stt_provider == "sarvam" {
        lbl("Cloud Indic/codemix engine — configure API key below.", 11.4, muted()).py(2.0)
    } else {
        let loaded = s.artifacts.iter().any(|a| a.id == stt_art);
        let model_note = if s.prefs.stt_model.is_empty() { "default".to_string() } else { s.prefs.stt_model.clone() };
        render_pointer_row(
            "voice-open-stt-art",
            format!("{stt_art} / {stt_con}"),
            format!("Active model: {model_note} · flags & presets live in artifact"),
            stt_art,
            stt_con,
            loaded,
        )
    };
    let stt_card = card()
        .child(section_label("ENGINE"))
        .child(stt_row)
        .child(hairline())
        .child(section_label("INFERENCE ARTIFACT"))
        .child(stt_pointer_el)
        .child(hairline())
        .child(section_label("LANGUAGE"))
        .child(lang_row);

    // TTS pointer card
    let mut tts_row = chip_row();
    for p in ttss {
        let v = p.to_string();
        tts_row = tts_row.child(tab_chip(format!("tts-{p}"), p, s.prefs.tts_provider == p).on_press(
            move |st: &mut DesktopState| {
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
            },
        ));
    }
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
    let tts_pointer_el = if s.prefs.tts_provider == "sarvam" {
        lbl("Cloud Indic/codemix engine — configure API key below.", 11.4, muted()).py(2.0)
    } else {
        let loaded = s.artifacts.iter().any(|a| a.id == tts_art);
        let model_note = if s.prefs.tts_model.is_empty() { "default".to_string() } else { s.prefs.tts_model.clone() };
        let voice_note = if s.prefs.tts_voice.is_empty() { "default".to_string() } else { s.prefs.tts_voice.clone() };
        render_pointer_row(
            "voice-open-tts-art",
            format!("{tts_art} / {tts_con}"),
            format!("Model: {model_note} · voice: {voice_note} · flags in artifact"),
            tts_art,
            tts_con,
            loaded,
        )
    };
    let mut tts_card = card()
        .child(section_label("ENGINE"))
        .child(tts_row)
        .child(hairline())
        .child(section_label("INFERENCE ARTIFACT"))
        .child(tts_pointer_el);

    if s.prefs.stt_provider == "sarvam" || s.prefs.tts_provider == "sarvam" {
        tts_card = tts_card
            .child(hairline())
            .child(section_label("SARVAM API KEY"))
            .child(
                row().w_full().gap(8.0).center_y()
                    .child(
                        input_box(&s.cfg_sarvam, "set-sarvam", "Sarvam key", "sk_…")
                            .grow(1.0)
                            .on_edit(|st: &mut DesktopState| &mut st.cfg_sarvam),
                    )
                    .child(primary_pill("set-sarvam-save", "Save").on_press(|st: &mut DesktopState| {
                        st.prefs.sarvam_key = st.cfg_sarvam.text.trim().to_string();
                        st.prefs.save();
                        st.show_toast("Saved Sarvam API key");
                    })),
            );
    }

    // VAD pointer card
    let mut vad_row = chip_row();
    for (id, label) in vads {
        let v = id.to_string();
        vad_row = vad_row.child(tab_chip(format!("vad-{id}"), label, active_vad == id).on_press(
            move |st: &mut DesktopState| {
                st.prefs.vad_provider = v.clone();
                let (aid, cid) = default_pointer("vad", &v);
                st.prefs.vad_artifact_id = aid.into();
                st.prefs.vad_concept_id = cid.into();
                st.prefs.save();
            },
        ));
    }
    let mut vad_card = card().child(section_label("DETECTOR")).child(vad_row);
    if active_vad == "silero-vad-v5" {
        let loaded = s.artifacts.iter().any(|a| a.id == "sherpa-onnx-studio");
        vad_card = vad_card.child(hairline()).child(render_pointer_row(
            "voice-open-vad-art",
            "sherpa-onnx-studio / silero-vad".into(),
            "Thresholds, silence window & threads live in artifact".into(),
            "sherpa-onnx-studio",
            "silero-vad",
            loaded,
        ));
    }

    // Audio Denoise pointer card
    let denoise_loaded = s.artifacts.iter().any(|a| a.id == "audio-cleaner");
    let denoise_card = card().child(render_pointer_row(
        "voice-open-denoise-art",
        "audio-cleaner / GTCRN".into(),
        "Speech enhancement ONNX & FFmpeg filters live in artifact".into(),
        "audio-cleaner",
        "gtcrn",
        denoise_loaded,
    ));

    // Voice Check card
    let check_card = card()
        .child(section_label("TEST SPEECH & MIC"))
        .child(
            input_box(&s.voice_test_in, "voice-test-in", "Voice test", "Type text to test or press Test Mic…")
                .on_edit(|st: &mut DesktopState| &mut st.voice_test_in),
        )
        .child(if !s.voice_status.is_empty() { lbl(s.voice_status.clone(), 11.4, mint()) } else { el() })
        .child(
            row().w_full().gap(8.0)
                .child(primary_pill("voice-test-tts", "Test Voice").on_press(|st: &mut DesktopState| {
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
        );

    let live_card = card().child(
        row().w_full().center_y().gap(10.0)
            .child(
                col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(
                        row().center_y().gap(6.0)
                            .child(lbl_b("Live Reflex (gemini-4-live)", 12.8, white()))
                            .child(pill_badge("Opt-in", accent(), bg())),
                    )
                    .child(lbl("Provider, streaming caps, overlay TTL & API keys", 11.2, muted())),
            )
            .child(secondary_pill("voice-open-live", "Configure →", text_col()).on_press(
                |st: &mut DesktopState| {
                    st.settings_tab = SettingsSubTab::Live;
                    st.send_rpc(RpcCmd::GetLiveConfig);
                },
            )),
    );

    col().w_full().gap(12.0)
        .child(header_card)
        .child(setting_section("Speech-to-Text (STT)"))
        .child(stt_card)
        .child(setting_section("Text-to-Speech (TTS)"))
        .child(tts_card)
        .child(setting_section("Voice Activity (VAD)"))
        .child(vad_card)
        .child(setting_section("Audio Denoise"))
        .child(denoise_card)
        .child(setting_section("Live Reflex"))
        .child(live_card)
        .child(setting_section("Voice Check"))
        .child(check_card)
        .child(lbl("Tip: open any Inference Artifact to tune threads, decoding, voices, language & save custom presets.", 11.0, green()))
}
