//! Unified Vayu desktop HUD (Linux & Windows via `anomalyco/rune`).
//! Mirrors the Android `ChakraOrbView` / `VoiceWaveView` + `omarchy-automation` HUD rules:
//! - 12-lobe fluid-gradient Chakra orb shows ALL voice states (glow, spin, breathe)
//! - Borderless translucent pill (`#E620201F`) stays HIDDEN until real transcript/reply/error text exists
//! - 9-bar animated waveform inside the pill while active
//! - Zero status spam (`IDLE`, `LISTENING`, `Ready`) cluttering the pill

use std::f32::consts::PI;

use rune::shape::Gradient as ShapeGradient;
use rune::{
    Color, El, Shape, Spring, Transition, col, el, row, text,
};

use crate::swarm_view::{LinkPulse, WorkerNode, render_swarm_side};

pub const SURFACE_GLASS: Color = Color { r: 0.01444, g: 0.01444, b: 0.01370, a: 0.90 }; // #20201F
pub const TEXT: Color = Color { r: 0.83880, g: 0.83880, b: 0.81485, a: 1.00 }; // #ECECE9
pub const MUTED: Color = Color { r: 0.32314, g: 0.32314, b: 0.30054, a: 1.00 }; // #9A9A95
pub const ACCENT: Color = Color { r: 0.69387, g: 0.18447, b: 0.09531, a: 1.00 }; // #D97757
pub const GREEN: Color = Color { r: 0.07227, g: 0.42869, b: 0.22323, a: 1.00 }; // #4CAF82
pub const MINT: Color = Color { r: 0.20508, g: 0.65141, b: 0.43415, a: 1.00 }; // #7DD3B0
pub const AMBER: Color = Color { r: 0.78354, g: 0.39676, b: 0.07227, a: 1.00 }; // #E5A94C
pub const RED: Color = Color { r: 0.74540, g: 0.10224, b: 0.10224, a: 1.00 }; // #E05A5A
pub const RED_DEEP: Color = Color { r: 0.32778, g: 0.02519, b: 0.02519, a: 1.00 }; // #9B2C2C
pub const STANDBY_A: Color = Color { r: 0.06848, g: 0.06663, b: 0.05951, a: 1.00 }; // #4A4945
pub const STANDBY_B: Color = Color { r: 0.02416, g: 0.02315, b: 0.02122, a: 1.00 }; // #2B2A28
pub const SHEEN: Color = Color { r: 0.95597, g: 0.94731, b: 0.91310, a: 0.22 }; // #FAF9F5

pub fn state_pair(voice: &str) -> (Color, Color) {
    match voice.to_ascii_uppercase().as_str() {
        "LISTENING" | "RECORDING" => (GREEN, MINT),
        "WAITING" => (MINT, ACCENT),
        "PROCESSING" | "THINKING" => (MINT, GREEN),
        "SPEAKING" => (ACCENT, AMBER),
        "ERROR" => (RED, RED_DEEP),
        _ => (STANDBY_A, STANDBY_B),
    }
}

pub fn is_active_voice(voice: &str) -> bool {
    matches!(
        voice.to_ascii_uppercase().as_str(),
        "LISTENING" | "RECORDING" | "WAITING" | "PROCESSING" | "THINKING" | "SPEAKING"
    )
}

/// Filter out non-conversational daemon state strings so the pill stays hidden unless real text exists.
pub fn is_displayable_pill_text(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    !matches!(
        lower.as_str(),
        "ready"
            | "vayu ready"
            | "idle"
            | "idle."
            | "listening"
            | "listening..."
            | "listening…"
            | "new session"
            | "aborted"
            | "interrupted"
            | "stopped"
    )
}

fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let k = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * k,
        g: a.g + (b.g - a.g) * k,
        b: a.b + (b.b - a.b) * k,
        a: a.a + (b.a - a.a) * k,
    }
}

