//! Collapsible chat disclosures (thinking, tools) and the session/memory bar.

use rune::{El, col, el, icon, row};

use crate::icons::{IC_CHEVRON, IC_CHEVRON_DOWN};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    IC_CLOSE, accent, bg, border, card, green, icon_btn, input_box, lbl, muted, primary_pill,
    secondary_pill, section_label, status_dot, surface, surface_alt, text_col,
};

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
pub(crate) fn render_thought_disclosure(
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
pub(crate) fn render_tool_disclosure(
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

pub(crate) fn render_session_memory_bar(s: &DesktopState) -> El {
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
