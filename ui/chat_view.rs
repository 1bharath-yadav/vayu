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

    row().w_full()
        .h(56.0)
        .px(14.0)
        .center_y()
        .gap(8.0)
        .child(
            icon_btn("toggle-sidebar", &IC_MENU, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                st.sidebar_open = !st.sidebar_open;
            }),
        )
        .child(el().grow(1.0).min_w(0.0))
        .child(toggle)
        .child(el().grow(1.0).min_w(0.0))
        .child(right_actions)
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

/// OpenCode/ChatGPT-style collapsible disclosure: quiet single line when collapsed (`› <tool>`),
/// expands on tap into a bordered inset card with thought text and full wrapped tool calls.
fn render_tool_disclosure(
    disc_key: String,
    tools: &[(String, String, String)],
    thought: &str,
    open: bool,
    running: bool,
    now: f64,
) -> El {
    let has_tools = !tools.is_empty();
    let has_thought = !thought.trim().is_empty();
    if !has_tools && !has_thought {
        return el();
    }
    let summary = if has_tools {
        if tools.len() == 1 {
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
        }
    } else if running {
        "Thinking".into()
    } else {
        "Thought".into()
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
            status_dot(if has_tools { green() } else { muted() }, 5.5)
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
        if has_thought {
            body = body.child(
                rune::text(thought.trim().to_string())
                    .font(rune::TextStyle::new(11.4, 420.0).lh(16.5))
                    .color(muted())
                    .wrap_anywhere(),
            );
        }
        if has_thought && has_tools {
            body = body.child(el().w_full().h(1.0).fill(border()));
        }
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
                    .child(if !m.tools.is_empty() || !m.thought.trim().is_empty() {
                        let dk = format!("msg-{i}");
                        let is_open = s.expanded_tools.contains(&dk);
                        render_tool_disclosure(dk, &m.tools, &m.thought, is_open, false, s.now)
                    } else {
                        el()
                    })
                    .child(crate::chat_render::render_assistant_message(&m.text, openui_on, i))
                    .child(
                        {
                            // OpenCode settled_tail footer: Copy + Quote, then quiet `model · 1.4s · 42 tok` metadata.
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
                        },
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
            status_row = status_row.child(lbl(format!("· {elapsed:.1}s"), 11.5, muted()));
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
            .child(status_row);
        if !s.live_tools.is_empty() || !s.live_thought.trim().is_empty() {
            let is_open = s.expanded_tools.contains("live");
            activity = activity.child(render_tool_disclosure(
                "live".into(),
                &s.live_tools,
                &s.live_thought,
                is_open,
                has_running_tool || s.live_tools.is_empty(),
                s.now,
            ));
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
