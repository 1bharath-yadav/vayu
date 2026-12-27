//! Pure-Rust Minimum Jerk cursor trajectory generator and vector shape builder.
//! Shared by direct-canvas `vayu act draw` and pointer motion across Linux, Windows, and Android.
//! Zero Wayscriber or external geometry crate dependencies.

use std::f64::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimedPoint {
    pub x: i32,
    pub y: i32,
    pub dt_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorSpeed {
    Fast,
    Balanced,
    Deliberate,
}

impl CursorSpeed {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "balanced" | "normal" => Self::Balanced,
            "deliberate" | "slow" => Self::Deliberate,
            _ => Self::Fast,
        }
    }

    fn params(self) -> (f64, f64, f64) {
        // (px_per_sec, min_seg_sec, hz)
        match self {
            Self::Fast => (1800.0, 0.025, 60.0),
            Self::Balanced => (900.0, 0.060, 80.0),
            Self::Deliberate => (450.0, 0.120, 90.0),
        }
    }
}

fn lerp(a: (f64, f64), b: (f64, f64), t: f64) -> (f64, f64) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn point_line_dist(pt: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let denom = dx.hypot(dy);
    if denom < 1e-9 {
        return (pt.0 - a.0).hypot(pt.1 - a.1);
    }
    ((dy * pt.0 - dx * pt.1 + b.0 * a.1 - b.1 * a.0).abs()) / denom
}

/// Curvature-adaptive De Casteljau quadratic Bezier flattener (excludes `p0`, includes `p2`).
pub fn flatten_quad(p0: (f64, f64), p1: (f64, f64), p2: (f64, f64), flatness: f64) -> Vec<(f64, f64)> {
    fn sub(a: (f64, f64), b: (f64, f64), c: (f64, f64), flat: f64, depth: u8, out: &mut Vec<(f64, f64)>) {
        if depth >= 8 || point_line_dist(b, a, c) <= flat {
            out.push(c);
            return;
        }
        let ab = lerp(a, b, 0.5);
        let bc = lerp(b, c, 0.5);
        let mid = lerp(ab, bc, 0.5);
        sub(a, ab, mid, flat, depth + 1, out);
        sub(mid, bc, c, flat, depth + 1, out);
    }
    let mut out = Vec::new();
    sub(p0, p1, p2, flatness.max(0.25), 0, &mut out);
    out
}

/// Curvature-adaptive De Casteljau cubic Bezier flattener (excludes `p0`, includes `p3`).
pub fn flatten_cubic(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    flatness: f64,
) -> Vec<(f64, f64)> {
    fn sub(
        a: (f64, f64),
        b: (f64, f64),
        c: (f64, f64),
        d: (f64, f64),
        flat: f64,
        depth: u8,
        out: &mut Vec<(f64, f64)>,
    ) {
        if depth >= 8 || (point_line_dist(b, a, d).max(point_line_dist(c, a, d)) <= flat) {
            out.push(d);
            return;
        }
        let ab = lerp(a, b, 0.5);
        let bc = lerp(b, c, 0.5);
        let cd = lerp(c, d, 0.5);
        let abc = lerp(ab, bc, 0.5);
        let bcd = lerp(bc, cd, 0.5);
        let mid = lerp(abc, bcd, 0.5);
        sub(a, ab, abc, mid, flat, depth + 1, out);
        sub(mid, bcd, cd, d, flat, depth + 1, out);
    }
    let mut out = Vec::new();
    sub(p0, p1, p2, p3, flatness.max(0.25), 0, &mut out);
    out
}

