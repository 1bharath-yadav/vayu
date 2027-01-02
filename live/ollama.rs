//! Local Ollama live voice/vision/tool adapter (`POST /api/chat` + `POST /api/show`).
//! Zero extra crate dependencies: uses stdlib HTTP/1.1 (`TcpStream`) for loopback/LAN Ollama,
//! energy-based utterance VAD for `send_audio`, and pluggable STT/TTS hooks so vision-only
//! models like `qwen3-vl:4b-instruct` work seamlessly in `vayu live` alongside `gemini-4-live`.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use tokio::sync::{Mutex, mpsc};
use vayu_core::{Result, VayuError};

use crate::{LiveEvent, LiveFut, LiveSessionConfig, LiveToolSpec, RealtimeSession};

pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";
pub const DEFAULT_OLLAMA_LIVE_MODEL: &str = "qwen3-vl:4b-instruct";

const MAX_HISTORY_MESSAGES: usize = 8;
const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
const MAX_RESP_BYTES: usize = 16 * 1024 * 1024;
const HTTP_TIMEOUT: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PREDICT_TOKENS: u32 = 256;
// Matches Ollama's default 4096 ctx to avoid reloading the runner; compact prompt + tools + 1024px frame ≈ 2.3k tokens.
const OLLAMA_NUM_CTX: u32 = 4096;

const SAMPLE_RATE_HZ: u64 = 16_000;
const VAD_RMS_ONSET: f32 = 0.025;
const VAD_RMS_CONTINUE: f32 = 0.015;
const VAD_HANGOVER_MS: u64 = 750;
const VAD_MIN_SPEECH_MS: u64 = 240;
const VAD_MAX_SPEECH_MS: u64 = 15_000;

/// Transcribe 16 kHz mono s16 LE PCM utterance bytes into text.
pub type SttHook = Arc<dyn Fn(&[u8]) -> Result<String> + Send + Sync>;
/// Synthesize model text into 24 kHz mono s16 LE PCM bytes.
pub type TtsHook = Arc<dyn Fn(&str) -> Result<Vec<u8>> + Send + Sync>;
/// Return `true` when local zero-LLM reflex handling owns the transcribed utterance.
pub type ReflexSkipHook = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Clone, Default)]
pub struct OllamaSpeechHooks {
    pub stt: Option<SttHook>,
    pub tts: Option<TtsHook>,
    pub should_skip_llm: Option<ReflexSkipHook>,
}

/// Resolve Ollama base URL: explicit config/arg > `OLLAMA_HOST` > `http://127.0.0.1:11434`.
pub fn resolve_ollama_url(explicit: &str) -> String {
    let raw = explicit.trim();
    let candidate = if !raw.is_empty() {
        raw.to_string()
    } else if let Ok(env) = std::env::var("OLLAMA_HOST")
        && !env.trim().is_empty()
    {
        env.trim().to_string()
    } else {
        return DEFAULT_OLLAMA_URL.to_string();
    };
    let trimmed = candidate.trim_end_matches('/');
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    }
}

/// Normalize live model ID for Ollama (strips `models/` prefix; defaults empty or Gemini IDs).
pub fn normalize_ollama_model(model: &str) -> String {
    let trimmed = model.trim().trim_start_matches("models/");
    if trimmed.is_empty() || trimmed.starts_with("gemini-") {
        DEFAULT_OLLAMA_LIVE_MODEL.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Recursively convert Gemini uppercase JSON Schema types (`OBJECT`, `NUMBER`, ...) to lowercase.
pub fn normalize_tool_schema(val: &Value) -> Value {
    match val {
        Value::Object(map) => {
            let mut out = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                if k == "type"
                    && let Some(s) = v.as_str()
                {
                    out.insert(k.clone(), Value::String(s.to_ascii_lowercase()));
                } else {
                    out.insert(k.clone(), normalize_tool_schema(v));
                }
            }
            Value::Object(out)
        }
        Value::Array(arr) => Value::Array(arr.iter().map(normalize_tool_schema).collect()),
        other => other.clone(),
    }
}

/// Build OpenAI/Ollama-compatible `tools` array from Vayu `LiveToolSpec` definitions.
pub fn build_ollama_tools(specs: &[LiveToolSpec]) -> Vec<Value> {
    specs
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": normalize_tool_schema(&t.parameters),
                }
            })
        })
        .collect()
}

/// Compact RFC 4648 standard base64 encoder (no external crate).
pub fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 0x3F) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 0x3F) as usize] as char } else { '=' });
    }
    out
}

fn parse_http_url(base_url: &str) -> Result<(String, u16, String)> {
    let s = base_url.trim().trim_end_matches('/');
    if s.starts_with("https://") {
        return Err(VayuError::Unsupported(
            "HTTPS Ollama URLs are not supported by the zero-dep adapter yet; use http:// or a local tunnel".into(),
        ));
    }
    let rest = s.strip_prefix("http://").unwrap_or(s);
    let (host_port, path_prefix) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, String::new()),
    };
    let (host, port) = if let Some((h, p)) = host_port.rsplit_once(':') {
        if h.contains(']') || !h.contains(':') {
            (h.trim_matches(['[', ']']).to_string(), p.parse::<u16>().map_err(|_| VayuError::InvalidArgs(format!("invalid port in Ollama URL '{base_url}'")))?)
        } else {
            (host_port.trim_matches(['[', ']']).to_string(), 11434)
        }
    } else {
        (host_port.trim_matches(['[', ']']).to_string(), 11434)
    };
    if host.is_empty() {
        return Err(VayuError::InvalidArgs(format!("empty host in Ollama URL '{base_url}'")));
    }
    Ok((host, port, path_prefix))
}

