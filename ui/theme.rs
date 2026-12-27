//! Vayu desktop theme system (`black` warm-charcoal, `white` warm-alabaster, and `system`),
//! SVG icons, and shared UI primitives matching Android `UiPalette` / `NavIcons`.

use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Color, El, Icon, TextEdit, col, el, icon, row, text, text_input};

static IS_LIGHT: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn is_light() -> bool {
    IS_LIGHT.load(Ordering::Relaxed)
}

/// Apply `"white"` (light), `"black"` (dark), or `"system"` (follows OS `system_dark`).
pub fn apply_theme(mode: &str, system_dark: bool) {
    let light = match mode.trim().to_ascii_lowercase().as_str() {
        "white" | "light" => true,
        "black" | "dark" => false,
        _ => !system_dark,
    };
    IS_LIGHT.store(light, Ordering::Relaxed);
}

macro_rules! theme_color {
    ($name:ident, $dark:expr, $light:expr) => {
        #[inline]
        pub fn $name() -> Color {
            if is_light() { $light } else { $dark }
        }
    };
}

theme_color!(bg, Color { r: 0.00750, g: 0.00750, b: 0.00750, a: 1.00 }, Color { r: 0.92158, g: 0.90466, b: 0.85499, a: 1.00 }); // #151515 / #F6F4EE
theme_color!(drawer_bg, Color { r: 0.00561, g: 0.00561, b: 0.00561, a: 1.00 }, Color { r: 0.84687, g: 0.82279, b: 0.76052, a: 1.00 }); // #111111 / #EDEAE2
theme_color!(surface, Color { r: 0.01444, g: 0.01444, b: 0.01370, a: 1.00 }, Color { r: 1.00000, g: 1.00000, b: 1.00000, a: 1.00 }); // #20201F / #FFFFFF
theme_color!(surface_alt, Color { r: 0.01938, g: 0.01938, b: 0.01938, a: 1.00 }, Color { r: 0.79910, g: 0.76815, b: 0.70110, a: 1.00 }); // #262626 / #E7E3DA
theme_color!(search_bg, Color { r: 0.03434, g: 0.03434, b: 0.03434, a: 1.00 }, Color { r: 0.76052, g: 0.72306, b: 0.64448, a: 1.00 }); // #343434 / #E2DDD2
theme_color!(border, Color { r: 0.02843, g: 0.02843, b: 0.02843, a: 1.00 }, Color { r: 0.68669, g: 0.65141, b: 0.57112, a: 1.00 }); // #2F2F2F / #D8D3C7
theme_color!(accent, Color { r: 0.69387, g: 0.18447, b: 0.09531, a: 1.00 }, Color { r: 0.55201, g: 0.10946, b: 0.04231, a: 1.00 }); // #D97757 / #C45D3A
theme_color!(text_col, Color { r: 0.83880, g: 0.83880, b: 0.81485, a: 1.00 }, Color { r: 0.01161, g: 0.01096, b: 0.00913, a: 1.00 }); // #ECECE9 / #1C1B18
theme_color!(muted, Color { r: 0.32314, g: 0.32314, b: 0.30054, a: 1.00 }, Color { r: 0.13287, g: 0.12477, b: 0.10702, a: 1.00 }); // #9A9A95 / #66635C
theme_color!(nav_inactive, Color { r: 0.25016, g: 0.24228, b: 0.21953, a: 1.00 }, Color { r: 0.15896, g: 0.14996, b: 0.12744, a: 1.00 }); // #898781 / #6F6C64
theme_color!(green, Color { r: 0.07227, g: 0.42869, b: 0.22323, a: 1.00 }, Color { r: 0.01370, g: 0.19462, b: 0.07227, a: 1.00 }); // #4CAF82 / #1F7A4C
theme_color!(mint, Color { r: 0.20508, g: 0.65141, b: 0.43415, a: 1.00 }, Color { r: 0.01764, g: 0.24228, b: 0.12477, a: 1.00 }); // #7DD3B0 / #248763
theme_color!(amber, Color { r: 0.78354, g: 0.39676, b: 0.07227, a: 1.00 }, Color { r: 0.44520, g: 0.14703, b: 0.00518, a: 1.00 }); // #E5A94C / #B26B10
theme_color!(red, Color { r: 0.74540, g: 0.10224, b: 0.10224, a: 1.00 }, Color { r: 0.52712, g: 0.04092, b: 0.02416, a: 1.00 }); // #E05A5A / #C0392B
// Primary emphasis / headings (`#FAF9F5` on dark, `#141413` on light) and its inverse label.
theme_color!(white, Color { r: 0.95597, g: 0.94731, b: 0.91310, a: 1.00 }, Color { r: 0.00700, g: 0.00700, b: 0.00651, a: 1.00 });
theme_color!(ink, Color { r: 0.00700, g: 0.00700, b: 0.00651, a: 1.00 }, Color { r: 0.95597, g: 0.94731, b: 0.91310, a: 1.00 });

