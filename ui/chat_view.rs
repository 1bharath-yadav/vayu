//! Chat & Swarm views matching Android (`Chat | Swarm` segmented toggle, Chakra orb empty state,
//! interactive constellation orbit, and warm-charcoal composer).

use rune::{El, ScrollSpec, Tx, col, el, icon, row};

use crate::composer::{COMPOSER_MAX_W, render_composer};
use crate::composer_cards::render_attachment_strip;
use crate::hud::render_chakra_orb;
use crate::icons::{IC_COPY, IC_QUOTE, IC_SEARCH, IC_SHIELD};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::swarm_view::worker_color;
use crate::theme::{
    accent, bg, border, green, IC_CLOSE, IC_MENU, IC_NEW, ink, muted, red,
    surface, surface_alt, text_col, white, card, icon_btn, input_box, lbl, lbl_b,
    primary_pill, secondary_pill, section_label, status_dot,
};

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
        .child(if !s.messages.is_empty() && s.chat_mode != "swarm" {
            icon_btn(
                "hdr-find",
                &IC_SEARCH,
                34.0,
                if s.overlays.find_bar.open { white() } else { surface_alt() },
                if s.overlays.find_bar.open { ink() } else { text_col() },
            )
            .on_press(|st: &mut DesktopState| {
                st.overlays.find_bar.open = !st.overlays.find_bar.open;
                if !st.overlays.find_bar.open {
                    st.overlays.find_bar.query.clear();
                }
            })
        } else { el() })
        .child(
            icon_btn("hdr-new-chat", &IC_NEW, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                st.clear_active_session();
                st.chat_mode = "chat".into();
                st.send_rpc(RpcCmd::NewSession { project_id: st.active_project_id.clone() });
            }),
        )
        .child(
            el().key("hdr-more")
                .role("button")
                .w(34.0)
                .h(34.0)
                .radius(17.0)
                .fill(if s.overlays.session_menu_open { white() } else { surface_alt() })
                .border(1.0, border())
                .center()
                .child(lbl_b("⋮", 16.0, if s.overlays.session_menu_open { ink() } else { text_col() }))
                .on_press(|st: &mut DesktopState| {
                    st.overlays.session_menu_open = !st.overlays.session_menu_open;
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
            .px(24.0)
            .center()
            .gap(16.0)
            .child(render_chakra_orb("IDLE", s.now, 72.0))
            .child(crate::theme::lbl_b("No active swarm workers", 15.0, text_col()))
            .child(crate::theme::lbl("Spawn crew agents from chat or configure defaults in Settings → Swarm.", 12.5, muted()).wrap());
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

fn render_messages(s: &DesktopState, win_w: f32) -> El {
    let side_pad = if win_w > 0.0 && win_w < 600.0 { 16.0 } else { 20.0 };
    let bubble_max_w = if win_w > 0.0 {
        (win_w - side_pad * 2.0 - 44.0).clamp(180.0, 620.0)
    } else {
        620.0
    };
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
                }, 12.5, if s.online { muted() } else { accent() }).wrap(),
            );
    }

    let find_hits = if s.overlays.find_bar.open { crate::find_bar::matching_indices(s) } else { Vec::new() };
    let active_hit = (!find_hits.is_empty()).then(|| find_hits[s.overlays.find_bar.active_idx % find_hits.len()]);
    let mut list = col().w_full().min_w(0.0).gap(14.0).py(16.0).px(side_pad);
    for (i, m) in s.messages.iter().enumerate() {
        let is_hit = find_hits.contains(&i);
        let is_active_hit = active_hit == Some(i);
        if m.from_user {
            let mut bubble_col = col().w_full().min_w(0.0).gap(6.0);
            if !m.attachments.is_empty() {
                bubble_col = bubble_col.child(
                    row().w_full().min_w(0.0).child(el().grow(1.0).min_w(0.0)).child(
                        render_attachment_strip(&m.attachments, 0, s.now, false).max_w(bubble_max_w).min_w(0.0),
                    ),
                );
            }
            if !m.text.is_empty() {
                let bubble_txt = m.text.replace("**", "").replace("__", "").replace('`', "");
                bubble_col = bubble_col.child(
                    row().w_full().min_w(0.0).child(el().grow(1.0).min_w(0.0)).child(
                        el().key(format!("msg-{i}"))
                            .max_w(bubble_max_w)
                            .min_w(0.0)
                            .px(14.0)
                            .py(10.0)
                            .radius(16.0)
                            .fill(surface_alt())
                            .border(if is_active_hit { 1.5 } else { 1.0 }, if is_hit { accent() } else { border() })
                            .child(lbl(bubble_txt, 14.0, text_col()).wrap().w_full()),
                    ),
                );
            }
            list = list.child(bubble_col);
        } else {
            let txt = m.text.clone();
            let q_txt = m.text.clone();
            let q_role = if m.meta.is_empty() { "assistant".to_string() } else { m.meta.clone() };
            let openui_on = s.orch.ui_mode == "openui"
                || s.skills.iter().any(|sk| sk.id == "ui-openui" && sk.enabled);
            list = list.child(
                col()
                    .key(format!("msg-{i}"))
                    .w_full()
                    .min_w(0.0)
                    .gap(6.0)
                    .child(crate::chat_render::render_assistant_message(&m.text, openui_on, i))
                    .child(
                        row()
                            .w_full()
                            .flex_wrap()
                            .gap(10.0)
                            .center_y()
                            .pt(2.0)
                            .child(if !m.meta.is_empty() && m.meta != "streaming…" {
                                lbl_b(m.meta.clone(), 11.0, muted())
                            } else {
                                el()
                            })
                            .child({
                                let is_last_reply = i + 1 == s.messages.len();
                                if is_last_reply && s.last_msg_usage_tok > 0 {
                                    lbl(format!("{} tok", s.last_msg_usage_tok), 11.0, muted())
                                } else {
                                    let est_tok = (m.text.chars().count() + 3) / 4;
                                    if est_tok > 0 { lbl(format!("~{est_tok} tok"), 11.0, muted()) } else { el() }
                                }
                            })
                            .child(
                                row().key(format!("copy-{i}")).role("button").px(6.0).py(2.0).radius(6.0).gap(4.0).center_y()
                                    .child(icon(&IC_COPY, 12.0).color(muted()))
                                    .child(lbl("Copy", 11.0, muted()))
                                    .on_press(move |st: &mut DesktopState, tx: &mut Tx| {
                                        tx.copy(txt.clone());
                                        st.show_toast("Copied reply");
                                    }),
                            )
                            .child(
                                row().key(format!("quote-{i}")).role("button").px(6.0).py(2.0).radius(6.0).gap(4.0).center_y()
                                    .child(icon(&IC_QUOTE, 12.0).color(muted()))
                                    .child(lbl("Quote", 11.0, muted()))
                                    .on_press(move |st: &mut DesktopState| {
                                        let snip: String = q_txt.chars().take(180).collect();
                                        st.quoted_reply = Some((q_role.clone(), snip));
                                    }),
                            ),
                    ),
            );
        }
    }
    if s.prompt_busy {
        let ag = s.active_agent();
        let streaming = s.messages.last().filter(|m| !m.from_user && m.meta == "streaming…");
        let has_running_tool = s.live_tools.iter().any(|(_, _, st)| st != "completed" && st != "done");
        let status_txt = if streaming.is_some() {
            "Receiving"
        } else if has_running_tool {
            "Working"
        } else {
            "Thinking"
        };
        let live_tok = if s.live_usage_tok > 0 {
            s.live_usage_tok
        } else {
            streaming.map(|m| ((m.text.chars().count() + 3) / 4) as u64).unwrap_or(0)
        };
        let elapsed = if s.prompt_started_at > 0.0 && s.now >= s.prompt_started_at {
            s.now - s.prompt_started_at
        } else {
            0.0
        };
        let mut status_row = row().key("thinking-row").w_full().min_w(0.0).flex_wrap().center_y().gap(8.0).py(4.0)
            .child(crate::opencode_anim::soft_radar_spinner(s.now, 16.0, accent()))
            .child(crate::opencode_anim::activity_shimmer(status_txt, s.now))
            .child(if streaming.is_some() { crate::opencode_anim::streaming_cursor(s.now) } else { el() })
            .child(lbl(ag, 11.5, muted()));
        if elapsed >= 0.1 {
            status_row = status_row.child(lbl(format!("{elapsed:.1}s"), 11.5, muted()));
        }
        if s.live_usage_tok > 0 {
            status_row = status_row.child(lbl(format!("{live_tok} tok"), 11.5, muted()));
        } else if live_tok > 0 {
            status_row = status_row.child(lbl(format!("~{live_tok} tok"), 11.5, muted()));
        }
        status_row = status_row.child(el().grow(1.0).min_w(0.0)).child(
            el().key("thinking-stop").role("button").px(8.0).py(3.0).radius(6.0).fill(surface_alt())
                .child(lbl("Stop", 11.0, red()))
                .on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::AbortRun);
                    st.prompt_busy = false;
                }),
        );
        let mut activity = col().w_full().min_w(0.0).gap(5.0)
            .child(crate::opencode_anim::indeterminate_bar(s.now, accent()))
            .child(status_row);
        if !s.live_thought.trim().is_empty() {
            let tail: String = s.live_thought.trim().chars().rev().take(160).collect::<String>().chars().rev().collect();
            activity = activity.child(
                row().w_full().min_w(0.0).px(10.0).py(6.0).radius(8.0).fill(surface()).gap(8.0)
                    .child(el().w(2.0).grow(0.0).min_h(14.0).radius(1.0).fill(accent().alpha(0.55)))
                    .child(lbl(tail, 11.2, muted()).grow(1.0).min_w(0.0).wrap()),
            );
        }
        if !s.live_tools.is_empty() {
            let mut tc_col = col().w_full().min_w(0.0).gap(3.0);
            for (tid, title, status) in s.live_tools.iter().rev().take(4).rev() {
                let done = status == "completed" || status == "done";
                tc_col = tc_col.child(
                    row().key(format!("live-tc-{tid}")).w_full().min_w(0.0).px(10.0).py(5.0).radius(7.0).fill(surface()).center_y().gap(8.0)
                        .child(if done {
                            status_dot(green(), 6.5)
                        } else {
                            crate::opencode_anim::soft_radar_spinner(s.now, 14.0, accent())
                        })
                        .child(lbl(title.clone(), 11.4, text_col()).grow(1.0).min_w(0.0).wrap())
                        .child(lbl(status.clone(), 10.6, muted())),
                );
            }
            activity = activity.child(tc_col);
        }
        list = list.child(activity);
    }

    col()
        .key("chat-messages")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .child(list)
}