fn decode_chunked(body: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < body.len() {
        let end = body[pos..]
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or_else(|| VayuError::Runtime("truncated chunked HTTP response from Ollama".into()))?;
        let line = std::str::from_utf8(&body[pos..pos + end])
            .map_err(|_| VayuError::Runtime("invalid chunk size header from Ollama".into()))?;
        let hex = line.split(';').next().unwrap_or("").trim();
        let len = usize::from_str_radix(hex, 16)
            .map_err(|_| VayuError::Runtime(format!("invalid chunk size '{hex}'")))?;
        pos += end + 2;
        if len == 0 {
            break;
        }
        if len > body.len().saturating_sub(pos) {
            return Err(VayuError::Runtime("incomplete chunk body from Ollama".into()));
        }
        out.extend_from_slice(&body[pos..pos + len]);
        pos += len;
        if body[pos..].starts_with(b"\r\n") {
            pos += 2;
        }
    }
    Ok(out)
}

fn parse_http_response(raw: &[u8]) -> Result<(u16, Vec<u8>)> {
    let sep = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| VayuError::Runtime("malformed HTTP response from Ollama".into()))?;
    let head = std::str::from_utf8(&raw[..sep])
        .map_err(|_| VayuError::Runtime("invalid UTF-8 HTTP headers from Ollama".into()))?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .ok_or_else(|| VayuError::Runtime("missing HTTP status code from Ollama".into()))?;
    let mut chunked = false;
    let mut content_len: Option<usize> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vl = v.trim().to_ascii_lowercase();
            if kl == "transfer-encoding" && vl.contains("chunked") {
                chunked = true;
            } else if kl == "content-length" {
                content_len = vl.parse::<usize>().ok();
            }
        }
    }
    let body_raw = &raw[sep + 4..];
    let body = if chunked {
        decode_chunked(body_raw)?
    } else if let Some(n) = content_len {
        body_raw[..body_raw.len().min(n)].to_vec()
    } else {
        body_raw.to_vec()
    };
    Ok((status, body))
}

fn post_json(base_url: &str, path: &str, payload: &Value, timeout: Duration) -> Result<Value> {
    let (host, port, prefix) = parse_http_url(base_url)?;
    let addrs = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|e| VayuError::Runtime(format!("failed to resolve Ollama host {host}:{port}: {e}")))?;
    let mut last_err = None;
    let mut stream = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, Duration::from_secs(3)) {
            Ok(s) => {
                stream = Some(s);
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    let mut stream = stream.ok_or_else(|| {
        VayuError::NotFound(format!(
            "Ollama unreachable at {host}:{port}: {}",
            last_err.map(|e| e.to_string()).unwrap_or_else(|| "no address".into())
        ))
    })?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let body = serde_json::to_vec(payload)
        .map_err(|e| VayuError::Runtime(format!("serialize Ollama request: {e}")))?;
    let host_hdr = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let req = format!(
        "POST {prefix}{path} HTTP/1.1\r\nHost: {host_hdr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(req.as_bytes()).map_err(VayuError::Io)?;
    stream.write_all(&body).map_err(VayuError::Io)?;
    stream.flush().map_err(VayuError::Io)?;
    let mut raw = Vec::new();
    stream
        .take((MAX_RESP_BYTES + 1) as u64)
        .read_to_end(&mut raw)
        .map_err(VayuError::Io)?;
    if raw.len() > MAX_RESP_BYTES {
        return Err(VayuError::Runtime(format!(
            "Ollama {path} response exceeded {MAX_RESP_BYTES} bytes"
        )));
    }
    let (status, resp_body) = parse_http_response(&raw)?;
    if !(200..300).contains(&status) {
        let msg: String = String::from_utf8_lossy(&resp_body).trim().chars().take(240).collect();
        return Err(VayuError::Runtime(format!("Ollama {path} HTTP {status}: {msg}")));
    }
    serde_json::from_slice(&resp_body)
        .map_err(|e| VayuError::Runtime(format!("invalid JSON from Ollama {path}: {e}")))
}

/// Probe Ollama `/api/show` to confirm the server is up and the model is installed.
pub fn probe_ollama_model(base_url: &str, model: &str) -> Result<Vec<String>> {
    let info = post_json(
        base_url,
        "/api/show",
        &json!({ "model": model, "verbose": false }),
        PROBE_TIMEOUT,
    )?;
    Ok(info
        .get("capabilities")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default())
}

#[derive(Debug, Clone, PartialEq)]
pub struct OllamaToolCall {
    pub id: String,
    pub name: String,
    pub args: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OllamaChatReply {
    pub content: String,
    pub tool_calls: Vec<OllamaToolCall>,
    pub raw_tool_calls: Value,
}

/// Parse an Ollama `/api/chat` response (`stream: false`) into text + normalized tool calls.
pub fn parse_ollama_chat_reply(resp: &Value, next_id: &mut u64) -> OllamaChatReply {
    let msg = resp.get("message").unwrap_or(&Value::Null);
    let content = msg
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let raw_tc = msg.get("tool_calls").cloned().unwrap_or(Value::Null);
    let mut tool_calls = Vec::new();
    if let Some(arr) = raw_tc.as_array() {
        for item in arr {
            let Some(fn_obj) = item.get("function") else { continue };
            let Some(name) = fn_obj.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                continue;
            };
            let id = item
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| {
                    let n = *next_id;
                    *next_id += 1;
                    format!("ollama_call_{n}")
                });
            let args = match fn_obj.get("arguments") {
                Some(Value::String(s)) => serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!({})),
                Some(v) if !v.is_null() => v.clone(),
                _ => json!({}),
            };
            tool_calls.push(OllamaToolCall { id, name: name.to_string(), args });
        }
    }
    OllamaChatReply { content, tool_calls, raw_tool_calls: raw_tc }
}

/// Detect Ollama's `qwen3vl.go` HTTP 500 tool-call JSON parser failure.
pub fn is_qwen_tool_parse_error(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("tool call parsing failed")
        || lower.contains("looking for beginning of object key string")
        || (lower.contains("http 500") && lower.contains("invalid character"))
}

