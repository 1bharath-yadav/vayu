//! Shared typed streaming event contract for warm agent backends (ACP, Codex app-server, fallback).

use std::sync::Arc;

use serde_json::{Value, json};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    Chunk(String),
    Thought(String),
    ToolCall {
        id: String,
        title: String,
        status: String,
    },
    Usage {
        total_tokens: u64,
        input_tokens: u64,
        output_tokens: u64,
    },
}

pub type EventSink = Arc<dyn Fn(AgentEvent) + Send + Sync>;

impl AgentEvent {
    pub fn to_wire_json(&self, req_id: &str) -> Value {
        match self {
            AgentEvent::Chunk(text) => json!({ "id": req_id, "event": "chunk", "text": text }),
            AgentEvent::Thought(text) => json!({ "id": req_id, "event": "thought", "text": text }),
            AgentEvent::ToolCall { id, title, status } => json!({
                "id": req_id,
                "event": "tool_call",
                "tool_id": id,
                "title": title,
                "status": status,
            }),
            AgentEvent::Usage { total_tokens, input_tokens, output_tokens } => json!({
                "id": req_id,
                "event": "usage",
                "total_tokens": total_tokens,
                "input_tokens": input_tokens,
                "output_tokens": output_tokens,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_agent_events_to_expected_wire_format() {
        let c = AgentEvent::Chunk("hi".into()).to_wire_json("r1");
        assert_eq!(c["event"], "chunk");
        assert_eq!(c["text"], "hi");

        let t = AgentEvent::ToolCall { id: "t1".into(), title: "Read file".into(), status: "running".into() }.to_wire_json("r1");
        assert_eq!(t["event"], "tool_call");
        assert_eq!(t["tool_id"], "t1");
        assert_eq!(t["status"], "running");

        let u = AgentEvent::Usage { total_tokens: 120, input_tokens: 100, output_tokens: 20 }.to_wire_json("r1");
        assert_eq!(u["event"], "usage");
        assert_eq!(u["total_tokens"], 120);
    }
}
