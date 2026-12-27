//! Chat & Swarm views matching Android (`Chat | Swarm` segmented toggle, Chakra orb empty state,
//! interactive constellation orbit, and warm-charcoal composer).

use rune::{El, ScrollSpec, Shape, Tx, col, el, icon, row, text_input};

use crate::hud::render_chakra_orb;
use crate::models::ChatMessage;
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::swarm_view::worker_color;
use crate::components::status_badge;
use crate::icons::{IC_FOLDER, IC_SHIELD};
use crate::models::ActiveTab;
use crate::theme::{
    accent, bg, border, divider, green, IC_CLOSE, IC_MENU, IC_MIC, IC_NEW, IC_PANEL, IC_PIN,
    IC_PLUS, IC_SEND, IC_STOP, IC_WAVEFORM, ink, muted, red, surface, surface_alt, text_col,
    white, card, chip_row, icon_btn, input_box, lbl, lbl_b, pill_badge, primary_pill,
    secondary_pill, section_label, status_dot,
};

fn send_composer(s: &mut DesktopState, tx: &mut Tx) {
    let prompt = s.composer.text.trim().to_string();
    if prompt.is_empty() || s.prompt_busy {
        return;
    }
    let atts = std::mem::take(&mut s.pending_attachments);
    let display = if atts.is_empty() {
        prompt.clone()
    } else {
        let names = atts.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        format!("{prompt}\n[Attached: {names}]")
    };
    s.messages.push(ChatMessage { from_user: true, text: display, meta: String::new(), turn_id: 0 });
    s.composer.clear();
    s.prompt_busy = true;
    let ag = s.active_agent();
    let pid = s.active_project_id.clone();
    s.send_rpc(RpcCmd::SendPrompt { text: prompt, agent: ag, project_id: pid, attachments: atts });
    tx.scroll_to_bottom("chat-messages");
}

fn render_header(s: &DesktopState) -> El {
    let is_swarm = s.chat_mode == "swarm";
    let toggle = row()
        .padding(3.0)
        .radius(999.0)
        .fill(surface())
        .border(1.0, border())
        .gap(2.0)
        .child(
            el().key("mode-chat")
                .role("button")
                .px(14.0)
                .py(5.0)
                .radius(999.0)
                .fill(if !is_swarm { white() } else { surface() })
                .child(crate::theme::lbl_b("Chat", 12.0, if !is_swarm { ink() } else { muted() }))
                .on_press(|st: &mut DesktopState| { st.chat_mode = "chat".into(); }),
        )
        .child(
            el().key("mode-swarm")
                .role("button")
                .px(14.0)
                .py(5.0)
                .radius(999.0)
                .fill(if is_swarm { white() } else { surface() })
                .child(crate::theme::lbl_b("Swarm", 12.0, if is_swarm { ink() } else { muted() }))
                .on_press(|st: &mut DesktopState| { st.chat_mode = "swarm".into(); }),
        );

    let right_actions = row()
        .center_y()
        .gap(6.0)
        .child(if !s.active_session_id.is_empty() {
            let sid = s.active_session_id.clone();
            let next_pin = !s.active_session_pinned;
            row().gap(6.0).center_y()
                .child(icon_btn("hdr-pin", &IC_PIN, 34.0, if s.active_session_pinned { surface() } else { surface_alt() }, if s.active_session_pinned { accent() } else { muted() })
                    .on_press(move |st: &mut DesktopState| {
                        st.active_session_pinned = next_pin;
                        st.send_rpc(RpcCmd::PinSession { id: sid.clone(), pinned: next_pin });
                    }))
                .child(icon_btn("hdr-mem", &IC_PANEL, 34.0, if s.session_panel_open { white() } else { surface_alt() }, if s.session_panel_open { ink() } else { text_col() })
                    .on_press(|st: &mut DesktopState| { st.session_panel_open = !st.session_panel_open; }))
        } else { el() })
        .child(
            icon_btn("hdr-new-chat", &IC_NEW, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                st.clear_active_session();
                st.chat_mode = "chat".into();
                st.send_rpc(RpcCmd::NewSession { project_id: st.active_project_id.clone() });
            }),
        );

    // Pin order in Rune is `(left, top, right, bottom)`: toggle sits at exact 50% regardless of right icon count.
    el().w_full()
        .h(56.0)
        .child(
            el().pin(Some(18.0), Some(0.0), Some(18.0), Some(0.0))
                .center()
                .child(toggle),
        )
        .child(
            el().pin(Some(18.0), Some(0.0), None, Some(0.0))
                .center_y()
                .child(
                    icon_btn("toggle-sidebar", &IC_MENU, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                        st.sidebar_open = !st.sidebar_open;
                    }),
                ),
        )
        .child(
            el().pin(None, Some(0.0), Some(18.0), Some(0.0))
                .center_y()
                .child(right_actions),
        )
}