/// Split assistant text at sentence boundaries (once `min_words` is reached) so local TTS
/// can start speaking the first sentence before the rest of the reply is synthesized.
pub fn split_tts_sentences(text: &str, min_words: usize) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let min_w = min_words.max(1);
    let mut chunks = Vec::new();
    let mut cur = String::new();
    let mut chars = trimmed.chars().peekable();
    while let Some(ch) = chars.next() {
        cur.push(ch);
        let at_boundary = ch == '\n' || chars.peek().is_none_or(|n| n.is_whitespace());
        if matches!(ch, '.' | '?' | '!' | '\n' | '।')
            && at_boundary
            && cur.split_whitespace().count() >= min_w
        {
            let piece = cur.trim();
            if !piece.is_empty() {
                chunks.push(piece.to_string());
            }
            cur.clear();
        }
    }
    let tail = cur.trim();
    if !tail.is_empty() {
        if tail.split_whitespace().count() < 3 && !chunks.is_empty() {
            if let Some(last) = chunks.last_mut() {
                last.push(' ');
                last.push_str(tail);
            }
        } else {
            chunks.push(tail.to_string());
        }
    }
    chunks
}

/// Parse a JSON-mode retry reply (`{"tool":"...","arguments":{...}}` or `{"text":"..."}`).
pub fn parse_json_mode_reply(resp: &Value, next_id: &mut u64) -> Option<OllamaChatReply> {
    let raw = resp
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_str)?
        .trim();
    let parsed: Value = serde_json::from_str(raw).ok()?;
    let obj = parsed.as_object()?;
    if let Some(name) = obj.get("tool").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        let mut args = obj.get("arguments").cloned().unwrap_or_else(|| json!({}));
        // Qwen3-VL JSON-mode retries sometimes emit {"point":[x,y]} instead of {"x":x,"y":y}.
        if let Some(aobj) = args.as_object_mut()
            && !aobj.contains_key("x")
            && !aobj.contains_key("y")
            && let Some(pt) = aobj.remove("point").and_then(|v| v.as_array().cloned())
            && pt.len() == 2
        {
            aobj.insert("x".into(), pt[0].clone());
            aobj.insert("y".into(), pt[1].clone());
        }
        let id = format!("ollama_json_{}", *next_id);
        *next_id += 1;
        let raw_tc = json!([{ "id": id, "function": { "name": name, "arguments": args } }]);
        return Some(OllamaChatReply {
            content: String::new(),
            tool_calls: vec![OllamaToolCall { id, name: name.to_string(), args }],
            raw_tool_calls: raw_tc,
        });
    }
    let content = obj
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    Some(OllamaChatReply { content, tool_calls: Vec::new(), raw_tool_calls: Value::Null })
}

fn pcm16_rms(pcm: &[u8]) -> f32 {
    let samples = pcm.len() / 2;
    if samples == 0 {
        return 0.0;
    }
    let mut sum_sq = 0.0_f64;
    for pair in pcm.chunks_exact(2) {
        let s = f64::from(i16::from_le_bytes([pair[0], pair[1]])) / 32768.0;
        sum_sq += s * s;
    }
    (sum_sq / samples as f64).sqrt() as f32
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, PartialEq, Eq)]
pub enum VadTransition {
    None,
    Started,
    Ended(Vec<u8>),
}

/// Adaptive-noise-floor RMS VAD for continuous 16 kHz mono s16 LE PCM streams.
/// Calibrates ambient mic noise so noisy laptop mics (~0.025 RMS) don't latch open forever.
#[derive(Debug, Default)]
pub struct SimpleEnergyVad {
    active: bool,
    start_ms: u64,
    last_voice_ms: u64,
    noise_floor: f32,
    init_frames: u8,
    buf: Vec<u8>,
}

impl SimpleEnergyVad {
    pub fn push(&mut self, pcm: &[u8], now_ms: u64) -> VadTransition {
        if pcm.len() < 2 {
            return VadTransition::None;
        }
        let rms = pcm16_rms(pcm);
        if self.init_frames < 4 {
            self.noise_floor = if self.init_frames == 0 {
                rms
            } else {
                self.noise_floor * 0.5 + rms * 0.5
            };
            self.init_frames += 1;
            return VadTransition::None;
        }
        let onset = (self.noise_floor * 2.2).max(VAD_RMS_ONSET);
        let cont = (self.noise_floor * 1.5).max(VAD_RMS_CONTINUE);
        if !self.active {
            if rms >= onset {
                self.active = true;
                self.start_ms = now_ms;
                self.last_voice_ms = now_ms;
                self.buf.clear();
                self.buf.extend_from_slice(pcm);
                return VadTransition::Started;
            }
            self.noise_floor = self.noise_floor * 0.92 + rms * 0.08;
            return VadTransition::None;
        }
        self.buf.extend_from_slice(pcm);
        if rms >= cont {
            self.last_voice_ms = now_ms;
        }
        let dur_ms = now_ms.saturating_sub(self.start_ms);
        let silence_ms = now_ms.saturating_sub(self.last_voice_ms);
        if silence_ms >= VAD_HANGOVER_MS || dur_ms >= VAD_MAX_SPEECH_MS {
            return self.finish(dur_ms);
        }
        VadTransition::None
    }

    pub fn flush(&mut self, now_ms: u64) -> Option<Vec<u8>> {
        if !self.active {
            return None;
        }
        let dur_ms = now_ms.saturating_sub(self.start_ms);
        match self.finish(dur_ms) {
            VadTransition::Ended(pcm) => Some(pcm),
            _ => None,
        }
    }

    fn finish(&mut self, dur_ms: u64) -> VadTransition {
        self.active = false;
        let pcm = std::mem::take(&mut self.buf);
        let sample_ms = ((pcm.len() / 2) as u64 * 1000) / SAMPLE_RATE_HZ;
        if dur_ms.max(sample_ms) < VAD_MIN_SPEECH_MS {
            VadTransition::None
        } else {
            VadTransition::Ended(pcm)
        }
    }
}

enum OllamaCmd {
    Audio(Vec<u8>),
    Frame(Vec<u8>),
    Context(String),
    ToolResponse { id: String, name: String, payload: Value },
    ActivityStart,
    ActivityEnd,
}

