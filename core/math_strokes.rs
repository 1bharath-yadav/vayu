//! Pure-Rust single-stroke LaTeX math expression layouter (zero Python/matplotlib dependency).
//! Supports `\frac{a}{b}`, `\sqrt{x}`, `^{sup}`, `_{sub}`, `\sum`, `\int`, `\prod`,
//! Greek/math symbols, `{...}` groups, and alignment fitted uniformly inside `(x, y, w, h)`.

use crate::cursor_geom::fit_subpaths_to_box;
use crate::stroke_font::{SvgFont, get_style_font, lookup_glyph};
use crate::{Result, VayuError};

#[derive(Debug, Clone)]
enum Node {
    Row(Vec<Node>),
    Char(char),
    Frac { num: Box<Node>, den: Box<Node> },
    Sqrt(Box<Node>),
    Script { base: Box<Node>, sup: Option<Box<Node>>, sub: Option<Box<Node>> },
    Space(f64),
}

struct Rendered {
    strokes: Vec<Vec<(f64, f64)>>, // Y-up coordinates
    width: f64,
    y_min: f64,
    y_max: f64,
}

impl Rendered {
    fn empty(width: f64) -> Self {
        Self { strokes: Vec::new(), width, y_min: 0.0, y_max: 0.0 }
    }

    fn shift(&mut self, dx: f64, dy: f64) {
        for sp in &mut self.strokes {
            for pt in sp {
                pt.0 += dx;
                pt.1 += dy;
            }
        }
        self.y_min += dy;
        self.y_max += dy;
    }

    fn scale(&mut self, s: f64) {
        for sp in &mut self.strokes {
            for pt in sp {
                pt.0 *= s;
                pt.1 *= s;
            }
        }
        self.width *= s;
        self.y_min *= s;
        self.y_max *= s;
    }
}

fn latex_command_char(cmd: &str) -> Option<char> {
    match cmd {
        "pi" => Some('π'),
        "alpha" => Some('α'),
        "beta" => Some('β'),
        "gamma" => Some('γ'),
        "theta" => Some('θ'),
        "lambda" => Some('λ'),
        "mu" => Some('μ'),
        "rho" => Some('ρ'),
        "sigma" => Some('σ'),
        "epsilon" | "varepsilon" => Some('ε'),
        "phi" | "varphi" => Some('φ'),
        "omega" => Some('ω'),
        "Delta" => Some('Δ'),
        "Sigma" => Some('Σ'),
        "Omega" => Some('Ω'),
        "infty" => Some('∞'),
        "pm" => Some('±'),
        "times" => Some('×'),
        "cdot" => Some('·'),
        "le" | "leq" => Some('≤'),
        "ge" | "geq" => Some('≥'),
        "ne" | "neq" => Some('≠'),
        "to" | "rightarrow" => Some('→'),
        "nabla" => Some('∇'),
        "partial" => Some('∂'),
        "int" => Some('∫'),
        "sum" => Some('∑'),
        "prod" => Some('∏'),
        "approx" => Some('≈'),
        "in" => Some('∈'),
        _ => None,
    }
}

