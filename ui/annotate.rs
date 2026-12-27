//! Lazy click-through multi-display drawing & pointing overlay (`vayu-annotate`).
//! Renders normalized `[0.0, 1000.0]` annotations (`box`, `circle`, `arrow`, `underline`,
//! `text`, `badge`, `pointer`) inside the single-process Rune host with TTL expiry and
//! stale-ack protection for Wayland `SuspendOverlay` / `ResumeOverlay` capture sync.

use std::f32::consts::PI;

use rune::{Color, El, LineCap, Shape, el, text};

const GLASS_BG: Color = Color { r: 0.01444, g: 0.01444, b: 0.01370, a: 0.90 };
const INK_LIGHT: Color = Color { r: 0.83880, g: 0.83880, b: 0.81485, a: 1.00 };
const DEFAULT_ACCENT: Color = Color { r: 0.69387, g: 0.18447, b: 0.09531, a: 1.00 }; // #D97757

#[derive(Debug, Clone)]
pub struct AnnotateItem {
    pub id: String,
    pub kind: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: String,
    pub color: String,
    /// Monotonic clock deadline in seconds (`None` = persistent until `ClearOverlay`).
    pub expires_at: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct SharedAnnotate {
    pub items: Vec<AnnotateItem>,
    pub suspended: bool,
    pub latest_ack_id: u64,
    pub pending_ack: Option<u64>,
    pub seq: u64,
    pub clock: f64,
}

impl SharedAnnotate {
    pub fn demo() -> Self {
        Self {
            items: vec![
                AnnotateItem {
                    id: "d-box".into(),
                    kind: "box".into(),
                    x: 80.0, y: 120.0, w: 260.0, h: 160.0,
                    label: "Target panel".into(),
                    color: "#D97757".into(),
                    expires_at: None,
                },
                AnnotateItem {
                    id: "d-circle".into(),
                    kind: "circle".into(),
                    x: 420.0, y: 140.0, w: 150.0, h: 150.0,
                    label: "Check status".into(),
                    color: "#4CAF82".into(),
                    expires_at: None,
                },
                AnnotateItem {
                    id: "d-arrow".into(),
                    kind: "arrow".into(),
                    x: 340.0, y: 200.0, w: 120.0, h: 140.0,
                    label: "Drag here".into(),
                    color: "#E5A94C".into(),
                    expires_at: None,
                },
                AnnotateItem {
                    id: "d-underline".into(),
                    kind: "underline".into(),
                    x: 90.0, y: 420.0, w: 300.0, h: 24.0,
                    label: "Key line".into(),
                    color: "#7DD3B0".into(),
                    expires_at: None,
                },
                AnnotateItem {
                    id: "d-text".into(),
                    kind: "text".into(),
                    x: 620.0, y: 140.0, w: 0.0, h: 0.0,
                    label: "Normalized [0..1000] callout".into(),
                    color: "#ECECE9".into(),
                    expires_at: None,
                },
                AnnotateItem {
                    id: "d-badge".into(),
                    kind: "badge".into(),
                    x: 620.0, y: 260.0, w: 0.0, h: 0.0,
                    label: "4".into(),
                    color: "#D97757".into(),
                    expires_at: None,
                },
                AnnotateItem {
                    id: "d-pointer".into(),
                    kind: "pointer".into(),
                    x: 720.0, y: 460.0, w: 0.0, h: 0.0,
                    label: "Click here".into(),
                    color: "#E05A5A".into(),
                    expires_at: None,
                },
            ],
            suspended: false,
            latest_ack_id: 0,
            pending_ack: None,
            seq: 1,
            clock: 0.0,
        }
    }

    pub fn apply_draw(&mut self, mut item: AnnotateItem, ttl_ms: u64) {
        item.x = item.x.clamp(0.0, 1000.0);
        item.y = item.y.clamp(0.0, 1000.0);
        item.w = item.w.clamp(0.0, 1000.0);
        item.h = item.h.clamp(0.0, 1000.0);
        item.expires_at = (ttl_ms > 0).then(|| self.clock + ttl_ms as f64 / 1000.0);
        if let Some(slot) = self.items.iter_mut().find(|i| i.id == item.id) {
            *slot = item;
        } else {
            self.items.push(item);
        }
        self.seq += 1;
    }

    pub fn apply_clear(&mut self, id: Option<&str>) {
        match id {
            Some(target) => self.items.retain(|i| i.id != target),
            None => self.items.clear(),
        }
        self.seq += 1;
    }

