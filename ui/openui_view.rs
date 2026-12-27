//! Bounded pure-Rust OpenUI Lang 1.0/1.1 subset parser + native GPU Rune renderer.
//! Follows `/thesysdev/openui/spec/language.md` §1.2 (comment stripping, `$var` bindings,
//! `id = Component(...)` statements). Any unsupported syntax or exceeded limit falls back cleanly
//! to the primary Markdown renderer.

use std::collections::BTreeMap;

use rune::{El, Tx, col, el, row};

use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, bg, border, green, lbl, lbl_b, muted, pill_badge, red, secondary_pill, surface,
    surface_alt, text_col, white,
};

const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_STMTS: usize = 128;
const MAX_DEPTH: usize = 12;
const MAX_NODES: usize = 256;

#[derive(Debug, Clone, PartialEq)]
pub enum OpenUiVal {
    Str(String),
    Num(f64),
    Bool(bool),
    Ident(String),
    List(Vec<OpenUiVal>),
    Call { name: String, args: Vec<OpenUiVal> },
}

#[derive(Debug, Clone, Default)]
pub struct OpenUiDoc {
    pub vars: BTreeMap<String, OpenUiVal>,
    pub stmts: BTreeMap<String, OpenUiVal>,
}

fn strip_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut esc = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if esc { esc = false; } else if b == b'\\' { esc = true; } else if b == b'"' { in_str = false; }
        } else if b == b'"' {
            in_str = true;
        } else if b == b'#' || (b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/') {
            return &line[..i];
        }
        i += 1;
    }
    line
}

fn split_top_level(input: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (idx, ch) in input.char_indices() {
        if in_str {
            if esc { esc = false; } else if ch == '\\' { esc = true; } else if ch == '"' { in_str = false; }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            c if c == sep && depth == 0 => {
                out.push(input[start..idx].trim());
                start = idx + ch.len_utf8();
            }
            _ => {}
        }
    }
    let tail = input[start..].trim();
    if !tail.is_empty() { out.push(tail); }
    out
}

fn unquote_str(s: &str) -> Option<String> {
    let t = s.trim();
    if t.len() < 2 || !t.starts_with('"') || !t.ends_with('"') { return None; }
    let inner = &t[1..t.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(o) => { out.push('\\'); out.push(o); }
                None => break,
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}

fn parse_val(raw: &str, depth: usize) -> Option<OpenUiVal> {
    if depth > MAX_DEPTH { return None; }
    let t = raw.trim();
    if t.is_empty() { return None; }
    if let Some(s) = unquote_str(t) { return Some(OpenUiVal::Str(s)); }
    if t == "true" { return Some(OpenUiVal::Bool(true)); }
    if t == "false" { return Some(OpenUiVal::Bool(false)); }
    if let Ok(n) = t.parse::<f64>() && n.is_finite() { return Some(OpenUiVal::Num(n)); }
    if t.starts_with('[') && t.ends_with(']') {
        let items = split_top_level(&t[1..t.len() - 1], ',')
            .into_iter()
            .filter_map(|p| parse_val(p, depth + 1))
            .collect();
        return Some(OpenUiVal::List(items));
    }
    if let Some(lp) = t.find('(') && t.ends_with(')') {
        let name = t[..lp].trim();
        if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            let inner = &t[lp + 1..t.len() - 1];
            let args = split_top_level(inner, ',')
                .into_iter()
                .filter_map(|p| parse_val(p, depth + 1))
                .collect();
            return Some(OpenUiVal::Call { name: name.to_string(), args });
        }
    }
    // Simple string concatenation (`"Hi " + $name`) handled gracefully in eval.
    if t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'$') {
        return Some(OpenUiVal::Ident(t.to_string()));
    }
    if t.contains('+') {
        let parts = split_top_level(t, '+');
        if parts.len() > 1 {
            let list: Vec<OpenUiVal> = parts.into_iter().filter_map(|p| parse_val(p, depth + 1)).collect();
            return Some(OpenUiVal::Call { name: "__concat__".into(), args: list });
        }
    }
    None
}

/// Parses a bounded OpenUI Lang program. Returns `None` if empty, oversized, or missing `root`.
pub fn parse_openui(src: &str) -> Option<OpenUiDoc> {
    if src.len() > MAX_SOURCE_BYTES { return None; }
    let mut doc = OpenUiDoc::default();
    let mut count = 0usize;
    for raw_line in src.lines() {
        let line = strip_line_comment(raw_line).trim();
        if line.is_empty() { continue; }
        let Some(eq) = line.find('=') else { continue; };
        let lhs = line[..eq].trim();
        let rhs = line[eq + 1..].trim();
        if lhs.is_empty() || rhs.is_empty() { continue; }
        count += 1;
        if count > MAX_STMTS { return None; }
        let val = parse_val(rhs, 0)?;
        if let Some(var) = lhs.strip_prefix('$') {
            if !var.is_empty() { doc.vars.insert(lhs.to_string(), val); }
        } else {
            doc.stmts.insert(lhs.to_string(), val);
        }
    }
    doc.stmts.contains_key("root").then_some(doc)
}

