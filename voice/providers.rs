//! Voice provider status probes and stdlib HTTP/1.1 client for OpenAI-compatible
//! audio servers (`/v1/audio/speech` — Speaches, Phonon, Ollama audio, or LAN daemon).

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use vayu_core::config::TtsConfig;
use vayu_core::{Config, Result, VayuError};

use crate::filter::{is_speakable_text, strip_markdown_for_tts};
use crate::sarvam::resolve_sarvam_api_key;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceProviderStatus {
    pub stt: String,
    pub tts: String,
    pub sherpa_available: bool,
    pub termux_api_available: bool,
    pub sarvam_key_set: bool,
    pub audio_http_reachable: bool,
    pub models_dir_found: bool,
}

/// Check whether a TCP endpoint accepts connections within `timeout`.
pub fn probe_tcp(host: &str, port: u16, timeout: Duration) -> bool {
    let Ok(addrs) = (host, port).to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

/// Check whether `sherpa-onnx` CLI or venv module is available.
pub fn is_sherpa_available() -> bool {
    vayu_core::env::has_binary("sherpa-onnx-offline")
        || vayu_core::env::has_binary("sherpa-onnx-offline-tts")
        || vayu_core::env::venv_has_module("sherpa_onnx")
}

/// Check whether Termux:API speech helpers are available on `PATH`.
pub fn is_termux_api_available() -> bool {
    vayu_core::env::has_binary("termux-speech-to-text")
        || vayu_core::env::has_binary("termux-tts-speak")
}

fn find_models_dir() -> bool {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        let base = Path::new(&xdg);
        if base.join("vayu/models").is_dir() || base.join("omarchy-automation/models").is_dir() {
            return true;
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let base = Path::new(&home).join(".local/share");
        if base.join("vayu/models").is_dir() || base.join("omarchy-automation/models").is_dir() {
            return true;
        }
    }
    false
}

/// Probe readiness of configured STT/TTS providers without revealing secrets.
pub fn probe_providers(cfg: &Config) -> VoiceProviderStatus {
    VoiceProviderStatus {
        stt: cfg.voice.stt_provider.clone(),
        tts: cfg.tts.provider.clone(),
        sherpa_available: is_sherpa_available(),
        termux_api_available: is_termux_api_available(),
        sarvam_key_set: resolve_sarvam_api_key().is_some(),
        audio_http_reachable: probe_tcp(&cfg.tts.host, cfg.tts.port, Duration::from_millis(250)),
        models_dir_found: find_models_dir(),
    }
}

fn decode_chunked_body(body: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < body.len() {
        let rel_end = body[pos..]
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| VayuError::Runtime("truncated chunked size line".into()))?;
        let line = std::str::from_utf8(&body[pos..pos + rel_end])
            .map_err(|_| VayuError::Runtime("invalid utf8 chunk size".into()))?;
        let size_hex = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16)
            .map_err(|_| VayuError::Runtime(format!("invalid chunk size '{size_hex}'")))?;
        pos += rel_end + 2;
        if size == 0 {
            break;
        }
        if pos + size > body.len() {
            return Err(VayuError::Runtime("truncated chunked payload".into()));
        }
        out.extend_from_slice(&body[pos..pos + size]);
        pos += size;
        if body[pos..].starts_with(b"\r\n") {
            pos += 2;
        }
    }
    Ok(out)
}

fn parse_http_response(raw: &[u8]) -> Result<Vec<u8>> {
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| VayuError::Runtime("malformed HTTP response".into()))?;
    let header_str = std::str::from_utf8(&raw[..sep])
        .map_err(|_| VayuError::Runtime("invalid utf8 HTTP headers".into()))?;
    let mut lines = header_str.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    if status_line.split_whitespace().nth(1) != Some("200") {
        return Err(VayuError::Runtime(format!(
            "audio HTTP TTS error: {}",
            status_line.trim()
        )));
    }
    let mut is_chunked = false;
    let mut content_length: Option<usize> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_ascii_lowercase();
            if key == "transfer-encoding" && val.contains("chunked") {
                is_chunked = true;
            } else if key == "content-length" {
                content_length = val.parse::<usize>().ok();
            }
        }
    }

    let body = &raw[sep + 4..];
    if is_chunked {
        decode_chunked_body(body)
    } else if let Some(len) = content_length {
        if body.len() < len {
            return Err(VayuError::Runtime("truncated HTTP body".into()));
        }
        Ok(body[..len].to_vec())
    } else {
        Ok(body.to_vec())
    }
}

/// Synthesize raw s16le mono PCM via any OpenAI-compatible HTTP/1.1 server
/// (`POST /v1/audio/speech` — Speaches, Phonon, Ollama audio, or LAN daemon).
pub fn openai_speech_pcm(text: &str, cfg: &TtsConfig, timeout: Duration) -> Result<Vec<u8>> {
    let cleaned = strip_markdown_for_tts(text);
    if !is_speakable_text(&cleaned) {
        return Ok(Vec::new());
    }
    let voice = if cfg.voice.trim().is_empty() {
        "default"
    } else {
        cfg.voice.trim()
    };
    let payload = json!({
        "model": "default",
        "input": cleaned,
        "voice": voice,
        "response_format": "pcm",
    })
    .to_string();

    let host = cfg.host.trim();
    let port = cfg.port;
    let addr = (host, port)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| VayuError::NotFound(format!("cannot resolve {host}:{port}")))?;

    let mut stream = TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;

    let req = format!(
        "POST /v1/audio/speech HTTP/1.1\r\n\
         Host: {host}:{port}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{}",
        payload.len(),
        payload
    );
    stream.write_all(req.as_bytes())?;
    stream.flush()?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    parse_http_response(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn parses_chunked_and_content_length_responses() {
        let raw_cl = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nabcd";
        assert_eq!(parse_http_response(raw_cl).unwrap(), b"abcd");
        let raw_ch = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\n\r\n";
        assert_eq!(parse_http_response(raw_ch).unwrap(), b"hi");
    }

    #[test]
    fn openai_speech_talks_to_local_tcp_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let n = sock.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("POST /v1/audio/speech"));
            assert!(req.contains("Hello"));
            let resp = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n\x01\x02\x03\x04";
            sock.write_all(resp).unwrap();
        });
        let cfg = TtsConfig {
            provider: "openai-http".into(),
            host: "127.0.0.1".into(),
            port,
            voice: "default".into(),
            ..Default::default()
        };
        let pcm = openai_speech_pcm("**Hello** 👍", &cfg, Duration::from_secs(2)).unwrap();
        assert_eq!(pcm, vec![1, 2, 3, 4]);
        handle.join().unwrap();
    }
}
