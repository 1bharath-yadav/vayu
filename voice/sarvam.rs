//! Zero-TLS-crate Sarvam AI STT/TTS client backed by the system `curl` binary.

use std::path::Path;
use std::process::Command;

use serde_json::json;
use vayu_core::config::{TtsConfig, VoiceConfig};
use vayu_core::{Result, VayuError};

pub const SARVAM_BASE_URL: &str = "https://api.sarvam.ai";
pub const SARVAM_STT_URL: &str = "https://api.sarvam.ai/speech-to-text";
pub const SARVAM_TTS_URL: &str = "https://api.sarvam.ai/text-to-speech";
pub const SARVAM_TTS_STREAM_URL: &str = "https://api.sarvam.ai/text-to-speech/stream";

fn sarvam_endpoint(path: &str) -> String {
    let base = vayu_core::config::resolve_sarvam_base_url()
        .unwrap_or_else(|| SARVAM_BASE_URL.to_string());
    format!("{}{path}", base.trim().trim_end_matches('/'))
}

const DEFAULT_STT_MODEL: &str = "saaras:v4";
const DEFAULT_STT_MODE: &str = "codemix";
const DEFAULT_STT_LANG: &str = "unknown";
const DEFAULT_TTS_MODEL: &str = "bulbul:v4-flash";
const DEFAULT_TTS_LANG: &str = "te-IN";

fn parse_env_key(content: &str, key_name: &str) -> Option<String> {
    let prefix = format!("{key_name}=");
    for raw in content.lines() {
        let mut line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(stripped) = line.strip_prefix("export ") {
            line = stripped.trim_start();
        }
        if let Some(val) = line.strip_prefix(&prefix) {
            let trimmed = val.trim();
            let unquoted = trimmed
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .or_else(|| trimmed.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                .unwrap_or(trimmed)
                .trim();
            if !unquoted.is_empty() {
                return Some(unquoted.to_string());
            }
        }
    }
    None
}

/// Resolve `SARVAM_API_KEY` from process environment, `~/.config/vayu/env`, or `~/.env` without ever logging it.
pub fn resolve_sarvam_api_key() -> Option<String> {
    if let Some(val) = vayu_core::config::resolve_env_value(&["SARVAM_API_KEY"]) {
        return Some(val);
    }
    let home = std::env::var_os("HOME")?;
    let content = std::fs::read_to_string(Path::new(&home).join(".env")).ok()?;
    parse_env_key(&content, "SARVAM_API_KEY")
}

/// Build `curl` arguments for Sarvam AI speech-to-text multipart upload.
pub fn build_stt_curl_args(audio_path: &Path, cfg: &VoiceConfig, api_key: &str) -> Vec<String> {
    let model = if cfg.sarvam_stt_model.trim().is_empty() {
        DEFAULT_STT_MODEL
    } else {
        cfg.sarvam_stt_model.trim()
    };
    let lang = if cfg.sarvam_stt_language_code.trim().is_empty() {
        DEFAULT_STT_LANG
    } else {
        cfg.sarvam_stt_language_code.trim()
    };
    let mode = if cfg.sarvam_stt_mode.trim().is_empty() {
        DEFAULT_STT_MODE
    } else {
        cfg.sarvam_stt_mode.trim()
    };

    vec![
        "-sS".into(),
        "--fail-with-body".into(),
        "--max-time".into(),
        "20".into(),
        "-X".into(),
        "POST".into(),
        sarvam_endpoint("/speech-to-text"),
        "-H".into(),
        format!("api-subscription-key: {api_key}"),
        "-F".into(),
        format!("file=@{}", audio_path.display()),
        "-F".into(),
        format!("model={model}"),
        "-F".into(),
        format!("language_code={lang}"),
        "-F".into(),
        format!("mode={mode}"),
    ]
}

/// Build `curl` arguments for Sarvam AI text-to-speech JSON synthesis.
pub fn build_tts_curl_args(text: &str, cfg: &TtsConfig, api_key: &str) -> Vec<String> {
    let model = if cfg.sarvam_model.trim().is_empty() {
        DEFAULT_TTS_MODEL
    } else {
        cfg.sarvam_model.trim()
    };
    let lang = if cfg.sarvam_language_code.trim().is_empty() {
        DEFAULT_TTS_LANG
    } else {
        cfg.sarvam_language_code.trim()
    };

    let mut body = json!({
        "text": text,
        "language_code": lang,
        "model": model,
    });
    let speaker = cfg.sarvam_speaker.trim();
    if !speaker.is_empty()
        && let Some(obj) = body.as_object_mut()
    {
        obj.insert("speaker".into(), json!(speaker));
    }

    vec![
        "-sS".into(),
        "--fail-with-body".into(),
        "--max-time".into(),
        "30".into(),
        "-X".into(),
        "POST".into(),
        sarvam_endpoint("/text-to-speech"),
        "-H".into(),
        format!("api-subscription-key: {api_key}"),
        "-H".into(),
        "Content-Type: application/json".into(),
        "--data-binary".into(),
        body.to_string(),
    ]
}

fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, "[REDACTED]")
}

