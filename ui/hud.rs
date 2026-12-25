//! Floating parent orb, bright-text / dim-shimmer status pill, and symmetrical swarm layout.

use rune::{Color, El, Icon, col, el, icon, row, text};

use crate::swarm_view::{LinkPulse, WorkerNode, render_swarm_side};

static CHAKRA_ORB: Icon = Icon {
    name: "vayu-chakra-orb",
    view: 48.0,
    body: r#"<circle cx="24" cy="24" r="19" fill="none" stroke="currentColor" stroke-width="3.2" opacity="0.92"/><circle cx="24" cy="24" r="12" fill="none" stroke="currentColor" stroke-width="2" stroke-dasharray="6 4" opacity="0.72"/><circle cx="24" cy="24" r="6" fill="currentColor"/>"#,
};

pub fn state_accent(voice: &str) -> Color {
    match voice.to_ascii_uppercase().as_str() {
        "LISTENING" => Color { r: 0.13, g: 0.77, b: 0.37, a: 1.0 },
        "RECORDING" => Color { r: 0.94, g: 0.27, b: 0.27, a: 1.0 },
        "PROCESSING" => Color { r: 0.96, g: 0.62, b: 0.04, a: 1.0 },
        "SPEAKING" => Color { r: 0.66, g: 0.33, b: 0.97, a: 1.0 },
        "ERROR" => Color { r: 0.96, g: 0.25, b: 0.37, a: 1.0 },
        _ => Color { r: 0.22, g: 0.74, b: 0.97, a: 1.0 },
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

    let accent = state_accent(voice);
    let mid = workers.len().div_ceil(2);
    let left_workers = &workers[..mid];
    let right_workers = &workers[mid..];

    // Inverted shimmer: bright readable text (#F8FAFC) with a subtle dim sweeping glow bar beneath.
    let shimmer_x = ((now * 1.15).sin() * 0.5 + 0.5) as f32;
    let shimmer_alpha = 0.22 + 0.26 * shimmer_x;
    let orb_pulse = if voice.eq_ignore_ascii_case("PROCESSING") || voice.eq_ignore_ascii_case("LISTENING") {
        0.72 + 0.28 * ((now * 3.8).sin() * 0.5 + 0.5) as f32
    } else {
        0.95
    };

    let parent_pill = row()
        .key("vayu-parent-pill")
        .padding(11.0)
        .pl(18.0)
        .pr(18.0)
        .gap(12.0)
        .center()
        .radius(999.0)
        .fill(Color { r: 0.04, g: 0.06, b: 0.11, a: 0.94 })
        .child(
            icon(&CHAKRA_ORB, 30.0)
                .key("vayu-orb")
                .color(accent.alpha(orb_pulse)),
        )
        .child(
            col()
                .gap(3.0)
                .child(
                    text(label.to_string())
                        .color(Color { r: 0.97, g: 0.98, b: 0.99, a: 1.0 }),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center()
                        .child(text(voice.to_ascii_uppercase()).color(accent))
                        .child(
                            el().size(46.0, 2.5)
                                .radius(999.0)
                                .fill(accent.alpha(shimmer_alpha)),
                        ),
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
        .padding(20.0)
        .child(row().w_full().center().child(cluster))
}
