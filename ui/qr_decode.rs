//! Offline QR decoder (`rqrr`, zero-image-crate dependency) and pairing payload parser.

use rqrr::PreparedImage;

/// Decodes the first QR symbol from an 8-bit grayscale (`YUV` Y-plane) buffer.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn decode_qr_luma(width: usize, height: usize, luma: &[u8]) -> Option<String> {
    if width == 0 || height == 0 || luma.len() < width.saturating_mul(height) {
        return None;
    }
    let slice = &luma[..width * height];
    let mut img = PreparedImage::prepare_from_greyscale(width, height, |x, y| slice[y * width + x]);
    for grid in img.detect_grids() {
        if let Ok((_meta, content)) = grid.decode() {
            let trimmed = content.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Parses a scanned pairing string into `(endpoint, code, token)`.
/// Supports:
/// - `vayu://pair?ep=127.0.0.1:7878&code=123456` (or `&token=...`)
/// - `{"endpoint":"...","code":"..."}` / `{"ep":"...","token":"..."}`
/// - plain 6-digit numeric code (`"123456"`)
pub fn parse_pair_payload(raw: &str) -> (Option<String>, Option<String>, Option<String>) {
    let s = raw.trim();
    if s.len() == 6 && s.bytes().all(|b| b.is_ascii_digit()) {
        return (None, Some(s.to_string()), None);
    }
    if let Some(rest) = s.strip_prefix("vayu://pair?") {
        let mut ep = None;
        let mut code = None;
        let mut tok = None;
        for part in rest.split('&') {
            let Some((k, v)) = part.split_once('=') else { continue };
            let val = v.replace("%3A", ":").replace("%3a", ":");
            match k {
                "ep" | "endpoint" if !val.is_empty() => ep = Some(val),
                "code" if !val.is_empty() => code = Some(val),
                "token" if !val.is_empty() => tok = Some(val),
                _ => {}
            }
        }
        return (ep, code, tok);
    }
    if s.starts_with('{')
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(s)
    {
        let ep = v.get("endpoint").or_else(|| v.get("ep")).and_then(|x| x.as_str()).filter(|x| !x.is_empty()).map(String::from);
        let code = v.get("code").and_then(|x| x.as_str()).filter(|x| !x.is_empty()).map(String::from);
        let tok = v.get("token").and_then(|x| x.as_str()).filter(|x| !x.is_empty()).map(String::from);
        return (ep, code, tok);
    }
    (None, None, None)
}

/// Parsed `vayu://` deep link (`pair` or `session` sync URL, modeled after `opencode://`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VayuLink {
    Pair { ep: Option<String>, code: Option<String>, token: Option<String> },
    Session { ep: Option<String>, id: String },
}

fn decode_url_val(v: &str) -> String {
    v.replace("%3A", ":").replace("%3a", ":").replace("%2F", "/").replace("%2f", "/")
}

/// Parses `vayu://pair?...`, `vayu://session/<id>[?ep=...]`, or `vayu://session?id=<id>[&ep=...]`.
pub fn parse_vayu_url(raw: &str) -> Option<VayuLink> {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix("vayu://session/") {
        let (id_part, query) = rest.split_once('?').unwrap_or((rest, ""));
        let id = id_part.trim_matches('/');
        if id.is_empty() {
            return None;
        }
        let mut ep = None;
        for part in query.split('&') {
            if let Some((k, v)) = part.split_once('=')
                && matches!(k, "ep" | "endpoint")
                && !v.is_empty()
            {
                ep = Some(decode_url_val(v));
            }
        }
        return Some(VayuLink::Session { ep, id: decode_url_val(id) });
    }
    if let Some(query) = s.strip_prefix("vayu://session?") {
        let mut ep = None;
        let mut id = None;
        for part in query.split('&') {
            let Some((k, v)) = part.split_once('=') else { continue };
            let val = decode_url_val(v);
            match k {
                "ep" | "endpoint" if !val.is_empty() => ep = Some(val),
                "id" | "session" if !val.is_empty() => id = Some(val),
                _ => {}
            }
        }
        return id.map(|id| VayuLink::Session { ep, id });
    }
    if s.starts_with("vayu://pair?") {
        let (ep, code, token) = parse_pair_payload(s);
        return Some(VayuLink::Pair { ep, code, token });
    }
    None
}

/// Builds a canonical `vayu://session/<id>[?ep=<host:port>]` sync deep link.
pub fn session_sync_url(ep: &str, session_id: &str) -> String {
    let ep_t = ep.trim();
    let id_t = session_id.trim();
    if ep_t.is_empty() {
        format!("vayu://session/{id_t}")
    } else {
        format!("vayu://session/{id_t}?ep={ep_t}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_deep_link_json_and_bare_pin() {
        assert_eq!(
            parse_pair_payload("vayu://pair?ep=100.64.0.1%3A7878&code=482913"),
            (Some("100.64.0.1:7878".into()), Some("482913".into()), None)
        );
        assert_eq!(
            parse_pair_payload(r#"{"ep":"127.0.0.1:7878","token":"abc123"}"#),
            (Some("127.0.0.1:7878".into()), None, Some("abc123".into()))
        );
        assert_eq!(parse_pair_payload("654321"), (None, Some("654321".into()), None));
    }

    #[test]
    fn parses_vayu_session_and_pair_urls() {
        assert_eq!(
            parse_vayu_url("vayu://session/sess-42?ep=100.64.0.1%3A7878"),
            Some(VayuLink::Session { ep: Some("100.64.0.1:7878".into()), id: "sess-42".into() })
        );
        assert_eq!(
            parse_vayu_url("vayu://session?id=abc-99"),
            Some(VayuLink::Session { ep: None, id: "abc-99".into() })
        );
        assert_eq!(
            parse_vayu_url("vayu://pair?ep=192.168.1.5:7878&code=112233"),
            Some(VayuLink::Pair {
                ep: Some("192.168.1.5:7878".into()),
                code: Some("112233".into()),
                token: None,
            })
        );
        assert_eq!(session_sync_url("192.168.1.5:7878", "sess-42"), "vayu://session/sess-42?ep=192.168.1.5:7878");
    }
}