fn render_session_memory_bar(s: &DesktopState) -> El {
    let sid_ren = s.active_session_id.clone();
    let sid_sum = s.active_session_id.clone();
    let sid_note = s.active_session_id.clone();
    let sid_exp = s.active_session_id.clone();

    let mut notes_col = col().w_full().gap(4.0);
    for (i, n) in s.active_session_notes.iter().enumerate() {
        let sid_rm = s.active_session_id.clone();
        notes_col = notes_col.child(
            row().w_full().center_y().gap(6.0).px(10.0).py(5.0).radius(8.0).fill(bg()).border(1.0, border())
                .child(lbl(n.clone(), 12.0, text_col()).grow(1.0))
                .child(secondary_pill(format!("mem-rm-{i}"), "×", muted()).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::UpdateSessionMemory { id: sid_rm.clone(), summary: None, add_note: None, remove_note_idx: Some(i) });
                })),
        );
    }

    el().w_full().px(24.0).pb(8.0).child(
        card()
            .child(row().w_full().center_y().gap(8.0)
                .child(section_label("SESSION & MEMORY").grow(1.0))
                .child(secondary_pill("sess-export", "Export MD", accent()).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::ExportSession(sid_exp.clone()));
                }))
                .child(icon_btn("sess-panel-x", &IC_CLOSE, 26.0, surface_alt(), muted()).on_press(|st: &mut DesktopState| {
                    st.session_panel_open = false;
                })))
            .child(row().w_full().gap(8.0).center_y()
                .child(input_box(&s.sess_rename_in, "sess-ren-in", "Title", "Session title").grow(1.0)
                    .on_edit(|st: &mut DesktopState| &mut st.sess_rename_in))
                .child(secondary_pill("sess-ren-btn", "Rename", text_col()).on_press(move |st: &mut DesktopState| {
                    let t = st.sess_rename_in.text.trim().to_string();
                    if !t.is_empty() {
                        st.active_session_title = t.clone();
                        st.send_rpc(RpcCmd::RenameSession { id: sid_ren.clone(), title: t });
                    }
                })))
            .child(row().w_full().gap(8.0).center_y()
                .child(input_box(&s.sess_summary_in, "sess-sum-in", "Summary", "Persistent memory summary…").grow(1.0)
                    .on_edit(|st: &mut DesktopState| &mut st.sess_summary_in))
                .child(primary_pill("sess-sum-save", "Save").on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::UpdateSessionMemory {
                        id: sid_sum.clone(),
                        summary: Some(st.sess_summary_in.text.trim().to_string()),
                        add_note: None, remove_note_idx: None,
                    });
                })))
            .child(notes_col)
            .child(row().w_full().gap(8.0).center_y()
                .child(input_box(&s.sess_note_in, "sess-note-in", "Add note", "Pin a note for future turns…").grow(1.0)
                    .on_edit(|st: &mut DesktopState| &mut st.sess_note_in))
                .child(secondary_pill("sess-note-add", "Add", green()).on_press(move |st: &mut DesktopState| {
                    let n = st.sess_note_in.text.trim().to_string();
                    if !n.is_empty() {
                        st.sess_note_in.clear();
                        st.send_rpc(RpcCmd::UpdateSessionMemory {
                            id: sid_note.clone(), summary: None, add_note: Some(n), remove_note_idx: None,
                        });
                    }
                }))),
    )
}

fn render_swarm_constellation(s: &DesktopState) -> El {
    let mut grid = row().w_full().flex_wrap().center().gap(14.0).px(24.0);
    if s.workers.is_empty() {
        return col()
            .w_full()
            .grow(1.0)
            .center()
            .gap(16.0)
            .child(render_chakra_orb("IDLE", s.now, 72.0))
            .child(crate::theme::lbl_b("No active swarm workers", 15.0, text_col()))
            .child(crate::theme::lbl("Spawn crew agents from chat or configure defaults in Settings → Swarm.", 12.5, muted()));
    }
    for w in &s.workers {
        let dot_c = worker_color(&w.status);
        let agent = w.agent.clone();
        let wid = w.id.clone();
        grid = grid.child(
            col()
                .key(format!("swarm-node-{wid}"))
                .role("button")
                .w(180.0)
                .padding(14.0)
                .radius(16.0)
                .fill(surface())
                .border(1.0, dot_c)
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(status_dot(dot_c, 9.0))
                        .child(crate::theme::lbl_b(w.id.clone(), 13.0, white()).grow(1.0)),
                )
                .child(crate::theme::lbl(format!("{} · {}", w.agent, w.status), 11.5, muted()))
                .on_press(move |st: &mut DesktopState| {
                    st.active_agent_override = agent.clone();
                    st.chat_mode = "chat".into();
                    st.show_toast(format!("Switched to {wid} ({agent})"));
                }),
        );
    }

    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(24.0)
        .child(render_chakra_orb("PROCESSING", s.now, 84.0))
        .child(crate::theme::lbl_b(format!("Primary Agent · {}", s.active_agent()), 13.5, white()))
        .child(grid)
        .child(crate::theme::lbl("Click any worker node to open its chat context", 11.5, muted()))
}

