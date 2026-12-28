//! Pure-Rust single-line SVG 1.1 `<font>` parser and handwriting trajectory layouter.
//! Ported from `omarchy-automation/scripts/annotate_handwrite.py` with vendored SIL OFL 1.1 fonts.
//! Zero XML or external font crates required.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::OnceLock;

use crate::cursor_geom::{flatten_cubic, flatten_quad};
use crate::{Result, VayuError};

const FONT_TECH_SVG: &str = include_str!("fonts/ReliefSingleLineSVG-Regular.svg");
const FONT_NEAT_SVG: &str = include_str!("fonts/EMSReadability.svg");
const FONT_SCRIPT_SVG: &str = include_str!("fonts/EMSAllure.svg");

#[derive(Debug, Clone)]
pub struct SvgGlyph {
    pub advance: f64,
    pub subpaths: Vec<Vec<(f64, f64)>>,
    pub y_min: f64,
    pub y_max: f64,
}

#[derive(Debug, Clone)]
pub struct SvgFont {
    pub units_per_em: f64,
    pub ascent: f64,
    pub descent: f64,
    pub default_advance: f64,
    pub glyphs: HashMap<char, SvgGlyph>,
}

#[derive(Debug, Clone, Copy)]
struct StyleProfile {
    drift_amp: f64,
    drift_wl: f64,
    slant_deg: f64,
    slant_jitter_deg: f64,
    scale_jitter: f64,
}

fn style_profile(style: &str) -> Result<StyleProfile> {
    match style.trim().to_ascii_lowercase().as_str() {
        "tech" => Ok(StyleProfile { drift_amp: 0.0, drift_wl: 180.0, slant_deg: 0.0, slant_jitter_deg: 0.0, scale_jitter: 0.0 }),
        "neat" => Ok(StyleProfile { drift_amp: 0.6, drift_wl: 180.0, slant_deg: 0.0, slant_jitter_deg: 2.0, scale_jitter: 0.02 }),
        "script" => Ok(StyleProfile { drift_amp: 1.0, drift_wl: 160.0, slant_deg: 6.0, slant_jitter_deg: 1.0, scale_jitter: 0.03 }),
        other => Err(VayuError::InvalidArgs(format!("unknown handwrite style '{other}' (expected tech, neat, script)"))),
    }
}

pub fn get_style_font(style: &str) -> Result<&'static SvgFont> {
    static TECH: OnceLock<SvgFont> = OnceLock::new();
    static NEAT: OnceLock<SvgFont> = OnceLock::new();
    static SCRIPT: OnceLock<SvgFont> = OnceLock::new();
    match style.trim().to_ascii_lowercase().as_str() {
        "tech" => Ok(TECH.get_or_init(|| parse_svg_font(FONT_TECH_SVG))),
        "neat" => Ok(NEAT.get_or_init(|| parse_svg_font(FONT_NEAT_SVG))),
        "script" => Ok(SCRIPT.get_or_init(|| parse_svg_font(FONT_SCRIPT_SVG))),
        other => Err(VayuError::InvalidArgs(format!("unknown handwrite style '{other}' (expected tech, neat, script)"))),
    }
}

fn decode_xml_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';') else {
            out.push('&');
            rest = after;
            continue;
        };
        let ent = &after[..semi];
        match ent {
            "lt" => out.push('<'),
            "gt" => out.push('>'),
            "amp" => out.push('&'),
            "quot" => out.push('"'),
            "apos" => out.push('\''),
            e if e.starts_with("#x") || e.starts_with("#X") => {
                if let Ok(n) = u32::from_str_radix(&e[2..], 16)
                    && let Some(c) = char::from_u32(n)
                {
                    out.push(c);
                }
            }
            e if e.starts_with('#') => {
                if let Ok(n) = e[1..].parse::<u32>()
                    && let Some(c) = char::from_u32(n)
                {
                    out.push(c);
                }
            }
            _ => {
                out.push('&');
                out.push_str(ent);
                out.push(';');
            }
        }
        rest = &after[semi + 1..];
    }
    out.push_str(rest);
    out
}

