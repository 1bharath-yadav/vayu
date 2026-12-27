//! In-chat transcript Find Bar modeled on OpenCode's `crates/opencode-ui/src/find_bar.rs`.

use rune::{El, el, icon, row, text_input};

use crate::icons::{IC_CLOSE, IC_SEARCH};
use crate::state::DesktopState;
use crate::theme::{accent, divider, lbl, muted, search_bg, surface, surface_alt, text_col};

pub fn matching_indices(s: &DesktopState) -> Vec<usize> {
    let q = s.overlays.find_bar.query.text.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    s.messages
        .iter()
        .enumerate()
        .filter(|(_, m)| m.text.to_ascii_lowercase().contains(&q))
        .map(|(i, _)| i)
        .collect()
}

pub fn render_find_bar(s: &DesktopState) -> El {
    if !s.overlays.find_bar.open {
        return el();
    }
    let hits = matching_indices(s);
    let total = hits.len();
    let idx = if total == 0 { 0 } else { (s.overlays.find_bar.active_idx % total) + 1 };
    let count_lbl = if s.overlays.find_bar.query.text.trim().is_empty() {
        String::new()
    } else if total == 0 {
        "0 / 0".to_string()
    } else {
        format!("{idx} / {total}")
    };

    el().w_full().px(16.0).py(6.0).child(
        row()
            .w_full()
            .h(40.0)
            .px(10.0)
            .gap(8.0)
            .radius(10.0)
            .fill(surface())
            .border(1.0, divider())
            .center_y()
            .child(icon(&IC_SEARCH, 14.0).color(accent()))
            .child(
                text_input(&s.overlays.find_bar.query, rune::tok::type_::BODY)
                    .key("chat-find-in")
                    .single_line()
                    .py(4.0)
                    .label("Find in chat")
                    .placeholder("Find in conversation…", muted())
                    .color(text_col())
                    .grow(1.0)
                    .on_edit(|st: &mut DesktopState| {
                        st.overlays.find_bar.active_idx = 0;
                        &mut st.overlays.find_bar.query
                    }),
            )
            .child(if count_lbl.is_empty() { el() } else { lbl(count_lbl, 11.2, muted()) })
            .child(
                el().key("find-prev").role("button").w(26.0).h(26.0).radius(6.0).fill(search_bg()).center()
                    .child(lbl("↑", 12.0, text_col()))
                    .on_press(move |st: &mut DesktopState| {
                        let n = matching_indices(st).len();
                        if n > 0 {
                            st.overlays.find_bar.active_idx = (st.overlays.find_bar.active_idx + n - 1) % n;
                        }
                    }),
            )
            .child(
                el().key("find-next").role("button").w(26.0).h(26.0).radius(6.0).fill(search_bg()).center()
                    .child(lbl("↓", 12.0, text_col()))
                    .on_press(move |st: &mut DesktopState| {
                        let n = matching_indices(st).len();
                        if n > 0 {
                            st.overlays.find_bar.active_idx = (st.overlays.find_bar.active_idx + 1) % n;
                        }
                    }),
            )
            .child(
                el().key("find-close").role("button").w(26.0).h(26.0).radius(6.0).fill(surface_alt()).center()
                    .child(icon(&IC_CLOSE, 12.5).color(muted()))
                    .on_press(|st: &mut DesktopState| {
                        st.overlays.find_bar.open = false;
                        st.overlays.find_bar.query.clear();
                    }),
            ),
    )
}