pub fn render_chat_view(s: &DesktopState, win_w: f32) -> El {
    let side_pad = if win_w > 0.0 && win_w < 600.0 { 16.0 } else { 24.0 };
    let confirm_banner = if let Some((req_id, summary, reason, confirm_id)) = &s.pending_confirm {
        let id_yes = req_id.clone();
        let id_no = req_id.clone();
        let cid_yes = confirm_id.clone();
        let cid_no = confirm_id.clone();
        el().w_full().max_w(COMPOSER_MAX_W).pb(8.0).child(
            row().w_full().padding(12.0).radius(12.0).fill(surface()).border(1.0, accent()).center_y().gap(10.0)
                .child(icon(&IC_SHIELD, 18.0).color(accent()))
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(lbl_b(format!("Confirm action: {summary}"), 12.8, white()))
                        .child(lbl(reason.clone(), 11.3, muted())),
                )
                .child(secondary_pill("chat-conf-deny", "Deny", red()).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::ConfirmReply { req_id: id_no.clone(), confirm_id: cid_no.clone(), approved: false });
                    st.pending_confirm = None;
                }))
                .child(primary_pill("chat-conf-allow", "Allow").on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::ConfirmReply { req_id: id_yes.clone(), confirm_id: cid_yes.clone(), approved: true });
                    st.pending_confirm = None;
                })),
        )
    } else {
        el()
    };

    let is_empty_chat = s.chat_mode != "swarm" && s.messages.is_empty();
    let base = if is_empty_chat {
        col()
            .w_full()
            .h_full()
            .fill(bg())
            .child(render_header(s))
            .child(if s.session_panel_open && !s.active_session_id.is_empty() { render_session_memory_bar(s) } else { el() })
            .child(
                col().w_full().grow(1.0).center().px(side_pad).pb(48.0).gap(16.0)
                    .child(render_chakra_orb(&s.voice_state, s.now, 60.0))
                    .child(lbl_b("How can I help?", 24.0, white()))
                    .child(confirm_banner)
                    .child(render_composer(s, true)),
            )
    } else {
        col()
            .w_full()
            .h_full()
            .fill(bg())
            .child(render_header(s))
            .child(crate::find_bar::render_find_bar(s))
            .child(if s.session_panel_open && !s.active_session_id.is_empty() { render_session_memory_bar(s) } else { el() })
            .child(if s.chat_mode == "swarm" { render_swarm_constellation(s) } else { render_messages(s, win_w) })
            .child(
                col().w_full().px(side_pad).pb(10.0).pt(6.0).center()
                    .child(confirm_banner)
                    .child(render_composer(s, false)),
            )
    };

    base
}