pub const IC_MENU: Icon = Icon {
    name: "vayu-menu",
    view: 24.0,
    body: r#"<path d="M4 7h16M4 12h16M4 17h12" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#,
};
pub const IC_SEARCH: Icon = Icon {
    name: "vayu-search",
    view: 24.0,
    body: r#"<circle cx="11" cy="11" r="6.5" fill="none" stroke="currentColor" stroke-width="1.9"/><path d="M16 16l4 4" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#,
};
pub const IC_NEW: Icon = Icon {
    name: "vayu-new",
    view: 24.0,
    body: r#"<path d="M12 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><path d="M18.5 3.5a2.1 2.1 0 0 1 3 3L12 16l-4 1 1-4z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#,
};
pub const IC_CHAT: Icon = Icon {
    name: "vayu-chat",
    view: 24.0,
    body: r#"<path d="M21 14a3 3 0 0 1-3 3H8l-5 4V6a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#,
};
pub const IC_FOLDER: Icon = Icon {
    name: "vayu-folder",
    view: 24.0,
    body: r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#,
};
pub const IC_PLUGINS: Icon = Icon {
    name: "vayu-plugins",
    view: 24.0,
    body: r#"<path d="M12 3l2.4 5.2L20 10l-4.2 3.8L17 19.5 12 16.6 7 19.5l1.2-5.7L4 10l5.6-1.8z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/>"#,
};
pub const IC_ARTIFACTS: Icon = Icon {
    name: "vayu-artifacts",
    view: 24.0,
    body: r#"<rect x="3" y="3" width="8" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="13" y="3" width="8" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="3" y="13" width="8" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="13" y="13" width="8" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/>"#,
};
pub const IC_SETTINGS: Icon = Icon {
    name: "vayu-settings",
    view: 24.0,
    body: r#"<circle cx="12" cy="12" r="3" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01A1.65 1.65 0 0 0 10 3.09V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" fill="none" stroke="currentColor" stroke-width="1.5"/>"#,
};
pub const IC_MIC: Icon = Icon {
    name: "vayu-mic",
    view: 24.0,
    body: r#"<rect x="9" y="3" width="6" height="11" rx="3" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#,
};
pub const IC_WAVEFORM: Icon = Icon {
    name: "vayu-waveform",
    view: 24.0,
    body: r#"<path d="M5 10v4M9 6v12M13 4v16M17 7v10M21 10v4" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/>"#,
};
pub const IC_STOP: Icon = Icon {
    name: "vayu-stop",
    view: 24.0,
    body: r#"<rect x="7" y="7" width="10" height="10" rx="2" fill="currentColor"/>"#,
};
pub const IC_SEND: Icon = Icon {
    name: "vayu-send",
    view: 24.0,
    body: r#"<path d="M12 19V5M6 11l6-6 6 6" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub const IC_PLUS: Icon = Icon {
    name: "vayu-plus",
    view: 24.0,
    body: r#"<path d="M12 5v14M5 12h14" fill="none" stroke="currentColor" stroke-width="2.0" stroke-linecap="round"/>"#,
};
pub const IC_BACK: Icon = Icon {
    name: "vayu-back",
    view: 24.0,
    body: r#"<path d="M15 6l-6 6 6 6" fill="none" stroke="currentColor" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub const IC_CLOSE: Icon = Icon {
    name: "vayu-close",
    view: 24.0,
    body: r#"<path d="M6 6l12 12M18 6L6 18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#,
};
pub const IC_CHECK: Icon = Icon {
    name: "vayu-check",
    view: 24.0,
    body: r#"<path d="M5 12l5 5 9-10" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub const IC_PANEL: Icon = Icon {
    name: "vayu-panel",
    view: 24.0,
    body: r#"<rect x="3" y="4" width="18" height="16" rx="3" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M15 4v16" stroke="currentColor" stroke-width="1.8"/>"#,
};
pub const IC_CHEVRON: Icon = Icon {
    name: "vayu-chevron",
    view: 24.0,
    body: r#"<path d="M9 6l6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#,
};
pub const IC_PIN: Icon = Icon {
    name: "vayu-pin",
    view: 24.0,
    body: r#"<path d="M12 17v5M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16h14v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"/>"#,
};

pub fn lbl(s: impl Into<String>, size: f32, color: Color) -> El {
    text(s.into()).font(rune::tok::TextStyle::new(size, 400.0)).color(color)
}

pub fn lbl_b(s: impl Into<String>, size: f32, color: Color) -> El {
    text(s.into()).font(rune::tok::TextStyle::new(size, 650.0)).color(color)
}