    pub fn prune_expired(&mut self, now: f64) -> bool {
        self.clock = now;
        let before = self.items.len();
        self.items.retain(|i| i.expires_at.is_none_or(|exp| exp > now));
        let changed = self.items.len() != before;
        if changed {
            self.seq += 1;
        }
        changed
    }

    /// Suspend active annotations for Wayland capture. Ignores stale `ack_id`s so a
    /// delayed message can never re-hide the overlay after a newer `Suspend`/`Resume`.
    /// Returns `true` if a caller should immediately ack (no visible items to hide).
    pub fn suspend(&mut self, ack_id: u64) -> bool {
        if ack_id < self.latest_ack_id || (self.latest_ack_id > 0 && ack_id == self.latest_ack_id) {
            return false;
        }
        self.latest_ack_id = ack_id;
        if self.items.is_empty() {
            self.suspended = false;
            self.pending_ack = None;
            return true;
        }
        self.suspended = true;
        self.pending_ack = Some(ack_id);
        self.seq += 1;
        false
    }

    pub fn resume(&mut self) {
        self.pending_ack = None;
        if self.suspended {
            self.suspended = false;
            self.seq += 1;
        }
    }

    pub fn take_pending_ack(&mut self) -> Option<u64> {
        self.pending_ack.take()
    }

