//! Realtime bidirectional WebSocket adapter trait (`RealtimeSession`) and Gemini Live client.
//! Isolated behind the `live-ws` feature flag on `vayu-cli` so offline/minimal builds carry zero TLS/WS deps.

pub mod gemini;
pub mod ollama;
pub mod openai;

use std::future::Future;
use std::pin::Pin;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use vayu_core::Result;

pub type LiveFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LiveToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone)]
pub struct LiveSessionConfig {
    pub api_key: String,
    pub base_url: String,
    pub model: String,
    pub thinking_level: String,
    pub system_instruction: String,
    pub tools: Vec<LiveToolSpec>,
}

#[derive(Debug, Clone)]
pub enum LiveEvent {
    SetupComplete,
    AudioOut(Vec<u8>),
    Transcript { text: String, is_user: bool, finished: bool },
    ToolCall { id: String, name: String, args: Value },
    ToolCallCancelled(Vec<String>),
    ActivityStart,
    ActivityEnd,
    Interrupted,
    TurnComplete,
    GoAway { time_left_ms: Option<u64> },
    Error(String),
    Closed { reason: String },
}

/// Normalize bare model IDs (e.g. `"gemini-4-live"`) to Gemini's `"models/..."` resource form.
pub fn normalize_model_name(model: &str) -> String {
    let trimmed = model.trim();
    if trimmed.is_empty() {
        "models/gemini-4-live".into()
    } else if trimmed.starts_with("models/") {
        trimmed.to_string()
    } else {
        format!("models/{trimmed}")
    }
}

/// Provider-agnostic bidirectional live voice/vision session (`gemini-4-live`, `gpt-realtime-2.1`, or local Ollama).
pub trait RealtimeSession: Send {
    fn send_audio<'a>(&'a self, pcm_16k_s16: &'a [u8]) -> LiveFut<'a, Result<()>>;
    fn send_frame<'a>(&'a self, jpeg: &'a [u8]) -> LiveFut<'a, Result<()>>;
    fn send_tool_response<'a>(
        &'a self,
        call_id: &'a str,
        name: &'a str,
        payload: Value,
    ) -> LiveFut<'a, Result<()>>;
    fn send_context<'a>(&'a self, text: &'a str) -> LiveFut<'a, Result<()>>;
    fn send_activity_start(&self) -> LiveFut<'_, Result<()>>;
    fn send_activity_end(&self) -> LiveFut<'_, Result<()>>;
    fn recv_event(&mut self) -> LiveFut<'_, Option<LiveEvent>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_model_names() {
        assert_eq!(normalize_model_name("gemini-4-live"), "models/gemini-4-live");
        assert_eq!(normalize_model_name("models/gemini-3.8-live"), "models/gemini-3.8-live");
        assert_eq!(normalize_model_name("  "), "models/gemini-4-live");
    }
}