fn eval_text(doc: &OpenUiDoc, v: &OpenUiVal) -> String {
    match v {
        OpenUiVal::Str(s) => s.clone(),
        OpenUiVal::Num(n) => {
            if (n.fract()).abs() < 1e-9 { format!("{}", *n as i64) } else { format!("{n:.2}") }
        }
        OpenUiVal::Bool(b) => b.to_string(),
        OpenUiVal::Ident(id) => {
            if let Some(val) = doc.vars.get(id).or_else(|| doc.stmts.get(id)) {
                eval_text(doc, val)
            } else {
                id.clone()
            }
        }
        OpenUiVal::Call { name, args } if name == "__concat__" => {
            args.iter().map(|a| eval_text(doc, a)).collect::<Vec<_>>().join("")
        }
        OpenUiVal::List(items) => items.iter().map(|a| eval_text(doc, a)).collect::<Vec<_>>().join(", "),
        _ => String::new(),
    }
}

fn render_node(doc: &OpenUiDoc, v: &OpenUiVal, depth: usize, nodes: &mut usize, key_prefix: &str) -> El {
    if depth > MAX_DEPTH || *nodes >= MAX_NODES { return el(); }
    *nodes += 1;
    let resolved = match v {
        OpenUiVal::Ident(id) => match doc.stmts.get(id) {
            Some(target) => target,
            None => return lbl(eval_text(doc, v), 13.5, text_col()).wrap().w_full(),
        },
        other => other,
    };
    let OpenUiVal::Call { name, args } = resolved else {
        return lbl(eval_text(doc, resolved), 13.5, text_col()).wrap().w_full();
    };
    let low = name.to_ascii_lowercase();
    let k = format!("{key_prefix}-{nodes}");
    match low.as_str() {
        "stack" | "col" | "column" | "vstack" => {
            let mut c = col().w_full().gap(8.0);
            if let Some(OpenUiVal::List(ch)) = args.first() {
                for child in ch { c = c.child(render_node(doc, child, depth + 1, nodes, &k)); }
            } else {
                for child in args { c = c.child(render_node(doc, child, depth + 1, nodes, &k)); }
            }
            c
        }
        "row" | "hstack" | "grid" => {
            let mut r = row().w_full().flex_wrap().gap(8.0).center_y();
            if let Some(OpenUiVal::List(ch)) = args.first() {
                for child in ch { r = r.child(render_node(doc, child, depth + 1, nodes, &k)); }
            } else {
                for child in args { r = r.child(render_node(doc, child, depth + 1, nodes, &k)); }
            }
            r
        }
        "card" => {
            let mut inner = col().w_full().gap(8.0);
            if let Some(OpenUiVal::List(ch)) = args.first() {
                for child in ch { inner = inner.child(render_node(doc, child, depth + 1, nodes, &k)); }
            } else {
                for child in args { inner = inner.child(render_node(doc, child, depth + 1, nodes, &k)); }
            }
            col().w_full().padding(14.0).radius(14.0).fill(surface()).border(1.0, border()).child(inner)
        }
        "heading" | "title" => lbl_b(args.first().map(|a| eval_text(doc, a)).unwrap_or_default(), 16.5, white()).wrap().w_full(),
        "text" | "textcontent" => lbl(args.first().map(|a| eval_text(doc, a)).unwrap_or_default(), 13.5, text_col()).wrap().w_full(),
        "badge" | "chip" | "tag" => {
            let label = args.first().map(|a| eval_text(doc, a)).unwrap_or_default();
            let tone = args.get(1).map(|a| eval_text(doc, a)).unwrap_or_default().to_ascii_lowercase();
            let fg = match tone.as_str() { "ok" | "green" | "success" => green(), "err" | "red" | "danger" => red(), "accent" => accent(), _ => text_col() };
            pill_badge(label, fg, surface_alt())
        }
        "metric" | "stat" => {
            let label = args.first().map(|a| eval_text(doc, a)).unwrap_or_default();
            let val = args.get(1).map(|a| eval_text(doc, a)).unwrap_or_default();
            let sub = args.get(2).map(|a| eval_text(doc, a)).unwrap_or_default();
            col().min_w(120.0).padding(12.0).radius(12.0).fill(surface_alt()).border(1.0, border()).gap(2.0)
                .child(lbl(label, 11.2, muted()))
                .child(lbl_b(val, 18.0, white()))
                .child(if !sub.is_empty() { lbl(sub, 11.0, green()) } else { el() })
        }
        "progress" => {
            let (label, pct) = if args.len() == 1 {
                let n = args.first().and_then(|a| eval_text(doc, a).parse::<f32>().ok()).unwrap_or(0.0);
                (String::new(), n.clamp(0.0, 100.0))
            } else {
                let l = args.first().map(|a| eval_text(doc, a)).unwrap_or_default();
                let n = args.get(1).and_then(|a| eval_text(doc, a).parse::<f32>().ok()).unwrap_or(0.0);
                (l, n.clamp(0.0, 100.0))
            };
            let fill_row = row().w_full().h(6.0).radius(3.0).fill(surface_alt());
            let bar = if pct >= 99.5 {
                fill_row.child(el().grow(1.0).h(6.0).radius(3.0).fill(accent()))
            } else if pct <= 0.5 {
                fill_row
            } else {
                fill_row
                    .child(el().grow(pct).h(6.0).radius(3.0).fill(accent()))
                    .child(el().grow(100.0 - pct).h(6.0))
            };
            col().w_full().gap(4.0)
                .child(row().w_full().child(lbl(label, 12.0, text_col()).grow(1.0)).child(lbl(format!("{pct:.0}%"), 11.5, muted())))
                .child(bar)
        }
        "keyvalue" | "kv" => {
            if let Some(OpenUiVal::List(pairs)) = args.first() {
                let mut c = col().w_full().gap(4.0);
                for pair in pairs {
                    if let OpenUiVal::List(kv) = pair {
                        let k_txt = kv.first().map(|a| eval_text(doc, a)).unwrap_or_default();
                        let v_txt = kv.get(1).map(|a| eval_text(doc, a)).unwrap_or_default();
                        c = c.child(
                            row().w_full().gap(8.0).py(2.0)
                                .child(lbl(k_txt, 12.2, muted()).w(110.0))
                                .child(lbl_b(v_txt, 12.6, text_col()).wrap().grow(1.0)),
                        );
                    }
                }
                c
            } else {
                let key = args.first().map(|a| eval_text(doc, a)).unwrap_or_default();
                let val = args.get(1).map(|a| eval_text(doc, a)).unwrap_or_default();
                row().w_full().gap(8.0).py(2.0).child(lbl(key, 12.2, muted()).w(110.0)).child(lbl_b(val, 12.6, text_col()).wrap().grow(1.0))
            }
        }
        "callout" | "alert" => {
            let txt = args.first().map(|a| eval_text(doc, a)).unwrap_or_default();
            let tone = args.get(1).map(|a| eval_text(doc, a)).unwrap_or_default().to_ascii_lowercase();
            let bar = if tone == "error" || tone == "danger" { red() } else if tone == "ok" || tone == "success" { green() } else { accent() };
            row().w_full().radius(10.0).fill(surface()).border(1.0, border()).gap(10.0).padding(10.0)
                .child(el().w(3.0).h(18.0).radius(2.0).fill(bar))
                .child(lbl(txt, 13.0, text_col()).wrap().grow(1.0))
        }
        "code" => {
            let body = args.first().map(|a| eval_text(doc, a)).unwrap_or_default();
            el().w_full().padding(10.0).radius(10.0).fill(bg()).border(1.0, border()).child(lbl(body, 12.0, text_col()).wrap().w_full())
        }
        "list" => {
            let mut c = col().w_full().gap(4.0);
            if let Some(OpenUiVal::List(items)) = args.first() {
                for it in items {
                    c = c.child(row().w_full().gap(6.0).child(lbl("•", 13.0, accent())).child(lbl(eval_text(doc, it), 13.0, text_col()).wrap().grow(1.0)));
                }
            }
            c
        }
        "table" => {
            let mut t = col().w_full().radius(10.0).fill(bg()).border(1.0, border());
            if let Some(OpenUiVal::List(headers)) = args.first() {
                let mut hr = row().w_full().px(10.0).py(6.0).fill(surface_alt()).gap(8.0);
                for h in headers { hr = hr.child(lbl_b(eval_text(doc, h), 11.8, white()).grow(1.0)); }
                t = t.child(hr);
            }
            if let Some(OpenUiVal::List(rows)) = args.get(1) {
                for r in rows {
                    if let OpenUiVal::List(cols) = r {
                        let mut rr = row().w_full().px(10.0).py(5.0).gap(8.0).border(1.0, border());
                        for cell in cols { rr = rr.child(lbl(eval_text(doc, cell), 12.0, text_col()).wrap().grow(1.0)); }
                        t = t.child(rr);
                    }
                }
            }
            t
        }
        "button" => {
            let label = args.first().map(|a| eval_text(doc, a)).unwrap_or_else(|| "Run".into());
            let action = args.get(1).map(|a| eval_text(doc, a)).unwrap_or_else(|| label.clone());
            row().child(secondary_pill(k, label, accent()).on_press(move |st: &mut DesktopState, tx: &mut Tx| {
                let ag = st.active_agent();
                let pid = st.active_project_id.clone();
                let dot = st.active_dot_id.clone();
                let ui_p = (st.orch.ui_mode == "openui").then(|| "openui".to_string());
                st.prompt_busy = true;
                st.prompt_started_at = st.now;
                st.send_rpc(RpcCmd::SendPrompt {
                    text: action.clone(), agent: ag, project_id: pid, attachments: Vec::new(),
                    dot_id: dot, grace_ms: 0, job_id: String::new(), ui_plugin: ui_p,
                });
                tx.scroll_to_bottom("chat-messages");
            }))
        }
        "divider" => el().w_full().h(1.0).fill(border()),
        _ => lbl(format!("{name}({})", args.iter().map(|a| eval_text(doc, a)).collect::<Vec<_>>().join(", ")), 12.5, muted()).wrap().w_full(),
    }
}