fn parse_stt_transcript(raw: &str) -> Result<String> {
    let value: serde_json::Value = serde_json::from_str(raw)?;
    let transcript = value
        .get("transcript")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    Ok(transcript)
}

fn parse_tts_response(bytes: &[u8]) -> Result<Vec<u8>> {
    let trimmed = bytes.iter().copied().find(|b| !b.is_ascii_whitespace());
    if trimmed == Some(b'{') {
        let value: serde_json::Value = serde_json::from_slice(bytes)?;
        let encoded = value
            .get("audios")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|v| v.as_str())
            .ok_or_else(|| VayuError::Runtime("sarvam TTS response missing audios[0]".into()))?;
        return decode_base64(encoded);
    }
    Ok(bytes.to_vec())
}

/// Pure-Rust RFC 4648 standard base64 decoder (ignores ASCII whitespace).
pub fn decode_base64(input: &str) -> Result<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.is_empty() {
        return Ok(Vec::new());
    }
    if !clean.len().is_multiple_of(4) {
        return Err(VayuError::InvalidArgs("invalid base64 length".into()));
    }

    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    let num_chunks = clean.len() / 4;
    for (idx, chunk) in clean.chunks_exact(4).enumerate() {
        let is_last = idx + 1 == num_chunks;
        let a = val(chunk[0])
            .ok_or_else(|| VayuError::InvalidArgs("invalid base64 character".into()))?;
        let b = val(chunk[1])
            .ok_or_else(|| VayuError::InvalidArgs("invalid base64 character".into()))?;
        let c_pad = chunk[2] == b'=';
        let d_pad = chunk[3] == b'=';
        if (c_pad && !d_pad) || ((c_pad || d_pad) && !is_last) {
            return Err(VayuError::InvalidArgs("invalid base64 padding".into()));
        }

        out.push((a << 2) | (b >> 4));
        if !c_pad {
            let c = val(chunk[2])
                .ok_or_else(|| VayuError::InvalidArgs("invalid base64 character".into()))?;
            out.push((b << 4) | (c >> 2));
            if !d_pad {
                let d = val(chunk[3])
                    .ok_or_else(|| VayuError::InvalidArgs("invalid base64 character".into()))?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

/// Transcribe an audio file via Sarvam AI STT using `curl`.
pub fn stt_transcribe_file(audio_path: &Path, cfg: &VoiceConfig) -> Result<String> {
    if !audio_path.is_file() {
        return Err(VayuError::NotFound(format!(
            "audio file not found: {}",
            audio_path.display()
        )));
    }
    let api_key = resolve_sarvam_api_key()
        .ok_or_else(|| VayuError::InvalidArgs("SARVAM_API_KEY not set in env or ~/.env".into()))?;
    let args = build_stt_curl_args(audio_path, cfg, &api_key);
    let output = Command::new("curl").args(&args).output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let safe = redact_secret(stderr.trim(), &api_key);
        let snippet: String = safe.chars().take(240).collect();
        return Err(VayuError::Runtime(format!(
            "sarvam STT curl failed ({}): {snippet}",
            output.status
        )));
    }
    let body = String::from_utf8_lossy(&output.stdout);
    parse_stt_transcript(&body)
}

/// Synthesize speech audio via Sarvam AI TTS using `curl`.
pub fn tts_synthesize(text: &str, cfg: &TtsConfig) -> Result<Vec<u8>> {
    let api_key = resolve_sarvam_api_key()
        .ok_or_else(|| VayuError::InvalidArgs("SARVAM_API_KEY not set in env or ~/.env".into()))?;
    let args = build_tts_curl_args(text, cfg, &api_key);
    let output = Command::new("curl").args(&args).output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let safe = redact_secret(stderr.trim(), &api_key);
        let snippet: String = safe.chars().take(240).collect();
        return Err(VayuError::Runtime(format!(
            "sarvam TTS curl failed ({}): {snippet}",
            output.status
        )));
    }
    parse_tts_response(&output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_env_key_safely() {
        let env = "
# comment
OTHER=foo
export SARVAM_API_KEY=\"sk-test-123\"
";
        assert_eq!(parse_env_key(env, "SARVAM_API_KEY").as_deref(), Some("sk-test-123"));
        assert_eq!(parse_env_key("SARVAM_API_KEY='abc'", "SARVAM_API_KEY").as_deref(), Some("abc"));
        assert_eq!(parse_env_key("SARVAM_API_KEY=", "SARVAM_API_KEY"), None);
    }

    #[test]
    fn builds_stt_and_tts_curl_args() {
        let vcfg = VoiceConfig::default();
        let stt = build_stt_curl_args(Path::new("/tmp/clip.wav"), &vcfg, "k-secret");
        assert!(stt.contains(&SARVAM_STT_URL.to_string()));
        assert!(stt.contains(&"api-subscription-key: k-secret".to_string()));
        assert!(stt.contains(&"file=@/tmp/clip.wav".to_string()));
        assert!(stt.contains(&"model=saaras:v4".to_string()));

        let mut tcfg = TtsConfig::default();
        let tts = build_tts_curl_args("hello", &tcfg, "k-secret");
        assert!(tts.contains(&SARVAM_TTS_URL.to_string()));
        let payload = tts.last().unwrap();
        let parsed: serde_json::Value = serde_json::from_str(payload).unwrap();
        assert_eq!(parsed["model"], "bulbul:v4-flash");
        assert_eq!(parsed["language_code"], "te-IN");
        assert!(parsed.get("speaker").is_none());

        tcfg.sarvam_speaker = "anushka".into();
        let tts2 = build_tts_curl_args("hi", &tcfg, "k-secret");
        let parsed2: serde_json::Value = serde_json::from_str(tts2.last().unwrap()).unwrap();
        assert_eq!(parsed2["speaker"], "anushka");
    }

    #[test]
    fn decodes_base64_vectors_and_rejects_invalid() {
        assert_eq!(decode_base64("").unwrap(), b"");
        assert_eq!(decode_base64("Zg==").unwrap(), b"f");
        assert_eq!(decode_base64("Zm8=").unwrap(), b"fo");
        assert_eq!(decode_base64("Zm9v").unwrap(), b"foo");
        assert_eq!(decode_base64("Zm9v\nYmFy").unwrap(), b"foobar");
        assert!(decode_base64("abc").is_err());
        assert!(decode_base64("ab$d").is_err());
        assert!(decode_base64("a=aa").is_err());
        assert!(decode_base64("Zg==Zg==").is_err());
    }

    #[test]
    fn parses_stt_and_tts_responses() {
        assert_eq!(parse_stt_transcript(r#"{"transcript":"  నమస్కారం  "}"#).unwrap(), "నమస్కారం");
        assert_eq!(parse_stt_transcript(r#"{}"#).unwrap(), "");
        assert!(parse_stt_transcript("not json").is_err());

        let json_audio = r#"{"audios":["aGVsbG8="]}"#;
        assert_eq!(parse_tts_response(json_audio.as_bytes()).unwrap(), b"hello");
        assert!(parse_tts_response(br#"{"audios":[]}"#).is_err());
        assert_eq!(parse_tts_response(b"\x01\x02\x03\x04").unwrap(), b"\x01\x02\x03\x04");
    }

    #[test]
    fn redacts_secret_from_errors() {
        let msg = "curl failed with key super-secret-key here";
        assert_eq!(
            redact_secret(msg, "super-secret-key"),
            "curl failed with key [REDACTED] here"
        );
    }
}