struct Parser<'a> {
    chars: Vec<char>,
    pos: usize,
    _src: &'a str,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        let trimmed = src.trim().trim_matches('$');
        Self { chars: trimmed.chars().collect(), pos: 0, _src: trimmed }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn parse_row(&mut self, stop_brace: bool) -> Node {
        let mut items = Vec::new();
        while let Some(ch) = self.peek() {
            if ch.is_whitespace() {
                self.bump();
                continue;
            }
            if stop_brace && ch == '}' {
                self.bump();
                break;
            }
            let Some(atom) = self.parse_atom() else { break };
            let (mut sup, mut sub) = (None, None);
            loop {
                self.skip_ws();
                match self.peek() {
                    Some('^') => {
                        self.bump();
                        sup = self.parse_arg().map(Box::new);
                    }
                    Some('_') => {
                        self.bump();
                        sub = self.parse_arg().map(Box::new);
                    }
                    _ => break,
                }
            }
            if sup.is_some() || sub.is_some() {
                items.push(Node::Script { base: Box::new(atom), sup, sub });
            } else {
                items.push(atom);
            }
        }
        Node::Row(items)
    }

    fn parse_arg(&mut self) -> Option<Node> {
        self.skip_ws();
        if self.peek() == Some('{') {
            self.bump();
            Some(self.parse_row(true))
        } else {
            self.parse_atom()
        }
    }

    fn parse_command(&mut self) -> String {
        let mut name = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphabetic() {
                name.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if name.is_empty()
            && let Some(c) = self.bump()
        {
            name.push(c);
        }
        name
    }

    fn parse_atom(&mut self) -> Option<Node> {
        self.skip_ws();
        match self.peek()? {
            '{' => {
                self.bump();
                Some(self.parse_row(true))
            }
            '}' => None,
            '\\' => {
                self.bump();
                let cmd = self.parse_command();
                match cmd.as_str() {
                    "frac" | "dfrac" | "tfrac" => {
                        let num = self.parse_arg().unwrap_or(Node::Space(0.25));
                        let den = self.parse_arg().unwrap_or(Node::Space(0.25));
                        Some(Node::Frac { num: Box::new(num), den: Box::new(den) })
                    }
                    "sqrt" => {
                        let inner = self.parse_arg().unwrap_or(Node::Space(0.25));
                        Some(Node::Sqrt(Box::new(inner)))
                    }
                    "left" | "right" => self.parse_atom(),
                    "text" | "mathrm" => {
                        let arg = self.parse_arg().unwrap_or(Node::Space(0.1));
                        Some(arg)
                    }
                    "," | ";" => Some(Node::Space(0.18)),
                    "quad" => Some(Node::Space(0.55)),
                    "qquad" => Some(Node::Space(1.0)),
                    " " => Some(Node::Space(0.25)),
                    "{" | "}" => Some(Node::Char(cmd.chars().next().unwrap())),
                    other => {
                        if let Some(ch) = latex_command_char(other) {
                            Some(Node::Char(ch))
                        } else if other.chars().count() == 1 {
                            Some(Node::Char(other.chars().next().unwrap()))
                        } else {
                            Some(Node::Row(other.chars().map(Node::Char).collect()))
                        }
                    }
                }
            }
            '-' => {
                self.bump();
                Some(Node::Char('−'))
            }
            ch => {
                self.bump();
                Some(Node::Char(ch))
            }
        }
    }
}

fn render_node(node: &Node, primary: &SvgFont, fallback: Option<&SvgFont>) -> Rendered {
    let upm = primary.units_per_em.max(1.0);
    match node {
        Node::Space(em) => Rendered::empty(*em),
        Node::Char(ch) => {
            let g = lookup_glyph(*ch, primary, fallback);
            let s = 1.0 / upm;
            let strokes: Vec<Vec<(f64, f64)>> = g
                .subpaths
                .iter()
                .map(|sp| sp.iter().map(|&(x, y)| (x * s, y * s)).collect())
                .filter(|sp: &Vec<(f64, f64)>| !sp.is_empty())
                .collect();
            let pad = if matches!(ch, '+' | '−' | '=' | '±' | '×' | '≤' | '≥' | '≠' | '≈' | '→') { 0.14 } else { 0.0 };
            let mut r = Rendered {
                strokes,
                width: (g.advance * s) + pad * 2.0,
                y_min: g.y_min * s,
                y_max: g.y_max * s,
            };
            if pad > 0.0 {
                r.shift(pad, 0.0);
            }
            r
        }
        Node::Row(items) => {
            let mut out = Vec::new();
            let mut x = 0.0;
            let (mut y_min, mut y_max) = (0.0_f64, 0.0_f64);
            for item in items {
                let mut r = render_node(item, primary, fallback);
                r.shift(x, 0.0);
                x += r.width;
                y_min = y_min.min(r.y_min);
                y_max = y_max.max(r.y_max);
                out.extend(r.strokes);
            }
            Rendered { strokes: out, width: x, y_min, y_max }
        }
        Node::Frac { num, den } => {
            let mut n = render_node(num, primary, fallback);
            let mut d = render_node(den, primary, fallback);
            n.scale(0.78);
            d.scale(0.78);
            let w = n.width.max(d.width) + 0.18;
            let bar_y = 0.28;
            let gap = 0.12;
            n.shift((w - n.width) * 0.5, bar_y + gap - n.y_min.min(0.0));
            d.shift((w - d.width) * 0.5, bar_y - gap - d.y_max.max(0.55));
            let mut strokes = n.strokes;
            strokes.push(vec![(0.0, bar_y), (w, bar_y)]);
            strokes.extend(d.strokes);
            Rendered { strokes, width: w, y_min: d.y_min, y_max: n.y_max }
        }
        Node::Sqrt(inner) => {
            let mut b = render_node(inner, primary, fallback);
            let top = b.y_max.max(0.65) + 0.10;
            let bot = b.y_min.min(0.0) - 0.04;
            let tick_w = 0.36;
            b.shift(tick_w + 0.06, 0.0);
            let right = tick_w + 0.06 + b.width + 0.08;
            let mut strokes = vec![vec![
                (0.0, (top + bot) * 0.42),
                (tick_w * 0.32, (top + bot) * 0.48),
                (tick_w * 0.56, bot),
                (tick_w, top),
                (right, top),
            ]];
            strokes.extend(b.strokes);
            Rendered { strokes, width: right, y_min: bot, y_max: top }
        }
        Node::Script { base, sup, sub } => {
            let mut b = render_node(base, primary, fallback);
            let big_op = matches!(base.as_ref(), Node::Char('∑' | '∫' | '∏'));
            if big_op {
                b.scale(1.25);
            }
            let mut extra_w = 0.0_f64;
            let mut strokes = b.strokes;
            let (mut y_min, mut y_max) = (b.y_min, b.y_max);
            if let Some(s) = sup {
                let mut r = render_node(s, primary, fallback);
                r.scale(0.62);
                if big_op {
                    r.shift(((b.width - r.width) * 0.5).max(0.0), b.y_max + 0.08 - r.y_min.min(0.0));
                } else {
                    r.shift(b.width + 0.03, b.y_max.max(0.55) * 0.65);
                    extra_w = extra_w.max(r.width + 0.05);
                }
                y_max = y_max.max(r.y_max);
                strokes.extend(r.strokes);
            }
            if let Some(s) = sub {
                let mut r = render_node(s, primary, fallback);
                r.scale(0.62);
                if big_op {
                    r.shift(((b.width - r.width) * 0.5).max(0.0), b.y_min - 0.08 - r.y_max.max(0.45));
                } else {
                    r.shift(b.width + 0.03, b.y_min.min(0.0) - 0.16);
                    extra_w = extra_w.max(r.width + 0.05);
                }
                y_min = y_min.min(r.y_min);
                strokes.extend(r.strokes);
            }
            Rendered { strokes, width: b.width + extra_w, y_min, y_max }
        }
    }
}