/// Best-effort parser for streaming/truncated OpenUI blocks or blocks missing an explicit `root`.
fn parse_openui_lenient(src: &str) -> Option<OpenUiDoc> {
    if src.len() > MAX_SOURCE_BYTES { return None; }
    let mut doc = OpenUiDoc::default();
    let mut order = Vec::new();
    let mut count = 0usize;
    for raw_line in src.lines() {
        let line = strip_line_comment(raw_line).trim();
        if line.is_empty() { continue; }
        let Some(eq) = line.find('=') else { continue; };
        let lhs = line[..eq].trim();
        let rhs = line[eq + 1..].trim();
        if lhs.is_empty() || rhs.is_empty() { continue; }
        count += 1;
        if count > MAX_STMTS { return None; }
        let Some(val) = parse_val(rhs, 0) else { continue; };
        if let Some(var) = lhs.strip_prefix('$') {
            if !var.is_empty() { doc.vars.insert(lhs.to_string(), val); }
        } else {
            if !doc.stmts.contains_key(lhs) && lhs != "root" {
                order.push(OpenUiVal::Ident(lhs.to_string()));
            }
            doc.stmts.insert(lhs.to_string(), val);
        }
    }
    if doc.stmts.is_empty() {
        return None;
    }
    if !doc.stmts.contains_key("root") {
        doc.stmts.insert("root".into(), OpenUiVal::Call { name: "Stack".into(), args: vec![OpenUiVal::List(order)] });
    }
    Some(doc)
}

