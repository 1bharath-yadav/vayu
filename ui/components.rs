//! Shared flat-hairline UI primitives for Vayu desktop (Option B: zero extra deps,
//! visual geometry inspired by `anomaly-rune-ui`).

use rune::{Color, El, Icon, Tx, col, el, icon, row};

use crate::icons::IC_CLOSE;
use crate::theme::{
    accent, bg, divider, green, ink, lbl, lbl_b, muted, red, surface, surface_alt,
    text_col, track_off, white,
};

/// Shared horizontal padding, centered content rail, and row rhythm across pages.
pub const PAGE_PAD: f32 = 24.0;
pub const CONTENT_MAX_W: f32 = 720.0;
pub const ROW_PY: f32 = 10.5;
pub const SECTION_GAP: f32 = 16.0;
pub const CONFIRM_ARMED_SECS: f64 = 4.0;

/// Two-step press-to-arm confirmation state for destructive actions.
/// Zero idle polling: callers schedule `tx.wake_at(until)` only when arming.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConfirmState {
    pub target: Option<String>,
    pub until: f64,
}

impl ConfirmState {
    pub fn is_armed(&self, id: &str, now: f64) -> bool {
        self.target.as_deref() == Some(id) && now < self.until
    }

    pub fn has_active(&self) -> bool {
        self.target.is_some()
    }

    /// Returns `true` on the second click inside `CONFIRM_ARMED_SECS` (confirmed),
    /// or `false` on the first click (now armed until `now + CONFIRM_ARMED_SECS`).
    pub fn press(&mut self, id: &str, now: f64, tx: &mut Tx) -> bool {
        if self.is_armed(id, now) {
            self.target = None;
            self.until = 0.0;
            true
        } else {
            let until = now + CONFIRM_ARMED_SECS;
            self.target = Some(id.to_string());
            self.until = until;
            tx.wake_at(until);
            false
        }
    }

    pub fn disarm(&mut self) -> bool {
        if self.target.take().is_some() {
            self.until = 0.0;
            true
        } else {
            false
        }
    }

    /// Clears expired arming state; returns `true` only if UI state changed.
    pub fn tick(&mut self, now: f64) -> bool {
        if self.target.is_some() && now >= self.until {
            self.target = None;
            self.until = 0.0;
            true
        } else {
            false
        }
    }
}

/// Centered max-width content column so wide monitors never stretch rows across 1000 px.
pub fn content_rail(inner: El) -> El {
    col().w_full().child(col().w_full().max_w(CONTENT_MAX_W).gap(SECTION_GAP).self_center().child(inner))
}

/// Flat group container with a single hairline border and zero nested borders inside.
pub fn settings_group(rows: Vec<El>) -> El {
    let mut c = col()
        .w_full()
        .radius(14.0)
        .fill(surface())
        .border(1.0, divider())
        .px(14.0);
    let len = rows.len();
    for (i, r) in rows.into_iter().enumerate() {
        c = c.child(r);
        if i + 1 < len {
            c = c.child(el().w_full().h(1.0).fill(divider()));
        }
    }
    c
}

/// Uniform page header with optional muted subtitle and right-aligned action elements.
pub fn page_header(title: impl Into<String>, subtitle: Option<&str>, actions: Vec<El>) -> El {
    let mut titles = col().grow(1.0).min_w(0.0).gap(3.0).child(lbl_b(title.into(), 22.0, white()));
    if let Some(sub) = subtitle
        && !sub.is_empty()
    {
        titles = titles.child(lbl(sub.to_string(), 12.2, muted()).wrap());
    }
    let mut hdr = row().w_full().flex_wrap().center_y().gap(10.0).child(titles.min_w(180.0));
    if !actions.is_empty() {
        let mut act = row().flex_wrap().center_y().gap(8.0);
        for a in actions {
            act = act.child(a);
        }
        hdr = hdr.child(act);
    }
    hdr
}

/// Borderless subtle tinted status badge (avoids nested borders inside rows/cards).
pub fn status_badge(label: impl Into<String>, fg: Color, tint_bg: Color) -> El {
    el().px(9.0)
        .py(3.5)
        .radius(999.0)
        .fill(tint_bg)
        .center()
        .child(lbl_b(label.into(), 11.0, fg))
}

/// Real sliding capsule toggle switch (`36×20` track + `16×16` thumb).
pub fn switch_control(on: bool, danger: bool) -> El {
    let track = if on && danger {
        red()
    } else if on {
        accent()
    } else {
        track_off()
    };
    let thumb = rune::Color::WHITE;
    let inner = if on {
        row().w_full().h_full().px(2.0).center_y().child(el().grow(1.0)).child(el().w(16.0).h(16.0).radius(8.0).fill(thumb))
    } else {
        row().w_full().h_full().px(2.0).center_y().child(el().w(16.0).h(16.0).radius(8.0).fill(thumb)).child(el().grow(1.0))
    };
    el().w(36.0).h(20.0).radius(10.0).fill(track).child(inner)
}

