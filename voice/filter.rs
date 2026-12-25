//! Unicode and Indic-safe TTS text hygiene and tokenization (zero extra crates).

#[inline]
fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

#[inline]
fn is_indic_range(ch: char) -> bool {
    matches!(ch, '\u{0900}'..='\u{0DFF}')
}

#[inline]
fn is_indic_danda(ch: char) -> bool {
    matches!(ch, '\u{0964}' | '\u{0965}')
}

#[inline]
fn is_keep_punct(ch: char) -> bool {
    matches!(
        ch,
        '_' | '.'
            | ','
            | '!'
            | '?'
            | ';'
            | ':'
            | '\''
            | '"'
            | '('
            | ')'
            | '-'
            | '\u{2013}'
            | '\u{2014}'
            | '\u{2018}'
            | '\u{2019}'
            | '\u{201C}'
            | '\u{201D}'
            | '/'
            | '%'
            | '$'
            | '@'
            | '#'
            | '&'
            | '+'
            | '|'
            | '\u{0964}'
            | '\u{0965}'
    )
}

fn strip_fenced_code_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut fence_char: Option<char> = None;
    let mut fence_len = 0usize;

    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(fc) = fence_char {
            let count = trimmed.chars().take_while(|&c| c == fc).count();
            if count >= fence_len && trimmed[count * fc.len_utf8()..].trim().is_empty() {
                fence_char = None;
                fence_len = 0;
            }
            continue;
        }
        let first = trimmed.chars().next();
        if matches!(first, Some('`') | Some('~')) {
            let fc = first.unwrap_or('`');
            let count = trimmed.chars().take_while(|&c| c == fc).count();
            if count >= 3 {
                fence_char = Some(fc);
                fence_len = count;
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn strip_markdown_links(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '['
            && let Some(close_rel) = chars[i + 1..].iter().position(|&c| c == ']')
        {
            let close = i + 1 + close_rel;
            if close + 1 < chars.len()
                && chars[close + 1] == '('
                && let Some(paren_rel) = chars[close + 2..].iter().position(|&c| c == ')')
            {
                for &c in &chars[i + 1..close] {
                    out.push(c);
                }
                i = close + 2 + paren_rel + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn strip_urls(text: &str) -> String {
    let mut out = Vec::new();
    for tok in text.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.")
        {
            // Keep trailing sentence punctuation if attached directly to a URL.
            if let Some(last) = tok.chars().last()
                && matches!(last, '.' | ',' | '!' | '?' | ';' | ':')
                && !out.is_empty()
            {
                let prev: &mut String = out.last_mut().expect("checked non-empty");
                prev.push(last);
            }
            continue;
        }
        out.push(tok.to_string());
    }
    out.join(" ")
}

fn strip_line_prefixes(line: &str) -> &str {
    let trimmed = line.trim_start();
    // Strip ATX headings (# .. ######).
    let hash_count = trimmed.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hash_count) {
        let rest = &trimmed[hash_count..];
        if rest.starts_with(' ') || rest.starts_with('\t') {
            return rest.trim_start();
        }
    }
    // Strip unordered bullet markers (- , * , + ).
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        return rest.trim_start();
    }
    trimmed
}

fn is_word_char_for_underscore(ch: char) -> bool {
    ch.is_alphanumeric() || is_combining_mark(ch) || (is_indic_range(ch) && !is_indic_danda(ch))
}

/// Strip markdown formatting, code fences, URLs, and emoji while preserving Unicode/Indic script.
pub fn strip_markdown_for_tts(text: &str) -> String {
    let without_fences = strip_fenced_code_blocks(text);
    let mut joined = String::with_capacity(without_fences.len());
    for line in without_fences.lines() {
        let cleaned = strip_line_prefixes(line);
        if !cleaned.is_empty() {
            if !joined.is_empty() {
                joined.push(' ');
            }
            joined.push_str(cleaned);
        }
    }

    let linked = strip_markdown_links(&joined);
    let url_clean = strip_urls(&linked);
    let chars: Vec<char> = url_clean.chars().collect();

    let mut filtered = String::with_capacity(url_clean.len());
    for (i, &ch) in chars.iter().enumerate() {
        // Drop inline code and emphasis markers; preserve interior underscores (foo_bar).
        if matches!(ch, '`' | '*' | '~') {
            continue;
        }
        if ch == '_' {
            let prev_word = i > 0 && is_word_char_for_underscore(chars[i - 1]);
            let next_word = i + 1 < chars.len() && is_word_char_for_underscore(chars[i + 1]);
            if !(prev_word && next_word) {
                continue;
            }
        }

        if ch.is_whitespace() {
            filtered.push(' ');
        } else if ch.is_alphanumeric()
            || is_combining_mark(ch)
            || is_indic_range(ch)
            || matches!(ch, '\u{200C}' | '\u{200D}')
            || is_keep_punct(ch)
        {
            filtered.push(ch);
        } else {
            filtered.push(' ');
        }
    }

    let mut collapsed = String::with_capacity(filtered.len());
    let mut prev_space = true;
    for ch in filtered.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(ch);
            prev_space = false;
        }
    }
    collapsed.trim().to_string()
}

