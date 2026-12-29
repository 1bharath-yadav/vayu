//! Native Ollama voice adapter using `GET /api/tags` + `POST /api/show` capability discovery
//! (`"audio"` for STT via `/v1/audio/transcriptions`, `"speech"` + `voices` for TTS via `/v1/audio/speech`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vayu_core::config::writable_temp_dir;
use vayu_core::env::find_binary;
use vayu_core::{Result, VayuError};

use crate::filter::{is_speakable_text, strip_markdown_for_tts};
use crate::providers::probe_tcp;

pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";

static NEXT_TTS_TEMP_ID: AtomicU64 = AtomicU64::new(1);

struct TtsTempFile(PathBuf);

impl Drop for TtsTempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn reserve_tts_temp_file() -> Result<TtsTempFile> {
    let dir = writable_temp_dir();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    for _ in 0..64 {
        let serial = NEXT_TTS_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("vayu-ollama-tts-{}-{stamp}-{serial}.wav", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(TtsTempFile(path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(VayuError::Io(e)),
        }
    }
    Err(VayuError::Runtime("could not reserve a unique Ollama TTS output file".into()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaVoiceModel {
    pub name: String,
    pub can_stt: bool,
    pub can_tts: bool,
    pub capabilities: Vec<String>,
    pub voices: Vec<String>,
    pub size_bytes: u64,
}

fn ollama_host_port(base_url: &str) -> (&str, u16) {
    let trimmed = base_url
        .trim()
        .strip_prefix("http://")
        .or_else(|| base_url.trim().strip_prefix("https://"))
        .unwrap_or(base_url.trim());
    let host_port = trimmed.split('/').next().unwrap_or("127.0.0.1:11434");
    match host_port.rsplit_once(':') {
        Some((h, p)) => (h, p.parse::<u16>().unwrap_or(11434)),
        None => (host_port, 11434),
    }
}

pub fn is_ollama_reachable(base_url: &str) -> bool {
    let (host, port) = ollama_host_port(base_url);
    probe_tcp(host, port, Duration::from_millis(120))
}

fn curl_json(args: &[&str]) -> Option<Value> {
    let curl = find_binary("curl")?;
    let out = Command::new(curl).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    serde_json::from_slice(&out.stdout).ok()
}

const OLLAMA_PROBE_TTL: Duration = Duration::from_secs(5);

type ProbeCache = Option<(String, Instant, Vec<OllamaVoiceModel>)>;

fn probe_cache() -> &'static Mutex<ProbeCache> {
    static CACHE: OnceLock<Mutex<ProbeCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

/// Query `GET /api/tags` then `POST /api/show` (`verbose: false`) for each installed model,
/// returning only models exposing `"audio"` (STT) and/or `"speech"` (TTS).
/// Cached for 5 seconds per `base_url` so rapid UI/artifact calls don't repeatedly fork `curl`.
pub fn probe_ollama_voice_models(base_url: &str) -> Vec<OllamaVoiceModel> {
    let base = base_url.trim().trim_end_matches('/');
    if let Ok(guard) = probe_cache().lock()
        && let Some((cached_url, ts, models)) = &*guard
        && cached_url == base
        && ts.elapsed() < OLLAMA_PROBE_TTL
    {
        return models.clone();
    }
    if !is_ollama_reachable(base) {
        return Vec::new();
    }
    let tags_url = format!("{base}/api/tags");
    let Some(tags) = curl_json(&["-sf", "--max-time", "2", &tags_url]) else {
        return Vec::new();
    };
    let show_url = format!("{base}/api/show");
    let mut found = Vec::new();
    if let Some(arr) = tags.get("models").and_then(Value::as_array) {
        for m in arr {
            let Some(name) = m.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                continue;
            };
            let size_bytes = m.get("size").and_then(Value::as_u64).unwrap_or(0);
            let body = json!({ "model": name, "verbose": false }).to_string();
            let info = curl_json(&[
                "-sf",
                "--max-time",
                "2",
                "-H",
                "Content-Type: application/json",
                "-d",
                &body,
                &show_url,
            ]);
            let caps_val = info
                .as_ref()
                .and_then(|v| v.get("capabilities"))
                .or_else(|| m.get("capabilities"));
            let capabilities: Vec<String> = caps_val
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                .unwrap_or_default();
            let can_stt = capabilities.iter().any(|c| c == "audio");
            let can_tts = capabilities.iter().any(|c| c == "speech");
            if !can_stt && !can_tts {
                continue;
            }
            let voices: Vec<String> = info
                .as_ref()
                .and_then(|v| v.get("voices"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                .unwrap_or_default();
            found.push(OllamaVoiceModel {
                name: name.to_string(),
                can_stt,
                can_tts,
                capabilities,
                voices,
                size_bytes,
            });
        }
    }
    if let Ok(mut guard) = probe_cache().lock() {
        *guard = Some((base.to_string(), Instant::now(), found.clone()));
    }
    found
}

/// Transcribe a WAV file via Ollama's `POST /v1/audio/transcriptions` using an `"audio"`-capable model.
pub fn ollama_transcribe(wav_path: &Path, model_hint: Option<&str>, base_url: &str) -> Result<String> {
    let base = base_url.trim().trim_end_matches('/');
    if !is_ollama_reachable(base) {
        return Err(VayuError::NotFound(format!("Ollama is not reachable at {base}")));
    }
    let model = match model_hint.map(str::trim).filter(|s| !s.is_empty()) {
        Some(m) => m.to_string(),
        None => probe_ollama_voice_models(base)
            .into_iter()
            .find(|m| m.can_stt)
            .map(|m| m.name)
            .ok_or_else(|| {
                VayuError::NotFound("no Ollama model with \"audio\" capability installed (try `ollama pull gemma4:e2b`)".into())
            })?,
    };
    let curl = find_binary("curl")
        .ok_or_else(|| VayuError::Unsupported("curl is required for Ollama voice HTTP requests".into()))?;
    let url = format!("{base}/v1/audio/transcriptions");
    let out = Command::new(curl)
        .args([
            "-sS",
            "--max-time",
            "60",
            "-w",
            "\n%{http_code}",
            "-F",
            &format!("model={model}"),
            "-F",
            &format!("file=@{}", wav_path.display()),
            &url,
        ])
        .output()
        .map_err(VayuError::Io)?;
    if !out.status.success() {
        return Err(VayuError::Runtime(format!(
            "Ollama STT request failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    let (body, status) = raw.rsplit_once('\n').unwrap_or((&raw, "0"));
    if !status.trim().starts_with('2') {
        let msg: String = body.trim().chars().take(180).collect();
        return Err(VayuError::Runtime(format!("Ollama STT HTTP {status}: {msg}")));
    }
    let val: Value = serde_json::from_str(body)
        .map_err(|e| VayuError::Runtime(format!("invalid Ollama STT JSON: {e}")))?;
    Ok(val.get("text").and_then(Value::as_str).unwrap_or("").trim().to_string())
}

/// Synthesize speech WAV bytes via Ollama's `POST /v1/audio/speech` using a `"speech"`-capable model.
pub fn ollama_speak_wav(
    text: &str,
    model_hint: Option<&str>,
    voice: Option<&str>,
    base_url: &str,
) -> Result<Vec<u8>> {
    let cleaned = strip_markdown_for_tts(text);
    if !is_speakable_text(&cleaned) {
        return Ok(Vec::new());
    }
    let base = base_url.trim().trim_end_matches('/');
    if !is_ollama_reachable(base) {
        return Err(VayuError::NotFound(format!("Ollama is not reachable at {base}")));
    }
    let model = match model_hint.map(str::trim).filter(|s| !s.is_empty()) {
        Some(m) => m.to_string(),
        None => probe_ollama_voice_models(base)
            .into_iter()
            .find(|m| m.can_tts)
            .map(|m| m.name)
            .ok_or_else(|| {
                VayuError::NotFound("no Ollama model with \"speech\" capability installed (try `ollama pull lfm3-omni`)".into())
            })?,
    };
    let curl = find_binary("curl")
        .ok_or_else(|| VayuError::Unsupported("curl is required for Ollama voice HTTP requests".into()))?;
    let out_wav = reserve_tts_temp_file()?;
    let payload = json!({
        "model": model,
        "input": cleaned,
        "voice": voice.filter(|s| !s.trim().is_empty()).unwrap_or("default"),
        "response_format": "wav",
    })
    .to_string();
    let url = format!("{base}/v1/audio/speech");
    let out = Command::new(curl)
        .args([
            "-sS",
            "--max-time",
            "60",
            "-o",
            &out_wav.0.to_string_lossy(),
            "-w",
            "%{http_code}",
            "-H",
            "Content-Type: application/json",
            "-d",
            &payload,
            &url,
        ])
        .output()
        .map_err(VayuError::Io)?;
    if !out.status.success() {
        return Err(VayuError::Runtime(format!(
            "Ollama TTS request failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    let status = String::from_utf8_lossy(&out.stdout);
    if !status.trim().starts_with('2') {
        let err_body = std::fs::read_to_string(&out_wav.0).unwrap_or_default();
        let msg: String = err_body.trim().chars().take(180).collect();
        return Err(VayuError::Runtime(format!("Ollama TTS HTTP {status}: {msg}")));
    }
    let mut bytes = std::fs::read(&out_wav.0).map_err(VayuError::Io)?;
    fix_streaming_wav_header(&mut bytes);
    Ok(bytes)
}

/// Ollama's `/v1/audio/speech` streams WAVs with `0xFFFFFFFF` placeholder chunk sizes.
/// Patch RIFF and `data` lengths to real byte counts so players report accurate duration.
pub fn fix_streaming_wav_header(bytes: &mut [u8]) {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return;
    }
    let riff_size = (bytes.len() - 8) as u32;
    let cur_riff = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if cur_riff == u32::MAX || cur_riff == i32::MAX as u32 || cur_riff != riff_size {
        bytes[4..8].copy_from_slice(&riff_size.to_le_bytes());
    }
    let mut pos = 12usize;
    while pos + 8 <= bytes.len() {
        let tag = &bytes[pos..pos + 4];
        let sz = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]);
        if tag == b"data" {
            let real_data = (bytes.len() - (pos + 8)) as u32;
            if sz == u32::MAX || sz == i32::MAX as u32 || sz > real_data {
                bytes[pos + 4..pos + 8].copy_from_slice(&real_data.to_le_bytes());
            }
            break;
        }
        let next = pos.saturating_add(8).saturating_add(sz as usize);
        if next <= pos || next > bytes.len() {
            break;
        }
        pos = next + (sz as usize & 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_tts_temp_reservations_are_distinct() {
        let first = reserve_tts_temp_file().unwrap();
        let second = reserve_tts_temp_file().unwrap();
        assert_ne!(first.0, second.0);
        assert!(first.0.exists());
        assert!(second.0.exists());
    }

    #[test]
    fn parses_ollama_host_and_port() {
        assert_eq!(ollama_host_port("http://127.0.0.1:11434"), ("127.0.0.1", 11434));
        assert_eq!(ollama_host_port("http://localhost:11500/"), ("localhost", 11500));
        assert_eq!(ollama_host_port("127.0.0.1"), ("127.0.0.1", 11434));
    }

    #[test]
    fn patches_streaming_wav_placeholder_sizes() {
        let mut wav = vec![0u8; 44 + 320];
        wav[0..4].copy_from_slice(b"RIFF");
        wav[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        wav[8..12].copy_from_slice(b"WAVE");
        wav[12..16].copy_from_slice(b"fmt ");
        wav[16..20].copy_from_slice(&16u32.to_le_bytes());
        wav[36..40].copy_from_slice(b"data");
        wav[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        fix_streaming_wav_header(&mut wav);
        assert_eq!(u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]), (wav.len() - 8) as u32);
        assert_eq!(u32::from_le_bytes([wav[40], wav[41], wav[42], wav[43]]), 320);
    }
}