/// Chaikin corner-cutting smoother for freehand `pen` strokes.
pub fn chaikin_smooth(points: &[(f64, f64)], iters: usize) -> Vec<(f64, f64)> {
    if points.len() < 3 || iters == 0 {
        return points.to_vec();
    }
    let mut cur = points.to_vec();
    for _ in 0..iters.min(4) {
        let mut next = Vec::with_capacity(cur.len() * 2);
        next.push(cur[0]);
        for w in cur.windows(2) {
            next.push(lerp(w[0], w[1], 0.25));
            next.push(lerp(w[0], w[1], 0.75));
        }
        next.push(*cur.last().unwrap());
        cur = next;
    }
    cur
}

pub fn regular_polygon(cx: f64, cy: f64, rx: f64, ry: f64, sides: usize, rot_deg: f64) -> Vec<(f64, f64)> {
    let n = sides.max(3);
    let r0 = rot_deg.to_radians();
    (0..=n)
        .map(|i| {
            let a = r0 + (2.0 * PI * (i % n) as f64) / n as f64;
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

pub fn elliptical_arc(cx: f64, cy: f64, rx: f64, ry: f64, start_deg: f64, end_deg: f64) -> Vec<(f64, f64)> {
    let sweep = end_deg - start_deg;
    let steps = ((sweep.abs() / 6.0).ceil() as usize).clamp(4, 120);
    (0..=steps)
        .map(|i| {
            let a = (start_deg + sweep * (i as f64 / steps as f64)).to_radians();
            (cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

pub fn arrow_subpaths(p0: (f64, f64), p1: (f64, f64)) -> Vec<Vec<(f64, f64)>> {
    let len = (p1.0 - p0.0).hypot(p1.1 - p0.1);
    if len < 1e-6 {
        return vec![vec![p0, p1]];
    }
    let ang = (p1.1 - p0.1).atan2(p1.0 - p0.0);
    let hlen = (len * 0.18).clamp(10.0, 28.0);
    let spread = 28.0_f64.to_radians();
    let left = (p1.0 - hlen * (ang - spread).cos(), p1.1 - hlen * (ang - spread).sin());
    let right = (p1.0 - hlen * (ang + spread).cos(), p1.1 - hlen * (ang + spread).sin());
    vec![vec![p0, p1], vec![left, p1, right]]
}

pub fn rect_subpath(x: f64, y: f64, w: f64, h: f64) -> Vec<(f64, f64)> {
    vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h), (x, y)]
}

/// Uniformly scales arbitrary subpaths to fit inside `(bx, by, bw, bh)` preserving aspect ratio.
pub fn fit_subpaths_to_box(subpaths: &[Vec<(f64, f64)>], bx: f64, by: f64, bw: f64, bh: f64) -> Vec<Vec<(f64, f64)>> {
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for sp in subpaths {
        for &(x, y) in sp {
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
    }
    if !min_x.is_finite() {
        return subpaths.to_vec();
    }
    let sw = (max_x - min_x).max(1e-6);
    let sh = (max_y - min_y).max(1e-6);
    let scale = (bw.max(1.0) / sw).min(bh.max(1.0) / sh);
    let ox = bx + (bw - sw * scale) * 0.5;
    let oy = by + (bh - sh * scale) * 0.5;
    subpaths
        .iter()
        .map(|sp| sp.iter().map(|&(x, y)| (ox + (x - min_x) * scale, oy + (y - min_y) * scale)).collect())
        .collect()
}

/// Splits a polyline at sharp corners (> `angle_deg`) so pointer motion decelerates at vertices.
fn split_sharp_corners(points: &[(f64, f64)], angle_deg: f64) -> Vec<Vec<(f64, f64)>> {
    if points.len() < 3 {
        return if points.is_empty() { vec![] } else { vec![points.to_vec()] };
    }
    let cos_t = angle_deg.to_radians().cos();
    let mut segs = Vec::new();
    let mut cur = vec![points[0]];
    for i in 1..(points.len() - 1) {
        let prev = *cur.last().unwrap();
        let p = points[i];
        let next = points[i + 1];
        cur.push(p);
        let (ax, ay) = (p.0 - prev.0, p.1 - prev.1);
        let (bx, by) = (next.0 - p.0, next.1 - p.1);
        let (ma, mb) = (ax.hypot(ay), bx.hypot(by));
        if ma < 1e-6 || mb < 1e-6 {
            continue;
        }
        let dot = ((ax * bx + ay * by) / (ma * mb)).clamp(-1.0, 1.0);
        if dot < cos_t {
            segs.push(cur);
            cur = vec![p];
        }
    }
    cur.push(*points.last().unwrap());
    segs.push(cur);
    segs.into_iter().filter(|s| s.len() >= 2).collect()
}

fn arc_lengths(points: &[(f64, f64)]) -> Vec<f64> {
    let mut cum = Vec::with_capacity(points.len());
    cum.push(0.0);
    for w in points.windows(2) {
        cum.push(cum.last().unwrap() + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
    }
    cum
}

/// Resamples a polyline with 5th-order Minimum Jerk timing (`10τ³ - 15τ⁴ + 6τ⁵`),
/// coalescing intermediate points closer than `min_step_px` (default `2.0 px`) to minimize syscalls.
pub fn sample_minimum_jerk(points: &[(f64, f64)], speed: CursorSpeed, min_step_px: f64) -> Vec<TimedPoint> {
    if points.is_empty() {
        return Vec::new();
    }
    if points.len() == 1 {
        return vec![TimedPoint { x: points[0].0.round() as i32, y: points[0].1.round() as i32, dt_ms: 0 }];
    }
    let (px_per_sec, min_seg_s, hz) = speed.params();
    let segs = split_sharp_corners(points, 35.0);
    let mut out: Vec<TimedPoint> = Vec::new();

    for (seg_idx, seg) in segs.iter().enumerate() {
        let cum = arc_lengths(seg);
        let seg_len = *cum.last().unwrap_or(&0.0);
        if seg_len < 1e-6 {
            continue;
        }
        let dur = ((seg_len / px_per_sec) + 0.04 * (seg_len / 12.0 + 1.0).log2()).clamp(min_seg_s, 2.5);
        let steps = (dur * hz).round().max(2.0) as usize;
        let dt_ms = ((dur / steps as f64) * 1000.0).round().max(1.0) as u64;
        let mut pt_i = 0usize;
        let start = usize::from(!out.is_empty());

        for step in start..=steps {
            let tau = step as f64 / steps as f64;
            let s = 10.0 * tau.powi(3) - 15.0 * tau.powi(4) + 6.0 * tau.powi(5);
            let target = s * seg_len;
            while pt_i + 2 < cum.len() && cum[pt_i + 1] < target {
                pt_i += 1;
            }
            let span = cum[pt_i + 1] - cum[pt_i];
            let lt = if span > 1e-9 { (target - cum[pt_i]) / span } else { 0.0 };
            let (p0, p1) = (seg[pt_i], seg[pt_i + 1]);
            let x = (p0.0 + lt * (p1.0 - p0.0)).round() as i32;
            let y = (p0.1 + lt * (p1.1 - p0.1)).round() as i32;
            let is_end = step == steps;
            let keep = is_end
                || out.last().is_none_or(|prev| {
                    (((x - prev.x) as f64).hypot((y - prev.y) as f64)) >= min_step_px
                });
            if keep {
                let dt = if out.is_empty() { 0 } else { dt_ms };
                out.push(TimedPoint { x, y, dt_ms: dt });
            }
        }
        if seg_idx + 1 < segs.len()
            && let Some(last) = out.last_mut()
        {
            last.dt_ms = last.dt_ms.max(15);
        }
    }
    out
}

/// Unified direct-canvas shape builder shared by `vayu act draw` and Live pointer actions.
#[allow(clippy::too_many_arguments)]
pub fn build_shape_subpaths(
    shape: &str,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    x2: Option<f64>,
    y2: Option<f64>,
    sides: usize,
    start_deg: f64,
    end_deg: f64,
    points: &[(f64, f64)],
) -> crate::Result<Vec<Vec<(f64, f64)>>> {
    let kind = shape.trim().to_ascii_lowercase();
    let (cx, cy, rx, ry) = (x + w * 0.5, y + h * 0.5, (w * 0.5).max(1.0), (h * 0.5).max(1.0));
    match kind.as_str() {
        "rect" | "box" | "square" => Ok(vec![rect_subpath(x, y, w.max(1.0), h.max(1.0))]),
        "circle" => {
            let r = rx.min(ry);
            Ok(vec![elliptical_arc(cx, cy, r, r, 0.0, 360.0)])
        }
        "ellipse" => Ok(vec![elliptical_arc(cx, cy, rx, ry, 0.0, 360.0)]),
        "arc" => Ok(vec![elliptical_arc(cx, cy, rx, ry, start_deg, end_deg)]),
        "poly" | "polygon" => Ok(vec![regular_polygon(cx, cy, rx, ry, sides, -90.0)]),
        "line" => Ok(vec![vec![(x, y), (x2.unwrap_or(x + w), y2.unwrap_or(y + h))]]),
        "arrow" => Ok(arrow_subpaths((x, y), (x2.unwrap_or(x + w), y2.unwrap_or(y + h)))),
        "polyline" | "pen" => {
            if points.len() < 2 {
                return Err(crate::VayuError::InvalidArgs("polyline/pen requires at least 2 --points".into()));
            }
            let out = if kind == "pen" { chaikin_smooth(points, 2) } else { points.to_vec() };
            Ok(vec![out])
        }
        "bezier" => match points {
            [p0, p1, p2] => {
                let mut v = vec![*p0];
                v.extend(flatten_quad(*p0, *p1, *p2, 0.5));
                Ok(vec![v])
            }
            [p0, p1, p2, p3] => {
                let mut v = vec![*p0];
                v.extend(flatten_cubic(*p0, *p1, *p2, *p3, 0.5));
                Ok(vec![v])
            }
            _ => Err(crate::VayuError::InvalidArgs("bezier requires 3 (quad) or 4 (cubic) --points".into())),
        },
        other => Err(crate::VayuError::InvalidArgs(format!(
            "unknown shape '{other}' (expected rect, circle, ellipse, arc, poly, line, arrow, polyline, pen, bezier)"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimum_jerk_hits_endpoints_and_coalesces_short_moves() {
        let pts = sample_minimum_jerk(&[(0.0, 0.0), (10.0, 0.0)], CursorSpeed::Fast, 2.0);
        assert_eq!((pts[0].x, pts[0].y), (0, 0));
        assert_eq!((pts.last().unwrap().x, pts.last().unwrap().y), (10, 0));
        assert!(pts.len() <= 8, "short move should coalesce tightly: {}", pts.len());

        let rect = rect_subpath(10.0, 10.0, 100.0, 80.0);
        let traced = sample_minimum_jerk(&rect, CursorSpeed::Balanced, 2.0);
        assert!(traced.len() > 10);
        assert_eq!((traced.last().unwrap().x, traced.last().unwrap().y), (10, 10));
    }

    #[test]
    fn bezier_arrow_and_fit_preserve_bounds() {
        let q = flatten_quad((0.0, 0.0), (50.0, 100.0), (100.0, 0.0), 1.0);
        assert!(q.len() >= 4);
        assert_eq!(*q.last().unwrap(), (100.0, 0.0));

        let arr = arrow_subpaths((0.0, 0.0), (100.0, 0.0));
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[1].len(), 3);

        let fitted = fit_subpaths_to_box(&[vec![(0.0, 0.0), (200.0, 100.0)]], 10.0, 20.0, 100.0, 100.0);
        assert!((fitted[0][0].0 - 10.0).abs() < 1e-6);
        assert!((fitted[0][1].0 - 110.0).abs() < 1e-6);
    }
}