/// Return true if text contains any Unicode alphanumeric or Indic script letter/sign.
pub fn is_speakable_text(text: &str) -> bool {
    text.chars()
        .any(|ch| ch.is_alphanumeric() || (is_indic_range(ch) && !is_indic_danda(ch)))
}

/// Lowercase word tokens preserving Unicode/Indic characters and combining marks.
pub fn tokenize_unicode(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();

    for ch in text.chars() {
        let is_token_char = ch.is_alphanumeric()
            || is_combining_mark(ch)
            || (is_indic_range(ch) && !is_indic_danda(ch))
            || matches!(ch, '\u{200C}' | '\u{200D}');
        if is_token_char {
            for lc in ch.to_lowercase() {
                current.push(lc);
            }
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_english_markdown_and_urls() {
        let input = "## Hello **world** _now_ see [docs](https://x.io) and `cmd`!\n- Visit https://example.com/a/b";
        assert_eq!(
            strip_markdown_for_tts(input),
            "Hello world now see docs and cmd! Visit"
        );
        assert_eq!(strip_markdown_for_tts("use foo_bar"), "use foo_bar");
    }

    #[test]
    fn strips_fenced_code_blocks() {
        let input = "Before.\n```rust\nfn main() {}\n```\nAfter.";
        assert_eq!(strip_markdown_for_tts(input), "Before. After.");

        let unclosed = "Say hi\n~~~\nsecret code\nmore";
        assert_eq!(strip_markdown_for_tts(unclosed), "Say hi");
    }

    #[test]
    fn preserves_telugu_hindi_and_codemix() {
        assert_eq!(strip_markdown_for_tts("**నమస్కారం** 👍"), "నమస్కారం");
        assert_eq!(strip_markdown_for_tts("हेलो।"), "हेलो।");
        let mix = "Check **ఇది** at [site](https://example.com) and https://foo.bar";
        assert_eq!(strip_markdown_for_tts(mix), "Check ఇది at site and");
        assert!(is_speakable_text("నమస్కారం"));
        assert!(is_speakable_text("हेलो।"));
    }

    #[test]
    fn punctuation_only_is_not_speakable() {
        assert_eq!(strip_markdown_for_tts("👍"), "");
        assert!(!is_speakable_text("... !!! ---"));
        assert!(!is_speakable_text("।"));
        assert!(!is_speakable_text(""));
        assert!(is_speakable_text("Done 👍"));
    }

    #[test]
    fn tokenize_unicode_keeps_indic_words_intact() {
        let tokens = tokenize_unicode("Hello, నమస్కారం! हेलो। Rust_2024");
        assert_eq!(tokens, vec!["hello", "నమస్కారం", "हेलो", "rust", "2024"]);
        // Combining acute accent stays attached to its base letter.
        assert_eq!(tokenize_unicode("cafe\u{0301} test"), vec!["cafe\u{0301}", "test"]);
    }
}
