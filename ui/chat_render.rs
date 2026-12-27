//! Pluggable chat response renderer: pure **Markdown** primary + optional **OpenUI** plugin.

use rune::{El, Tx, col, el, icon, row};

use crate::icons::IC_COPY;
use crate::openui_view::try_render_openui;
use crate::state::DesktopState;
use crate::theme::{accent, bg, border, lbl, lbl_b, muted, pill_badge, surface, surface_alt, text_col, white};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatSegment {
    Markdown(String),
    OpenUi(String),
}

/// Splits assistant text into Markdown prose and optional ```` ```openui ```` blocks.
/// Per OpenUI spec §1.2, ```` ```openui-js ```` blocks are ignored as scripts (stay Markdown).
pub fn split_segments(text: &str, openui_enabled: bool) -> Vec<ChatSegment> {
    if !openui_enabled {
        return vec![ChatSegment::Markdown(text.to_string())];
    }
    let trimmed = text.trim();
    if trimmed.starts_with("root =") && !trimmed.contains("```") {
        return vec![ChatSegment::OpenUi(trimmed.to_string())];
    }
    let mut out = Vec::new();
    let mut md_buf = Vec::new();
    let mut ui_buf = Vec::new();
    let mut in_openui = false;
    let mut in_other_fence = false;

    for line in text.lines() {
        let lt = line.trim_start();
        if !in_openui && !in_other_fence && lt.starts_with("```") {
            let tag = lt.trim_start_matches('`').trim().to_ascii_lowercase();
            if tag == "openui" {
                if !md_buf.is_empty() {
                    out.push(ChatSegment::Markdown(md_buf.join("\n")));
                    md_buf.clear();
                }
                in_openui = true;
                continue;
            }
            in_other_fence = true;
            md_buf.push(line);
            continue;
        }
        if in_openui {
            if lt.starts_with("```") {
                out.push(ChatSegment::OpenUi(ui_buf.join("\n")));
                ui_buf.clear();
                in_openui = false;
            } else {
                ui_buf.push(line);
            }
            continue;
        }
        if in_other_fence && lt.starts_with("```") {
            in_other_fence = false;
        }
        md_buf.push(line);
    }
    if in_openui && !ui_buf.is_empty() {
        // Streaming progressive block — try rendering even before closing fence lands.
        out.push(ChatSegment::OpenUi(ui_buf.join("\n")));
    } else if !md_buf.is_empty() {
        out.push(ChatSegment::Markdown(md_buf.join("\n")));
    }
    if out.is_empty() {
        out.push(ChatSegment::Markdown(text.to_string()));
    }
    out
}

fn render_code_block(lang: &str, code: String, key_id: String) -> El {
    let copy_txt = code.clone();
    col().w_full().min_w(0.0).radius(12.0).fill(bg()).border(1.0, border()).clip_x()
        .child(
            row().w_full().min_w(0.0).px(12.0).py(6.0).fill(surface()).center_y().gap(6.0)
                .child(pill_badge(if lang.is_empty() { "code" } else { lang }, muted(), surface_alt()))
                .child(el().grow(1.0).min_w(0.0))
                .child(
                    row().key(key_id).role("button").px(7.0).py(2.0).radius(6.0).gap(4.0).center_y()
                        .child(icon(&IC_COPY, 12.0).color(muted()))
                        .child(lbl("Copy", 11.0, muted()))
                        .on_press(move |st: &mut DesktopState, tx: &mut Tx| {
                            tx.copy(copy_txt.clone());
                            st.show_toast("Copied code block");
                        }),
                ),
        )
        .child(el().w_full().min_w(0.0).px(12.0).py(10.0).child(crate::code_highlight::render_highlighted_code(lang, &code)))
}

fn strip_inline_md(s: &str) -> String {
    s.replace("**", "").replace("__", "").replace('`', "")
}

