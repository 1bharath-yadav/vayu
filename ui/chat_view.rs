//! Chat & Swarm views matching Android (`Chat | Swarm` segmented toggle, Chakra orb empty state,
//! interactive constellation orbit, and warm-charcoal composer).

use rune::{El, ScrollSpec, Tx, col, el, icon, row};

use crate::composer::{COMPOSER_MAX_W, render_composer};
use crate::composer_cards::render_attachment_strip;
use crate::hud::render_chakra_orb;
use crate::icons::{IC_CHEVRON, IC_CHEVRON_DOWN, IC_COPY, IC_QUOTE, IC_SEARCH, IC_SHIELD};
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
        .padding(2.0)
        .radius(999.0)
        .fill(surface())
        .border(1.0, border())
        .gap(2.0)
        .child(
            el().key("mode-chat")
                .role("button")
                .px(12.0)
                .py(5.0)
                .radius(999.0)
                .fill(if !is_swarm { white() } else { surface() })
                .child(crate::theme::lbl_b("Chat", 12.0, if !is_swarm { ink() } else { muted() }))
                .on_press(|st: &mut DesktopState| { st.chat_mode = "chat".into(); }),
        )
        .child(
            el().key("mode-swarm")
                .role("button")
                .px(12.0)
                .py(5.0)
                .radius(999.0)
                .fill(if is_swarm { white() } else { surface() })
                .child(crate::theme::lbl_b("Swarm", 12.0, if is_swarm { ink() } else { muted() }))
                .on_press(|st: &mut DesktopState| { st.chat_mode = "swarm".into(); }),
        );

    let sidebar_btn = icon_btn("toggle-sidebar", &IC_MENU, 32.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
        st.sidebar_open = !st.sidebar_open;
    });

    let right_actions = row()
        .center_y()
        .gap(4.0)
        .child(if !s.messages.is_empty() && s.chat_mode != "swarm" {
            icon_btn(
                "hdr-find",
                &IC_SEARCH,
                32.0,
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
            icon_btn("hdr-new-chat", &IC_NEW, 32.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                st.clear_active_session();
                st.chat_mode = "chat".into();
                st.send_rpc(RpcCmd::NewSession { project_id: st.active_project_id.clone() });
            }),
        )
        .child(
            el().key("hdr-more")
                .role("button")
                .w(32.0)
                .h(32.0)
                .radius(16.0)
                .fill(if s.overlays.session_menu_open { white() } else { surface_alt() })
                .border(1.0, border())
                .center()
                .child(lbl_b("⋮", 16.0, if s.overlays.session_menu_open { ink() } else { text_col() }))
                .on_press(|st: &mut DesktopState| {
                    st.overlays.session_menu_open = !st.overlays.session_menu_open;
                }),
        );

    // True horizontal centering of `Chat | Swarm` independent of asymmetric left/right controls.
    el().key("hdr-root")
        .w_full()
        .h(56.0)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .child(toggle),
        )
        .child(
            el().pin(Some(12.0), Some(0.0), None, Some(0.0))
                .center_y()
                .child(sidebar_btn),
        )
        .child(
            el().pin(None, Some(0.0), Some(12.0), Some(0.0))
                .center_y()
                .child(right_actions),
        )
}

/// Extract a concise single-word tool name from a raw command or title (never dump full args collapsed).
fn short_tool_label(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return "tool".into();
    }
    let first = t.split_whitespace().next().unwrap_or(t);
    let base = first.rsplit('/').next().unwrap_or(first);
    match base {
        "sh" | "bash" | "zsh" | "fish" | "dash" | "cmd" | "powershell" => "shell".into(),
        _ => base.chars().take(24).collect(),
    }
}