#[derive(Clone)]
pub struct OllamaTx {
    cmd_tx: mpsc::UnboundedSender<OllamaCmd>,
}

impl OllamaTx {
    pub async fn send_audio(&self, pcm_16k_s16: &[u8]) -> Result<()> {
        self.cmd_tx
            .send(OllamaCmd::Audio(pcm_16k_s16.to_vec()))
            .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
    }

    pub async fn send_frame(&self, jpeg: &[u8]) -> Result<()> {
        self.cmd_tx
            .send(OllamaCmd::Frame(jpeg.to_vec()))
            .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
    }

    pub async fn send_tool_response(&self, id: &str, name: &str, payload: Value) -> Result<()> {
        self.cmd_tx
            .send(OllamaCmd::ToolResponse {
                id: id.to_string(),
                name: name.to_string(),
                payload,
            })
            .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
    }

    pub async fn send_context(&self, text: &str) -> Result<()> {
        self.cmd_tx
            .send(OllamaCmd::Context(text.to_string()))
            .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
    }
}

struct SessionState {
    history: Vec<Value>,
    latest_frame: Option<Vec<u8>>,
    pending_call_ids: HashSet<String>,
    next_call_id: u64,
}

#[derive(Clone)]
struct SessionWorker {
    base_url: String,
    model: String,
    think_false: bool,
    system_prompt: String,
    tools_json: Vec<Value>,
    speech: OllamaSpeechHooks,
    state: Arc<Mutex<SessionState>>,
    turn_gen: Arc<AtomicU64>,
    in_flight: Arc<AtomicBool>,
    turn_lock: Arc<Mutex<()>>,
    ev_tx: mpsc::UnboundedSender<LiveEvent>,
}

fn trim_history(history: &mut Vec<Value>) {
    while history.len() > MAX_HISTORY_MESSAGES {
        history.remove(0);
    }
    // Drop orphaned leading tool replies whose parent assistant tool_calls message was trimmed.
    while history
        .first()
        .and_then(|m| m.get("role"))
        .and_then(Value::as_str)
        == Some("tool")
    {
        history.remove(0);
    }
    // Strip stale embedded images from older turns so vision tokens stay bounded.
    let len = history.len();
    for (i, msg) in history.iter_mut().enumerate() {
        if i + 2 < len
            && let Some(obj) = msg.as_object_mut()
        {
            obj.remove("images");
        }
    }
}

impl SessionWorker {
    fn build_request_body(&self, history: &[Value]) -> Value {
        let mut messages = Vec::with_capacity(history.len() + 1);
        if !self.system_prompt.trim().is_empty() {
            messages.push(json!({ "role": "system", "content": self.system_prompt }));
        }
        messages.extend(history.iter().cloned());
        let mut body = json!({
            "model": self.model,
            "stream": false,
            "messages": messages,
            "options": {
                "temperature": 0.2,
                "num_ctx": OLLAMA_NUM_CTX,
                "num_predict": MAX_PREDICT_TOKENS,
            },
        });
        if self.think_false {
            body["think"] = json!(false);
        }
        if !self.tools_json.is_empty() {
            body["tools"] = Value::Array(self.tools_json.clone());
        }
        body
    }

    async fn push_user_turn(&self, text: &str, attach_frame: bool) {
        let mut st = self.state.lock().await;
        // New user turn invalidates any pending tool responses from earlier turns.
        st.pending_call_ids.clear();
        let mut msg = json!({ "role": "user", "content": text });
        if attach_frame
            && let Some(jpeg) = &st.latest_frame
            && !jpeg.is_empty()
        {
            msg["images"] = json!([encode_base64(jpeg)]);
        }
        st.history.push(msg);
        trim_history(&mut st.history);
    }

    async fn interrupt_if_busy(&self) {
        if self.in_flight.load(Ordering::Acquire) {
            self.turn_gen.fetch_add(1, Ordering::AcqRel);
            self.state.lock().await.pending_call_ids.clear();
            let _ = self.ev_tx.send(LiveEvent::Interrupted);
        }
    }

