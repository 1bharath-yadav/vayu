//! OpenCode-inspired streaming, thinking, and tool-activity animations for Rune.
//!
//! Ported directly from `anomalyco/opencode` (`packages/ui/src/components/`):
//! - `spinner-radar.ts`: 5×5 clockwise Soft Radar dot grid (`1.8 s` loop, steady centre dot, 48% ease-in-out trail).
//! - `progress.css`: `35%`-wide indeterminate track fill sweeping smoothly across `1.3 s` ease-in-out.
//! - `typewriter.css`: `1.0 s` step-end blinking streaming cursor (`│`).
//! - Shimmer heading sweep across active status labels (`Thinking` / `Streaming` / `Working`).

use rune::{Color, El, col, el, row};

use crate::theme::{accent, lbl, lbl_b, muted, surface_alt, text_col, white};

const RADAR_SPAN: i32 = 5;
const RADAR_LOOP_SEC: f64 = 1.8;
const RADAR_DIM: f32 = 0.20;
const RADAR_FADE: [f32; 13] = [
    1.0, 0.987, 0.934, 0.812, 0.599, 0.384, 0.238, 0.143, 0.081, 0.041, 0.017, 0.004, 0.0,
];

fn frac(v: f64) -> f64 {
    v - v.floor()
}

fn trail_level(pct: f64) -> f32 {
    if pct <= 0.0 {
        return 0.55;
    }
    if pct >= 48.0 {
        return 0.0;
    }
    let idx = pct / 4.0;
    let i0 = idx.floor() as usize;
    let i1 = (i0 + 1).min(RADAR_FADE.len() - 1);
    let t = (idx - i0 as f64) as f32;
    0.55 * (RADAR_FADE[i0] + (RADAR_FADE[i1] - RADAR_FADE[i0]) * t)
}

fn radar_dot_opacity(gx: i32, gy: i32, phase: f64) -> f32 {
    if gx == 0 && gy == 0 {
        return RADAR_DIM + (1.0 - RADAR_DIM) * 0.55;
    }
    let at = frac((gx as f64).atan2(-gy as f64) / std::f64::consts::TAU);
    let delta_pct = frac(phase - at) * 100.0;
    let level = if delta_pct <= 7.0 {
        1.0
    } else if delta_pct < 12.0 {
        let t = ((delta_pct - 7.0) / 5.0) as f32;
        1.0 + (trail_level(12.0) - 1.0) * t
    } else {
        trail_level(delta_pct)
    };
    (RADAR_DIM + (1.0 - RADAR_DIM) * level).clamp(RADAR_DIM, 1.0)
}

/// Soft Radar 5×5 clockwise sweeping dot spinner matching OpenCode's `Spinner`.
/// Every instance reading `now` stays automatically in phase.
pub fn soft_radar_spinner(now: f64, px: f32, color: Color) -> El {
    let phase = frac(now / RADAR_LOOP_SEC);
    let unit = px / 16.0;
    let dot_sz = 2.0 * unit;
    let pitch = 3.0 * unit;
    let mut grid = col().w(px).h(px).gap(pitch - dot_sz).center();
    for r in 0..RADAR_SPAN {
        let gy = r - (RADAR_SPAN - 1) / 2;
        let mut line = row().gap(pitch - dot_sz).center_y();
        for c in 0..RADAR_SPAN {
            let gx = c - (RADAR_SPAN - 1) / 2;
            let op = radar_dot_opacity(gx, gy, phase);
            line = line.child(
                el().w(dot_sz)
                    .h(dot_sz)
                    .radius(dot_sz * 0.35)
                    .fill(color.alpha(op)),
            );
        }
        grid = grid.child(line);
    }
    grid
}

/// Shimmering status label (dim base text with a bright highlight crest sweeping left→right).
pub fn shimmer_label(text: &str, now: f64, size: f32, base: Color, bright: Color) -> El {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len().max(1) as f64;
    let sweep_pos = frac(now / 1.6) * (n + 5.0) - 2.5;
    let mut r = row().center_y();
    for (i, ch) in chars.into_iter().enumerate() {
        let dist = (i as f64 - sweep_pos).abs();
        let k = (1.0 - dist / 2.6).clamp(0.0, 1.0) as f32;
        let glow = k * k * (3.0 - 2.0 * k);
        let c = Color {
            r: base.r + (bright.r - base.r) * glow,
            g: base.g + (bright.g - base.g) * glow,
            b: base.b + (bright.b - base.b) * glow,
            a: 1.0,
        };
        r = r.child(lbl_b(ch.to_string(), size, c));
    }
    r
}

/// OpenCode `progress.css` indeterminate sweeping track (`35%` pill across `1.3 s` ease-in-out).
pub fn indeterminate_bar(now: f64, color: Color) -> El {
    let raw = frac(now / 1.3);
    // Ease-in-out cubic matching CSS `ease-in-out`.
    let eased = if raw < 0.5 {
        4.0 * raw * raw * raw
    } else {
        1.0 - (-2.0 * raw + 2.0).powi(3) / 2.0
    };
    let seg = 0.32_f32;
    let lead = (eased as f32) * (1.0 - seg);
    let trail = (1.0 - seg - lead).max(0.0);
    row()
        .w_full()
        .h(2.0)
        .radius(1.0)
        .fill(surface_alt())
        .clip_x()
        .child(el().grow(lead.max(0.001)).h(2.0))
        .child(el().grow(seg).h(2.0).radius(1.0).fill(color))
        .child(el().grow(trail.max(0.001)).h(2.0))
}

/// OpenCode `typewriter.css` `1.0 s` step-end blinking streaming cursor (`│`).
pub fn streaming_cursor(now: f64) -> El {
    let on = frac(now) < 0.5;
    lbl("│", 13.5, if on { accent() } else { text_col().alpha(0.0) })
}

/// Convenience helper for consistent subtle OpenCode activity text color.
pub fn activity_shimmer(label: &str, now: f64) -> El {
    shimmer_label(label, now, 12.2, muted(), white())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radar_center_is_steady_and_outer_dots_sweep_in_range() {
        let c0 = radar_dot_opacity(0, 0, 0.0);
        let c1 = radar_dot_opacity(0, 0, 0.5);
        assert!((c0 - c1).abs() < 1e-6);
        assert!((c0 - 0.64).abs() < 0.01);

        let top_lit = radar_dot_opacity(0, -2, 0.0);
        let top_dim = radar_dot_opacity(0, -2, 0.75);
        assert!(top_lit > top_dim);
        assert!(top_lit <= 1.0 && top_dim >= RADAR_DIM);
    }
}
