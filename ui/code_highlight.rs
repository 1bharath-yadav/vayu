//! Lightweight pure-Rust syntax highlighter for fenced code blocks in chat.
//! Uses an OpenCode-inspired calm dark palette (no heavy syntect/tree-sitter bloat).

use rune::{Color, El, col, row};

use crate::theme::{lbl, muted, text_col};

const C_KW: Color = Color { r: 0.85, g: 0.56, b: 0.65, a: 1.0 };      // muted rose (keywords)
const C_STR: Color = Color { r: 0.62, g: 0.80, b: 0.62, a: 1.0 };     // soft sage (strings)
const C_NUM: Color = Color { r: 0.88, g: 0.72, b: 0.48, a: 1.0 };     // warm amber (numbers)
const C_CMT: Color = Color { r: 0.47, g: 0.50, b: 0.56, a: 1.0 };     // dim slate (comments)
const C_TYPE: Color = Color { r: 0.56, g: 0.74, b: 0.88, a: 1.0 };    // muted sky (types)
const C_FN: Color = Color { r: 0.72, g: 0.68, b: 0.90, a: 1.0 };      // soft lavender (calls)
const C_OP: Color = Color { r: 0.62, g: 0.65, b: 0.70, a: 1.0 };      // subtle steel (operators)

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokKind {
    Plain,
    Keyword,
    StringLit,
    Number,
    Comment,
    TypeName,
    FuncCall,
    Op,
}

fn color_for(kind: TokKind) -> Color {
    match kind {
        TokKind::Plain => text_col(),
        TokKind::Keyword => C_KW,
        TokKind::StringLit => C_STR,
        TokKind::Number => C_NUM,
        TokKind::Comment => C_CMT,
        TokKind::TypeName => C_TYPE,
        TokKind::FuncCall => C_FN,
        TokKind::Op => C_OP,
    }
}

fn is_keyword(lang: &str, word: &str) -> bool {
    let l = lang.to_ascii_lowercase();
    match l.as_str() {
        "rs" | "rust" => matches!(
            word,
            "fn" | "let" | "mut" | "pub" | "struct" | "enum" | "impl" | "trait" | "use" | "mod"
                | "match" | "if" | "else" | "for" | "while" | "loop" | "return" | "async" | "await"
                | "move" | "ref" | "where" | "type" | "const" | "static" | "true" | "false"
                | "self" | "Self" | "super" | "crate" | "in" | "as" | "break" | "continue"
        ),
        "py" | "python" => matches!(
            word,
            "def" | "class" | "import" | "from" | "return" | "if" | "elif" | "else" | "for"
                | "while" | "in" | "and" | "or" | "not" | "try" | "except" | "finally" | "with"
                | "as" | "async" | "await" | "yield" | "lambda" | "pass" | "True" | "False" | "None"
        ),
        "js" | "ts" | "jsx" | "tsx" | "javascript" | "typescript" => matches!(
            word,
            "function" | "const" | "let" | "var" | "return" | "if" | "else" | "for" | "while"
                | "switch" | "case" | "break" | "continue" | "import" | "export" | "from" | "default"
                | "class" | "extends" | "new" | "async" | "await" | "try" | "catch" | "finally"
                | "throw" | "type" | "interface" | "true" | "false" | "null" | "undefined" | "this"
        ),
        "sh" | "bash" | "zsh" | "shell" => matches!(
            word,
            "if" | "then" | "else" | "elif" | "fi" | "for" | "do" | "done" | "while" | "case"
                | "esac" | "function" | "return" | "export" | "local" | "echo" | "cd" | "sudo"
                | "true" | "false"
        ),
        "json" => matches!(word, "true" | "false" | "null"),
        "sql" => matches!(
            word.to_ascii_uppercase().as_str(),
            "SELECT" | "FROM" | "WHERE" | "INSERT" | "INTO" | "UPDATE" | "DELETE" | "JOIN"
                | "LEFT" | "RIGHT" | "ON" | "GROUP" | "BY" | "ORDER" | "LIMIT" | "CREATE" | "TABLE"
                | "AND" | "OR" | "NOT" | "NULL" | "AS" | "VALUES"
        ),
        "toml" | "yaml" | "yml" => matches!(word, "true" | "false" | "null"),
        _ => matches!(
            word,
            "fn" | "fun" | "func" | "def" | "class" | "struct" | "enum" | "let" | "var" | "val"
                | "const" | "return" | "if" | "else" | "for" | "while" | "match" | "switch"
                | "import" | "use" | "pub" | "public" | "private" | "async" | "await" | "true"
                | "false" | "null" | "None"
        ),
    }
}