    async fn run_chat_turn(&self, my_gen: u64) {
        struct InFlightGuard(Arc<AtomicBool>);
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _guard = self.turn_lock.lock().await;
        if self.turn_gen.load(Ordering::Acquire) != my_gen {
            return;
        }
        self.in_flight.store(true, Ordering::Release);
        let _in_flight = InFlightGuard(self.in_flight.clone());
        let url = self.base_url.clone();
        let body = {
            let st = self.state.lock().await;
            self.build_request_body(&st.history)
        };
        let has_tools = !self.tools_json.is_empty();
        let mut resp = tokio::task::spawn_blocking({
            let url = url.clone();
            let body = body.clone();
            move || post_json(&url, "/api/chat", &body, HTTP_TIMEOUT)
        })
        .await;
        let mut used_json_fallback = false;
        if has_tools
            && let Ok(Err(ref e)) = resp
            && is_qwen_tool_parse_error(&e.to_string())
        {
            tracing::warn!(error = %e, "retrying Ollama qwen3-vl turn in JSON mode");
            let mut retry_body = body;
            if let Some(obj) = retry_body.as_object_mut() {
                obj.remove("tools");
                obj.insert("format".into(), json!("json"));
            }
            let tool_names: Vec<&str> = self
                .tools_json
                .iter()
                .filter_map(|t| t.pointer("/function/name").and_then(Value::as_str))
                .collect();
            if let Some(msgs) = retry_body.get_mut("messages").and_then(Value::as_array_mut) {
                msgs.push(json!({
                    "role": "system",
                    "content": format!(
                        "Reply ONLY with valid JSON. To call a tool from [{}], return {{\"tool\":\"<name>\",\"arguments\":{{...}}}}. Otherwise return {{\"text\":\"<short reply>\"}}.",
                        tool_names.join(", ")
                    )
                }));
            }
            resp = tokio::task::spawn_blocking(move || post_json(&url, "/api/chat", &retry_body, HTTP_TIMEOUT)).await;
            used_json_fallback = true;
        }
        if self.turn_gen.load(Ordering::Acquire) != my_gen {
            return;
        }
        let resp = match resp {
            Ok(Ok(v)) => v,
            Ok(Err(e)) => {
                let _ = self.ev_tx.send(LiveEvent::Error(e.to_string()));
                let _ = self.ev_tx.send(LiveEvent::TurnComplete);
                return;
            }
            Err(e) => {
                let _ = self.ev_tx.send(LiveEvent::Error(format!("Ollama task failed: {e}")));
                let _ = self.ev_tx.send(LiveEvent::TurnComplete);
                return;
            }
        };
        let prompt_tokens = resp.get("prompt_eval_count").and_then(Value::as_u64).unwrap_or(0);
        let eval_tokens = resp.get("eval_count").and_then(Value::as_u64).unwrap_or(0);
        let total_ms = resp.get("total_duration").and_then(Value::as_u64).unwrap_or(0) / 1_000_000;
        tracing::info!(prompt_tokens, eval_tokens, total_ms, used_json_fallback, "ollama chat turn");
        let reply = {
            let mut st = self.state.lock().await;
            if used_json_fallback {
                let Some(parsed) = parse_json_mode_reply(&resp, &mut st.next_call_id) else {
                    drop(st);
                    let _ = self.ev_tx.send(LiveEvent::Error(
                        "Ollama JSON-mode fallback returned unparseable reply".into(),
                    ));
                    let _ = self.ev_tx.send(LiveEvent::TurnComplete);
                    return;
                };
                parsed
            } else {
                parse_ollama_chat_reply(&resp, &mut st.next_call_id)
            }
        };
        {
            let mut st = self.state.lock().await;
            let mut assistant_msg = json!({ "role": "assistant", "content": reply.content });
            if !reply.tool_calls.is_empty() {
                assistant_msg["tool_calls"] = reply.raw_tool_calls.clone();
                for tc in &reply.tool_calls {
                    st.pending_call_ids.insert(tc.id.clone());
                }
            }
            st.history.push(assistant_msg);
            trim_history(&mut st.history);
        }

        if !reply.content.is_empty() {
            let _ = self.ev_tx.send(LiveEvent::Transcript {
                text: reply.content.clone(),
                is_user: false,
                finished: true,
            });
            if let Some(tts) = self.speech.tts.clone() {
                let gen_ref = self.turn_gen.clone();
                let ev_tx = self.ev_tx.clone();
                let synth = |chunk: String| {
                    let tts_fn = tts.clone();
                    tokio::task::spawn_blocking(move || tts_fn(&chunk))
                };
                // Synthesize one sentence ahead; emit strictly in order.
                let mut chunks = split_tts_sentences(&reply.content, 6).into_iter();
                let mut next = chunks.next().map(&synth);
                while let Some(job) = next.take() {
                    if gen_ref.load(Ordering::Acquire) != my_gen {
                        break;
                    }
                    next = chunks.next().map(&synth);
                    if let Ok(Ok(pcm24k)) = job.await
                        && !pcm24k.is_empty()
                        && gen_ref.load(Ordering::Acquire) == my_gen
                    {
                        let _ = ev_tx.send(LiveEvent::AudioOut(pcm24k));
                    }
                }
            }
        }

        if !reply.tool_calls.is_empty() {
            for tc in reply.tool_calls {
                let _ = self.ev_tx.send(LiveEvent::ToolCall { id: tc.id, name: tc.name, args: tc.args });
            }
        } else {
            let _ = self.ev_tx.send(LiveEvent::TurnComplete);
        }
    }

    async fn handle_utterance(&self, pcm16k: Vec<u8>, my_gen: u64) {
        let Some(stt) = self.speech.stt.clone() else {
            let _ = self.ev_tx.send(LiveEvent::Error(
                "Ollama model has no audio transcription hook configured".into(),
            ));
            return;
        };
        match tokio::task::spawn_blocking(move || stt(&pcm16k)).await {
            Ok(Ok(text)) => {
                if self.turn_gen.load(Ordering::Acquire) != my_gen {
                    return;
                }
                let clean = text.trim();
                if clean.is_empty() {
                    return;
                }
                let _ = self.ev_tx.send(LiveEvent::Transcript {
                    text: clean.to_string(),
                    is_user: true,
                    finished: true,
                });
                if let Some(skip) = &self.speech.should_skip_llm
                    && skip(clean)
                {
                    let _ = self.ev_tx.send(LiveEvent::TurnComplete);
                    return;
                }
                self.push_user_turn(clean, true).await;
                self.run_chat_turn(my_gen).await;
            }
            Ok(Err(e)) => {
                let _ = self.ev_tx.send(LiveEvent::Error(format!("STT failed: {e}")));
            }
            Err(e) => {
                let _ = self.ev_tx.send(LiveEvent::Error(format!("STT task failed: {e}")));
            }
        }
    }
}

pub struct OllamaLiveSession {
    cmd_tx: mpsc::UnboundedSender<OllamaCmd>,
    ev_rx: mpsc::UnboundedReceiver<LiveEvent>,
}

