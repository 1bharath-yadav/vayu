//! ChatGPT-inspired floating dark-glass capsule, rotating/breathing Chakra orb, and inverted shimmer.

use rune::{Color, El, Icon, col, el, icon, row, text};

use crate::swarm_view::{LinkPulse, WorkerNode, render_swarm_side};

static CHAKRA_RING: Icon = Icon {
    name: "vayu-chakra-ring",
    view: 48.0,
    body: r#"<circle cx="24" cy="24" r="19" fill="none" stroke="currentColor" stroke-width="2.2" stroke-dasharray="14 6 4 6" stroke-linecap="round" opacity="0.92"/><circle cx="24" cy="24" r="12.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-dasharray="5 5" opacity="0.65"/>"#,
};

static CHAKRA_CORE: Icon = Icon {
    name: "vayu-chakra-core",
    view: 48.0,
    body: r#"<circle cx="24" cy="24" r="5.5" fill="currentColor"/>"#,
};

pub fn state_accent(voice: &str) -> Color {
    match voice.to_ascii_uppercase().as_str() {
        "LISTENING" => Color { r: 0.06, g: 0.64, b: 0.50, a: 1.0 }, // ChatGPT #10A37F
        "RECORDING" => Color { r: 0.94, g: 0.27, b: 0.27, a: 1.0 }, // #EF4444
        "PROCESSING" => Color { r: 0.21, g: 0.79, b: 0.65, a: 1.0 }, // Mint #36C9A7
        "SPEAKING" => Color { r: 0.93, g: 0.93, b: 0.95, a: 1.0 }, // Bright monochrome #ECECF1
        "ERROR" => Color { r: 0.96, g: 0.25, b: 0.37, a: 1.0 },
        _ => Color { r: 0.77, g: 0.77, b: 0.82, a: 1.0 }, // Calm #C5C5D2
    }
}

pub fn render_hud_overlay(
    voice: &str,
    label: &str,
    workers: &[WorkerNode],
    pulses: &[LinkPulse],
    now: f64,
    hidden: bool,
) -> El {
    if hidden {
        return el().w_full().h_full();
    }

    let upper = voice.to_ascii_uppercase();
    let accent = state_accent(&upper);
    let active = matches!(upper.as_str(), "LISTENING" | "RECORDING" | "PROCESSING" | "SPEAKING");

    // Smooth continuous rotation speed scaled by state energy.
    let spin_rate = match upper.as_str() {
        "PROCESSING" => 2.2,
        "RECORDING" => 1.6,
        "SPEAKING" => 1.2,
        "LISTENING" => 0.9,
        _ => 0.25,
    };
    let angle = (now * spin_rate) as f32;
    let breath = if active {
        0.94 + 0.10 * (((now * 3.4).sin() * 0.5 + 0.5) as f32)
    } else {
        1.0
    };

    // Inverted shimmer: crisp bright text (#ECECF1) + subtle dim sweeping progress segment.
    let sweep = ((now * 1.4).sin() * 0.5 + 0.5) as f32;
    let seg_left = 10.0 * sweep;
    let seg_alpha = if active { 0.38 + 0.42 * sweep } else { 0.22 };

    let mid = workers.len().div_ceil(2);
    let left_workers = &workers[..mid];
    let right_workers = &workers[mid..];

    let orb = el()
        .key("vayu-orb")
        .size(30.0, 30.0)
        .center()
        .child(
            icon(&CHAKRA_RING, 30.0)
                .rotate(angle)
                .scale(breath)
                .color(accent),
        )
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .center()
                .child(icon(&CHAKRA_CORE, 30.0).scale(breath * 0.95).color(accent)),
        );

    let rim_top = if active {
        accent.alpha(0.45)
    } else {
        Color { r: 0.30, g: 0.30, b: 0.34, a: 0.9 }
    };
    let rim_bottom = Color { r: 0.15, g: 0.15, b: 0.18, a: 0.95 };

    let shimmer_track = row()
        .size(56.0, 3.0)
        .pl(seg_left * 2.8)
        .radius(999.0)
        .fill(Color { r: 0.24, g: 0.25, b: 0.29, a: 0.55 })
        .child(
            el().size(26.0, 3.0)
                .radius(999.0)
                .fill(accent.alpha(seg_alpha)),
        );

    let parent_pill = row()
        .key("vayu-parent-pill")
        .padding(11.0)
        .pl(14.0)
        .pr(18.0)
        .gap(12.0)
        .center()
        .radius(999.0)
        .fill(Color { r: 0.08, g: 0.08, b: 0.09, a: 0.94 }) // #141417 ChatGPT dark capsule
        .border_gradient(1.0, rim_top, rim_bottom)
        .child(orb)
        .child(
            col()
                .gap(3.0)
                .child(
                    text(label.to_string())
                        .color(Color { r: 0.93, g: 0.93, b: 0.95, a: 1.0 }), // #ECECF1
                )
                .child(
                    row()
                        .gap(8.0)
                        .center()
                        .child(text(upper).color(Color { r: 0.65, g: 0.65, b: 0.72, a: 1.0 }))
                        .child(shimmer_track),
                ),
        );

    let mut cluster = row().gap(6.0).center();
    if !left_workers.is_empty() {
        cluster = cluster.child(render_swarm_side(left_workers, pulses, now, true));
    }
    cluster = cluster.child(parent_pill);
    if !right_workers.is_empty() {
        cluster = cluster.child(render_swarm_side(right_workers, pulses, now, false));
    }

    col()
        .w_full()
        .h_full()
        .padding(10.0)
        .child(row().w_full().center().child(cluster))
}