/// Flat row inside `settings_group` or directly on a section canvas.
/// Uses a fixed `20 px` leading icon slot when `ic` is supplied.
pub fn settings_row(
    key: Option<String>,
    ic: Option<&'static Icon>,
    title: impl Into<String>,
    sub: impl Into<String>,
    sub_color: Color,
    trailing: El,
) -> El {
    let sub_s = sub.into();
    let mut text_col_el = col().grow(1.0).min_w(170.0).gap(2.0).child(lbl_b(title.into(), 13.5, text_col()));
    if !sub_s.is_empty() {
        text_col_el = text_col_el.child(lbl(sub_s, 11.5, sub_color).wrap());
    }
    let mut left = row().grow(1.0).min_w(180.0).center_y().gap(12.0);
    if let Some(glyph) = ic {
        left = left.child(el().w(20.0).center().child(icon(glyph, 16.5).color(muted())));
    }
    let mut r = row().w_full().flex_wrap().py(ROW_PY).center_y().gap(12.0);
    if let Some(k) = key {
        r = r.key(k);
    }
    r.child(left.child(text_col_el)).child(trailing)
}

/// Clickable flat row with a sliding capsule switch on the right.
pub fn settings_switch_row(
    key: impl Into<String>,
    ic: Option<&'static Icon>,
    title: impl Into<String>,
    sub: impl Into<String>,
    on: bool,
    danger: bool,
) -> El {
    settings_row(
        Some(key.into()),
        ic,
        title,
        sub,
        if on && danger { red() } else { muted() },
        switch_control(on, danger),
    )
    .role("switch")
}

/// Recessed segmented control groove with a raised active pill and zero nested borders.
pub fn segmented_groove(items: Vec<El>) -> El {
    let mut r = row()
        .padding(3.0)
        .radius(10.0)
        .fill(bg())
        .border(1.0, divider())
        .gap(2.0)
        .center_y();
    for item in items {
        r = r.child(item);
    }
    r
}

pub fn segmented_item(key: impl Into<String>, label: impl Into<String>, active: bool) -> El {
    el().key(key.into())
        .role("button")
        .px(11.0)
        .py(5.0)
        .radius(7.0)
        .fill(if active { white() } else { bg().alpha(0.0) })
        .center()
        .child(lbl_b(label.into(), 11.6, if active { ink() } else { muted() }))
}

/// Compact keycap pill with optional `×` clear affordance (matching reference Image 12).
pub fn shortcut_pill(key: impl Into<String>, label: impl Into<String>, clear_key: Option<String>) -> El {
    let mut r = row()
        .key(key.into())
        .px(10.0)
        .py(5.0)
        .radius(8.0)
        .fill(surface_alt())
        .border(1.0, divider())
        .center_y()
        .gap(6.0)
        .child(lbl_b(label.into(), 11.5, text_col()));
    if let Some(ck) = clear_key {
        r = r.child(el().key(ck).role("button").child(icon(&IC_CLOSE, 12.0).color(muted())));
    }
    r
}

/// Uniform empty-state block with centered monochrome icon, headline, description, and optional action.
pub fn empty_state(ic: &'static Icon, title: impl Into<String>, body: impl Into<String>, action: Option<El>) -> El {
    let mut c = col()
        .w_full()
        .py(40.0)
        .px(20.0)
        .radius(16.0)
        .fill(surface())
        .border(1.0, divider())
        .center()
        .gap(8.0)
        .child(
            el().w(44.0).h(44.0).radius(12.0).fill(surface_alt()).center()
                .child(icon(ic, 20.0).color(muted())),
        )
        .child(lbl_b(title.into(), 15.0, white()).wrap())
        .child(lbl(body.into(), 12.5, muted()).wrap());
    if let Some(act) = action {
        c = c.child(el().pt(6.0).child(act));
    }
    c
}

/// Danger/confirm pill button: neutral-muted at rest, solid red tint when armed.
pub fn confirm_pill(key: impl Into<String>, idle: &str, armed_label: &str, armed: bool) -> El {
    el().key(key.into())
        .role("button")
        .px(12.0)
        .py(6.0)
        .radius(999.0)
        .fill(if armed { red() } else { surface_alt() })
        .border(1.0, if armed { red() } else { divider() })
        .center()
        .child(lbl_b(
            if armed { armed_label.to_string() } else { idle.to_string() },
            11.5,
            if armed { rune::Color::WHITE } else { red() },
        ))
}

/// Small muted section heading above a `settings_group`.
pub fn group_heading(title: impl Into<String>) -> El {
    el().px(4.0).pb(6.0).child(lbl_b(title.into(), 12.0, muted()))
}

/// Helper for subtle success/danger/info tint fills.
pub fn tone_ok() -> Color {
    green().alpha(0.16)
}
pub fn tone_warn() -> Color {
    accent().alpha(0.16)
}
pub fn tone_bad() -> Color {
    red().alpha(0.16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirm_state_tick_and_expiry_work_without_idle_flag() {
        let mut c = ConfirmState::default();
        assert!(!c.has_active());
        assert!(!c.tick(10.0));
        c.target = Some("del-1".into());
        c.until = 14.0;
        assert!(c.has_active());
        assert!(c.is_armed("del-1", 12.0));
        assert!(!c.is_armed("del-2", 12.0));
        assert!(!c.tick(13.5));
        assert!(c.tick(14.0));
        assert!(!c.has_active());
        assert!(!c.disarm());
    }
}