/// Attempts to parse & render an OpenUI Lang block into native Rune `El`.
pub fn try_render_openui(src: &str, key_prefix: &str) -> Option<El> {
    let doc = parse_openui(src).or_else(|| parse_openui_lenient(src))?;
    let root = doc.stmts.get("root")?;
    let mut nodes = 0usize;
    let body = render_node(&doc, root, 0, &mut nodes, key_prefix);
    Some(col().w_full().gap(6.0).child(row().gap(6.0).center_y().child(pill_badge("OpenUI", accent(), surface_alt()))).child(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_openui_vars_comments_and_concat() {
        let src = r#"
            // header comment
            $name = "Vayu" # inline comment
            root = Stack([title, greet])
            title = Heading("Status")
            greet = Text("Hi " + $name)
        "#;
        let doc = parse_openui(src).expect("valid openui doc");
        assert!(doc.stmts.contains_key("root"));
        let Some(OpenUiVal::Call { name, args }) = doc.stmts.get("greet") else {
            panic!("expected Text call");
        };
        assert_eq!(name, "Text");
        assert_eq!(eval_text(&doc, &args[0]), "Hi Vayu");
    }

    #[test]
    fn rejects_oversized_or_rootless_programs() {
        assert!(parse_openui("title = Heading(\"No root\")").is_none());
        let too_many = (0..140).map(|i| format!("n{i} = Text(\"x\")")).collect::<Vec<_>>().join("\n");
        assert!(parse_openui(&format!("root = Stack([])\n{too_many}")).is_none());
    }

    #[test]
    fn lenient_parser_handles_gallery_without_root_and_truncated_tail() {
        let src = r#"
            title = Heading("OpenUI component gallery")
            progress = Progress(100)
            details = KeyValue([["Mode", "Gallery"], ["Coverage", "Complete"]])
            note = Callout("Truncated stream...
        "#;
        let doc = parse_openui_lenient(src).expect("should synthesize root");
        assert!(doc.stmts.contains_key("root"));
        assert!(doc.stmts.contains_key("title"));
        assert!(doc.stmts.contains_key("progress"));
        assert!(doc.stmts.contains_key("details"));
        assert!(!doc.stmts.contains_key("note"));
    }
}
