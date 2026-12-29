//! OpenAI GPT Realtime WebSocket adapter (`wss://api.openai.com/v1/realtime`, GA protocol).
//! Reuses `tokio-tungstenite` + `rustls`/`webpki-roots` already locked in `live/Cargo.lock`
//! (zero OpenSSL, zero new TLS crates).

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use vayu_core::{Result, VayuError};

use crate::ollama::{encode_base64, normalize_tool_schema};
use crate::{LiveEvent, LiveFut, LiveSessionConfig, LiveToolSpec, RealtimeSession};

pub const DEFAULT_OPENAI_REALTIME_URL: &str = "wss://api.openai.com/v1/realtime";
pub const DEFAULT_OPENAI_REALTIME_MODEL: &str = "gpt-realtime-2.1";
pub const DEFAULT_OPENAI_VOICE: &str = "marin";

/// Normalize model ID for OpenAI Realtime (strips `models/` prefix; defaults empty or Gemini/Ollama IDs).
pub fn normalize_openai_model(model: &str) -> String {
    let trimmed = model.trim().trim_start_matches("models/");
    if trimmed.is_empty()
        || trimmed.starts_with("gemini-")
        || trimmed.contains(':')
    {
        DEFAULT_OPENAI_REALTIME_MODEL.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Build the full Realtime WebSocket URL (`base_url?model=<model>`).
pub fn build_realtime_url(base_url: &str, model: &str) -> String {
    let raw = if base_url.trim().is_empty() {
        DEFAULT_OPENAI_REALTIME_URL
    } else {
        base_url.trim().trim_end_matches('/')
    };
    // `http::Uri` requires a path `/` before `?` when only `scheme://host[:port]` is given.
    let base = if let Some((_, rest)) = raw.split_once("://")
        && !rest.contains('/')
        && !rest.contains('?')
    {
        format!("{raw}/")
    } else {
        raw.to_string()
    };
    let sep = if base.contains('?') { '&' } else { '?' };
    format!("{base}{sep}model={model}")
}

/// Build GA `session.update` payload (no deprecated `OpenAI-Beta` header or flat audio formats).
pub fn build_session_update(cfg: &LiveSessionConfig) -> Value {
    let tools: Vec<Value> = cfg
        .tools
        .iter()
        .map(|t: &LiveToolSpec| {
            json!({
                "type": "function",
                "name": t.name,
                "description": t.description,
                "parameters": normalize_tool_schema(&t.parameters),
            })
        })
        .collect();
    let mut session = json!({
        "type": "realtime",
        "instructions": cfg.system_instruction,
        "audio": {
            "input": {
                "format": { "type": "audio/pcm", "rate": 24000 },
                "turn_detection": { "type": "server_vad" },
                "transcription": { "model": "gpt-4o-mini-transcribe" }
            },
            "output": {
                "format": { "type": "audio/pcm", "rate": 24000 },
                "voice": DEFAULT_OPENAI_VOICE
            }
        }
    });
    if !tools.is_empty() {
        session["tools"] = Value::Array(tools);
    }
    json!({ "type": "session.update", "session": session })
}

/// Upsample mono signed 16-bit LE PCM from 16 kHz (Vayu mic) to 24 kHz (OpenAI Realtime input).
pub fn upsample_16k_to_24k_pcm16(pcm16k: &[u8]) -> Vec<u8> {
    let count = pcm16k.len() / 2;
    if count == 0 {
        return Vec::new();
    }
    let sample = |i: usize| -> i32 {
        let j = i.min(count - 1) * 2;
        i32::from(i16::from_le_bytes([pcm16k[j], pcm16k[j + 1]]))
    };
    let out_samples = (count * 3) / 2;
    let mut out = Vec::with_capacity(out_samples * 2);
    for i in 0..out_samples {
        let pos = (i as f64) * (2.0 / 3.0);
        let idx = pos.floor() as usize;
        let frac = pos - idx as f64;
        let a = sample(idx) as f64;
        let b = sample(idx + 1) as f64;
        let v = (a + (b - a) * frac).round().clamp(-32768.0, 32767.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Standard RFC 4648 base64 decoder (zero external crate dependency).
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
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !bytes.len().is_multiple_of(4) {
        return Err(VayuError::Runtime("invalid base64 length".into()));
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let num_chunks = bytes.len() / 4;
    for (ci, chunk) in bytes.chunks_exact(4).enumerate() {
        let is_last = ci + 1 == num_chunks;
        let a = val(chunk[0]).ok_or_else(|| VayuError::Runtime("invalid base64 char".into()))?;
        let b = val(chunk[1]).ok_or_else(|| VayuError::Runtime("invalid base64 char".into()))?;
        out.push((a << 2) | (b >> 4));
        match (chunk[2], chunk[3]) {
            (b'=', b'=') if is_last => {}
            (c_b, b'=') if is_last && c_b != b'=' => {
                let c = val(c_b).ok_or_else(|| VayuError::Runtime("invalid base64 char".into()))?;
                out.push((b << 4) | (c >> 2));
            }
            (c_b, d_b) if c_b != b'=' && d_b != b'=' => {
                let c = val(c_b).ok_or_else(|| VayuError::Runtime("invalid base64 char".into()))?;
                let d = val(d_b).ok_or_else(|| VayuError::Runtime("invalid base64 char".into()))?;
                out.push((b << 4) | (c >> 2));
                out.push((c << 6) | d);
            }
            _ => return Err(VayuError::Runtime("invalid base64 padding".into())),
        }
    }
    Ok(out)
}

/// Map one OpenAI Realtime server event JSON object into Vayu `LiveEvent` items.
pub fn map_openai_event(msg: &Value, out: &mut VecDeque<LiveEvent>) {
    let ty = msg.get("type").and_then(Value::as_str).unwrap_or("");
    match ty {
        // Only emit SetupComplete once session.update is acknowledged by the server.
        "session.updated" => out.push_back(LiveEvent::SetupComplete),
        "response.output_audio.delta" | "response.audio.delta" => {
            if let Some(b64) = msg.get("delta").and_then(Value::as_str)
                && let Ok(pcm) = decode_base64(b64)
                && !pcm.is_empty()
            {
                out.push_back(LiveEvent::AudioOut(pcm));
            }
        }
        "response.output_audio_transcript.delta" | "response.audio_transcript.delta" => {
            if let Some(text) = msg.get("delta").and_then(Value::as_str)
                && !text.is_empty()
            {
                out.push_back(LiveEvent::Transcript {
                    text: text.to_string(),
                    is_user: false,
                    finished: false,
                });
            }
        }
        "conversation.item.input_audio_transcription.completed" => {
            if let Some(text) = msg.get("transcript").and_then(Value::as_str) {
                out.push_back(LiveEvent::Transcript {
                    text: text.to_string(),
                    is_user: true,
                    finished: true,
                });
            }
        }
        "input_audio_buffer.speech_started" => {
            out.push_back(LiveEvent::Interrupted);
            out.push_back(LiveEvent::ActivityStart);
        }
        "input_audio_buffer.speech_stopped" => out.push_back(LiveEvent::ActivityEnd),
        "response.function_call_arguments.done" => {
            let id = msg.get("call_id").and_then(Value::as_str).unwrap_or("").to_string();
            let name = msg.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let args = match msg.get("arguments") {
                Some(Value::String(s)) => serde_json::from_str::<Value>(s).unwrap_or_else(|_| json!({})),
                Some(v) => v.clone(),
                None => json!({}),
            };
            if !name.is_empty() {
                out.push_back(LiveEvent::ToolCall { id, name, args });
            }
        }
        "response.done" => out.push_back(LiveEvent::TurnComplete),
        "error" => {
            let err_msg = msg
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("unknown OpenAI Realtime error");
            out.push_back(LiveEvent::Error(err_msg.to_string()));
        }
        _ => {}
    }
}

#[derive(Clone)]
pub struct OpenAiTx {
    out_tx: mpsc::UnboundedSender<Value>,
    pending_calls: Arc<Mutex<HashSet<String>>>,
}

impl OpenAiTx {
    pub async fn send_audio(&self, pcm_16k_s16: &[u8]) -> Result<()> {
        if pcm_16k_s16.is_empty() {
            return Ok(());
        }
        let pcm24k = upsample_16k_to_24k_pcm16(pcm_16k_s16);
        let msg = json!({
            "type": "input_audio_buffer.append",
            "audio": encode_base64(&pcm24k),
        });
        self.out_tx
            .send(msg)
            .map_err(|_| VayuError::Runtime("OpenAI Realtime session closed".into()))
    }

    pub async fn send_frame(&self, jpeg: &[u8]) -> Result<()> {
        if jpeg.is_empty() {
            return Ok(());
        }
        let data_url = format!("data:image/jpeg;base64,{}", encode_base64(jpeg));
        let msg = json!({
            "type": "conversation.item.create",
            "item": {
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_image", "image_url": data_url }]
            }
        });
        self.out_tx
            .send(msg)
            .map_err(|_| VayuError::Runtime("OpenAI Realtime session closed".into()))
    }

    pub async fn send_tool_response(&self, call_id: &str, _name: &str, payload: Value) -> Result<()> {
        let item = json!({
            "type": "conversation.item.create",
            "item": {
                "type": "function_call_output",
                "call_id": call_id,
                "output": payload.to_string(),
            }
        });
        self.out_tx
            .send(item)
            .map_err(|_| VayuError::Runtime("OpenAI Realtime session closed".into()))?;
        let ready = {
            let mut set = self.pending_calls.lock().unwrap_or_else(|e| e.into_inner());
            // Only emit response.create for a call ID that was still pending (never after cancel_response).
            set.remove(call_id) && set.is_empty()
        };
        if ready {
            self.out_tx
                .send(json!({ "type": "response.create" }))
                .map_err(|_| VayuError::Runtime("OpenAI Realtime session closed".into()))?;
        }
        Ok(())
    }

    pub async fn send_context(&self, text: &str) -> Result<()> {
        let clean = text.trim();
        if clean.is_empty() {
            return Ok(());
        }
        let item = json!({
            "type": "conversation.item.create",
            "item": {
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_text", "text": clean }]
            }
        });
        self.out_tx
            .send(item)
            .map_err(|_| VayuError::Runtime("OpenAI Realtime session closed".into()))?;
        self.out_tx
            .send(json!({ "type": "response.create" }))
            .map_err(|_| VayuError::Runtime("OpenAI Realtime session closed".into()))
    }

    /// Immediately cancel any in-flight assistant response (barge-in) and clear pending tool IDs.
    pub async fn cancel_response(&self) -> Result<()> {
        self.pending_calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.out_tx
            .send(json!({ "type": "response.cancel" }))
            .map_err(|_| VayuError::Runtime("OpenAI Realtime session closed".into()))
    }
}

pub struct OpenAiRealtimeSession {
    out_tx: mpsc::UnboundedSender<Value>,
    ev_rx: mpsc::UnboundedReceiver<LiveEvent>,
    pending_calls: Arc<Mutex<HashSet<String>>>,
}

impl OpenAiRealtimeSession {
    pub async fn connect(cfg: LiveSessionConfig) -> Result<Self> {
        let model = normalize_openai_model(&cfg.model);
        let url = build_realtime_url(&cfg.base_url, &model);
        let mut req = url
            .as_str()
            .into_client_request()
            .map_err(|e| VayuError::InvalidArgs(format!("invalid OpenAI Realtime URL: {e}")))?;
        let scheme = req.uri().scheme_str().unwrap_or("");
        let is_local_ws = scheme == "ws"
            && matches!(req.uri().host(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if scheme == "ws" && !is_local_ws {
            return Err(VayuError::InvalidArgs(
                "non-local OpenAI Realtime URL must use wss://".into(),
            ));
        }
        if scheme != "wss" && !is_local_ws {
            return Err(VayuError::InvalidArgs(
                "OpenAI Realtime URL must use wss://".into(),
            ));
        }
        if cfg.api_key.trim().is_empty() && !is_local_ws {
            return Err(VayuError::InvalidArgs(
                "missing OPENAI_API_KEY for OpenAI Realtime live session".into(),
            ));
        }
        if !cfg.api_key.trim().is_empty() {
            let auth = HeaderValue::from_str(&format!("Bearer {}", cfg.api_key.trim()))
                .map_err(|_| VayuError::InvalidArgs("invalid OPENAI_API_KEY characters".into()))?;
            req.headers_mut().insert("Authorization", auth);
        }

        let (ws_stream, _) = tokio_tungstenite::connect_async(req)
            .await
            .map_err(|e| VayuError::Runtime(format!("OpenAI Realtime connect failed: {e}")))?;
        let (mut sink, mut stream) = ws_stream.split();

        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Value>();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel::<LiveEvent>();
        let pending_calls = Arc::new(Mutex::new(HashSet::new()));
        let pending_rx = pending_calls.clone();

        let setup = build_session_update(&cfg);
        sink.send(Message::Text(setup.to_string().into()))
            .await
            .map_err(|e| VayuError::Runtime(format!("OpenAI session.update send failed: {e}")))?;

        tokio::spawn(async move {
            while let Some(msg) = out_rx.recv().await {
                if sink.send(Message::Text(msg.to_string().into())).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });

        tokio::spawn(async move {
            let mut pending = VecDeque::new();
            while let Some(frame) = stream.next().await {
                match frame {
                    Ok(Message::Text(txt)) => {
                        if let Ok(val) = serde_json::from_str::<Value>(&txt) {
                            map_openai_event(&val, &mut pending);
                            while let Some(ev) = pending.pop_front() {
                                if let LiveEvent::ToolCall { ref id, .. } = ev
                                    && !id.is_empty()
                                {
                                    pending_rx.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone());
                                }
                                if ev_tx.send(ev).is_err() {
                                    return;
                                }
                            }
                        }
                    }
                    Ok(Message::Close(reason)) => {
                        let msg = reason
                            .map(|r| r.reason.to_string())
                            .unwrap_or_else(|| "closed".into());
                        let _ = ev_tx.send(LiveEvent::Closed { reason: msg });
                        return;
                    }
                    Err(e) => {
                        let _ = ev_tx.send(LiveEvent::Error(format!("OpenAI WS error: {e}")));
                        let _ = ev_tx.send(LiveEvent::Closed { reason: "error".into() });
                        return;
                    }
                    _ => {}
                }
            }
            let _ = ev_tx.send(LiveEvent::Closed { reason: "eof".into() });
        });

        Ok(Self { out_tx, ev_rx, pending_calls })
    }

    pub fn tx_session(&self) -> OpenAiTx {
        OpenAiTx {
            out_tx: self.out_tx.clone(),
            pending_calls: self.pending_calls.clone(),
        }
    }
}

impl RealtimeSession for OpenAiRealtimeSession {
    fn send_audio<'a>(&'a self, pcm_16k_s16: &'a [u8]) -> LiveFut<'a, Result<()>> {
        let tx = self.tx_session();
        Box::pin(async move { tx.send_audio(pcm_16k_s16).await })
    }

    fn send_frame<'a>(&'a self, jpeg: &'a [u8]) -> LiveFut<'a, Result<()>> {
        let tx = self.tx_session();
        Box::pin(async move { tx.send_frame(jpeg).await })
    }

    fn send_tool_response<'a>(
        &'a self,
        call_id: &'a str,
        name: &'a str,
        payload: Value,
    ) -> LiveFut<'a, Result<()>> {
        let tx = self.tx_session();
        Box::pin(async move { tx.send_tool_response(call_id, name, payload).await })
    }

    fn send_context<'a>(&'a self, text: &'a str) -> LiveFut<'a, Result<()>> {
        let tx = self.tx_session();
        Box::pin(async move { tx.send_context(text).await })
    }

    fn send_activity_start(&self) -> LiveFut<'_, Result<()>> {
        let tx = self.tx_session();
        Box::pin(async move { tx.cancel_response().await })
    }

    fn send_activity_end(&self) -> LiveFut<'_, Result<()>> {
        Box::pin(async move {
            self.out_tx
                .send(json!({ "type": "input_audio_buffer.commit" }))
                .map_err(|_| VayuError::Runtime("OpenAI Realtime session closed".into()))
        })
    }

    fn recv_event(&mut self) -> LiveFut<'_, Option<LiveEvent>> {
        Box::pin(async move { self.ev_rx.recv().await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn normalizes_openai_model_and_ga_session_update() {
        assert_eq!(normalize_openai_model(""), DEFAULT_OPENAI_REALTIME_MODEL);
        assert_eq!(normalize_openai_model("gemini-4-live"), DEFAULT_OPENAI_REALTIME_MODEL);
        assert_eq!(normalize_openai_model("qwen3-vl:4b-instruct"), DEFAULT_OPENAI_REALTIME_MODEL);
        assert_eq!(normalize_openai_model("gpt-realtime-2.1-mini"), "gpt-realtime-2.1-mini");
        assert_eq!(
            build_realtime_url("", "gpt-realtime-2.1"),
            "wss://api.openai.com/v1/realtime?model=gpt-realtime-2.1"
        );

        let setup = build_session_update(&LiveSessionConfig {
            api_key: "sk-test".into(),
            base_url: String::new(),
            model: "gpt-realtime-2.1".into(),
            thinking_level: "minimal".into(),
            system_instruction: "Be brief.".into(),
            tools: vec![LiveToolSpec {
                name: "point_at".into(),
                description: "Point".into(),
                parameters: json!({
                    "type": "OBJECT",
                    "properties": { "x": { "type": "NUMBER" }, "y": { "type": "NUMBER" } },
                    "required": ["x", "y"]
                }),
            }],
        });
        assert_eq!(setup["type"], "session.update");
        assert_eq!(setup["session"]["type"], "realtime");
        assert_eq!(setup["session"]["audio"]["input"]["format"]["rate"], 24000);
        assert_eq!(setup["session"]["tools"][0]["parameters"]["type"], "object");
    }

    #[test]
    fn upsamples_16k_to_24k_and_roundtrips_base64() {
        let pcm16k: Vec<u8> = (0..160)
            .flat_map(|i| (((i as f32 * 0.1).sin() * 12000.0) as i16).to_le_bytes())
            .collect();
        let pcm24k = upsample_16k_to_24k_pcm16(&pcm16k);
        assert_eq!(pcm24k.len(), 480); // 160 * 3/2 * 2 bytes
        let enc = encode_base64(&pcm24k);
        assert_eq!(decode_base64(&enc).unwrap(), pcm24k);
    }

    #[test]
    fn rejects_malformed_base64_and_non_local_ws() {
        assert!(decode_base64("AA=A").is_err());
        assert!(decode_base64("AA==AAAA").is_err());
        assert_eq!(decode_base64("AQ==").unwrap(), vec![1]);
        let rt = tokio::runtime::Runtime::new().unwrap();
        let err = rt
            .block_on(OpenAiRealtimeSession::connect(LiveSessionConfig {
                api_key: "sk-test".into(),
                base_url: "ws://127.0.0.1.evil.com/v1/realtime".into(),
                model: "gpt-realtime-2.1".into(),
                thinking_level: "minimal".into(),
                system_instruction: String::new(),
                tools: Vec::new(),
            }))
            .err()
            .expect("must reject non-local ws:// host bypass");
        assert!(err.to_string().contains("wss://"));
    }

    #[test]
    fn maps_ga_and_legacy_openai_events() {
        let mut out = VecDeque::new();
        map_openai_event(&json!({ "type": "session.created" }), &mut out);
        assert!(out.is_empty());
        map_openai_event(&json!({ "type": "session.updated" }), &mut out);
        map_openai_event(
            &json!({ "type": "response.output_audio.delta", "delta": encode_base64(&[1, 2, 3, 4]) }),
            &mut out,
        );
        map_openai_event(
            &json!({ "type": "response.audio.delta", "delta": encode_base64(&[5, 6]) }),
            &mut out,
        );
        map_openai_event(
            &json!({ "type": "response.function_call_arguments.done", "call_id": "c1", "name": "point_at", "arguments": "{\"x\":100,\"y\":200}" }),
            &mut out,
        );
        map_openai_event(&json!({ "type": "input_audio_buffer.speech_started" }), &mut out);
        map_openai_event(&json!({ "type": "response.done" }), &mut out);

        assert!(matches!(out.pop_front(), Some(LiveEvent::SetupComplete)));
        assert!(matches!(out.pop_front(), Some(LiveEvent::AudioOut(b)) if b == vec![1, 2, 3, 4]));
        assert!(matches!(out.pop_front(), Some(LiveEvent::AudioOut(b)) if b == vec![5, 6]));
        assert!(matches!(out.pop_front(), Some(LiveEvent::ToolCall { ref name, .. }) if name == "point_at"));
        assert!(matches!(out.pop_front(), Some(LiveEvent::Interrupted)));
        assert!(matches!(out.pop_front(), Some(LiveEvent::ActivityStart)));
        assert!(matches!(out.pop_front(), Some(LiveEvent::TurnComplete)));
    }

    #[tokio::test]
    async fn mock_openai_ws_roundtrip_handles_tool_call_and_audio() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (sock, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(sock).await.unwrap();
            ws.send(Message::Text(json!({ "type": "session.created" }).to_string().into()))
                .await
                .unwrap();
            let mut saw_setup = false;
            let mut saw_tool_out = false;
            while let Some(Ok(Message::Text(txt))) = ws.next().await {
                let val: Value = serde_json::from_str(&txt).unwrap();
                match val["type"].as_str() {
                    Some("session.update") => {
                        assert_eq!(val["session"]["type"], "realtime");
                        saw_setup = true;
                        ws.send(Message::Text(json!({ "type": "session.updated" }).to_string().into()))
                            .await
                            .unwrap();
                    }
                    Some("response.create") if !saw_tool_out => {
                        ws.send(Message::Text(
                            json!({
                                "type": "response.function_call_arguments.done",
                                "call_id": "call_1",
                                "name": "point_at",
                                "arguments": "{\"x\":500,\"y\":400}"
                            })
                            .to_string()
                            .into(),
                        ))
                        .await
                        .unwrap();
                    }
                    Some("conversation.item.create")
                        if val["item"]["type"] == "function_call_output" =>
                    {
                        saw_tool_out = true;
                    }
                    Some("response.create") if saw_tool_out => {
                        ws.send(Message::Text(
                            json!({
                                "type": "response.output_audio.delta",
                                "delta": encode_base64(&[0u8; 480])
                            })
                            .to_string()
                            .into(),
                        ))
                        .await
                        .unwrap();
                        ws.send(Message::Text(
                            json!({ "type": "response.output_audio_transcript.delta", "delta": "Pointed." })
                                .to_string()
                                .into(),
                        ))
                        .await
                        .unwrap();
                        ws.send(Message::Text(json!({ "type": "response.done" }).to_string().into()))
                            .await
                            .unwrap();
                        break;
                    }
                    _ => {}
                }
            }
            assert!(saw_setup && saw_tool_out);
        });

        let mut s = OpenAiRealtimeSession::connect(LiveSessionConfig {
            api_key: String::new(),
            base_url: format!("ws://{addr}"),
            model: "gpt-realtime-2.1".into(),
            thinking_level: "minimal".into(),
            system_instruction: "Brief.".into(),
            tools: vec![LiveToolSpec {
                name: "point_at".into(),
                description: "Point".into(),
                parameters: json!({ "type": "OBJECT", "properties": { "x": { "type": "NUMBER" }, "y": { "type": "NUMBER" } } }),
            }],
        })
        .await
        .unwrap();

        assert!(matches!(s.recv_event().await, Some(LiveEvent::SetupComplete)));
        s.send_context("Point at center").await.unwrap();
        let (mut saw_tool, mut saw_audio, mut saw_text) = (false, false, false);
        while let Some(ev) = tokio::time::timeout(std::time::Duration::from_secs(5), s.recv_event())
            .await
            .unwrap()
        {
            match ev {
                LiveEvent::ToolCall { id, name, args } => {
                    assert_eq!(name, "point_at");
                    assert_eq!(args["x"], 500);
                    saw_tool = true;
                    s.send_tool_response(&id, &name, json!({ "ok": true })).await.unwrap();
                }
                LiveEvent::AudioOut(b) => {
                    assert_eq!(b.len(), 480);
                    saw_audio = true;
                }
                LiveEvent::Transcript { text, is_user: false, .. } => {
                    assert_eq!(text, "Pointed.");
                    saw_text = true;
                }
                LiveEvent::TurnComplete => break,
                _ => {}
            }
        }
        assert!(saw_tool && saw_audio && saw_text);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn cancel_response_clears_pending_calls_and_blocks_late_response_create() {
        let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Value>();
        let (_ev_tx, ev_rx) = mpsc::unbounded_channel::<LiveEvent>();
        let pending_calls = Arc::new(Mutex::new(HashSet::from(["call_a".to_string()])));
        let s = OpenAiRealtimeSession { out_tx, ev_rx, pending_calls: pending_calls.clone() };
        let tx = s.tx_session();
        tx.cancel_response().await.unwrap();
        assert!(pending_calls.lock().unwrap().is_empty());
        assert_eq!(out_rx.recv().await.unwrap()["type"], "response.cancel");
        // Late tool completion for cancelled call must emit function_call_output, never response.create.
        tx.send_tool_response("call_a", "point_at", json!({ "ok": true })).await.unwrap();
        assert_eq!(out_rx.recv().await.unwrap()["type"], "conversation.item.create");
        assert!(out_rx.try_recv().is_err());
    }
}