/// Pure-Rust Markdown block renderer (headings, fenced code blocks with Copy, lists, quotes, rules).
pub fn render_markdown(md: &str, key_prefix: &str) -> El {
    let mut out = col().w_full().gap(6.0);
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<&str> = Vec::new();
    let mut block_idx = 0usize;

    for line in md.lines() {
        let lt = line.trim_start();
        if in_code {
            if lt.starts_with("```") {
                block_idx += 1;
                out = out.child(render_code_block(&code_lang, code_lines.join("\n"), format!("{key_prefix}-cp-{block_idx}")));
                code_lines.clear();
                code_lang.clear();
                in_code = false;
            } else {
                code_lines.push(line);
            }
            continue;
        }
        if lt.starts_with("```") {
            in_code = true;
            code_lang = lt.trim_start_matches('`').trim().to_string();
            continue;
        }
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t == "---" || t == "***" {
            out = out.child(el().w_full().h(1.0).fill(border()));
        } else if let Some(h) = t.strip_prefix("### ") {
            out = out.child(lbl_b(strip_inline_md(h), 14.5, white()).wrap().w_full());
        } else if let Some(h) = t.strip_prefix("## ") {
            out = out.child(lbl_b(strip_inline_md(h), 15.8, white()).wrap().w_full());
        } else if let Some(h) = t.strip_prefix("# ") {
            out = out.child(lbl_b(strip_inline_md(h), 17.5, white()).wrap().w_full());
        } else if let Some(q) = t.strip_prefix("> ") {
            out = out.child(
                row().w_full().gap(8.0).pl(2.0)
                    .child(el().w(3.0).h(16.0).radius(2.0).fill(accent()))
                    .child(lbl(strip_inline_md(q), 13.5, muted()).wrap().grow(1.0)),
            );
        } else if let Some(b) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
            out = out.child(
                row().w_full().gap(7.0).pl(4.0)
                    .child(lbl("•", 13.5, accent()))
                    .child(lbl(strip_inline_md(b), 13.8, text_col()).wrap().grow(1.0)),
            );
        } else if let Some(pos) = t.find(". ")
            && pos <= 3
            && t[..pos].bytes().all(|c| c.is_ascii_digit())
        {
            out = out.child(
                row().w_full().gap(7.0).pl(4.0)
                    .child(lbl_b(&t[..=pos], 13.2, accent()))
                    .child(lbl(strip_inline_md(&t[pos + 2..]), 13.8, text_col()).wrap().grow(1.0)),
            );
        } else {
            out = out.child(lbl(strip_inline_md(t), 14.0, text_col()).wrap().w_full());
        }
    }
    if in_code && !code_lines.is_empty() {
        block_idx += 1;
        out = out.child(render_code_block(&code_lang, code_lines.join("\n"), format!("{key_prefix}-cp-{block_idx}")));
    }
    out
}

/// Entrypoint for pluggable assistant response rendering (`markdown` primary, `openui` optional plugin).
pub fn render_assistant_message(text: &str, openui_enabled: bool, msg_idx: usize) -> El {
    let segs = split_segments(text, openui_enabled);
    if segs.len() == 1 {
        return match &segs[0] {
            ChatSegment::Markdown(md) => render_markdown(md, &format!("m{msg_idx}")),
            ChatSegment::OpenUi(src) => try_render_openui(src, &format!("ou{msg_idx}"))
                .unwrap_or_else(|| render_markdown(text, &format!("m{msg_idx}"))),
        };
    }
    let mut wrap = col().w_full().gap(10.0);
    for (s_i, seg) in segs.iter().enumerate() {
        let kp = format!("m{msg_idx}-s{s_i}");
        match seg {
            ChatSegment::Markdown(md) => { wrap = wrap.child(render_markdown(md, &kp)); }
            ChatSegment::OpenUi(src) => {
                let node = try_render_openui(src, &kp).unwrap_or_else(|| render_markdown(&format!("```openui\n{src}\n```"), &kp));
                wrap = wrap.child(node);
            }
        }
    }
    wrap
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_markdown_primary_when_openui_disabled() {
        let s = "Hi\n```openui\nroot = Stack([])\n```";
        let segs = split_segments(s, false);
        assert_eq!(segs.len(), 1);
        assert!(matches!(segs[0], ChatSegment::Markdown(_)));
    }

    #[test]
    fn splits_mixed_markdown_and_openui_and_ignores_openui_js() {
        let s = "Intro\n```openui\nroot = Text(\"ok\")\n```\n```openui-js\nconsole.log(1)\n```";
        let segs = split_segments(s, true);
        assert_eq!(segs.len(), 3);
        assert!(matches!(segs[0], ChatSegment::Markdown(_)));
        assert!(matches!(segs[1], ChatSegment::OpenUi(_)));
        assert!(matches!(segs[2], ChatSegment::Markdown(_)));
    }
}