/// Lay out a LaTeX math expression as single-stroke trajectories fitted inside `(bx, by, bw, bh)`.
pub fn layout_math(
    latex: &str,
    box_rect: (f64, f64, f64, f64),
    style: &str,
    align: &str,
) -> Result<Vec<Vec<(f64, f64)>>> {
    if latex.trim().is_empty() {
        return Ok(Vec::new());
    }
    let align_key = align.trim().to_ascii_lowercase();
    if !matches!(align_key.as_str(), "left" | "center" | "right") {
        return Err(VayuError::InvalidArgs(format!("unknown align '{align}' (expected left, center, right)")));
    }
    let (bx, by, bw, bh) = box_rect;
    if bw <= 1.0 || bh <= 1.0 {
        return Err(VayuError::InvalidArgs("math box width and height must be > 1".into()));
    }
    let primary = get_style_font(style)?;
    let fallback = if style.eq_ignore_ascii_case("neat") { None } else { Some(get_style_font("neat")?) };
    let ast = Parser::new(latex).parse_row(false);
    let rendered = render_node(&ast, primary, fallback);
    if rendered.strokes.is_empty() {
        return Ok(Vec::new());
    }
    // Flip Y-up font coordinates to Y-down screen coordinates before uniform box fit.
    let flipped: Vec<Vec<(f64, f64)>> = rendered
        .strokes
        .into_iter()
        .map(|sp| sp.into_iter().map(|(x, y)| (x, -y)).collect())
        .collect();
    let mut fitted = fit_subpaths_to_box(&flipped, bx, by, bw, bh);
    if align_key != "center" {
        let (mut min_x, mut max_x) = (f64::INFINITY, f64::NEG_INFINITY);
        for sp in &fitted {
            for &(x, _) in sp {
                min_x = min_x.min(x);
                max_x = max_x.max(x);
            }
        }
        let shift_x = if align_key == "left" { bx - min_x } else { (bx + bw) - max_x };
        for sp in &mut fitted {
            for pt in sp { pt.0 += shift_x; }
        }
    }
    Ok(fitted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_quadratic_sum_and_integral_inside_box() {
        for expr in [
            r"\frac{-b \pm \sqrt{b^2 - 4ac}}{2a}",
            r"\sum_{i=1}^{n} x_i^2",
            r"\int_0^\infty e^{-x} dx",
        ] {
            let sps = layout_math(expr, (50.0, 60.0, 400.0, 140.0), "tech", "center").expect(expr);
            assert!(sps.len() >= 4, "{expr} produced too few strokes: {}", sps.len());
            for sp in &sps {
                for &(x, y) in sp {
                    assert!(x >= 49.5 && x <= 450.5, "{expr} x={x} out of box");
                    assert!(y >= 59.5 && y <= 200.5, "{expr} y={y} out of box");
                }
            }
        }
        // Fraction bar exists as a horizontal stroke in quadratic formula.
        let quad = layout_math(r"\frac{a}{b}", (0.0, 0.0, 200.0, 200.0), "tech", "left").unwrap();
        assert!(quad.iter().any(|sp| sp.len() == 2 && (sp[0].1 - sp[1].1).abs() < 1e-6));
    }
}
