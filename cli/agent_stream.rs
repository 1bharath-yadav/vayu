//! Shared typed streaming event contract for warm agent backends (ACP, Codex app-server, fallback).

use std::io::Read;
use std::process::{Child, ChildStderr, Command};
use std::sync::Arc;

use serde_json::{Value, json};

/// Place spawned agent CLI in its own Unix process group so cancel/drop kills grandchildren too.
pub fn configure_process_group(cmd: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = cmd;
}

/// Kill the agent subprocess and (on Unix) its entire process group, then reap it.
pub fn kill_child_group(child: &mut Child) {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn kill(pid: i32, sig: i32) -> i32;
        }
        let pid = child.id() as i32;
        if pid > 0 {
            // SIGKILL = 9 on Linux/macOS/Android; negative pid targets the process group.
            unsafe {
                kill(-pid, 9);
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Drain stderr on a background thread so verbose CLI warnings never deadlock the pipe buffer.
pub fn drain_stderr_bg(stderr: Option<ChildStderr>) {
    if let Some(mut err) = stderr {
        std::thread::spawn(move || {
            let mut buf = [0u8; 4096];
            while let Ok(n) = err.read(&mut buf) {
                if n == 0 {
                    break;
                }
            }
        });
    }
}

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
    ConfirmRequest {
        req_id: String,
        summary: String,
        reason: String,
        confirm_id: Option<String>,
        tool: Option<String>,
        target: Option<String>,
        kind: Option<String>,
        options: Vec<String>,
    },
    ConfirmResolved {
        req_id: String,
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
            AgentEvent::ConfirmRequest { req_id: cid_req, summary, reason, confirm_id, tool, target, kind, options } => json!({
                "id": req_id,
                "event": "confirm_request",
                "req_id": cid_req,
                "summary": summary,
                "reason": reason,
                "confirm_id": confirm_id,
                "tool": tool,
                "target": target,
                "kind": kind,
                "options": options,
            }),
            AgentEvent::ConfirmResolved { req_id: cid_req } => json!({
                "id": req_id,
                "event": "confirm_resolved",
                "req_id": cid_req,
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
