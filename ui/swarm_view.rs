//! Clean ChatGPT-style monochrome SwarmGraph child nodes with animated lightning bolt pulses.

use rune::{Color, El, Icon, col, el, icon, row, text};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkerNode {
    pub id: String,
    pub agent: String,
    pub status: String,
}

#[derive(Debug, Clone)]
pub struct LinkPulse {
    pub from: String,
    pub to: String,
    pub started_at: f64,
}

static BOLT_LEFT: Icon = Icon {
    name: "vayu-bolt-left",
    view: 64.0,
    body: r#"<path d="M 60 32 L 42 25 L 36 37 L 20 27 L 4 32" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static BOLT_RIGHT: Icon = Icon {
    name: "vayu-bolt-right",
    view: 64.0,
    body: r#"<path d="M 4 32 L 22 25 L 28 37 L 44 27 L 60 32" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static BOLT_CORE_LEFT: Icon = Icon {
    name: "vayu-bolt-core-left",
    view: 64.0,
    body: r#"<path d="M 60 32 L 42 25 L 36 37 L 20 27 L 4 32" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static BOLT_CORE_RIGHT: Icon = Icon {
    name: "vayu-bolt-core-right",
    view: 64.0,
    body: r#"<path d="M 4 32 L 22 25 L 28 37 L 44 27 L 60 32" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub fn worker_color(status: &str) -> Color {
    match status {
        "working" | "running" => Color { r: 0.06, g: 0.64, b: 0.50, a: 1.0 }, // #10A37F
        "blocked" | "stalled" => Color { r: 0.96, g: 0.62, b: 0.04, a: 1.0 },
        "done" | "idle" => Color { r: 0.21, g: 0.79, b: 0.65, a: 1.0 }, // #36C9A7
        "error" | "failed" => Color { r: 0.94, g: 0.27, b: 0.27, a: 1.0 },
        _ => Color { r: 0.56, g: 0.56, b: 0.63, a: 1.0 }, // #8E8EA0
    }
}

fn pulse_strength(pulses: &[LinkPulse], node_id: &str, now: f64) -> f32 {
    let mut best = 0.0f32;
    for p in pulses {
        if p.from == node_id || p.to == node_id {
            let age = (now - p.started_at).max(0.0);
            if age < 1.8 {
                let decay = (1.0 - age / 1.8) as f32;
                let flicker = 0.65 + 0.35 * ((age * 16.0).sin() as f32);
                best = best.max(decay * flicker);
            }
        }
    }
    best
}

fn node_pill(worker: &WorkerNode, accent: Color, pulse: f32, now: f64) -> El {
    let is_working = matches!(worker.status.as_str(), "working" | "running");
    let dot_scale = if is_working {
        0.92 + 0.22 * (((now * 4.2).sin() * 0.5 + 0.5) as f32)
    } else {
        1.0
    };
    let short_id = if worker.id.len() > 11 {
        &worker.id[..11]
    } else {
        worker.id.as_str()
    };
    let rim_top = if pulse > 0.15 {
        accent.alpha(0.35 + 0.45 * pulse)
    } else {
        Color { r: 0.29, g: 0.29, b: 0.33, a: 0.85 }
    };
    let rim_bottom = Color { r: 0.16, g: 0.16, b: 0.19, a: 0.9 };
    let card_scale = 1.0 + 0.03 * pulse;

    row()
        .key(format!("worker-{}", worker.id))
        .padding(7.0)
        .pl(11.0)
        .pr(12.0)
        .gap(7.0)
        .center()
        .scale(card_scale)
        .radius(999.0)
        .fill(Color { r: 0.09, g: 0.09, b: 0.10, a: 0.94 })
        .border_gradient(1.0, rim_top, rim_bottom)
        .child(
            el().size(8.0, 8.0)
                .scale(dot_scale)
                .radius(999.0)
                .fill(accent),
        )
        .child(
            col()
                .gap(1.0)
                .child(text(short_id.to_string()).color(Color { r: 0.93, g: 0.93, b: 0.95, a: 1.0 }))
                .child(text(worker.agent.clone()).color(Color { r: 0.56, g: 0.56, b: 0.63, a: 1.0 })),
        )
}

pub fn render_swarm_side(
    workers: &[WorkerNode],
    pulses: &[LinkPulse],
    now: f64,
    is_left: bool,
) -> El {
    let mut strip = row().gap(2.0).center();
    for worker in workers {
        let base = worker_color(&worker.status);
        let pulse = pulse_strength(pulses, &worker.id, now);
        let idle_breath = 0.24 + 0.10 * (((now * 2.0).sin() * 0.5 + 0.5) as f32);
        let glow_alpha = (idle_breath + 0.72 * pulse).min(1.0);
        let core_alpha = (0.18 + 0.82 * pulse).min(1.0);
        let bolt_svg = if is_left { &BOLT_LEFT } else { &BOLT_RIGHT };
        let core_svg = if is_left { &BOLT_CORE_LEFT } else { &BOLT_CORE_RIGHT };

        // Layered outer accent arc + crisp white filament when pulse travels across link.
        let bolt_layer = el()
            .size(38.0, 24.0)
            .center()
            .child(icon(bolt_svg, 36.0).color(base.alpha(glow_alpha)))
            .child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .center()
                    .child(icon(core_svg, 36.0).color(Color::WHITE.alpha(core_alpha * 0.85))),
            );

        if is_left {
            strip = strip
                .child(node_pill(worker, base, pulse, now))
                .child(bolt_layer);
        } else {
            strip = strip
                .child(bolt_layer)
                .child(node_pill(worker, base, pulse, now));
        }
    }
    strip
}