/// Collapsible Thinking chevron independent of tool calls (uses `thinking_expanded` while
/// streaming and `expanded_tools` key `thought-msg-{i}` on settled messages).
fn render_thought_disclosure(
    thought_key: String,
    thought: &str,
    open: bool,
    running: bool,
    now: f64,
) -> El {
    let trimmed = thought.trim();
    if trimmed.is_empty() {
        return el();
    }
    let is_live = thought_key == "live";
    let k_toggle = thought_key.clone();
    let label = if running { "Thinking" } else { "Thought" };
    let hdr = row()
        .key(format!("thought-hdr-{thought_key}"))
        .role("button")
        .self_start()
        .px(8.0)
        .py(4.0)
        .radius(8.0)
        .border(1.0, if open { accent().alpha(0.55) } else { border().alpha(0.0) })
        .fill(if open { surface() } else { surface().alpha(0.0) })
        .center_y()
        .gap(6.0)
        .child(if running {
            crate::opencode_anim::soft_radar_spinner(now, 12.0, accent())
        } else {
            status_dot(muted(), 5.5)
        })
        .child(lbl(label, 11.8, if open { text_col() } else { muted() }))
        .child(icon(if open { &IC_CHEVRON_DOWN } else { &IC_CHEVRON }, 13.0).color(muted()))
        .on_press(move |st: &mut DesktopState| {
            if is_live {
                st.thinking_expanded = !st.thinking_expanded;
            } else if !st.expanded_tools.remove(&k_toggle) {
                st.expanded_tools.insert(k_toggle.clone());
            }
        });

    let mut out = col().w_full().min_w(0.0).gap(5.0).child(hdr);
    if open {
        out = out.child(
            col()
                .w_full()
                .min_w(0.0)
                .px(10.0)
                .py(8.0)
                .radius(10.0)
                .fill(surface())
                .border(1.0, border())
                .child(
                    rune::text(trimmed.to_string())
                        .font(rune::TextStyle::new(11.4, 420.0).lh(16.5))
                        .color(muted())
                        .wrap_anywhere(),
                ),
        );
    }
    out
}