fn render_messages(s: &DesktopState) -> El {
    if s.messages.is_empty() {
        return col()
            .w_full()
            .grow(1.0)
            .center()
            .gap(14.0)
            .child(render_chakra_orb(&s.voice_state, s.now, 64.0))
            .child(crate::theme::lbl_b("How can I help?", 22.0, white()))
            .child(
                crate::theme::lbl(if s.online {
                    format!("{} ready · press Enter to send", s.active_agent())
                } else {
                    "Daemon offline — configure endpoint in Settings → Device".into()
                }, 12.5, if s.online { muted() } else { accent() }),
            );
    }

    let mut list = col().w_full().gap(14.0).py(16.0).px(28.0);
    for (i, m) in s.messages.iter().enumerate() {
        if m.from_user {
            list = list.child(
                row().w_full().child(el().grow(1.0)).child(
                    el().key(format!("msg-{i}"))
                        .max_w(640.0)
                        .px(16.0)
                        .py(11.0)
                        .radius(18.0)
                        .fill(surface_alt())
                        .border(1.0, border())
                        .child(crate::theme::lbl(m.text.clone(), 14.0, text_col()).wrap().w_full()),
                ),
            );
        } else {
            let txt = m.text.clone();
            list = list.child(
                col()
                    .key(format!("msg-{i}"))
                    .w_full()
                    .gap(6.0)
                    .child(crate::theme::lbl(m.text.clone(), 14.0, text_col()).wrap().w_full())
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(if !m.meta.is_empty() { pill_badge(m.meta.clone(), muted(), surface()) } else { el() })
                            .child(
                                el().key(format!("copy-{i}"))
                                    .role("button")
                                    .px(8.0)
                                    .py(3.0)
                                    .child(crate::theme::lbl("Copy", 11.0, muted()))
                                    .on_press(move |_: &mut DesktopState, tx: &mut Tx| {
                                        tx.copy(txt.clone());
                                    }),
                            ),
                    ),
            );
        }
    }
    if s.prompt_busy {
        list = list.child(crate::theme::lbl("Thinking…", 12.5, muted()));
    }

    col()
        .key("chat-messages")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .child(list)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Fixed-width capsule ring-buffer waveform reflecting real mic RMS dBFS levels.
/// Silent bars collapse to `bar_w × bar_w` dots along the centerline (matching the target UI).
fn render_inline_waveform(levels: &[f32]) -> El {
    let bars = 92usize;
    let bar_w = 2.6f32;
    let gap = 3.8f32;
    let slot = bar_w + gap;
    let w = bars as f32 * slot;
    let h = 32.0f32;
    let cy = h * 0.5;
    let start = levels.len().saturating_sub(bars);
    let pad = bars.saturating_sub(levels.len());

    let mut shape = Shape::new().view_box(w, h);
    for i in 0..bars {
        let raw = if i < pad { 0.0 } else { levels[start + (i - pad)].clamp(0.0, 1.0) };
        let edge = smoothstep(0.0, 6.0, i as f32).min(smoothstep(0.0, 6.0, (bars - 1 - i) as f32));
        let amp = raw * (0.30 + 0.70 * edge);
        let bh = (amp * (h - 4.0)).max(bar_w);
        let left = i as f32 * slot + gap * 0.5;
        let alpha = (0.28 + 0.68 * amp) * (0.16 + 0.84 * edge);
        shape = shape.rounded_rect([left, cy - bh * 0.5, bar_w, bh], bar_w * 0.5, text_col().alpha(alpha));
    }
    el().key("comp-inline-wave").grow(1.0).min_w(0.0).h(h).center()
        .child(el().w(w).h(h).shape(shape))
}

