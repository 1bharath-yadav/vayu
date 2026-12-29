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

/// Uniformly scale & recenter multi-stroke drawings only when any point leaves `bounds`
/// `(left, top, right, bottom)`, preserving wheel centers and shared edge alignment.
pub fn fit_subpaths_to_bounds(subpaths: &mut [Vec<(f64, f64)>], bounds: (f64, f64, f64, f64)) {
    let (l, t, r, b) = bounds;
    if !l.is_finite() || !t.is_finite() || !r.is_finite() || !b.is_finite() || r <= l || b <= t {
        return;
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for sp in subpaths.iter() {
        for &(x, y) in sp {
            if x.is_finite() && y.is_finite() {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !min_x.is_finite() || (min_x >= l && min_y >= t && max_x <= r && max_y <= b) {
        return;
    }
    let w = (max_x - min_x).max(1.0);
    let h = (max_y - min_y).max(1.0);
    let k = (0.88 * ((r - l) / w).min((b - t) / h)).min(1.0);
    let (cx_dst, cy_dst) = ((l + r) * 0.5, (t + b) * 0.5);
    let (cx_src, cy_src) = ((min_x + max_x) * 0.5, (min_y + max_y) * 0.5);
    for sp in subpaths.iter_mut() {
        for (x, y) in sp.iter_mut() {
            *x = cx_dst + k * (*x - cx_src);
            *y = cy_dst + k * (*y - cy_src);
        }
    }
}

/// Minimal pure-Rust SVG path `d` parser (`M/m, L/l, H/h, V/v, Q/q, C/c, Z/z`) with bounded output.
pub fn parse_svg_path_subpaths(d: &str) -> crate::Result<Vec<Vec<(f64, f64)>>> {
    const MAX_POINTS: usize = 20_000;
    let bytes = d.as_bytes();
    let mut i = 0usize;
    let skip_ws = |idx: &mut usize| {
        while *idx < bytes.len() && matches!(bytes[*idx], b' ' | b'\t' | b'\r' | b'\n' | b',') {
            *idx += 1;
        }
    };
    let read_num = |idx: &mut usize| -> Option<f64> {
        skip_ws(idx);
        let start = *idx;
        if *idx < bytes.len() && matches!(bytes[*idx], b'+' | b'-') {
            *idx += 1;
        }
        let mut saw_digit = false;
        while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
            saw_digit = true;
            *idx += 1;
        }
        if *idx < bytes.len() && bytes[*idx] == b'.' {
            *idx += 1;
            while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
                saw_digit = true;
                *idx += 1;
            }
        }
        if !saw_digit {
            *idx = start;
            return None;
        }
        if *idx < bytes.len() && matches!(bytes[*idx], b'e' | b'E') {
            let exp_start = *idx;
            *idx += 1;
            if *idx < bytes.len() && matches!(bytes[*idx], b'+' | b'-') {
                *idx += 1;
            }
            let mut exp_digits = false;
            while *idx < bytes.len() && bytes[*idx].is_ascii_digit() {
                exp_digits = true;
                *idx += 1;
            }
            if !exp_digits {
                *idx = exp_start;
            }
        }
        d[start..*idx].parse::<f64>().ok().filter(|v| v.is_finite())
    };

    let mut subpaths: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut cur_sp: Vec<(f64, f64)> = Vec::new();
    let mut cur = (0.0, 0.0);
    let mut start = (0.0, 0.0);
    let mut cmd: u8 = 0;
    let mut total_pts = 0usize;

    let push_pt = |sp: &mut Vec<(f64, f64)>, pt: (f64, f64), total: &mut usize| -> crate::Result<()> {
        if !pt.0.is_finite() || !pt.1.is_finite() {
            return Err(crate::VayuError::InvalidArgs("SVG path coordinate overflow".into()));
        }
        if *total >= MAX_POINTS {
            return Err(crate::VayuError::InvalidArgs("SVG path exceeds 20,000 flattened points".into()));
        }
        sp.push(pt);
        *total += 1;
        Ok(())
    };

    loop {
        skip_ws(&mut i);
        if i >= bytes.len() {
            break;
        }
        if bytes[i].is_ascii_alphabetic() {
            cmd = bytes[i];
            i += 1;
        } else if cmd == 0 {
            return Err(crate::VayuError::InvalidArgs("SVG path must start with a command".into()));
        }
        let rel = cmd.is_ascii_lowercase();
        let op = cmd.to_ascii_uppercase();
        match op {
            b'M' => {
                let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) else {
                    return Err(crate::VayuError::InvalidArgs("SVG M requires (x, y)".into()));
                };
                if cur_sp.len() >= 2 {
                    subpaths.push(std::mem::take(&mut cur_sp));
                } else {
                    cur_sp.clear();
                }
                cur = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                start = cur;
                push_pt(&mut cur_sp, cur, &mut total_pts)?;
                cmd = if rel { b'l' } else { b'L' };
            }
            b'L' => {
                let (Some(x), Some(y)) = (read_num(&mut i), read_num(&mut i)) else {
                    return Err(crate::VayuError::InvalidArgs("SVG L requires (x, y)".into()));
                };
                cur = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                push_pt(&mut cur_sp, cur, &mut total_pts)?;
            }
            b'H' => {
                let Some(x) = read_num(&mut i) else {
                    return Err(crate::VayuError::InvalidArgs("SVG H requires x".into()));
                };
                cur.0 = if rel { cur.0 + x } else { x };
                push_pt(&mut cur_sp, cur, &mut total_pts)?;
            }
            b'V' => {
                let Some(y) = read_num(&mut i) else {
                    return Err(crate::VayuError::InvalidArgs("SVG V requires y".into()));
                };
                cur.1 = if rel { cur.1 + y } else { y };
                push_pt(&mut cur_sp, cur, &mut total_pts)?;
            }
            b'Q' => {
                let (Some(cx), Some(cy), Some(x), Some(y)) =
                    (read_num(&mut i), read_num(&mut i), read_num(&mut i), read_num(&mut i))
                else {
                    return Err(crate::VayuError::InvalidArgs("SVG Q requires 4 coordinates".into()));
                };
                let c = if rel { (cur.0 + cx, cur.1 + cy) } else { (cx, cy) };
                let end = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                for pt in flatten_quad(cur, c, end, 0.5) {
                    push_pt(&mut cur_sp, pt, &mut total_pts)?;
                }
                cur = end;
            }
            b'C' => {
                let (Some(c1x), Some(c1y), Some(c2x), Some(c2y), Some(x), Some(y)) = (
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                    read_num(&mut i),
                ) else {
                    return Err(crate::VayuError::InvalidArgs("SVG C requires 6 coordinates".into()));
                };
                let c1 = if rel { (cur.0 + c1x, cur.1 + c1y) } else { (c1x, c1y) };
                let c2 = if rel { (cur.0 + c2x, cur.1 + c2y) } else { (c2x, c2y) };
                let end = if rel { (cur.0 + x, cur.1 + y) } else { (x, y) };
                for pt in flatten_cubic(cur, c1, c2, end, 0.5) {
                    push_pt(&mut cur_sp, pt, &mut total_pts)?;
                }
                cur = end;
            }
            b'Z' => {
                if !cur_sp.is_empty() && cur != start {
                    push_pt(&mut cur_sp, start, &mut total_pts)?;
                    cur = start;
                }
                if cur_sp.len() >= 2 {
                    subpaths.push(std::mem::take(&mut cur_sp));
                }
                cmd = 0;
            }
            other => {
                return Err(crate::VayuError::InvalidArgs(format!(
                    "unsupported SVG path command '{}'",
                    other as char
                )));
            }
        }
    }
    if cur_sp.len() >= 2 {
        subpaths.push(cur_sp);
    }
    if subpaths.is_empty() {
        return Err(crate::VayuError::InvalidArgs("SVG path produced no strokes".into()));
    }
    Ok(subpaths)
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
        "polyline" | "pen" | "freehand" => {
            if points.len() < 2 {
                return Err(crate::VayuError::InvalidArgs("polyline/pen/freehand requires at least 2 --points".into()));
            }
            let out = if matches!(kind.as_str(), "pen" | "freehand") {
                chaikin_smooth(points, 2)
            } else {
                points.to_vec()
            };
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

    #[test]
    fn parses_svg_path_and_fits_multistroke_sketch_uniformly() {
        let sps = parse_svg_path_subpaths("M 0 0 L 100 0 l 0 50 H 0 Z M 20 80 Q 60 120 100 80 C 120 80 140 120 160 120").unwrap();
        assert_eq!(sps.len(), 2);
        assert_eq!(sps[0].first().copied(), Some((0.0, 0.0)));
        assert_eq!(sps[0].last().copied(), Some((0.0, 0.0)));
        assert!(sps[1].len() >= 6);
        assert!(parse_svg_path_subpaths("M 0 0 X 10 10").is_err());
        assert!(parse_svg_path_subpaths("M 1e308 0 l 1e308 0").is_err());

        let mut big = vec![vec![(100.0, 100.0), (1500.0, 500.0)]];
        fit_subpaths_to_bounds(&mut big, (800.0, 600.0, 1800.0, 1200.0));
        assert!(big[0].iter().all(|&(x, y)| x > 800.0 && x < 1800.0 && y > 600.0 && y < 1200.0));
        let before = big.clone();
        fit_subpaths_to_bounds(&mut big, (800.0, 600.0, 1800.0, 1200.0));
        assert_eq!(big, before);
    }
}