    pub fn should_show(&self) -> bool {
        !self.suspended && !self.items.is_empty()
    }
}

fn srgb_to_linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn parse_hex_color(raw: &str) -> Color {
    let hex = raw.trim().trim_start_matches('#');
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    match hex.len() {
        6 => {
            if let (Some(r), Some(g), Some(b)) = (byte(0), byte(2), byte(4)) {
                Color { r: srgb_to_linear(r), g: srgb_to_linear(g), b: srgb_to_linear(b), a: 1.0 }
            } else {
                DEFAULT_ACCENT
            }
        }
        8 => {
            if let (Some(r), Some(g), Some(b), Some(a)) = (byte(0), byte(2), byte(4), byte(6)) {
                Color { r: srgb_to_linear(r), g: srgb_to_linear(g), b: srgb_to_linear(b), a: a as f32 / 255.0 }
            } else {
                DEFAULT_ACCENT
            }
        }
        _ => DEFAULT_ACCENT,
    }
}

fn norm_to_px(x: f32, y: f32, w: f32, h: f32, dw: f32, dh: f32) -> (f32, f32, f32, f32) {
    (x * 0.001 * dw, y * 0.001 * dh, w * 0.001 * dw, h * 0.001 * dh)
}

fn label_chip(content: &str, accent: Color, x: f32, y: f32, dw: f32, dh: f32) -> El {
    let cx = x.clamp(6.0, (dw - 260.0).max(6.0));
    let cy = y.clamp(6.0, (dh - 34.0).max(6.0));
    el().pin(Some(cx), Some(cy), None, None)
        .max_w(320.0)
        .px(10.0)
        .py(4.0)
        .radius(8.0)
        .fill(GLASS_BG)
        .border(1.2, accent.alpha(0.72))
        .child(text(content.to_string()).color(INK_LIGHT).wrap())
}

pub fn render_annotations(items: &[AnnotateItem], dw: f32, dh: f32, suspended: bool) -> El {
    if suspended || items.is_empty() || dw <= 0.0 || dh <= 0.0 {
        return el().w_full().h_full();
    }
    let mut shape = Shape::new().view_box(dw, dh);
    let mut root = el().w_full().h_full();
    let mut chips: Vec<El> = Vec::new();

    for it in items {
        let color = parse_hex_color(&it.color);
        let (px, py, pw, ph) = norm_to_px(it.x, it.y, it.w, it.h, dw, dh);
        match it.kind.as_str() {
            "circle" => {
                let rx = (pw * 0.5).max(16.0);
                let ry = (ph * 0.5).max(16.0);
                let cx = px + pw * 0.5;
                let cy = py + ph * 0.5;
                let pts: Vec<[f32; 2]> = (0..48)
                    .map(|i| {
                        let a = 2.0 * PI * i as f32 / 48.0;
                        [cx + rx * a.cos(), cy + ry * a.sin()]
                    })
                    .collect();
                shape = shape.stroke_with(pts, true, 3.0, LineCap::Round, color);
                if !it.label.is_empty() {
                    chips.push(label_chip(&it.label, color, cx - rx, cy - ry - 30.0, dw, dh));
                }
            }
            "arrow" => {
                let a = [px, py];
                let b = [px + pw, py + ph];
                let dx = b[0] - a[0];
                let dy = b[1] - a[1];
                let len = (dx * dx + dy * dy).sqrt().max(1.0);
                let ux = dx / len;
                let uy = dy / len;
                let head = 14.0f32;
                let p1 = [b[0] - head * ux - 7.0 * uy, b[1] - head * uy + 7.0 * ux];
                let p2 = [b[0] - head * ux + 7.0 * uy, b[1] - head * uy - 7.0 * ux];
                shape = shape
                    .segment(a, b, 3.2, LineCap::Round, color)
                    .fill([b, p1, p2], color);
                if !it.label.is_empty() {
                    chips.push(label_chip(&it.label, color, a[0], a[1] - 28.0, dw, dh));
                }
            }
            "underline" => {
                let lw = pw.max(24.0);
                let ly = py + ph;
                shape = shape.rounded_rect([px, ly - 2.0, lw, 4.0], 2.0, color);
                if !it.label.is_empty() {
                    chips.push(label_chip(&it.label, color, px, ly + 8.0, dw, dh));
                }
            }
            "text" => {
                if !it.label.is_empty() {
                    chips.push(label_chip(&it.label, color, px, py, dw, dh));
                }
            }
            "badge" => {
                let txt = if it.label.is_empty() { &it.id } else { &it.label };
                chips.push(
                    el().pin(Some((px - 12.0).clamp(2.0, dw - 40.0)), Some((py - 12.0).clamp(2.0, dh - 28.0)), None, None)
                        .px(9.0)
                        .py(3.0)
                        .radius(999.0)
                        .fill(color)
                        .child(text(txt.to_string()).color(Color::WHITE)),
                );
            }
            "pointer" => {
                let ring: Vec<[f32; 2]> = (0..32)
                    .map(|i| {
                        let a = 2.0 * PI * i as f32 / 32.0;
                        [px + 18.0 * a.cos(), py + 18.0 * a.sin()]
                    })
                    .collect();
                shape = shape
                    .stroke_with(ring, true, 2.5, LineCap::Round, color.alpha(0.75))
                    .rounded_rect([px - 6.0, py - 6.0, 12.0, 12.0], 6.0, color);
                if !it.label.is_empty() {
                    chips.push(label_chip(&it.label, color, px + 24.0, py - 14.0, dw, dh));
                }
            }
            _ => {
                let bw = pw.max(12.0);
                let bh = ph.max(12.0);
                let r = [[px, py], [px + bw, py], [px + bw, py + bh], [px, py + bh]];
                shape = shape
                    .rounded_rect([px, py, bw, bh], 8.0, color.alpha(0.10))
                    .stroke_with(r, true, 2.8, LineCap::Round, color);
                if !it.label.is_empty() {
                    let ly = if py > 34.0 { py - 30.0 } else { py + bh + 6.0 };
                    chips.push(label_chip(&it.label, color, px, ly, dw, dh));
                }
            }
        }
    }

    root = root.child(el().pin(Some(0.0), Some(0.0), None, None).size(dw, dh).shape(shape));
    for c in chips {
        root = root.child(c);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspend_ignores_stale_ack_and_resume_restores() {
        let mut st = SharedAnnotate::default();
        assert!(st.suspend(1)); // empty short-circuits immediately
        assert!(!st.suspended);

        st.apply_draw(
            AnnotateItem {
                id: "b1".into(), kind: "box".into(),
                x: 10.0, y: 20.0, w: 100.0, h: 60.0,
                label: "hi".into(), color: "#D97757".into(), expires_at: None,
            },
            0,
        );
        assert!(st.should_show());
        assert!(!st.suspend(5));
        assert!(st.suspended);
        assert_eq!(st.take_pending_ack(), Some(5));
        assert!(!st.suspend(3)); // stale ack ignored
        st.resume();
        assert!(st.should_show());
        assert!(!st.suspend(5)); // duplicate ack ignored
        assert!(st.should_show());
    }

    #[test]
    fn ttl_expiry_clears_non_persistent_items_only() {
        let mut st = SharedAnnotate::default();
        st.apply_draw(
            AnnotateItem {
                id: "tmp".into(), kind: "pointer".into(),
                x: 100.0, y: 100.0, w: 0.0, h: 0.0,
                label: "".into(), color: "#D97757".into(), expires_at: None,
            },
            1000,
        );
        st.apply_draw(
            AnnotateItem {
                id: "keep".into(), kind: "badge".into(),
                x: 200.0, y: 200.0, w: 0.0, h: 0.0,
                label: "1".into(), color: "#4CAF82".into(), expires_at: None,
            },
            0,
        );
        assert!(st.prune_expired(1.5));
        assert_eq!(st.items.len(), 1);
        assert_eq!(st.items[0].id, "keep");
    }
}