/// 12-lobe fluid-gradient Chakra orb matching Android `ChakraOrbView` & `ChakraCore.qml`.
pub fn render_chakra_orb(voice: &str, now: f64, size: f32) -> El {
    let upper = voice.to_ascii_uppercase();
    let (c_a, c_b) = state_pair(&upper);
    let c_mid = lerp_color(c_a, c_b, 0.52);
    let active = is_active_voice(&upper);
    let is_error = upper == "ERROR";

    let spin_speed = match upper.as_str() {
        "PROCESSING" | "THINKING" => 3.6,
        "WAITING" => 2.4,
        "SPEAKING" => 2.0,
        "LISTENING" | "RECORDING" => 1.5,
        _ => 0.0,
    };
    let spin_rad = (now * spin_speed) as f32;
    let phase = (now * if matches!(upper.as_str(), "SPEAKING" | "LISTENING" | "RECORDING") { 6.5 } else { 3.6 }) as f32;

    let breathe = match upper.as_str() {
        "SPEAKING" => 0.86 + 0.10 * phase.sin(),
        "LISTENING" | "RECORDING" => 0.86 + 0.07 * phase.sin(),
        "WAITING" | "PROCESSING" | "THINKING" => 0.86 + 0.06 * phase.sin(),
        "ERROR" => 0.86 + 0.05 * phase.sin(),
        _ => 0.82,
    };

    let pad = 12.0; // soft outer bloom margin
    let total = size + pad * 2.0;
    let cx = total * 0.5;
    let cy = total * 0.5;
    let base_r = (size * 0.46) * breathe;
    let amp = base_r * if active { 0.095 } else { 0.068 };

    let samples = 96usize;
    let lobes = 12.0f32;
    let mut points = Vec::with_capacity(samples);
    for i in 0..samples {
        let theta = (2.0 * PI * i as f32) / samples as f32;
        let r = base_r + amp * (theta * lobes).sin();
        points.push([cx + r * theta.cos(), cy + r * theta.sin()]);
    }

    let orb_shape = Shape::new()
        .view_box(total, total)
        .fill_gradient(
            points,
            ShapeGradient::linear_angle(
                spin_rad,
                [(0.0, c_a), (0.55, c_mid), (1.0, c_b)],
            ),
        );

    let inner_r = base_r * if active { 0.19 } else { 0.24 };
    let mut wrapper = el()
        .key("vayu-chakra-orb")
        .size(total, total)
        .center();

    if active || is_error {
        wrapper = wrapper.radial_gradient(
            [0.5, 0.5],
            total * 0.5,
            [
                (0.0, c_a.alpha(0.36)),
                (0.45, c_a.alpha(0.18)),
                (1.0, Color::TRANSPARENT),
            ],
        );
    }

    wrapper
        .child(
            el().size(total, total)
                .rotate(spin_rad * 0.35)
                .shape(orb_shape),
        )
        .child(
            el().pin(Some(cy - base_r * 0.18 - inner_r), None, None, Some(cx - base_r * 0.18 - inner_r))
                .size(inner_r * 2.0, inner_r * 2.0)
                .radius(999.0)
                .radial_gradient(
                    [0.5, 0.5],
                    inner_r,
                    [(0.0, SHEEN), (1.0, Color::TRANSPARENT)],
                ),
        )
}

/// Smooth 9-bar capsule waveform driven by live mic dBFS levels (falls back to gentle motion while speaking).
fn render_voice_wave(color: Color, levels: &[f32], now: f64) -> El {
    let bars = 9usize;
    let bar_w = 2.6f32;
    let gap = 2.6f32;
    let slot = bar_w + gap;
    let w = bars as f32 * slot;
    let h = 18.0f32;
    let cy = h * 0.5;
    let phase = (now * 7.8) as f32;
    let has_live = levels.iter().any(|&v| v > 0.01);

    let mut shape = Shape::new().view_box(w, h);
    for i in 0..bars {
        let amp = if has_live {
            let start = levels.len().saturating_sub(bars);
            let pad = bars.saturating_sub(levels.len());
            if i < pad { 0.0 } else { levels[start + (i - pad)].clamp(0.0, 1.0) }
        } else {
            let mid = (bars - 1) as f32 * 0.5;
            let center_w = 1.0 - ((i as f32 - mid).abs() / (bars as f32 * 0.5)) * 0.55;
            0.22 + 0.62 * center_w * (0.5 + 0.5 * (phase + i as f32 * 0.65).sin())
        };
        let bh = (amp * (h - 2.0)).max(bar_w);
        let left = i as f32 * slot + gap * 0.5;
        shape = shape.rounded_rect([left, cy - bh * 0.5, bar_w, bh], bar_w * 0.5, color);
    }

    el().key("vayu-wave").size(w, h).shape(shape)
}