impl OllamaLiveSession {
    pub async fn connect(cfg: LiveSessionConfig, speech: OllamaSpeechHooks) -> Result<Self> {
        let base_url = resolve_ollama_url(&cfg.base_url);
        let model = normalize_ollama_model(&cfg.model);
        let probe_url = base_url.clone();
        let probe_model = model.clone();
        tokio::task::spawn_blocking(move || probe_ollama_model(&probe_url, &probe_model))
            .await
            .map_err(|e| VayuError::Runtime(format!("Ollama probe task failed: {e}")))??;

        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let _ = ev_tx.send(LiveEvent::SetupComplete);

        let think_false = matches!(cfg.thinking_level.trim().to_ascii_lowercase().as_str(), "minimal" | "low" | "");
        let tools_json = build_ollama_tools(&cfg.tools);
        let worker = SessionWorker {
            base_url,
            model,
            think_false,
            system_prompt: cfg.system_instruction,
            tools_json,
            speech,
            state: Arc::new(Mutex::new(SessionState {
                history: Vec::new(),
                latest_frame: None,
                pending_call_ids: HashSet::new(),
                next_call_id: 1,
            })),
            turn_gen: Arc::new(AtomicU64::new(0)),
            in_flight: Arc::new(AtomicBool::new(false)),
            turn_lock: Arc::new(Mutex::new(())),
            ev_tx,
        };

        tokio::spawn(async move {
            let mut vad = SimpleEnergyVad::default();
            while let Some(cmd) = cmd_rx.recv().await {
                match cmd {
                    OllamaCmd::Audio(pcm) => match vad.push(&pcm, now_ms()) {
                        VadTransition::None => {}
                        VadTransition::Started => {
                            worker.interrupt_if_busy().await;
                            let _ = worker.ev_tx.send(LiveEvent::ActivityStart);
                        }
                        VadTransition::Ended(utterance) => {
                            let _ = worker.ev_tx.send(LiveEvent::ActivityEnd);
                            let my_gen = worker.turn_gen.fetch_add(1, Ordering::AcqRel) + 1;
                            let w = worker.clone();
                            tokio::spawn(async move { w.handle_utterance(utterance, my_gen).await });
                        }
                    },
                    OllamaCmd::Frame(jpeg) => {
                        if !jpeg.is_empty() && jpeg.len() <= MAX_FRAME_BYTES {
                            worker.state.lock().await.latest_frame = Some(jpeg);
                        }
                    }
                    OllamaCmd::Context(text) => {
                        let clean = text.trim().to_string();
                        if !clean.is_empty() {
                            let my_gen = worker.turn_gen.fetch_add(1, Ordering::AcqRel) + 1;
                            let w = worker.clone();
                            tokio::spawn(async move {
                                w.push_user_turn(&clean, true).await;
                                w.run_chat_turn(my_gen).await;
                            });
                        }
                    }
                    OllamaCmd::ToolResponse { id, name, payload } => {
                        let ready = {
                            let mut st = worker.state.lock().await;
                            if !st.pending_call_ids.remove(&id) {
                                false
                            } else {
                                st.history.push(json!({
                                    "role": "tool",
                                    "tool_name": name,
                                    "content": payload.to_string(),
                                }));
                                trim_history(&mut st.history);
                                st.pending_call_ids.is_empty()
                            }
                        };
                        if ready {
                            let my_gen = worker.turn_gen.fetch_add(1, Ordering::AcqRel) + 1;
                            let w = worker.clone();
                            tokio::spawn(async move { w.run_chat_turn(my_gen).await });
                        }
                    }
                    OllamaCmd::ActivityStart => {
                        worker.interrupt_if_busy().await;
                        let _ = worker.ev_tx.send(LiveEvent::ActivityStart);
                    }
                    OllamaCmd::ActivityEnd => {
                        let _ = worker.ev_tx.send(LiveEvent::ActivityEnd);
                        if let Some(utterance) = vad.flush(now_ms()) {
                            let my_gen = worker.turn_gen.fetch_add(1, Ordering::AcqRel) + 1;
                            let w = worker.clone();
                            tokio::spawn(async move { w.handle_utterance(utterance, my_gen).await });
                        }
                    }
                }
            }
            worker.turn_gen.fetch_add(1, Ordering::AcqRel);
            let _ = worker.ev_tx.send(LiveEvent::Closed { reason: "session dropped".into() });
        });

        Ok(Self { cmd_tx, ev_rx })
    }

    pub fn tx_session(&self) -> OllamaTx {
        OllamaTx { cmd_tx: self.cmd_tx.clone() }
    }
}

impl RealtimeSession for OllamaLiveSession {
    fn send_audio<'a>(&'a self, pcm_16k_s16: &'a [u8]) -> LiveFut<'a, Result<()>> {
        let data = pcm_16k_s16.to_vec();
        Box::pin(async move {
            self.cmd_tx
                .send(OllamaCmd::Audio(data))
                .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
        })
    }

    fn send_frame<'a>(&'a self, jpeg: &'a [u8]) -> LiveFut<'a, Result<()>> {
        let data = jpeg.to_vec();
        Box::pin(async move {
            self.cmd_tx
                .send(OllamaCmd::Frame(data))
                .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
        })
    }

