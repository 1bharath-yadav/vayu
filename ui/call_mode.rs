//! Upgraded Live Speech / Call Mode full-screen overlay with RMS-reactive Chakra orb,
//! ambient sound cue controls, live status ring, mute/interrupt/end actions.

use rune::{Color, El, col, el, icon, row};

use crate::hud::render_chakra_orb;
use crate::icons::{IC_CLOSE, IC_MIC, IC_STOP, IC_VOICE};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{accent, bg, divider, green, lbl, lbl_b, muted, red, surface, surface_alt, text_col, white};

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

pub fn render_call_mode(s: &DesktopState) -> El {
    if !s.overlays.call_mode_open {
        return el();
    }
    let level = s.mic_levels.last().copied().unwrap_or(0.0).clamp(0.0, 1.0);
    let orb_sz = 128.0 + level * 28.0;
    let state_label = if s.voice_busy {
        "Listening…"
    } else if s.prompt_busy {
        "Thinking…"
    } else if s.live_running {
        "Live active"
    } else {
        match s.voice_state.as_str() {
            "LISTENING" => "Listening…",
            "PROCESSING" => "Thinking…",
            "SPEAKING" => "Speaking…",
            _ => "Ready",
        }
    };
    let status_c = match s.voice_state.as_str() {
        "LISTENING" => green(),
        "PROCESSING" | "SPEAKING" => accent(),
        _ => muted(),
    };

    let bars = (0..11).fold(row().gap(5.0).h(40.0).center_y(), |r, i| {
        let wave = ((s.now * 5.0 + i as f64 * 0.7).sin().abs() as f32) * (0.25 + level * 0.75);
        let h = if s.voice_busy || s.live_running { 8.0 + wave * 28.0 } else { 6.0 };
        r.child(el().w(4.0).h(h).radius(2.0).fill(if s.voice_busy || s.live_running { accent() } else { divider() }))
    });

    let last_reply = s.messages.iter().rev().find(|m| !m.from_user).map(|m| m.text.as_str()).unwrap_or("");
    let transcript_preview = if !s.voice_status.is_empty() {
        s.voice_status.clone()
    } else if !last_reply.is_empty() {
        last_reply.chars().take(180).collect()
    } else {
        "Tap Speak to talk with Vayu".into()
    };

    let ctrl_btn = |key: &str, ic: &'static rune::Icon, label: &str, fill_c: Color, fg: Color| {
        col().center().gap(6.0)
            .child(
                el().key(key.to_string()).role("button").w(60.0).h(60.0).radius(30.0)
                    .fill(fill_c).border(1.0, divider()).center()
                    .child(icon(ic, 22.0).color(fg)),
            )
            .child(lbl(label, 11.2, muted()))
    };

    col()
        .key("call-mode-overlay")
        .w_full()
        .h_full()
        .fill(bg())
        .padding(24.0)
        .child(
            row().w_full().center_y().gap(10.0)
                .child(el().w(8.0).h(8.0).radius(4.0).fill(status_c))
                .child(lbl_b(format!("{} · {}", s.active_agent(), state_label), 13.5, white()).grow(1.0))
                .child(
                    el().key("call-ambient").role("button").px(11.0).py(6.0).radius(999.0)
                        .fill(if s.prefs.ambient_sounds { surface_alt() } else { surface() })
                        .border(1.0, divider())
                        .child(row().gap(6.0).center_y()
                            .child(icon(&IC_VOICE, 13.0).color(if s.prefs.ambient_sounds { accent() } else { muted() }))
                            .child(lbl(if s.prefs.ambient_sounds { "Ambient on" } else { "Muted cues" }, 11.2, text_col())))
                        .on_press(|st: &mut DesktopState| {
                            st.prefs.ambient_sounds = !st.prefs.ambient_sounds;
                            st.prefs.save();
                        }),
                )
                .child(
                    el().key("call-close").role("button").w(36.0).h(36.0).radius(18.0)
                        .fill(surface_alt()).border(1.0, divider()).center()
                        .child(icon(&IC_CLOSE, 16.0).color(text_col()))
                        .on_press(|st: &mut DesktopState| {
                            st.overlays.call_mode_open = false;
                            if st.voice_busy {
                                st.voice_busy = false;
                                #[cfg(target_os = "android")]
                                let _ = crate::android_jni::dispatch_android_cmd("voice_stop", "{}");
                            }
                        }),
                ),
        )
        .child(
            col().w_full().grow(1.0).center().gap(22.0)
                .child(
                    el().w(196.0).h(196.0).radius(98.0)
                        .fill(surface().alpha(0.6))
                        .border(1.5, status_c.alpha(0.45))
                        .center()
                        .child(render_chakra_orb(&s.voice_state, s.now, orb_sz)),
                )
                .child(bars)
                .child(lbl_b(state_label, 18.0, white()))
                .child(el().max_w(460.0).px(18.0).child(lbl(transcript_preview, 13.0, muted()).wrap())),
        )
        .child(
            row().w_full().center().gap(28.0).pb(14.0)
                .child(
                    ctrl_btn("call-mic", if s.voice_busy { &IC_STOP } else { &IC_MIC }, if s.voice_busy { "Stop" } else { "Speak" }, if s.voice_busy { accent() } else { white() }, if s.voice_busy { white() } else { bg() })
                        .on_press(|st: &mut DesktopState| {
                            if st.voice_busy {
                                st.voice_busy = false;
                                #[cfg(target_os = "android")]
                                let _ = crate::android_jni::dispatch_android_cmd("voice_stop", "{}");
                                play_cue(st, "done");
                            } else {
                                st.voice_busy = true;
                                st.voice_status = "Listening…".into();
                                play_cue(st, "listen");
                                #[cfg(target_os = "android")]
                                {
                                    let pay = serde_json::json!({
                                        "target": "speech_send",
                                        "lang": if st.prefs.voice_lang.is_empty() { "en-US" } else { st.prefs.voice_lang.as_str() },
                                    }).to_string();
                                    let _ = crate::android_jni::dispatch_android_cmd("voice_listen", &pay);
                                }
                                #[cfg(not(target_os = "android"))]
                                st.send_rpc(RpcCmd::VoiceListen {
                                    target: "speech_send".into(),
                                    stt_provider: st.prefs.stt_provider.clone(),
                                    stt_model: st.prefs.stt_model.clone(),
                                    lang: st.prefs.voice_lang.clone(),
                                    sarvam_key: st.prefs.sarvam_key.clone(),
                                    seconds: 6,
                                });
                            }
                        }),
                )
                .child(
                    ctrl_btn("call-end", &IC_CLOSE, "End", red(), white())
                        .on_press(|st: &mut DesktopState| {
                            st.overlays.call_mode_open = false;
                            if st.live_running {
                                st.send_rpc(RpcCmd::LiveStop);
                            }
                            if st.voice_busy {
                                st.voice_busy = false;
                                #[cfg(target_os = "android")]
                                let _ = crate::android_jni::dispatch_android_cmd("voice_stop", "{}");
                            }
                            play_cue(st, "done");
                        }),
                ),
        )
}
