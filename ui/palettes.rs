//! Curated OpenCode-inspired color palettes with live preview swatches.

use rune::{Color, El, el, row};

use crate::state::DesktopState;
use crate::theme::{divider, lbl_b, muted, surface_alt, text_col, white};

#[derive(Clone, Copy)]
pub struct PalettePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub dark_bg: Color,
    pub light_bg: Color,
    pub dark_accent: Color,
    pub light_accent: Color,
}

pub const PALETTES: &[PalettePreset] = &[
    PalettePreset {
        id: "vayu",
        name: "Vayu",
        dark_bg: Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 },
        light_bg: Color { r: 0.9216, g: 0.9047, b: 0.8550, a: 1.0 },
        dark_accent: Color { r: 0.78, g: 0.24, b: 0.08, a: 1.0 },
        light_accent: Color { r: 0.5520, g: 0.1095, b: 0.0423, a: 1.0 },
    },
    PalettePreset {
        id: "opencode",
        name: "OpenCode",
        dark_bg: Color { r: 0.009, g: 0.010, b: 0.013, a: 1.0 },
        light_bg: Color { r: 0.955, g: 0.958, b: 0.965, a: 1.0 },
        dark_accent: Color { r: 0.16, g: 0.36, b: 0.95, a: 1.0 },
        light_accent: Color { r: 0.08, g: 0.25, b: 0.82, a: 1.0 },
    },
    PalettePreset {
        id: "catppuccin",
        name: "Catppuccin",
        dark_bg: Color { r: 0.013, g: 0.013, b: 0.025, a: 1.0 },
        light_bg: Color { r: 0.880, g: 0.892, b: 0.930, a: 1.0 },
        dark_accent: Color { r: 0.56, g: 0.34, b: 0.90, a: 1.0 },
        light_accent: Color { r: 0.42, g: 0.14, b: 0.78, a: 1.0 },
    },
    PalettePreset {
        id: "tokyo",
        name: "Tokyo Night",
        dark_bg: Color { r: 0.010, g: 0.012, b: 0.022, a: 1.0 },
        light_bg: Color { r: 0.89, g: 0.90, b: 0.93, a: 1.0 },
        dark_accent: Color { r: 0.22, g: 0.44, b: 0.96, a: 1.0 },
        light_accent: Color { r: 0.10, g: 0.26, b: 0.78, a: 1.0 },
    },
    PalettePreset {
        id: "gruvbox",
        name: "Gruvbox",
        dark_bg: Color { r: 0.020, g: 0.020, b: 0.020, a: 1.0 },
        light_bg: Color { r: 0.93, g: 0.88, b: 0.70, a: 1.0 },
        dark_accent: Color { r: 0.76, g: 0.46, b: 0.04, a: 1.0 },
        light_accent: Color { r: 0.55, g: 0.22, b: 0.02, a: 1.0 },
    },
    PalettePreset {
        id: "nord",
        name: "Nord",
        dark_bg: Color { r: 0.026, g: 0.035, b: 0.052, a: 1.0 },
        light_bg: Color { r: 0.88, g: 0.90, b: 0.93, a: 1.0 },
        dark_accent: Color { r: 0.26, g: 0.52, b: 0.68, a: 1.0 },
        light_accent: Color { r: 0.14, g: 0.34, b: 0.50, a: 1.0 },
    },
];

pub fn render_palette_swatches(s: &DesktopState) -> El {
    let cur = if s.prefs.palette_id.is_empty() { "vayu" } else { s.prefs.palette_id.as_str() };
    let mut r = row().w_full().flex_wrap().gap(8.0);
    for p in PALETTES {
        let on = cur == p.id;
        let pid = p.id.to_string();
        r = r.child(
            row()
                .key(format!("pal-sw-{}", p.id))
                .role("button")
                .px(10.0)
                .py(7.0)
                .gap(7.0)
                .radius(10.0)
                .fill(if on { surface_alt() } else { crate::theme::surface() })
                .border(if on { 1.5 } else { 1.0 }, if on { p.dark_accent } else { divider() })
                .center_y()
                .child(
                    row().gap(0.0).radius(6.0)
                        .child(el().w(12.0).h(16.0).fill(p.dark_bg).radius(3.0))
                        .child(el().w(12.0).h(16.0).fill(p.dark_accent).radius(3.0)),
                )
                .child(lbl_b(p.name, 11.8, if on { white() } else { text_col() }))
                .on_press(move |st: &mut DesktopState| {
                    st.prefs.palette_id = pid.clone();
                    st.prefs.save();
                    st.show_toast(format!("Theme palette: {}", p.name));
                }),
        );
    }
    let _ = muted();
    r
}