/// Tight logical square enclosing the 48 px Chakra orb + 12 px outer bloom on each side.
pub const ORB_BOX: f32 = 76.0;
pub const PILL_MAX_W: f32 = 420.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HAlign {
    Start,
    Center,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudLayout {
    pub rect_x: f32,
    pub rect_y: f32,
    pub rect_w: f32,
    pub rect_h: f32,
    pub orb_local_x: f32,
    pub orb_local_y: f32,
    pub pill_below: bool,
    pub h_align: HAlign,
}

/// Compute a tight surface `Rect` around the orb that lets the orb touch every screen edge/corner
/// when idle, and opens the text pill away from the nearest edges (e.g. top-center -> bottom,
/// top-right -> down-left, bottom-left -> up-right) without moving the orb on screen.
pub fn compute_hud_layout(
    orb_pos: (f32, f32),
    bounds: (f32, f32),
    has_pill: bool,
    has_workers: bool,
) -> HudLayout {
    let max_ox = (bounds.0 - ORB_BOX).max(0.0);
    let max_oy = (bounds.1 - ORB_BOX).max(0.0);
    let ox = orb_pos.0.clamp(0.0, max_ox);
    let oy = orb_pos.1.clamp(0.0, max_oy);

    if !has_pill && !has_workers {
        return HudLayout {
            rect_x: ox,
            rect_y: oy,
            rect_w: ORB_BOX,
            rect_h: ORB_BOX,
            orb_local_x: 0.0,
            orb_local_y: 0.0,
            pill_below: oy < bounds.1 * 0.55,
            h_align: HAlign::Center,
        };
    }

    let orb_cx = ox + ORB_BOX * 0.5;
    let orb_cy = oy + ORB_BOX * 0.5;
    let pill_below = orb_cy < bounds.1 * 0.55;
    let h_align = if orb_cx < bounds.0 * 0.30 {
        HAlign::Start
    } else if orb_cx > bounds.0 * 0.70 {
        HAlign::End
    } else {
        HAlign::Center
    };

    let w = (if has_workers { 580.0f32 } else { 460.0f32 }).min(bounds.0);
    let h = (if has_pill { 200.0f32 } else { ORB_BOX + 24.0 }).min(bounds.1);

    let ideal_rx = match h_align {
        HAlign::Start => ox,
        HAlign::End => ox + ORB_BOX - w,
        HAlign::Center => orb_cx - w * 0.5,
    };
    let ideal_ry = if pill_below { oy } else { oy + ORB_BOX - h };

    let rect_x = ideal_rx.clamp(0.0, (bounds.0 - w).max(0.0));
    let rect_y = ideal_ry.clamp(0.0, (bounds.1 - h).max(0.0));
    let orb_local_x = (ox - rect_x).clamp(0.0, (w - ORB_BOX).max(0.0));
    let orb_local_y = (oy - rect_y).clamp(0.0, (h - ORB_BOX).max(0.0));

    HudLayout { rect_x, rect_y, rect_w: w, rect_h: h, orb_local_x, orb_local_y, pill_below, h_align }
}

pub fn has_displayable_pill(user_text: &str, reply_text: &str) -> bool {
    is_displayable_pill_text(user_text) || is_displayable_pill_text(reply_text)
}

fn build_text_pill(voice: &str, user_text: &str, reply_text: &str, levels: &[f32], now: f64) -> Option<El> {
    let show_user = is_displayable_pill_text(user_text);
    let show_reply = is_displayable_pill_text(reply_text);
    if !show_user && !show_reply {
        return None;
    }
    let upper = voice.to_ascii_uppercase();
    let (accent, _) = state_pair(&upper);
    let active = is_active_voice(&upper);
    let mut text_col = col().max_w(PILL_MAX_W).gap(2.0);
    if show_user {
        let u: String = user_text.trim().chars().take(140).collect();
        text_col = text_col.child(text(u).color(MUTED).wrap());
    }
    if show_reply {
        let r: String = reply_text.trim().chars().take(180).collect();
        text_col = text_col.child(text(r).color(TEXT).wrap());
    }
    let mut pill_inner = row().gap(11.0).center();
    if active {
        pill_inner = pill_inner.child(render_voice_wave(accent, levels, now));
    }
    pill_inner = pill_inner.child(text_col);
    Some(
        el().key("vayu-text-pill")
            .padding(10.0)
            .pl(14.0)
            .pr(16.0)
            .radius(22.0)
            .fill(SURFACE_GLASS)
            .transition(Transition::scale(0.94).combined(Transition::opacity()))
            .transition_motion(Spring::new(0.18, 0.0), Spring::new(0.14, 0.0))
            .child(pill_inner),
    )
}

/// Returns `(orb_row_with_wings, optional_pill)` so the host can place the pill adaptively
/// (below/above + left/center/right) while keeping only visible pieces `.hit()`-enabled.
pub fn render_hud_parts(
    voice: &str,
    user_text: &str,
    reply_text: &str,
    workers: &[WorkerNode],
    pulses: &[LinkPulse],
    levels: &[f32],
    now: f64,
    hidden: bool,
) -> Option<(El, Option<El>)> {
    if hidden {
        return None;
    }
    let upper = voice.to_ascii_uppercase();
    let orb = el().size(ORB_BOX, ORB_BOX).center().child(render_chakra_orb(&upper, now, 48.0));

    let mid = workers.len().div_ceil(2);
    let left_workers = &workers[..mid];
    let right_workers = &workers[mid..];
    let orb_row = if left_workers.is_empty() && right_workers.is_empty() {
        orb
    } else {
        let mut r = row().gap(8.0).center();
        if !left_workers.is_empty() {
            r = r.child(render_swarm_side(left_workers, pulses, now, true));
        }
        r = r.child(orb);
        if !right_workers.is_empty() {
            r = r.child(render_swarm_side(right_workers, pulses, now, false));
        }
        r
    };
    let pill = build_text_pill(&upper, user_text, reply_text, levels, now);
    Some((orb_row, pill))
}

#[allow(dead_code)]
pub fn render_hud_overlay(
    voice: &str,
    user_text: &str,
    reply_text: &str,
    workers: &[WorkerNode],
    pulses: &[LinkPulse],
    levels: &[f32],
    now: f64,
    hidden: bool,
) -> El {
    let Some((orb_row, pill)) = render_hud_parts(voice, user_text, reply_text, workers, pulses, levels, now, hidden) else {
        return el().w_full().h_full();
    };
    let mut stack = col().gap(6.0).center();
    stack = stack.child(orb_row);
    if let Some(p) = pill {
        stack = stack.child(p);
    }
    el().w_full().h_full().padding(8.0).center().child(stack)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_hud_hugs_all_edges_and_corners() {
        let b = (1536.0, 864.0);
        let tl = compute_hud_layout((0.0, 0.0), b, false, false);
        assert_eq!((tl.rect_x, tl.rect_y, tl.rect_w, tl.rect_h), (0.0, 0.0, ORB_BOX, ORB_BOX));
        let br = compute_hud_layout((b.0, b.1), b, false, false);
        assert_eq!((br.rect_x, br.rect_y), (b.0 - ORB_BOX, b.1 - ORB_BOX));
    }

    #[test]
    fn adaptive_pill_places_away_from_edges() {
        let b = (1536.0, 864.0);
        let top_center = compute_hud_layout((730.0, 12.0), b, true, false);
        assert!(top_center.pill_below);
        assert_eq!(top_center.h_align, HAlign::Center);

        let top_right = compute_hud_layout((1460.0, 10.0), b, true, false);
        assert!(top_right.pill_below);
        assert_eq!(top_right.h_align, HAlign::End);
        assert_eq!(top_right.rect_x + top_right.rect_w, b.0);

        let bottom_left = compute_hud_layout((8.0, 780.0), b, true, false);
        assert!(!bottom_left.pill_below);
        assert_eq!(bottom_left.h_align, HAlign::Start);
        assert_eq!(bottom_left.rect_x, 8.0);
    }
}
