//! Vayu desktop theme system (`black` warm-charcoal, `white` warm-alabaster, and `system`)
//! and shared base primitives. Icons live in `ui/icons.rs`, flat controls in `ui/components.rs`.

use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Color, El, Icon, TextEdit, col, el, icon, row, text, text_input};

pub use crate::icons::*;

static IS_LIGHT: AtomicBool = AtomicBool::new(false);
static PALETTE_IDX: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[inline]
pub fn is_light() -> bool {
    IS_LIGHT.load(Ordering::Relaxed)
}

pub fn set_palette(id: &str) {
    let idx = crate::palettes::PALETTES.iter().position(|p| p.id == id).unwrap_or(0);
    PALETTE_IDX.store(idx, Ordering::Relaxed);
}

#[inline]
fn active_palette() -> &'static crate::palettes::PalettePreset {
    let idx = PALETTE_IDX.load(Ordering::Relaxed);
    crate::palettes::PALETTES.get(idx).unwrap_or(&crate::palettes::PALETTES[0])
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

#[inline]
pub fn bg() -> Color {
    let p = active_palette();
    if is_light() { p.light_bg } else { p.dark_bg }
}
theme_color!(drawer_bg, Color { r: 0.00561, g: 0.00561, b: 0.00561, a: 1.00 }, Color { r: 0.84687, g: 0.82279, b: 0.76052, a: 1.00 }); // #111111 / #EDEAE2
theme_color!(surface, Color { r: 0.01444, g: 0.01444, b: 0.01370, a: 1.00 }, Color { r: 1.00000, g: 1.00000, b: 1.00000, a: 1.00 }); // #20201F / #FFFFFF
theme_color!(surface_alt, Color { r: 0.01938, g: 0.01938, b: 0.01938, a: 1.00 }, Color { r: 0.79910, g: 0.76815, b: 0.70110, a: 1.00 }); // #262626 / #E7E3DA
theme_color!(search_bg, Color { r: 0.03434, g: 0.03434, b: 0.03434, a: 1.00 }, Color { r: 0.76052, g: 0.72306, b: 0.64448, a: 1.00 }); // #343434 / #E2DDD2
theme_color!(border, Color { r: 0.02843, g: 0.02843, b: 0.02843, a: 1.00 }, Color { r: 0.68669, g: 0.65141, b: 0.57112, a: 1.00 }); // #2F2F2F / #D8D3C7
#[inline]
pub fn accent() -> Color {
    let p = active_palette();
    if is_light() { p.light_accent } else { p.dark_accent }
}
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
theme_color!(divider, Color { r: 1.0, g: 1.0, b: 1.0, a: 0.085 }, Color { r: 0.0, g: 0.0, b: 0.0, a: 0.095 });
theme_color!(track_off, Color { r: 0.08, g: 0.08, b: 0.08, a: 1.00 }, Color { r: 0.60, g: 0.57, b: 0.52, a: 1.00 });

pub fn lbl(s: impl Into<String>, size: f32, color: Color) -> El {
    text(s.into()).font(rune::tok::TextStyle::new(size, 400.0)).color(color)
}

pub fn lbl_b(s: impl Into<String>, size: f32, color: Color) -> El {
    text(s.into()).font(rune::tok::TextStyle::new(size, 650.0)).color(color)
}

pub fn card() -> El {
    col().w_full().fill(surface()).radius(14.0).border(1.0, divider()).padding(14.0).gap(8.0)
}

pub fn hairline() -> El {
    el().w_full().h(1.0).fill(divider())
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