/// OpenCode/ChatGPT-style collapsible tool disclosure: quiet single line when collapsed (`› <tool>`),
/// expands on tap into a bordered inset card with wrapped tool calls.
fn render_tool_disclosure(
    disc_key: String,
    tools: &[(String, String, String)],
    open: bool,
    running: bool,
    now: f64,
) -> El {
    if tools.is_empty() {
        return el();
    }
    let summary = if tools.len() == 1 {
        let name = short_tool_label(&tools[0].1);
        if running { format!("Running {name}") } else { format!("Used {name}") }
    } else {
        let unique: Vec<String> = {
            let mut seen = Vec::new();
            for (_, title, _) in tools {
                let s = short_tool_label(title);
                if !seen.contains(&s) {
                    seen.push(s);
                }
            }
            seen
        };
        if unique.len() == 1 {
            format!("{} {} ({}×)", if running { "Running" } else { "Used" }, unique[0], tools.len())
        } else {
            format!("{} {} tools", if running { "Running" } else { "Used" }, tools.len())
        }
    };

    let k_toggle = disc_key.clone();
    let hdr = row()
        .key(format!("disc-hdr-{disc_key}"))
        .role("button")
        .self_start()
        .px(8.0)
        .py(4.0)
        .radius(8.0)
        .border(1.0, if open { accent().alpha(0.55) } else { border().alpha(0.0) })
        .fill(if open { surface() } else { surface().alpha(0.0) })
        .center_y()
        .gap(6.0)
        .child(if running {
            crate::opencode_anim::soft_radar_spinner(now, 12.0, accent())
        } else {
            status_dot(green(), 5.5)
        })
        .child(lbl(summary, 11.8, if open { text_col() } else { muted() }))
        .child(icon(if open { &IC_CHEVRON_DOWN } else { &IC_CHEVRON }, 13.0).color(muted()))
        .on_press(move |st: &mut DesktopState| {
            if !st.expanded_tools.remove(&k_toggle) {
                st.expanded_tools.insert(k_toggle.clone());
            }
        });

    let mut out = col().w_full().min_w(0.0).gap(5.0).child(hdr);
    if open {
        let mut body = col()
            .w_full()
            .min_w(0.0)
            .px(10.0)
            .py(8.0)
            .radius(10.0)
            .fill(surface())
            .border(1.0, border())
            .gap(6.0);
        for (tid, title, status) in tools {
            let done = status == "completed" || status == "done";
            body = body.child(
                row()
                    .key(format!("tc-detail-{disc_key}-{tid}"))
                    .w_full()
                    .min_w(0.0)
                    .center_y()
                    .gap(8.0)
                    .child(if done {
                        status_dot(green(), 6.0)
                    } else {
                        crate::opencode_anim::soft_radar_spinner(now, 12.0, accent())
                    })
                    .child(
                        rune::text(title.clone())
                            .font(rune::TextStyle::new(11.4, 440.0).mono().lh(16.0))
                            .color(text_col())
                            .grow(1.0)
                            .min_w(0.0)
                            .wrap_anywhere(),
                    )
                    .child(lbl(status.clone(), 10.5, muted())),
            );
        }
        out = out.child(body);
    }
    out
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

fn render_worker_focus_banner(s: &DesktopState) -> El {
    let Some(w) = &s.focused_worker else { return el() };
    let status_lbl = if w.stalled { "stalled" } else { w.status.as_str() };
    let dc = worker_color(status_lbl);
    row()
        .key("worker-focus-banner")
        .w_full()
        .px(14.0)
        .py(8.0)
        .fill(surface())
        .border(1.0, border())
        .center_y()
        .gap(10.0)
        .child(
            el().key("worker-back-btn")
                .role("button")
                .px(10.0)
                .py(5.0)
                .radius(999.0)
                .fill(surface_alt())
                .border(1.0, border())
                .child(lbl_b("← Orchestrator", 11.2, text_col()))
                .on_press(|st: &mut DesktopState| {
                    st.focused_worker = None;
                    st.worker_peek_text.clear();
                    st.worker_peek_loading = false;
                    st.expanded_tools.remove("worker-task");
                    if !st.active_session_id.is_empty() {
                        st.send_rpc(RpcCmd::SwitchSession(st.active_session_id.clone()));
                    } else {
                        st.messages.clear();
                    }
                }),
        )
        .child(icon(crate::icons::agent_icon(&w.agent), 18.0))
        .child(
            col().grow(1.0).min_w(0.0).gap(1.0)
                .child(
                    row().gap(6.0).center_y()
                        .child(status_dot(dc, 7.0))
                        .child(lbl_b(w.id.clone(), 13.0, white())),
                )
                .child(lbl(format!("{} · {}", w.agent, status_lbl), 11.0, muted())),
        )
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
        if m.meta == "link" {
            list = list.child(
                row().key(format!("msg-link-{i}")).w_full().center().py(2.0).child(
                    row().px(10.0).py(4.0).radius(999.0).fill(surface()).border(1.0, border()).center_y().gap(6.0)
                        .child(status_dot(accent(), 6.0))
                        .child(lbl(m.text.clone(), 11.0, muted())),
                ),
            );
        } else if m.from_user {
            let mut bubble_col = col().w_full().min_w(0.0).gap(4.0);
            if !m.sender.is_empty() {
                let is_hub = m.sender == "firstmate" || m.sender == "parent" || m.sender == "orchestrator";
                bubble_col = bubble_col.child(
                    row().w_full().min_w(0.0).child(el().grow(1.0).min_w(0.0)).child(
                        row().gap(5.0).center_y().px(4.0)
                            .child(status_dot(if is_hub { accent() } else { green() }, 5.5))
                            .child(lbl_b(m.sender.clone(), 10.8, muted())),
                    ),
                );
            }
            if !m.attachments.is_empty() {
                bubble_col = bubble_col.child(
                    row().w_full().min_w(0.0).child(el().grow(1.0).min_w(0.0)).child(
                        render_attachment_strip(&m.attachments, 0, s.now, false).max_w(bubble_max_w).min_w(0.0),
                    ),
                );
            }
            if !m.text.is_empty() {
                let cleaned = m.text.replace("**", "").replace("__", "").replace('`', "");
                let is_long = !m.sender.is_empty() && cleaned.chars().count() > 260;
                let ek = format!("msg-exp-{i}");
                let expanded = !is_long || s.expanded_tools.contains(&ek);
                let shown = if expanded {
                    cleaned
                } else {
                    let head: String = cleaned.chars().take(240).collect();
                    format!("{head}…")
                };
                let mut inner = col().w_full().min_w(0.0).gap(6.0).child(lbl(shown, 13.6, text_col()).wrap().w_full());
                if is_long {
                    let ek_c = ek.clone();
                    inner = inner.child(
                        el().key(format!("msg-exp-btn-{i}"))
                            .role("button")
                            .self_start()
                            .on_press(move |st: &mut DesktopState| {
                                if !st.expanded_tools.remove(&ek_c) {
                                    st.expanded_tools.insert(ek_c.clone());
                                }
                            })
                            .child(lbl_b(if expanded { "Show less" } else { "Show full prompt" }, 11.0, accent())),
                    );
                }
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
                            .child(inner),
                    ),
                );
            }
            list = list.child(bubble_col);
        } else if m.meta == "error" && !m.sender.is_empty() {
            list = list.child(
                col().key(format!("msg-err-{i}")).w_full().min_w(0.0).padding(12.0).gap(4.0)
                    .radius(12.0).fill(red().alpha(0.10)).border(1.0, red().alpha(0.42))
                    .child(row().gap(6.0).center_y().child(status_dot(red(), 6.0)).child(lbl_b(format!("{} · stopped", m.sender), 11.2, red())))
                    .child(lbl(m.text.clone(), 12.8, text_col()).wrap().w_full()),
            );
        } else {
            let txt = m.text.clone();
            let q_txt = m.text.clone();
            let has_text = !m.text.trim().is_empty();
            let q_role = if !m.sender.is_empty() { m.sender.clone() } else if m.meta.is_empty() { "assistant".to_string() } else { m.meta.clone() };
            let openui_on = s.orch.ui_mode == "openui"
                || s.skills.iter().any(|sk| sk.id == "ui-openui" && sk.enabled);
            let sender_hdr = if !m.sender.is_empty() {
                let agent_hint = s.focused_worker.as_ref().map(|w| w.agent.as_str()).unwrap_or("opencode");
                let meta_lbl = if !m.meta.is_empty() && m.meta != "streaming…" {
                    format!(" · {}", m.meta)
                } else {
                    String::new()
                };
                row().gap(6.0).center_y()
                    .child(icon(crate::icons::agent_icon(agent_hint), 13.0))
                    .child(lbl_b(m.sender.clone(), 11.2, text_col()))
                    .child(if !meta_lbl.is_empty() { lbl(meta_lbl, 10.8, muted()) } else { el() })
            } else {
                el()
            };
            let mut turn_col = col()
                .key(format!("msg-{i}"))
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .child(sender_hdr)
                .child(if !m.thought.trim().is_empty() {
                    let tk = format!("thought-msg-{i}");
                    let is_open = s.expanded_tools.contains(&tk);
                    render_thought_disclosure(tk, &m.thought, is_open, false, s.now)
                } else {
                    el()
                })
                .child(if !m.tools.is_empty() {
                    let dk = format!("msg-{i}");
                    let is_open = s.expanded_tools.contains(&dk);
                    render_tool_disclosure(dk, &m.tools, is_open, false, s.now)
                } else {
                    el()
                });
            if has_text {
                turn_col = turn_col
                    .child(crate::chat_render::render_assistant_message(&m.text, openui_on, i))
                    .child({
                        let mut meta_parts: Vec<String> = Vec::new();
                        if !m.meta.is_empty() && m.meta != "streaming…" {
                            meta_parts.push(m.meta.clone());
                        }
                        if m.duration_ms >= 100 {
                            meta_parts.push(format!("{:.1}s", m.duration_ms as f64 / 1000.0));
                        }
                        if m.out_tokens > 0 {
                            meta_parts.push(format!("{} tok", m.out_tokens));
                        }
                        let meta_line = meta_parts.join(" · ");
                        row()
                            .w_full()
                            .flex_wrap()
                            .gap(10.0)
                            .center_y()
                            .pt(2.0)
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
                            )
                            .child(if !meta_line.is_empty() {
                                lbl(meta_line, 11.0, muted())
                            } else {
                                el()
                            })
                    });
            } else if m.duration_ms >= 100 {
                turn_col = turn_col.child(lbl(format!("{:.1}s", m.duration_ms as f64 / 1000.0), 10.6, muted()).px(8.0));
            }
            list = list.child(turn_col);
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
        let elapsed = if s.prompt_started_at > 0.0 && s.now >= s.prompt_started_at {
            s.now - s.prompt_started_at
        } else {
            0.0
        };
        let mut toggle_hdr = row()
            .key("thinking-toggle")
            .role("button")
            .min_w(0.0)
            .center_y()
            .gap(7.0)
            .py(3.0)
            .pr(6.0)
            .child(crate::opencode_anim::soft_radar_spinner(s.now, 15.0, accent()))
            .child(crate::opencode_anim::activity_shimmer(status_txt, s.now))
            .child(if streaming.is_some() { crate::opencode_anim::streaming_cursor(s.now) } else { el() })
            .child(lbl(ag, 11.5, muted()));
        if elapsed >= 0.1 {
            toggle_hdr = toggle_hdr.child(lbl(format!("· {elapsed:.1}s"), 11.5, muted()));
        }
        toggle_hdr = toggle_hdr
            .child(icon(if s.thinking_expanded { &IC_CHEVRON_DOWN } else { &IC_CHEVRON }, 13.0).color(muted()))
            .on_press(|st: &mut DesktopState| {
                st.thinking_expanded = !st.thinking_expanded;
            });
        let status_row = row().key("thinking-row").w_full().min_w(0.0).center_y().gap(8.0).py(2.0)
            .child(toggle_hdr)
            .child(el().grow(1.0).min_w(0.0))
            .child(
                el().key("thinking-stop").role("button").px(8.0).py(3.0).radius(6.0).fill(surface_alt())
                    .child(lbl("Stop", 11.0, red()))
                    .on_press(|st: &mut DesktopState| {
                        st.send_rpc(RpcCmd::AbortRun);
                        st.prompt_busy = false;
                    }),
            );
        let mut activity = col().w_full().min_w(0.0).gap(5.0)
            .child(status_row);
        if s.thinking_expanded {
            let thought_body = if s.live_thought.trim().is_empty() {
                "Waiting for streamed thinking…".to_string()
            } else {
                s.live_thought.trim().to_string()
            };
            activity = activity.child(
                col()
                    .key("thinking-stream-box")
                    .w_full()
                    .min_w(0.0)
                    .max_h(220.0)
                    .scroll(ScrollSpec { stick_bottom: true })
                    .px(10.0)
                    .py(8.0)
                    .radius(10.0)
                    .fill(surface())
                    .border(1.0, border())
                    .child(
                        rune::text(thought_body)
                            .font(rune::TextStyle::new(11.4, 420.0).lh(16.5))
                            .color(muted())
                            .wrap_anywhere(),
                    ),
            );
        }
        if !s.live_tools.is_empty() {
            let is_open = s.expanded_tools.contains("live");
            activity = activity.child(render_tool_disclosure(
                "live".into(),
                &s.live_tools,
                is_open,
                has_running_tool,
                s.now,
            ));
        }
        list = list.child(activity);
    }

    // Quiet collapsible raw terminal peek at the bottom of subagent chats.
    if s.focused_worker.is_some() && !s.worker_peek_text.trim().is_empty() {
        let term_open = s.expanded_tools.contains("worker-terminal");
        let mut term = col().w_full().min_w(0.0).gap(5.0).pt(4.0).child(
            row()
                .key("worker-terminal-toggle")
                .role("button")
                .self_start()
                .px(8.0)
                .py(4.0)
                .radius(8.0)
                .border(1.0, if term_open { accent().alpha(0.55) } else { border() })
                .fill(if term_open { surface() } else { surface().alpha(0.0) })
                .center_y()
                .gap(6.0)
                .child(lbl("Terminal peek", 11.2, if term_open { text_col() } else { muted() }))
                .child(icon(if term_open { &IC_CHEVRON_DOWN } else { &IC_CHEVRON }, 13.0).color(muted()))
                .on_press(|st: &mut DesktopState| {
                    if !st.expanded_tools.remove("worker-terminal") {
                        st.expanded_tools.insert("worker-terminal".into());
                    }
                }),
        );
        if term_open {
            term = term.child(
                col().w_full().min_w(0.0).px(10.0).py(8.0).radius(10.0).fill(surface()).border(1.0, border()).child(
                    rune::text(s.worker_peek_text.clone())
                        .font(rune::TextStyle::new(11.0, 420.0).mono().lh(16.0))
                        .color(muted())
                        .wrap_anywhere(),
                ),
            );
        }
        list = list.child(term);
    }

    col()
        .key("chat-messages")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: true })
        .child(list)
}