fn uses_hash_comment(lang: &str) -> bool {
    matches!(
        lang.to_ascii_lowercase().as_str(),
        "py" | "python" | "sh" | "bash" | "zsh" | "shell" | "toml" | "yaml" | "yml" | "ruby" | "rb"
    )
}

pub fn tokenize_line(lang: &str, line: &str) -> Vec<(TokKind, String)> {
    let chars: Vec<char> = line.chars().collect();
    let n = chars.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    let hash_cmt = uses_hash_comment(lang);

    while i < n {
        let ch = chars[i];
        // Line comments (`//`, `#`, `--`).
        if (ch == '/' && i + 1 < n && chars[i + 1] == '/')
            || (hash_cmt && ch == '#')
            || (ch == '-' && i + 1 < n && chars[i + 1] == '-' && lang.eq_ignore_ascii_case("sql"))
        {
            out.push((TokKind::Comment, chars[i..].iter().collect()));
            break;
        }
        // Quoted strings (`"..."`, `'...'`, `` `...` ``).
        if ch == '"' || ch == '\'' || ch == '`' {
            let q = ch;
            let start = i;
            i += 1;
            while i < n {
                if chars[i] == '\\' && i + 1 < n {
                    i += 2;
                    continue;
                }
                i += 1;
                if chars[i - 1] == q {
                    break;
                }
            }
            out.push((TokKind::StringLit, chars[start..i].iter().collect()));
            continue;
        }
        // Numeric literals.
        if ch.is_ascii_digit() {
            let start = i;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '_') {
                i += 1;
            }
            out.push((TokKind::Number, chars[start..i].iter().collect()));
            continue;
        }
        // Identifiers / keywords / types / function calls.
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < n && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let kind = if is_keyword(lang, &word) {
                TokKind::Keyword
            } else if i < n && chars[i] == '(' {
                TokKind::FuncCall
            } else if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                TokKind::TypeName
            } else {
                TokKind::Plain
            };
            out.push((kind, word));
            continue;
        }
        // Whitespace stays grouped in Plain tokens.
        if ch.is_whitespace() {
            let start = i;
            while i < n && chars[i].is_whitespace() {
                i += 1;
            }
            out.push((TokKind::Plain, chars[start..i].iter().collect()));
            continue;
        }
        // Operators & punctuation.
        let start = i;
        while i < n
            && !chars[i].is_whitespace()
            && !chars[i].is_ascii_alphanumeric()
            && !matches!(chars[i], '_' | '"' | '\'' | '`' | '/')
            && !(hash_cmt && chars[i] == '#')
        {
            i += 1;
        }
        if i == start {
            i += 1;
        }
        out.push((TokKind::Op, chars[start..i].iter().collect()));
    }
    out
}

/// Renders syntax-highlighted code lines with wrapping for mobile + desktop chat bubbles.
pub fn render_highlighted_code(lang: &str, code: &str) -> El {
    let mut lines_col = col().w_full().min_w(0.0).gap(2.0);
    for raw in code.lines() {
        if raw.is_empty() {
            lines_col = lines_col.child(lbl(" ", 12.2, muted()));
            continue;
        }
        let tokens = tokenize_line(lang, raw);
        let mut line_row = row().w_full().min_w(0.0).flex_wrap().center_y();
        for (kind, txt) in tokens {
            line_row = line_row.child(lbl(txt, 12.2, color_for(kind)));
        }
        lines_col = lines_col.child(line_row);
    }
    lines_col
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_rust_keywords_types_calls_strings_and_comments() {
        let toks = tokenize_line("rust", "let x: String = foo(\"hi\"); // ok");
        assert!(toks.iter().any(|(k, t)| *k == TokKind::Keyword && t == "let"));
        assert!(toks.iter().any(|(k, t)| *k == TokKind::TypeName && t == "String"));
        assert!(toks.iter().any(|(k, t)| *k == TokKind::FuncCall && t == "foo"));
        assert!(toks.iter().any(|(k, t)| *k == TokKind::StringLit && t == "\"hi\""));
        assert!(toks.iter().any(|(k, t)| *k == TokKind::Comment && t == "// ok"));
    }

    #[test]
    fn highlights_python_hash_comments_and_numbers() {
        let toks = tokenize_line("py", "def add(n=42): # sum");
        assert!(toks.iter().any(|(k, t)| *k == TokKind::Keyword && t == "def"));
        assert!(toks.iter().any(|(k, t)| *k == TokKind::Number && t == "42"));
        assert!(toks.iter().any(|(k, t)| *k == TokKind::Comment && t == "# sum"));
    }
}