    fn send_tool_response<'a>(
        &'a self,
        call_id: &'a str,
        name: &'a str,
        payload: Value,
    ) -> LiveFut<'a, Result<()>> {
        let id = call_id.to_string();
        let name = name.to_string();
        Box::pin(async move {
            self.cmd_tx
                .send(OllamaCmd::ToolResponse { id, name, payload })
                .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
        })
    }

    fn send_context<'a>(&'a self, text: &'a str) -> LiveFut<'a, Result<()>> {
        let body = text.to_string();
        Box::pin(async move {
            self.cmd_tx
                .send(OllamaCmd::Context(body))
                .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
        })
    }

    fn send_activity_start(&self) -> LiveFut<'_, Result<()>> {
        Box::pin(async move {
            self.cmd_tx
                .send(OllamaCmd::ActivityStart)
                .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
        })
    }

    fn send_activity_end(&self) -> LiveFut<'_, Result<()>> {
        Box::pin(async move {
            self.cmd_tx
                .send(OllamaCmd::ActivityEnd)
                .map_err(|_| VayuError::Runtime("Ollama live session closed".into()))
        })
    }

    fn recv_event(&mut self) -> LiveFut<'_, Option<LiveEvent>> {
        Box::pin(async move { self.ev_rx.recv().await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn splits_tts_sentences_speculatively_at_min_words() {
        assert!(split_tts_sentences("   ", 6).is_empty());
        assert_eq!(split_tts_sentences("Short reply.", 6), vec!["Short reply."]);
        let two = split_tts_sentences(
            "I opened the Chrome browser window now. Next I am going to check the active tab.",
            6,
        );
        assert_eq!(
            two,
            vec![
                "I opened the Chrome browser window now.",
                "Next I am going to check the active tab.",
            ]
        );
        // Tiny trailing fragment merges into the previous chunk rather than spawning a stub TTS call.
        assert_eq!(
            split_tts_sentences("Dr. Smith checked your open Chrome window right now. Done.", 6),
            vec!["Dr. Smith checked your open Chrome window right now. Done."],
        );
        // Decimals and filenames must not split mid-token.
        assert_eq!(
            split_tts_sentences("Set the timeout to roughly 1.5 seconds please now.", 6),
            vec!["Set the timeout to roughly 1.5 seconds please now."],
        );
    }

    #[test]
    fn normalizes_urls_models_and_gemini_tool_schemas() {
        assert_eq!(normalize_ollama_model(""), DEFAULT_OLLAMA_LIVE_MODEL);
        assert_eq!(normalize_ollama_model("gemini-4-live"), DEFAULT_OLLAMA_LIVE_MODEL);
        assert_eq!(normalize_ollama_model("models/qwen3-vl:4b-instruct"), "qwen3-vl:4b-instruct");
        assert_eq!(resolve_ollama_url("http://127.0.0.1:11434/"), "http://127.0.0.1:11434");
        assert_eq!(resolve_ollama_url("localhost:11500"), "http://localhost:11500");
        assert_eq!(parse_http_url("http://[::1]:11434").unwrap(), ("::1".into(), 11434, String::new()));
        assert!(parse_http_url("https://example.com:11434").is_err());
        assert!(parse_http_url("http://127.0.0.1:bad").is_err());

        let mut hist: Vec<Value> = (0..10)
            .map(|i| json!({ "role": if i == 2 { "tool" } else { "user" }, "content": format!("m{i}") }))
            .collect();
        trim_history(&mut hist);
        assert_ne!(hist[0]["role"], "tool");

        let schema = json!({
            "type": "OBJECT",
            "properties": {
                "x": { "type": "NUMBER" },
                "tags": { "type": "ARRAY", "items": { "type": "STRING" } }
            },
            "required": ["x"]
        });
        let norm = normalize_tool_schema(&schema);
        assert_eq!(norm["type"], "object");
        assert_eq!(norm["properties"]["x"]["type"], "number");
        assert_eq!(norm["properties"]["tags"]["type"], "array");
        assert_eq!(norm["properties"]["tags"]["items"]["type"], "string");
    }

    #[test]
    fn encodes_base64_and_parses_chunked_http() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");

        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
        let (status, body) = parse_http_response(raw).unwrap();
        assert_eq!(status, 200);
        assert_eq!(body, b"hello world");

        assert!(decode_chunked(b"ffffffffffffffff\r\nx").is_err());
    }

    #[test]
    fn vad_detects_speech_onset_and_hangover_end_with_noisy_floor() {
        let mut vad = SimpleEnergyVad::default();
        let make_tone = |amp: f32| -> Vec<u8> {
            let mut out = Vec::with_capacity(640);
            for i in 0..320 {
                let s = ((i as f32 * 0.25).sin() * amp) as i16;
                out.extend_from_slice(&s.to_le_bytes());
            }
            out
        };
        // Simulate ~0.026 RMS laptop mic ambient noise (previously stuck above 0.025).
        let noise = make_tone(1200.0);
        let speech = make_tone(8000.0);
        for t in [0, 40, 80, 120, 160] {
            assert_eq!(vad.push(&noise, t), VadTransition::None);
        }
        assert_eq!(vad.push(&speech, 200), VadTransition::Started);
        assert_eq!(vad.push(&speech, 400), VadTransition::None);
        assert_eq!(vad.push(&noise, 800), VadTransition::None);
        match vad.push(&noise, 1200) {
            VadTransition::Ended(pcm) => assert!(!pcm.is_empty()),
            other => panic!("expected Ended, got {other:?}"),
        }
    }

    #[test]
    fn parses_tool_calls_with_string_or_object_args() {
        let resp = json!({
            "message": {
                "role": "assistant",
                "content": "",
                "tool_calls": [
                    { "id": "c1", "function": { "name": "point_at", "arguments": { "x": 100, "y": 200 } } },
                    { "function": { "name": "open_app", "arguments": "{\"target\":\"firefox\"}" } }
                ]
            }
        });
        let mut seq = 1;
        let parsed = parse_ollama_chat_reply(&resp, &mut seq);
        assert_eq!(parsed.tool_calls.len(), 2);
        assert_eq!(parsed.tool_calls[0].id, "c1");
        assert_eq!(parsed.tool_calls[0].args["x"], 100);
        assert_eq!(parsed.tool_calls[1].id, "ollama_call_1");
        assert_eq!(parsed.tool_calls[1].args["target"], "firefox");
    }

    #[test]
    fn detects_qwen_parse_error_and_parses_json_mode_fallback() {
        assert!(is_qwen_tool_parse_error(
            "Ollama /api/chat HTTP 500: {\"error\":\"invalid character '3' looking for beginning of object key string\"}"
        ));
        assert!(!is_qwen_tool_parse_error("Ollama /api/chat HTTP 404: model not found"));

        let mut seq = 1;
        let tc = parse_json_mode_reply(
            &json!({ "message": { "content": "{\"tool\":\"point_at\",\"arguments\":{\"x\":112,\"y\":305}}" } }),
            &mut seq,
        )
        .unwrap();
        assert_eq!(tc.tool_calls.len(), 1);
        assert_eq!(tc.tool_calls[0].name, "point_at");
        assert_eq!(tc.tool_calls[0].args["y"], 305);

        let txt = parse_json_mode_reply(
            &json!({ "message": { "content": "{\"text\":\"Done.\"}" } }),
            &mut seq,
        )
        .unwrap();
        assert!(txt.tool_calls.is_empty());
        assert_eq!(txt.content, "Done.");
    }

    #[tokio::test]
    async fn mock_ollama_roundtrip_handles_tool_call_and_audio_hooks() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut chat_calls = 0usize;
            for _ in 0..3 {
                let Ok((mut sock, _)) = listener.accept() else { break };
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let n = sock.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(sep) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..sep]);
                        let cl = head
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse::<usize>().ok())?
                            })
                            .unwrap_or(0);
                        if buf.len() >= sep + 4 + cl {
                            break;
                        }
                    }
                }
                let req = String::from_utf8_lossy(&buf);
                let resp_body = if req.starts_with("POST /api/show ") {
                    json!({ "capabilities": ["completion", "vision", "tools"] })
                } else {
                    chat_calls += 1;
                    if chat_calls == 1 {
                        json!({
                            "message": {
                                "role": "assistant",
                                "content": "",
                                "tool_calls": [{
                                    "id": "t1",
                                    "function": { "name": "point_at", "arguments": { "x": 500, "y": 500, "label": "ok" } }
                                }]
                            }
                        })
                    } else {
                        json!({ "message": { "role": "assistant", "content": "Pointed at ok." } })
                    }
                };
                let body = resp_body.to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes());
            }
        });

        let hooks = OllamaSpeechHooks {
            stt: Some(Arc::new(|_| Ok("point at ok".into()))),
            tts: Some(Arc::new(|_| Ok(vec![0u8; 480]))),
            should_skip_llm: None,
        };
        let mut s = OllamaLiveSession::connect(
            LiveSessionConfig {
                api_key: String::new(),
                base_url: format!("http://{addr}"),
                model: "qwen3-vl:4b-instruct".into(),
                thinking_level: "minimal".into(),
                system_instruction: "Short replies.".into(),
                tools: vec![LiveToolSpec {
                    name: "point_at".into(),
                    description: "Point".into(),
                    parameters: json!({ "type": "OBJECT", "properties": { "x": { "type": "NUMBER" }, "y": { "type": "NUMBER" } } }),
                }],
            },
            hooks,
        )
        .await
        .unwrap();

        assert!(matches!(s.recv_event().await, Some(LiveEvent::SetupComplete)));
        s.send_frame(&[0xFF, 0xD8, 0xFF, 0xD9]).await.unwrap();
        s.send_context("point at ok").await.unwrap();

        let mut saw_tool = false;
        let mut saw_audio = false;
        let mut saw_text = false;
        while let Some(ev) = tokio::time::timeout(Duration::from_secs(5), s.recv_event()).await.unwrap() {
            match ev {
                LiveEvent::ToolCall { id, name, args } => {
                    assert_eq!(name, "point_at");
                    assert_eq!(args["x"], 500);
                    saw_tool = true;
                    s.send_tool_response(&id, &name, json!({ "ok": true })).await.unwrap();
                }
                LiveEvent::Transcript { text, is_user: false, .. } => {
                    assert_eq!(text, "Pointed at ok.");
                    saw_text = true;
                }
                LiveEvent::AudioOut(pcm) => {
                    assert_eq!(pcm.len(), 480);
                    saw_audio = true;
                }
                LiveEvent::TurnComplete => break,
                _ => {}
            }
        }
        assert!(saw_tool && saw_text && saw_audio);
        drop(s);
        let _ = server.join();
    }

    #[tokio::test]
    #[ignore = "live Ollama check requiring local qwen3-vl:4b-instruct"]
    async fn live_handshake_qwen3_vl_4b_instruct() {
        let t0 = std::time::Instant::now();
        let mut s = OllamaLiveSession::connect(
            LiveSessionConfig {
                api_key: String::new(),
                base_url: DEFAULT_OLLAMA_URL.into(),
                model: DEFAULT_OLLAMA_LIVE_MODEL.into(),
                thinking_level: "minimal".into(),
                system_instruction: "Reply in one short sentence. Call the requested tool immediately.".into(),
                tools: vec![LiveToolSpec {
                    name: "point_at".into(),
                    description: "Point at normalized [0..1000] screen coords".into(),
                    parameters: json!({
                        "type": "OBJECT",
                        "properties": {
                            "x": { "type": "NUMBER" },
                            "y": { "type": "NUMBER" },
                            "label": { "type": "STRING" }
                        },
                        "required": ["x", "y"]
                    }),
                }],
            },
            OllamaSpeechHooks::default(),
        )
        .await
        .expect("Ollama connect should succeed");
        let connect_ms = t0.elapsed().as_millis();
        assert!(matches!(s.recv_event().await, Some(LiveEvent::SetupComplete)));

        let t1 = std::time::Instant::now();
        s.send_context("Call the point_at tool with x=500, y=500, label='ok'. Do not ask questions.")
            .await
            .expect("send_context should succeed");

        let mut saw_tool = false;
        let mut first_tool_ms = None;
        let mut final_text = String::new();
        let mut saw_error = None;
        while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(45), s.recv_event()).await {
            match ev {
                LiveEvent::ToolCall { id, name, args } => {
                    first_tool_ms.get_or_insert_with(|| t1.elapsed().as_millis());
                    println!("TOOL_CALL: {name} id={id} args={args}");
                    assert_eq!(name, "point_at");
                    saw_tool = true;
                    s.send_tool_response(&id, &name, json!({ "ok": true }))
                        .await
                        .expect("send_tool_response should succeed");
                }
                LiveEvent::Transcript { text, is_user: false, .. } => {
                    println!("REPLY: {text}");
                    final_text = text;
                }
                LiveEvent::Error(e) => {
                    saw_error = Some(e);
                    break;
                }
                LiveEvent::TurnComplete => break,
                _ => {}
            }
        }
        let total_ms = t1.elapsed().as_millis();
        println!("METRICS: connect_ms={connect_ms} first_tool_ms={first_tool_ms:?} total_ms={total_ms} final_text={final_text:?}");
        assert!(saw_error.is_none(), "ollama live error: {saw_error:?}");
        assert!(saw_tool, "expected point_at ToolCall from qwen3-vl:4b-instruct");
    }
}
