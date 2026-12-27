//! Rich horizontal file-attachment cards (document badge, extension tag, line/size metadata,
//! uploading spinner arc, and removable `×` corner badge) shared between the composer and
//! sent user message bubbles.

use rune::{El, Shape, col, el, icon, row};

use crate::icons::IC_CLOSE;
use crate::models::AttachmentRef;
use crate::state::DesktopState;
use crate::theme::{accent, border, divider, lbl, lbl_b, muted, surface, surface_alt, text_col};

fn truncate_middle(name: &str, max_chars: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max_chars {
        return name.to_string();
    }
    let head = (max_chars - 5).max(4);
    let tail = 4;
    let start: String = chars[..head].iter().collect();
    let end: String = chars[chars.len() - tail..].iter().collect();
    format!("{start}…{end}")
}

fn render_doc_thumb(ext: &str) -> El {
    let lines = Shape::new()
        .view_box(22.0, 14.0)
        .rounded_rect([0.0, 1.0, 20.0, 2.0], 1.0, divider())
        .rounded_rect([0.0, 5.5, 16.0, 2.0], 1.0, divider())
        .rounded_rect([0.0, 10.0, 18.0, 2.0], 1.0, divider());
    col()
        .w(36.0)
        .h(42.0)
        .radius(7.0)
        .fill(surface())
        .border(1.0, divider())
        .px(5.0)
        .py(5.0)
        .gap(4.0)
        .child(el().w(22.0).h(14.0).shape(lines))
        .child(el().grow(1.0))
        .child(lbl_b(ext.to_string(), 8.2, muted()))
}

fn render_spinner(now: f64) -> El {
    let cx = 6.5f32;
    let cy = 6.5f32;
    let r = 4.6f32;
    let start_ang = (now * 5.2) as f32;
    let mut shape = Shape::new().view_box(13.0, 13.0);
    // Faint full ring + bright rotating terracotta arc built from short rounded segments.
    for i in 0..12 {
        let a0 = (i as f32) * std::f32::consts::TAU / 12.0;
        let x = cx + r * a0.cos();
        let y = cy + r * a0.sin();
        shape = shape.rounded_rect([x - 0.9, y - 0.9, 1.8, 1.8], 0.9, divider());
    }
    for i in 0..5 {
        let a = start_ang + (i as f32) * 0.36;
        let x = cx + r * a.cos();
        let y = cy + r * a.sin();
        let alpha = 0.35 + 0.65 * (i as f32 / 4.0);
        shape = shape.rounded_rect([x - 1.05, y - 1.05, 2.1, 2.1], 1.05, accent().alpha(alpha));
    }
    el().w(13.0).h(13.0).shape(shape)
}

/// Renders one rich file card matching the desktop reference layout.
pub fn render_attachment_card(
    name: &str,
    ext: &str,
    subtitle: &str,
    uploading: bool,
    now: f64,
    remove_idx: Option<usize>,
) -> El {
    let sub_el = if uploading {
        row().center_y().gap(5.0)
            .child(render_spinner(now))
            .child(lbl("Uploading…", 11.0, muted()))
    } else {
        lbl(subtitle.to_string(), 11.0, muted())
    };
    let card = row()
        .w(194.0)
        .h(58.0)
        .radius(12.0)
        .fill(surface_alt().alpha(0.60))
        .border(1.0, divider())
        .px(9.0)
        .center_y()
        .gap(9.0)
        .child(render_doc_thumb(ext))
        .child(
            col().grow(1.0).min_w(0.0).gap(3.0)
                .child(lbl_b(truncate_middle(name, 17), 11.8, text_col()))
                .child(sub_el),
        );

    if let Some(i) = remove_idx {
        el().key(format!("att-card-{i}"))
            .w(202.0)
            .h(64.0)
            .child(el().pin(Some(0.0), Some(6.0), None, None).child(card))
            .child(
                el().pin(None, Some(0.0), Some(0.0), None)
                    .key(format!("att-rm-{i}"))
                    .role("button")
                    .w(20.0)
                    .h(20.0)
                    .radius(10.0)
                    .fill(surface())
                    .border(1.0, border())
                    .center()
                    .child(icon(&IC_CLOSE, 10.5).color(muted()))
                    .on_press(move |st: &mut DesktopState| {
                        if i < st.pending_attachments.len() {
                            st.pending_attachments.remove(i);
                        }
                    }),
            )
    } else {
        el().w(194.0).h(58.0).child(card)
    }
}

/// Horizontal row of attachment cards (plus optional in-flight `Uploading…` cards).
pub fn render_attachment_strip(
    atts: &[AttachmentRef],
    uploading_count: usize,
    now: f64,
    removable: bool,
) -> El {
    let mut r = row().flex_wrap().gap(8.0);
    for (i, a) in atts.iter().enumerate() {
        r = r.child(render_attachment_card(
            &a.name,
            &a.ext_badge(),
            &a.display_subtitle(),
            false,
            now,
            removable.then_some(i),
        ));
    }
    for u in 0..uploading_count {
        r = r.child(render_attachment_card(
            &format!("Staging file {}", u + 1),
            "FILE",
            "Uploading…",
            true,
            now,
            None,
        ));
    }
    r
}