pub fn render_chat_view(s: &DesktopState, win_w: f32, win_h: f32) -> El {
    let side_pad = if win_w > 0.0 && win_w < 600.0 { 16.0 } else { 24.0 };
    // OpenCode dock/permission.rs visual grammar: icon + wrapped human heading,
    // inset monospace code block for shell commands, wrapped right-aligned action footer.
    let confirm_banner = if let Some(cf) = &s.pending_confirm {
        let is_question = cf.kind.as_deref() == Some("question") && !cf.options.is_empty();
        let tool_name = cf.tool.as_deref().unwrap_or("").trim();
        let is_shell = matches!(tool_name, "bash" | "shell" | "execute");
        let target_txt = cf.target.as_deref().unwrap_or("").trim();
        let can_always = !is_question && !tool_name.is_empty() && !target_txt.is_empty();
        let heading_str = if is_question {
            cf.summary.clone()
        } else {
            match tool_name {
                "bash" | "shell" | "execute" => "Allow this command?".into(),
                "edit" | "write" => "Allow this file change?".into(),
                "permissions" => "Allow additional permissions?".into(),
                "" => cf.summary.clone(),
                other => format!("Allow {other}?"),
            }
        };
        let detail_text = if !is_shell && !target_txt.is_empty() {
            target_txt.to_string()
        } else if !cf.reason.trim().is_empty() && cf.reason.trim() != "Command approval requested" {
            cf.reason.trim().to_string()
        } else {
            String::new()
        };
        let id_no = cf.req_id.clone();
        let cid_no = cf.confirm_id.clone();
        let id_once = cf.req_id.clone();
        let cid_once = cf.confirm_id.clone();
        let id_always = cf.req_id.clone();
        let cid_always = cf.confirm_id.clone();

        let mut actions = row().key("permission-actions").w_full().flex_wrap().justify_end().center_y().gap(8.0);
        if is_question {
            for (i, opt) in cf.options.iter().enumerate() {
                let id_o = cf.req_id.clone();
                let cid_o = cf.confirm_id.clone();
                let ans = opt.clone();
                let label = opt.clone();
                actions = actions.child(
                    secondary_pill(format!("chat-q-opt-{i}"), label, accent()).on_press(move |st: &mut DesktopState| {
                        st.send_rpc(RpcCmd::ConfirmReply {
                            req_id: id_o.clone(),
                            confirm_id: cid_o.clone(),
                            approved: true,
                            decision: "answer".into(),
                            answer: Some(ans.clone()),
                        });
                        st.pending_confirm = None;
                    }),
                );
            }
            actions = actions.child(secondary_pill("chat-conf-deny", "Dismiss", muted()).on_press(move |st: &mut DesktopState| {
                st.send_rpc(RpcCmd::ConfirmReply {
                    req_id: id_no.clone(),
                    confirm_id: cid_no.clone(),
                    approved: false,
                    decision: "deny".into(),
                    answer: None,
                });
                st.pending_confirm = None;
            }));
        } else {
            actions = actions.child(secondary_pill("chat-conf-deny", "Deny", red()).on_press(move |st: &mut DesktopState| {
                st.send_rpc(RpcCmd::ConfirmReply {
                    req_id: id_no.clone(),
                    confirm_id: cid_no.clone(),
                    approved: false,
                    decision: "deny".into(),
                    answer: None,
                });
                st.pending_confirm = None;
            }));
            if can_always {
                actions = actions.child(secondary_pill("chat-conf-always", "Allow always", text_col()).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::ConfirmReply {
                        req_id: id_always.clone(),
                        confirm_id: cid_always.clone(),
                        approved: true,
                        decision: "allow_always".into(),
                        answer: None,
                    });
                    st.pending_confirm = None;
                }));
            }
            actions = actions.child(primary_pill("chat-conf-allow", if can_always { "Allow once" } else { "Allow" }).on_press(move |st: &mut DesktopState| {
                st.send_rpc(RpcCmd::ConfirmReply {
                    req_id: id_once.clone(),
                    confirm_id: cid_once.clone(),
                    approved: true,
                    decision: "allow_once".into(),
                    answer: None,
                });
                st.pending_confirm = None;
            }));
        }

        let code_box = (is_shell && !target_txt.is_empty()).then(|| {
            col().w_full().min_w(0.0).max_h(160.0).scroll(ScrollSpec::default())
                .px(10.0).py(7.0).radius(8.0)
                .fill(bg()).border(1.0, border())
                .child(
                    rune::text(target_txt.to_string())
                        .font(rune::TextStyle::new(12.2, 440.0).mono().lh(18.0))
                        .color(text_col())
                        .wrap_anywhere(),
                )
        });
        let detail_el = (!detail_text.is_empty()).then(|| {
            rune::text(detail_text)
                .font(rune::TextStyle::new(12.0, 420.0).lh(17.0))
                .color(muted())
                .wrap_anywhere()
        });
        el().w_full().max_w(COMPOSER_MAX_W).pb(8.0).child(
            col().key("permission-dock").w_full().min_w(0.0).padding(12.0).gap(10.0)
                .radius(14.0).fill(surface()).border(1.0, border())
                .child(
                    row().w_full().min_w(0.0).center_y().gap(8.0)
                        .child(el().size(20.0, 20.0).center().child(icon(&IC_SHIELD, 16.0).color(accent())))
                        .child(
                            rune::text(heading_str)
                                .font(rune::TextStyle::new(13.0, 560.0).lh(20.0))
                                .color(white())
                                .grow(1.0)
                                .min_w(0.0)
                                .wrap_anywhere(),
                        ),
                )
                .children(detail_el)
                .children(code_box)
                .child(actions),
        )
    } else {
        el()
    };

    let is_worker_view = s.chat_mode != "swarm" && s.focused_worker.is_some();
    let is_empty_chat = s.chat_mode != "swarm" && !is_worker_view && s.messages.is_empty();
    let worker_body = if is_worker_view && s.messages.is_empty() {
        let peek = if s.worker_peek_loading {
            "Loading subagent session…".to_string()
        } else if s.worker_peek_text.trim().is_empty() {
            "No messages yet for this subagent session.".to_string()
        } else {
            s.worker_peek_text.clone()
        };
        let task_open = s.expanded_tools.contains("worker-task");
        let task_card = if let Some(w) = s.focused_worker.as_ref().filter(|w| !w.task.trim().is_empty()) {
            let mut tc = col().w_full().min_w(0.0).gap(6.0).child(
                row()
                    .key("worker-task-toggle")
                    .role("button")
                    .self_start()
                    .px(10.0)
                    .py(5.0)
                    .radius(8.0)
                    .fill(surface())
                    .border(1.0, if task_open { accent().alpha(0.55) } else { border() })
                    .center_y()
                    .gap(6.0)
                    .child(lbl_b("Task prompt", 11.4, if task_open { text_col() } else { muted() }))
                    .child(icon(if task_open { &IC_CHEVRON_DOWN } else { &IC_CHEVRON }, 13.0).color(muted()))
                    .on_press(|st: &mut DesktopState| {
                        if !st.expanded_tools.remove("worker-task") {
                            st.expanded_tools.insert("worker-task".into());
                        }
                    }),
            );
            if task_open {
                tc = tc.child(
                    col()
                        .w_full()
                        .min_w(0.0)
                        .padding(12.0)
                        .radius(12.0)
                        .fill(surface())
                        .border(1.0, border())
                        .child(
                            rune::text(w.task.trim().to_string())
                                .font(rune::TextStyle::new(12.0, 420.0).lh(17.5))
                                .color(muted())
                                .wrap_anywhere(),
                        ),
                );
            }
            tc
        } else {
            el()
        };
        col()
            .key("worker-output-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
            .scroll(ScrollSpec { stick_bottom: true })
            .child(
                col().w_full().min_w(0.0).px(side_pad).py(12.0).gap(10.0)
                    .child(task_card)
                    .child(
                        col().w_full().min_w(0.0).padding(12.0).radius(12.0).fill(surface()).border(1.0, border()).gap(8.0)
                            .child(section_label("LIVE OUTPUT"))
                            .child(
                                rune::text(peek)
                                    .font(rune::TextStyle::new(11.4, 420.0).mono().lh(16.8))
                                    .color(text_col())
                                    .wrap_anywhere(),
                            ),
                    ),
            )
    } else {
        render_messages(s, win_w)
    };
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
            .child(if is_worker_view { render_worker_focus_banner(s) } else { el() })
            .child(crate::find_bar::render_find_bar(s))
            .child(if s.session_panel_open && !s.active_session_id.is_empty() { render_session_memory_bar(s) } else { el() })
            .child(if s.chat_mode == "swarm" { crate::swarm_orbit::render_swarm_orbit(s, win_w, win_h) } else { worker_body })
            .child(
                col().w_full().px(side_pad).pb(10.0).pt(6.0).center()
                    .child(confirm_banner)
                    .child(render_composer(s, false)),
            )
    };

    base
}