pub fn render_chat_view(s: &DesktopState) -> El {
    let has_content = !s.composer.text.trim().is_empty() || !s.pending_attachments.is_empty();
    let composer = if s.voice_busy {
        row()
            .key("chat-composer-pill")
            .w_full()
            .max_w(820.0)
            .h(58.0)
            .padding(10.0)
            .gap(10.0)
            .radius(29.0)
            .fill(surface())
            .border(1.0, border())
            .center_y()
            .child(
                icon_btn("comp-voice-cancel", &IC_CLOSE, 36.0, surface_alt(), text_col())
                    .on_press(|st: &mut DesktopState| {
                        st.voice_busy = false;
                        st.mic_levels.clear();
                        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
                    }),
            )
            .child(render_inline_waveform(&s.mic_levels))
            .child(
                icon_btn("comp-voice-stop", &IC_STOP, 36.0, surface_alt(), white())
                    .on_press(|st: &mut DesktopState| {
                        st.voice_busy = false;
                        st.mic_levels.clear();
                        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
                    }),
            )
            .child(
                el().key("comp-voice-send")
                    .role("button")
                    .w(36.0)
                    .h(36.0)
                    .radius(18.0)
                    .fill(accent())
                    .center()
                    .child(icon(&IC_SEND, 17.0).color(rune::Color::WHITE))
                    .on_press(|st: &mut DesktopState| {
                        st.voice_busy = false;
                        st.mic_levels.clear();
                        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
                    }),
            )
    } else {
        let (primary_ic, primary_bg, primary_fg) = if s.prompt_busy {
            (&IC_STOP, red(), rune::Color::WHITE)
        } else if has_content {
            (&IC_SEND, white(), ink())
        } else if s.live_running {
            (&IC_STOP, accent(), rune::Color::WHITE)
        } else {
            (&IC_WAVEFORM, white(), ink())
        };
        row()
            .key("chat-composer-pill")
            .w_full()
            .max_w(820.0)
            .h(58.0)
            .padding(10.0)
            .gap(8.0)
            .radius(29.0)
            .fill(surface())
            .border(1.0, border())
            .center_y()
            .child(
                icon_btn("comp-attach", &IC_PLUS, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::PickFile { target: "chat_attach".into() });
                }),
            )
            .child(
                text_input(&s.composer, rune::tok::type_::BODY)
                    .key("chat-composer").py(9.0)
                    .label("Message Vayu")
                    .placeholder(format!("Message {}…", s.active_agent()), muted())
                    .color(text_col())
                    .grow(1.0)
                    .on_edit(|st: &mut DesktopState| &mut st.composer)
                    .on_submit(send_composer),
            )
            .child(
                icon_btn("comp-mic", &IC_MIC, 34.0, surface_alt(), text_col())
                    .on_press(|st: &mut DesktopState| {
                        if st.voice_busy { return; }
                        st.voice_busy = true;
                        st.send_rpc(RpcCmd::VoiceListen {
                            target: "composer".into(),
                            stt_provider: st.prefs.stt_provider.clone(),
                            stt_model: st.prefs.stt_model.clone(),
                            lang: st.prefs.voice_lang.clone(),
                            sarvam_key: st.prefs.sarvam_key.clone(),
                            seconds: 4,
                        });
                    }),
            )
            .child(
                el().key("comp-primary")
                    .role("button")
                    .w(36.0)
                    .h(36.0)
                    .radius(18.0)
                    .fill(primary_bg)
                    .center()
                    .child(icon(primary_ic, 17.0).color(primary_fg))
                    .on_press(|st: &mut DesktopState, tx: &mut Tx| {
                        let has_text = !st.composer.text.trim().is_empty() || !st.pending_attachments.is_empty();
                        if st.prompt_busy {
                            st.send_rpc(RpcCmd::AbortRun);
                            st.prompt_busy = false;
                        } else if has_text {
                            send_composer(st, tx);
                        } else if st.live_running {
                            st.send_rpc(RpcCmd::LiveStop);
                        } else {
                            st.send_rpc(RpcCmd::LiveStart);
                        }
                    }),
            )
    };

    let proj_label = if s.active_project_id.is_empty() {
        "No project".to_string()
    } else {
        s.projects.iter().find(|p| p.id == s.active_project_id).map(|p| p.name.clone()).unwrap_or_else(|| "Project".into())
    };
    let gate_mode = s.app_config.pointer("/gate/mode").and_then(serde_json::Value::as_str).unwrap_or("smart");
    let selector_strip = row()
        .w_full()
        .max_w(820.0)
        .pt(8.0)
        .px(8.0)
        .center_y()
        .gap(8.0)
        .child(
            row().key("comp-proj-chip").role("button").px(9.0).py(4.0).radius(8.0).gap(5.0).center_y()
                .fill(surface_alt())
                .child(icon(&IC_FOLDER, 12.5).color(muted()))
                .child(lbl(proj_label, 11.4, text_col()))
                .on_press(|st: &mut DesktopState| { st.active_tab = ActiveTab::Projects; }),
        )
        .child(el().grow(1.0))
        .child(
            el().key("comp-agent-chip").role("button")
                .child(status_badge(s.active_agent(), text_col(), surface_alt()))
                .on_press(|st: &mut DesktopState| {
                    st.active_tab = ActiveTab::Settings;
                    st.settings_tab = crate::models::SettingsSubTab::Agents;
                }),
        )
        .child(
            row().key("comp-gate-chip").role("button").px(9.0).py(4.0).radius(8.0).gap(5.0).center_y()
                .fill(surface_alt())
                .child(icon(&IC_SHIELD, 12.5).color(if gate_mode == "strict" { accent() } else { muted() }))
                .child(lbl(format!("Gate: {gate_mode}"), 11.2, muted()))
                .on_press(|st: &mut DesktopState| {
                    st.active_tab = ActiveTab::Settings;
                    st.settings_tab = crate::models::SettingsSubTab::Safety;
                }),
        );

    let confirm_banner = if let Some((req_id, summary, reason)) = &s.pending_confirm {
        let id_yes = req_id.clone();
        let id_no = req_id.clone();
        el().w_full().max_w(820.0).pb(8.0).child(
            row().w_full().padding(12.0).radius(12.0).fill(surface()).border(1.0, accent()).center_y().gap(10.0)
                .child(icon(&IC_SHIELD, 18.0).color(accent()))
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(lbl_b(format!("Confirm action: {summary}"), 12.8, white()))
                        .child(lbl(reason.clone(), 11.3, muted())),
                )
                .child(secondary_pill("chat-conf-deny", "Deny", red()).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::ConfirmReply { req_id: id_no.clone(), approved: false });
                    st.pending_confirm = None;
                }))
                .child(primary_pill("chat-conf-allow", "Allow").on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::ConfirmReply { req_id: id_yes.clone(), approved: true });
                    st.pending_confirm = None;
                })),
        )
    } else {
        el()
    };

    let att_strip = if s.pending_attachments.is_empty() {
        el()
    } else {
        let mut r = chip_row().max_w(820.0).pb(6.0);
        for (i, a) in s.pending_attachments.iter().enumerate() {
            let kb = (a.bytes / 1024).max(1);
            r = r.child(
                row().key(format!("att-{i}")).px(10.0).py(4.0).radius(999.0)
                    .fill(surface_alt()).border(1.0, border()).center_y().gap(6.0)
                    .child(lbl_b(format!("{} ({kb}KB)", a.name), 11.0, text_col()))
                    .child(el().key(format!("att-rm-{i}")).role("button").child(lbl("×", 12.0, red()))
                        .on_press(move |st: &mut DesktopState| {
                            if i < st.pending_attachments.len() { st.pending_attachments.remove(i); }
                        })),
            );
        }
        el().w_full().center().child(r)
    };

    let _ = divider();
    let is_empty_chat = s.chat_mode != "swarm" && s.messages.is_empty() && !s.voice_busy;
    if is_empty_chat {
        // Reference Image 10: center greeting + composer + subtle selector strip together.
        return col()
            .w_full()
            .h_full()
            .fill(bg())
            .child(render_header(s))
            .child(if s.session_panel_open && !s.active_session_id.is_empty() { render_session_memory_bar(s) } else { el() })
            .child(
                col().w_full().grow(1.0).center().px(24.0).pb(48.0).gap(16.0)
                    .child(render_chakra_orb(&s.voice_state, s.now, 60.0))
                    .child(lbl_b("How can I help?", 24.0, white()))
                    .child(confirm_banner)
                    .child(att_strip)
                    .child(composer)
                    .child(selector_strip),
            );
    }

    col()
        .w_full()
        .h_full()
        .fill(bg())
        .child(render_header(s))
        .child(if s.session_panel_open && !s.active_session_id.is_empty() { render_session_memory_bar(s) } else { el() })
        .child(if s.chat_mode == "swarm" { render_swarm_constellation(s) } else { render_messages(s) })
        .child(
            col().w_full().px(24.0).pb(16.0).pt(6.0).center()
                .child(confirm_banner)
                .child(att_strip)
                .child(composer)
                .child(selector_strip),
        )
}
