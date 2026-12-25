//! SwarmGraph child worker nodes and animated lightning bolt pulse links for the Rune overlay.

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
    body: r#"<path d="M 60 32 L 40 24 L 36 36 L 16 28 L 4 32" fill="none" stroke="currentColor" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static BOLT_RIGHT: Icon = Icon {
    name: "vayu-bolt-right",
    view: 64.0,
    body: r#"<path d="M 4 32 L 24 24 L 28 36 L 48 28 L 60 32" fill="none" stroke="currentColor" stroke-width="3.2" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub fn worker_color(status: &str) -> Color {
    match status {
        "working" | "running" => Color { r: 0.22, g: 0.74, b: 0.97, a: 1.0 },
        "blocked" | "stalled" => Color { r: 0.96, g: 0.62, b: 0.04, a: 1.0 },
        "done" | "idle" => Color { r: 0.13, g: 0.77, b: 0.37, a: 1.0 },
        "error" | "failed" => Color { r: 0.94, g: 0.27, b: 0.27, a: 1.0 },
        _ => Color { r: 0.58, g: 0.64, b: 0.72, a: 1.0 },
    }
}

fn pulse_alpha(pulses: &[LinkPulse], node_id: &str, now: f64) -> f32 {
    let mut best = 0.28f32;
    for p in pulses {
        if p.from == node_id || p.to == node_id {
            let age = (now - p.started_at).max(0.0);
            if age < 1.6 {
                let wave = (1.0 - (age / 1.6)) as f32;
                let glow = 0.35 + 0.65 * wave;
                if glow > best {
                    best = glow;
                }
            }
        }
    }
    best
}

fn node_pill(worker: &WorkerNode, accent: Color, active: bool) -> El {
    let core_bg = Color { r: 0.06, g: 0.09, b: 0.16, a: if active { 0.96 } else { 0.88 } };
    let short_id = if worker.id.len() > 10 {
        &worker.id[..10]
    } else {
        worker.id.as_str()
    };
    row()
        .key(format!("worker-{}", worker.id))
        .padding(8.0)
        .gap(6.0)
        .radius(999.0)
        .fill(core_bg)
        .child(
            el().size(10.0, 10.0)
                .radius(999.0)
                .fill(accent),
        )
        .child(
            col()
                .gap(1.0)
                .child(text(short_id.to_string()).color(Color { r: 0.97, g: 0.98, b: 0.99, a: 1.0 }))
                .child(text(worker.agent.clone()).color(accent.alpha(0.9))),
        )
}

pub fn render_swarm_side(
    workers: &[WorkerNode],
    pulses: &[LinkPulse],
    now: f64,
    is_left: bool,
) -> El {
    let mut strip = row().gap(4.0).center();
    for worker in workers {
        let base = worker_color(&worker.status);
        let alpha = pulse_alpha(pulses, &worker.id, now);
        let bolt = icon(if is_left { &BOLT_LEFT } else { &BOLT_RIGHT }, 38.0)
            .color(base.alpha(alpha));
        if is_left {
            strip = strip
                .child(node_pill(worker, base, alpha > 0.5))
                .child(bolt);
        } else {
            strip = strip
                .child(bolt)
                .child(node_pill(worker, base, alpha > 0.5));
        }
    }
    strip
}
