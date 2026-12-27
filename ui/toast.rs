//! OpenCode-style stacked toast notifications with tone indicators and dismiss buttons.

use rune::{El, col, el, icon, row};

use crate::icons::{IC_ALERT, IC_CHECK_CIRCLE, IC_CLOSE, IC_INFO};
use crate::state::DesktopState;
use crate::theme::{divider, green, lbl, muted, red, surface, text_col, white};

pub fn render_toasts(s: &DesktopState) -> El {
    let mut stack = col().gap(6.0).max_w(420.0).w_full().center();
    let mut any = false;
    for t in s.overlays.toasts.iter().rev().take(3) {
        if s.now >= t.until {
            continue;
        }
        any = true;
        let low = t.text.to_ascii_lowercase();
        let (ic, col_c) = if low.contains("fail")
            || low.contains("error")
            || low.contains("denied")
            || low.contains("unsupported")
            || low.contains("unavailable")
            || low.contains("not enabled")
            || low.contains("invalid")
            || low.contains("rejected")
        {
            (&IC_ALERT, red())
        } else if low.contains("saved") || low.contains("enabled") || low.contains("created") || low.contains("updated") {
            (&IC_CHECK_CIRCLE, green())
        } else {
            (&IC_INFO, white())
        };
        let tid = t.id;
        stack = stack.child(
            row()
                .key(format!("toast-{tid}"))
                .w_full()
                .px(13.0)
                .py(10.0)
                .gap(9.0)
                .radius(12.0)
                .fill(surface())
                .border(1.0, divider())
                .center_y()
                .child(icon(ic, 15.5).color(col_c))
                .child(lbl(t.text.chars().take(180).collect::<String>(), 12.2, text_col()).grow(1.0).wrap())
                .child(
                    el().key(format!("toast-x-{tid}")).role("button").w(22.0).h(22.0).radius(6.0).center()
                        .child(icon(&IC_CLOSE, 11.5).color(muted()))
                        .on_press(move |st: &mut DesktopState| {
                            st.overlays.toasts.retain(|item| item.id != tid);
                        }),
                ),
        );
    }
    if !any {
        return el();
    }
    el().w_full().px(14.0).center().child(stack)
}