fn xml_attr(tag: &str, name: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let needle = name.as_bytes();
    let mut i = 0;
    while i + needle.len() + 2 <= bytes.len() {
        let boundary_ok = i == 0 || bytes[i - 1].is_ascii_whitespace();
        if boundary_ok && &bytes[i..i + needle.len()] == needle {
            let mut j = i + needle.len();
            while j < bytes.len() && bytes[j].is_ascii_whitespace() { j += 1; }
            if j < bytes.len() && bytes[j] == b'=' {
                j += 1;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() { j += 1; }
                if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let quote = bytes[j];
                    let start = j + 1;
                    if let Some(rel_end) = tag[start..].find(quote as char) {
                        return Some(decode_xml_entities(&tag[start..start + rel_end]));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

fn scan_tag(svg: &str, tag_name: &str) -> Option<String> {
    let pat = format!("<{tag_name}");
    let mut from = 0;
    while let Some(rel) = svg[from..].find(&pat) {
        let pos = from + rel;
        let next = svg.as_bytes().get(pos + pat.len()).copied().unwrap_or(b' ');
        if next.is_ascii_whitespace() || next == b'>' || next == b'/' {
            let end = svg[pos..].find('>')?;
            return Some(svg[pos..pos + end + 1].to_string());
        }
        from = pos + pat.len();
    }
    None
}

fn parse_svg_path_tokens(d: &str) -> Vec<(bool, char, f64)> {
    let mut tokens = Vec::new();
    let b = d.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() || c == b',' {
            i += 1;
            continue;
        }
        if c.is_ascii_alphabetic() {
            tokens.push((true, c as char, 0.0));
            i += 1;
            continue;
        }
        let start = i;
        if b[i] == b'-' || b[i] == b'+' { i += 1; }
        let mut saw_dot = false;
        while i < b.len() && (b[i].is_ascii_digit() || (!saw_dot && b[i] == b'.')) {
            if b[i] == b'.' { saw_dot = true; }
            i += 1;
        }
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            i += 1;
            if i < b.len() && (b[i] == b'-' || b[i] == b'+') { i += 1; }
            while i < b.len() && b[i].is_ascii_digit() { i += 1; }
        }
        if i > start {
            if let Ok(v) = d[start..i].parse::<f64>() {
                tokens.push((false, ' ', v));
            }
        } else {
            i += 1;
        }
    }
    tokens
}

/// Flatten an SVG path `d` string into polylines reusing `cursor_geom` Beziers.
pub fn parse_svg_path(d: &str, flatness: f64) -> Vec<Vec<(f64, f64)>> {
    let toks = parse_svg_path_tokens(d);
    let mut idx = 0usize;
    let next_num = |i: &mut usize| -> Option<f64> {
        if *i < toks.len() && !toks[*i].0 {
            let v = toks[*i].2;
            *i += 1;
            Some(v)
        } else {
            None
        }
    };
    let mut out: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    let mut cmd = ' ';
    let (mut x, mut y) = (0.0, 0.0);
    let (mut sx, mut sy) = (0.0, 0.0);
    let mut last_ctrl: Option<(f64, f64)> = None;
    let mut last_cmd = ' ';

    while idx < toks.len() {
        if toks[idx].0 {
            cmd = toks[idx].1;
            idx += 1;
        } else if cmd == ' ' {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let uc = cmd.to_ascii_uppercase();
        match uc {
            'M' => {
                let (Some(mut nx), Some(mut ny)) = (next_num(&mut idx), next_num(&mut idx)) else { break };
                if rel { nx += x; ny += y; }
                if !cur.is_empty() { out.push(std::mem::take(&mut cur)); }
                x = nx; y = ny; sx = nx; sy = ny;
                cur.push((x, y));
                cmd = if rel { 'l' } else { 'L' };
                last_ctrl = None;
            }
            'L' => {
                let (Some(mut nx), Some(mut ny)) = (next_num(&mut idx), next_num(&mut idx)) else { break };
                if rel { nx += x; ny += y; }
                x = nx; y = ny;
                cur.push((x, y));
                last_ctrl = None;
            }
            'H' => {
                let Some(mut nx) = next_num(&mut idx) else { break };
                if rel { nx += x; }
                x = nx;
                cur.push((x, y));
                last_ctrl = None;
            }
            'V' => {
                let Some(mut ny) = next_num(&mut idx) else { break };
                if rel { ny += y; }
                y = ny;
                cur.push((x, y));
                last_ctrl = None;
            }
            'C' => {
                let (Some(mut x1), Some(mut y1), Some(mut x2), Some(mut y2), Some(mut nx), Some(mut ny)) =
                    (next_num(&mut idx), next_num(&mut idx), next_num(&mut idx), next_num(&mut idx), next_num(&mut idx), next_num(&mut idx))
                else { break };
                if rel { x1 += x; y1 += y; x2 += x; y2 += y; nx += x; ny += y; }
                cur.extend(flatten_cubic((x, y), (x1, y1), (x2, y2), (nx, ny), flatness));
                last_ctrl = Some((x2, y2));
                x = nx; y = ny;
            }
            'S' => {
                let (Some(mut x2), Some(mut y2), Some(mut nx), Some(mut ny)) =
                    (next_num(&mut idx), next_num(&mut idx), next_num(&mut idx), next_num(&mut idx))
                else { break };
                if rel { x2 += x; y2 += y; nx += x; ny += y; }
                let (x1, y1) = if matches!(last_cmd, 'C' | 'c' | 'S' | 's') {
                    let (cx, cy) = last_ctrl.unwrap_or((x, y));
                    (2.0 * x - cx, 2.0 * y - cy)
                } else { (x, y) };
                cur.extend(flatten_cubic((x, y), (x1, y1), (x2, y2), (nx, ny), flatness));
                last_ctrl = Some((x2, y2));
                x = nx; y = ny;
            }
            'Q' => {
                let (Some(mut x1), Some(mut y1), Some(mut nx), Some(mut ny)) =
                    (next_num(&mut idx), next_num(&mut idx), next_num(&mut idx), next_num(&mut idx))
                else { break };
                if rel { x1 += x; y1 += y; nx += x; ny += y; }
                cur.extend(flatten_quad((x, y), (x1, y1), (nx, ny), flatness));
                last_ctrl = Some((x1, y1));
                x = nx; y = ny;
            }
            'T' => {
                let (Some(mut nx), Some(mut ny)) = (next_num(&mut idx), next_num(&mut idx)) else { break };
                if rel { nx += x; ny += y; }
                let (x1, y1) = if matches!(last_cmd, 'Q' | 'q' | 'T' | 't') {
                    let (cx, cy) = last_ctrl.unwrap_or((x, y));
                    (2.0 * x - cx, 2.0 * y - cy)
                } else { (x, y) };
                cur.extend(flatten_quad((x, y), (x1, y1), (nx, ny), flatness));
                last_ctrl = Some((x1, y1));
                x = nx; y = ny;
            }
            'Z' => {
                if !cur.is_empty() && (x != sx || y != sy) {
                    cur.push((sx, sy));
                }
                x = sx; y = sy;
                if !cur.is_empty() { out.push(std::mem::take(&mut cur)); }
                last_ctrl = None;
            }
            _ => { let _ = next_num(&mut idx); }
        }
        last_cmd = cmd;
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

pub fn parse_svg_font(svg: &str) -> SvgFont {
    let default_adv = scan_tag(svg, "font")
        .and_then(|t| xml_attr(&t, "horiz-adv-x"))
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(500.0);
    let ff = scan_tag(svg, "font-face").unwrap_or_default();
    let upm = xml_attr(&ff, "units-per-em").and_then(|s| s.parse::<f64>().ok()).unwrap_or(1000.0);
    let ascent = xml_attr(&ff, "ascent").and_then(|s| s.parse::<f64>().ok()).unwrap_or(800.0);
    let descent = xml_attr(&ff, "descent").and_then(|s| s.parse::<f64>().ok()).unwrap_or(-200.0);

    let mut glyphs = HashMap::new();
    let mut from = 0;
    while let Some(rel) = svg[from..].find("<glyph") {
        let pos = from + rel;
        let next = svg.as_bytes().get(pos + 6).copied().unwrap_or(b' ');
        if !next.is_ascii_whitespace() {
            from = pos + 6;
            continue;
        }
        let Some(end) = svg[pos..].find('>') else { break };
        let tag = &svg[pos..pos + end + 1];
        from = pos + end + 1;

        let Some(uni) = xml_attr(tag, "unicode") else { continue };
        let mut chars = uni.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else { continue };
        if glyphs.contains_key(&ch) { continue; }
        // Relief-SingleLine Issue #6: vertical glyphs (I, |) omit horiz-adv-x.
        let adv = xml_attr(tag, "horiz-adv-x")
            .and_then(|s| (!s.trim().is_empty()).then_some(s))
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(default_adv);
        let d = xml_attr(tag, "d").unwrap_or_default();
        let sps = if d.trim().is_empty() { Vec::new() } else { parse_svg_path(&d, 4.0) };
        let (mut y_min, mut y_max) = (f64::INFINITY, f64::NEG_INFINITY);
        for sp in &sps {
            for &(_, py) in sp {
                y_min = y_min.min(py);
                y_max = y_max.max(py);
            }
        }
        if !y_min.is_finite() { y_min = 0.0; y_max = 0.0; }
        glyphs.insert(ch, SvgGlyph { advance: adv, subpaths: sps, y_min, y_max });
    }
    SvgFont { units_per_em: upm, ascent, descent, default_advance: default_adv, glyphs }
}

fn fallback_glyph(ch: char) -> Option<(f64, Vec<Vec<(f64, f64)>>)> {
    let (adv, sps): (f64, &[&[(f64, f64)]]) = match ch {
        'π' => (480.0, &[&[(40., 480.), (440., 480.)], &[(160., 480.), (140., 0.)], &[(340., 480.), (340., 80.), (370., 0.), (420., 20.)]]),
        'α' => (460.0, &[&[(420., 420.), (310., 120.), (220., 20.), (120., 20.), (60., 120.), (60., 320.), (140., 440.), (240., 440.), (320., 300.), (390., 40.), (440., 20.)]]),
        'β' => (420.0, &[&[(80., -160.), (80., 540.), (180., 660.), (310., 640.), (350., 520.), (290., 380.), (160., 360.), (320., 340.), (380., 220.), (340., 60.), (220., 0.), (100., 20.)]]),
        'γ' => (400.0, &[&[(40., 420.), (190., 20.)], &[(360., 420.), (190., 20.), (140., -180.)]]),
        'Δ' => (480.0, &[&[(240., 680.), (440., 0.), (40., 0.), (240., 680.)]]),
        'Σ' | '∑' => (460.0, &[&[(420., 680.), (60., 680.), (280., 340.), (60., 0.), (420., 0.)]]),
        'Ω' => (500.0, &[&[(60., 0.), (190., 0.), (110., 160.), (90., 360.), (160., 580.), (250., 660.), (340., 580.), (410., 360.), (390., 160.), (310., 0.), (440., 0.)]]),
        '∞' => (520.0, &[&[(260., 240.), (170., 360.), (70., 340.), (40., 240.), (70., 140.), (170., 120.), (260., 240.), (350., 360.), (450., 340.), (480., 240.), (450., 140.), (350., 120.), (260., 240.)]]),
        '±' => (420.0, &[&[(210., 520.), (210., 160.)], &[(60., 340.), (360., 340.)], &[(60., 40.), (360., 40.)]]),
        '×' => (400.0, &[&[(80., 420.), (320., 140.)], &[(320., 420.), (80., 140.)]]),
        '·' | '⋅' | '∙' => (240.0, &[&[(115., 280.), (125., 280.)]]),
        '≤' => (420.0, &[&[(360., 500.), (60., 320.), (360., 140.)], &[(60., 40.), (360., 40.)]]),
        '≥' => (420.0, &[&[(60., 500.), (360., 320.), (60., 140.)], &[(60., 40.), (360., 40.)]]),
        '≠' => (420.0, &[&[(60., 360.), (360., 360.)], &[(60., 200.), (360., 200.)], &[(300., 500.), (120., 60.)]]),
        '→' => (480.0, &[&[(40., 260.), (440., 260.)], &[(330., 370.), (440., 260.), (330., 150.)]]),
        '∇' => (480.0, &[&[(40., 640.), (440., 640.), (240., 0.), (40., 640.)]]),
        '∂' => (420.0, &[&[(120., 560.), (200., 660.), (320., 620.), (360., 440.), (340., 180.), (260., 20.), (140., 20.), (70., 140.), (80., 280.), (180., 360.), (300., 320.), (350., 200.)]]),
        '∫' => (320.0, &[&[(280., 680.), (210., 720.), (170., 620.), (150., -80.), (110., -180.), (40., -140.)]]),
        '∏' => (460.0, &[&[(40., 680.), (420., 680.)], &[(120., 680.), (120., 0.)], &[(340., 680.), (340., 0.)]]),
        '−' => (400.0, &[&[(60., 260.), (340., 260.)]]),
        '—' => (520.0, &[&[(40., 260.), (480., 260.)]]),
        '√' => (440.0, &[&[(20., 280.), (110., 320.), (210., -40.), (420., 740.)]]),
        'θ' => (400.0, &[&[(200., 660.), (90., 560.), (60., 340.), (90., 100.), (200., 10.), (310., 100.), (340., 340.), (310., 560.), (200., 660.)], &[(75., 340.), (325., 340.)]]),
        'λ' => (420.0, &[&[(110., 680.), (180., 680.), (360., 0.)], &[(230., 420.), (60., 0.)]]),
        'μ' => (440.0, &[&[(90., -180.), (110., 440.)], &[(105., 160.), (170., 20.), (270., 20.), (330., 180.), (340., 440.)], &[(335., 140.), (365., 20.), (410., 40.)]]),
        'ρ' => (420.0, &[&[(100., -180.), (100., 260.), (140., 400.), (260., 440.), (350., 340.), (350., 140.), (260., 20.), (120., 20.)]]),
        'σ' => (460.0, &[&[(420., 430.), (220., 430.), (110., 360.), (60., 220.), (90., 80.), (200., 20.), (300., 80.), (330., 220.), (280., 360.), (200., 430.)]]),
        'ε' | 'ϵ' => (380.0, &[&[(330., 400.), (220., 450.), (100., 390.), (90., 280.), (190., 230.), (260., 230.)], &[(190., 230.), (80., 170.), (90., 50.), (220., 10.), (340., 70.)]]),
        'φ' => (460.0, &[&[(240., 680.), (220., -180.)], &[(170., 430.), (70., 320.), (70., 120.), (170., 20.), (290., 20.), (390., 120.), (390., 320.), (290., 430.), (170., 430.)]]),
        'ω' => (520.0, &[&[(110., 420.), (50., 240.), (80., 60.), (170., 20.), (260., 140.), (260., 280.), (260., 140.), (350., 20.), (440., 60.), (470., 240.), (410., 420.)]]),
        '≈' => (440.0, &[&[(40., 320.), (130., 390.), (220., 320.), (310., 250.), (400., 320.)], &[(40., 160.), (130., 230.), (220., 160.), (310., 90.), (400., 160.)]]),
        '∈' => (400.0, &[&[(340., 460.), (160., 460.), (60., 340.), (60., 180.), (160., 60.), (340., 60.)], &[(60., 260.), (310., 260.)]]),
        _ => return None,
    };
    Some((adv, sps.iter().map(|s| s.to_vec()).collect()))
}

pub fn lookup_glyph(ch: char, primary: &SvgFont, fallback: Option<&SvgFont>) -> SvgGlyph {
    if let Some(g) = primary.glyphs.get(&ch) {
        return g.clone();
    }
    if let Some(g) = fallback.and_then(|f| f.glyphs.get(&ch)) {
        return g.clone();
    }
    if let Some((adv, sps)) = fallback_glyph(ch) {
        let mut y_min = f64::INFINITY;
        let mut y_max = f64::NEG_INFINITY;
        for sp in &sps {
            for &(_, y) in sp {
                y_min = y_min.min(y);
                y_max = y_max.max(y);
            }
        }
        return SvgGlyph { advance: adv, subpaths: sps, y_min, y_max };
    }
    let adv = if ch.is_whitespace() { primary.default_advance * 0.9 } else { primary.default_advance };
    SvgGlyph { advance: adv, subpaths: Vec::new(), y_min: 0.0, y_max: 0.0 }
}

fn measure_line_units(line: &str, primary: &SvgFont, fallback: Option<&SvgFont>) -> f64 {
    let mut total = 0.0;
    let mut prev: Option<SvgGlyph> = None;
    for ch in line.chars() {
        let g = lookup_glyph(ch, primary, fallback);
        if let Some(p) = &prev
            && !p.subpaths.is_empty()
            && !g.subpaths.is_empty()
            && (p.y_max < g.y_min || g.y_max < p.y_min)
        {
            total -= primary.units_per_em * 0.04;
        }
        total += g.advance;
        prev = Some(g);
    }
    total
}

fn wrap_text(text: &str, max_units: f64, primary: &SvgFont, fallback: Option<&SvgFont>) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.lines() {
        let mut cur = String::new();
        for w in para.split(' ') {
            let cand = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
            if cur.is_empty() || measure_line_units(&cand, primary, fallback) <= max_units {
                cur = cand;
            } else {
                lines.push(cur);
                cur = w.to_string();
            }
        }
        lines.push(cur);
    }
    if lines.is_empty() { lines.push(String::new()); }
    lines
}

struct Rng(u64);
impl Rng {
    fn next_f64(&mut self) -> f64 {
        let mut x = self.0.max(0x9e37_79b9_7f4a_7c15);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        ((x >> 11) as f64) / ((1u64 << 53) as f64)
    }
    fn uniform(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }
}

/// Lay out text into screen-space (Y-down) single-line pen strokes fitted inside `(bx, by, bw, bh)`.
pub fn layout_handwriting(
    text: &str,
    box_rect: (f64, f64, f64, f64),
    style: &str,
    align: &str,
    seed: u64,
) -> Result<Vec<Vec<(f64, f64)>>> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let prof = style_profile(style)?;
    let align_key = align.trim().to_ascii_lowercase();
    if !matches!(align_key.as_str(), "left" | "center" | "right") {
        return Err(VayuError::InvalidArgs(format!("unknown align '{align}' (expected left, center, right)")));
    }
    let (bx, by, bw, bh) = box_rect;
    if bw <= 1.0 || bh <= 1.0 {
        return Err(VayuError::InvalidArgs("handwrite box width and height must be > 1".into()));
    }
    let primary = get_style_font(style)?;
    let fallback = if style.eq_ignore_ascii_case("neat") { None } else { Some(get_style_font("neat")?) };
    let mut rng = Rng(seed ^ 0x517c_c1b7_2722_0a95);

    let line_step_u = primary.units_per_em * 1.25;
    let span_u = (primary.ascent - primary.descent).max(1.0);
    let (mut lo, mut hi) = (0.005, bh / span_u);
    let mut best_scale = lo;
    let mut best_lines = vec![text.trim().to_string()];
    for _ in 0..18 {
        let mid = (lo + hi) * 0.5;
        let lines = wrap_text(text, bw / mid, primary, fallback);
        let max_w = lines.iter().map(|ln| measure_line_units(ln, primary, fallback)).fold(0.0_f64, f64::max);
        let total_h = (lines.len() - 1) as f64 * line_step_u + span_u;
        if max_w * mid <= bw && total_h * mid <= bh {
            best_scale = mid;
            best_lines = lines;
            lo = mid;
        } else {
            hi = mid;
        }
    }

    let total_h_px = ((best_lines.len() - 1) as f64 * line_step_u + span_u) * best_scale;
    let top_y = by + ((bh - total_h_px) * 0.5).max(0.0);
    let mut out = Vec::new();

    for (li, line) in best_lines.iter().enumerate() {
        let line_w_px = measure_line_units(line, primary, fallback) * best_scale;
        let mut pen_x = match align_key.as_str() {
            "center" => bx + (bw - line_w_px) * 0.5,
            "right" => bx + (bw - line_w_px),
            _ => bx,
        };
        let base_y = top_y + (primary.ascent + li as f64 * line_step_u) * best_scale;
        let mut prev: Option<SvgGlyph> = None;
        let mut word_slant = prof.slant_deg + if prof.slant_jitter_deg > 0.0 {
            rng.uniform(-prof.slant_jitter_deg, prof.slant_jitter_deg)
        } else { 0.0 };

        for ch in line.chars() {
            if ch.is_whitespace() {
                word_slant = prof.slant_deg + if prof.slant_jitter_deg > 0.0 {
                    rng.uniform(-prof.slant_jitter_deg, prof.slant_jitter_deg)
                } else { 0.0 };
            }
            let g = lookup_glyph(ch, primary, fallback);
            if let Some(p) = &prev
                && !p.subpaths.is_empty()
                && !g.subpaths.is_empty()
                && (p.y_max < g.y_min || g.y_max < p.y_min)
            {
                pen_x -= primary.units_per_em * 0.04 * best_scale;
            }
            let g_scale = best_scale * (1.0 + if prof.scale_jitter > 0.0 {
                rng.uniform(-prof.scale_jitter, prof.scale_jitter)
            } else { 0.0 });
            let drift = if prof.drift_amp > 0.0 {
                prof.drift_amp * ((pen_x - bx) * (2.0 * PI / prof.drift_wl)).sin()
            } else { 0.0 };
            let tan_s = (word_slant.to_radians()).tan();
            for sp in &g.subpaths {
                let pts: Vec<(f64, f64)> = sp
                    .iter()
                    .map(|&(gx, gy)| (pen_x + gx * g_scale + gy * g_scale * tan_s, base_y + drift - gy * g_scale))
                    .collect();
                if !pts.is_empty() {
                    out.push(pts);
                }
            }
            pen_x += g.advance * best_scale;
            prev = Some(g);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_three_fonts_and_issue6_advance() {
        for style in ["tech", "neat", "script"] {
            let f = get_style_font(style).expect(style);
            assert!(f.glyphs.len() > 50, "{style} glyph count too low: {}", f.glyphs.len());
            assert!(f.glyphs.contains_key(&'A'));
            assert!(f.glyphs.contains_key(&'a'));
        }
        let tech = get_style_font("tech").unwrap();
        let i_adv = tech.glyphs.get(&'I').map(|g| g.advance).unwrap_or(0.0);
        assert!(i_adv > 0.0, "ReliefSingleLine 'I' must receive parent default advance");
    }

    #[test]
    fn layout_handwriting_fits_box_and_supports_greek() {
        let sps = layout_handwriting("Hello π!", (100.0, 200.0, 320.0, 90.0), "neat", "center", 7).unwrap();
        assert!(sps.len() >= 8);
        for sp in &sps {
            for &(x, y) in sp {
                assert!(x >= 94.0 && x <= 426.0, "x out of bounds: {x}");
                assert!(y >= 190.0 && y <= 298.0, "y out of bounds: {y}");
            }
        }
        assert!(layout_handwriting("   ", (0.0, 0.0, 100.0, 50.0), "tech", "left", 1).unwrap().is_empty());
        assert!(layout_handwriting("hi", (0.0, 0.0, 100.0, 50.0), "bad", "left", 1).is_err());
    }
}