pub fn card() -> El {
    col().w_full().fill(surface()).radius(16.0).border(1.0, border()).padding(14.0).gap(8.0)
}

pub fn hairline() -> El {
    el().w_full().h(1.0).fill(border())
}

pub fn section_label(label: impl Into<String>) -> El {
    lbl_b(label.into(), 11.0, muted())
}

pub fn pill_badge(label: impl Into<String>, fg: Color, bg: Color) -> El {
    el().px(9.0)
        .py(4.0)
        .radius(999.0)
        .fill(bg)
        .border(1.0, border())
        .center()
        .child(lbl_b(label.into(), 11.0, fg))
}

pub fn icon_btn(key: impl Into<String>, ic: &'static Icon, size: f32, fill: Color, fg: Color) -> El {
    el().key(key.into())
        .role("button")
        .w(size)
        .h(size)
        .radius(size * 0.5)
        .fill(fill)
        .border(1.0, border())
        .center()
        .child(icon(ic, size * 0.48).color(fg))
}

pub fn primary_pill(key: impl Into<String>, label: impl Into<String>) -> El {
    el().key(key.into())
        .role("button")
        .px(14.0)
        .py(8.0)
        .radius(999.0)
        .fill(white())
        .center()
        .child(lbl_b(label.into(), 12.5, ink()))
}

pub fn secondary_pill(key: impl Into<String>, label: impl Into<String>, fg: Color) -> El {
    el().key(key.into())
        .role("button")
        .px(13.0)
        .py(7.0)
        .radius(999.0)
        .fill(surface_alt())
        .border(1.0, border())
        .center()
        .child(lbl_b(label.into(), 12.0, fg))
}

pub fn tab_chip(key: impl Into<String>, label: impl Into<String>, active: bool) -> El {
    el().key(key.into())
        .role("button")
        .px(12.0)
        .py(6.0)
        .radius(999.0)
        .fill(if active { white() } else { surface_alt() })
        .border(1.0, if active { white() } else { border() })
        .center()
        .child(lbl_b(label.into(), 11.5, if active { ink() } else { text_col() }))
}

pub fn status_dot(color: Color, size: f32) -> El {
    el().w(size).h(size).radius(size * 0.5).fill(color)
}

pub fn kv_row(k: impl Into<String>, v: impl Into<String>) -> El {
    row()
        .w_full()
        .center_y()
        .py(4.0)
        .child(lbl(k.into(), 12.5, muted()).grow(1.0))
        .child(lbl(v.into(), 12.5, text_col()))
}

/// Properly vertically padded single-line input box (avoids fixed `.h()` top-clipping in Rune).
pub fn input_box(edit: &TextEdit, key: impl Into<String>, label: &str, placeholder: &str) -> El {
    text_input(edit, rune::tok::type_::BODY)
        .key(key.into())
        .label(label)
        .single_line()
        .placeholder(placeholder.to_string(), muted())
        .color(text_col())
        .w_full()
        .px(12.0)
        .py(9.0)
        .radius(10.0)
        .fill(bg())
        .border(1.0, border())
}

/// Vertically padded multi-line input box for scripts, instructions, and manifests.
pub fn multiline_input(edit: &TextEdit, key: impl Into<String>, label: &str, placeholder: &str) -> El {
    text_input(edit, rune::tok::type_::BODY)
        .key(key.into())
        .label(label)
        .placeholder(placeholder.to_string(), muted())
        .color(text_col())
        .w_full()
        .min_h(64.0)
        .px(12.0)
        .py(9.0)
        .radius(10.0)
        .fill(bg())
        .border(1.0, border())
}

/// Wrapping chip row so options never overflow narrow windows.
pub fn chip_row() -> El {
    row().w_full().flex_wrap().gap(6.0).center_y()
}

pub fn toggle_row(key: impl Into<String>, title: &str, sub: &str, on: bool, danger: bool) -> El {
    let fg = if on && danger { red() } else if on { green() } else { muted() };
    row()
        .key(key.into())
        .role("button")
        .w_full()
        .py(6.0)
        .center_y()
        .gap(10.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.5)
                .child(lbl_b(title.to_string(), 13.0, if danger && on { red() } else { text_col() }))
                .child(lbl(sub.to_string(), 11.2, muted())),
        )
        .child(pill_badge(if on { "On" } else { "Off" }, fg, if on { surface_alt() } else { bg() }))
}

pub fn setting_section(title: &str) -> El {
    el().px(4.0).pt(4.0).child(lbl_b(title.to_uppercase(), 11.0, muted()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_modes_resolve_black_white_and_system() {
        apply_theme("white", true);
        assert!(is_light());
        apply_theme("black", false);
        assert!(!is_light());
        apply_theme("system", false);
        assert!(is_light());
        apply_theme("system", true);
        assert!(!is_light());
    }
}
