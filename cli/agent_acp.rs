//! Persistent warm stdio JSON-RPC 2.0 ACP v1 client (`omp acp`, `agy acp`, `opencode acp`).
//! Zero extra crate deps; mirrors `omarchy-automation/scripts/voice_backend_acp.py`.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vayu_core::{Result, VayuError};

use crate::agent_stream::{AgentEvent, EventSink};

pub struct WarmAcpSession {
    pub agent: String,
    child: Child,
    stdin: ChildStdin,
    stdout_rx: Receiver<Option<String>>,
    next_id: u64,
    session_id: String,
}

impl Drop for WarmAcpSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn parse_acp_update(obj: &Value) -> Option<AgentEvent> {
    if obj.get("method").and_then(Value::as_str) != Some("session/update") {
        return None;
    }
    let upd = obj.pointer("/params/update")?;
    match upd.get("sessionUpdate").and_then(Value::as_str)? {
        "agent_message_chunk" => {
            let txt = upd.pointer("/content/text").and_then(Value::as_str)?;
            (!txt.is_empty()).then(|| AgentEvent::Chunk(txt.to_string()))
        }
        "agent_thought_chunk" => {
            let txt = upd.pointer("/content/text").and_then(Value::as_str)?;
            (!txt.is_empty()).then(|| AgentEvent::Thought(txt.to_string()))
        }
        "tool_call" | "tool_call_update" => {
            let id = upd.get("toolCallId").and_then(Value::as_str).unwrap_or("tool").to_string();
            let title = upd.get("title")
                .or_else(|| upd.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or("tool")
                .to_string();
            let status = upd.get("status").and_then(Value::as_str).unwrap_or("running").to_string();
            Some(AgentEvent::ToolCall { id, title, status })
        }
        _ => None,
    }
}

impl WarmAcpSession {
    pub fn spawn_and_init(agent: &str, bin: &Path, cwd: &Path) -> Result<Self> {
        let mut child = Command::new(bin)
            .arg("acp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| VayuError::Runtime(format!("failed to spawn {agent} acp: {e}")))?;
        let stdin = child.stdin.take().ok_or_else(|| VayuError::Runtime("missing stdin".into()))?;
        let raw_out = child.stdout.take().ok_or_else(|| VayuError::Runtime("missing stdout".into()))?;
        let (tx, stdout_rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut br = BufReader::new(raw_out);
            let mut buf = String::new();
            loop {
                buf.clear();
                match br.read_line(&mut buf) {
                    Ok(0) | Err(_) => { let _ = tx.send(None); break; }
                    Ok(_) => { if tx.send(Some(buf.clone())).is_err() { break; } }
                }
            }
        });
        let mut sess = Self {
            agent: agent.to_string(),
            child,
            stdin,
            stdout_rx,
            next_id: 1,
            session_id: String::new(),
        };
        let init_res = sess.rpc_call(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": {},
                "clientInfo": { "name": "vayu", "version": env!("CARGO_PKG_VERSION") },
            }),
            Duration::from_secs(15),
        )?;
        if init_res.get("protocolVersion").is_none() {
            return Err(VayuError::Runtime(format!("{agent} acp initialize missing protocolVersion")));
        }
        let cwd_str = cwd.to_string_lossy().into_owned();
        let ns = sess.rpc_call(
            "session/new",
            json!({ "cwd": cwd_str, "mcpServers": [] }),
            Duration::from_secs(20),
        )?;
        let sid = ns
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| VayuError::Runtime(format!("{agent} acp session/new missing sessionId")))?;
        sess.session_id = sid.to_string();
        Ok(sess)
    }

    pub fn is_alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn send_json(&mut self, obj: &Value) -> Result<()> {
        let mut line = serde_json::to_string(obj)
            .map_err(|e| VayuError::Runtime(format!("json encode: {e}")))?;
        line.push('\n');
        self.stdin.write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| VayuError::Runtime(format!("{} acp write failed: {e}", self.agent)))
    }

    fn rpc_call(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let rid = self.next_id;
        self.next_id += 1;
        self.send_json(&json!({ "jsonrpc": "2.0", "id": rid, "method": method, "params": params }))?;
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let rem = deadline.saturating_duration_since(Instant::now()).min(Duration::from_millis(50));
            let line = match self.stdout_rx.recv_timeout(rem) {
                Ok(Some(l)) => l,
                Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                    return Err(VayuError::Runtime(format!("{} acp exited during {method}", self.agent)));
                }
                Err(RecvTimeoutError::Timeout) => continue,
            };
            let Ok(obj) = serde_json::from_str::<Value>(line.trim()) else { continue };
            if obj.get("id").and_then(Value::as_u64) == Some(rid) {
                if let Some(err) = obj.get("error") {
                    return Err(VayuError::Runtime(format!("{} acp {method} error: {err}", self.agent)));
                }
                return Ok(obj.get("result").cloned().unwrap_or(Value::Null));
            }
        }
        Err(VayuError::Runtime(format!("{} acp {method} timed out", self.agent)))
    }

    pub fn run_turn(
        &mut self,
        prompt: &str,
        timeout: Duration,
        cancel: Option<&AtomicBool>,
        on_event: Option<&EventSink>,
    ) -> Result<String> {
        let rid = self.next_id;
        self.next_id += 1;
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": rid,
            "method": "session/prompt",
            "params": {
                "sessionId": self.session_id,
                "prompt": [{ "type": "text", "text": prompt }],
            }
        }))?;
        let deadline = Instant::now() + timeout;
        let mut reply = String::new();
        loop {
            if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                let _ = self.send_json(&json!({
                    "jsonrpc": "2.0",
                    "method": "session/cancel",
                    "params": { "sessionId": self.session_id },
                }));
                return Err(VayuError::Runtime(format!("agent '{}' aborted by user", self.agent)));
            }
            if Instant::now() >= deadline {
                let _ = self.send_json(&json!({
                    "jsonrpc": "2.0",
                    "method": "session/cancel",
                    "params": { "sessionId": self.session_id },
                }));
                return Err(VayuError::Runtime(format!("agent '{}' timed out after {}s", self.agent, timeout.as_secs())));
            }
            let line = match self.stdout_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Some(l)) => l,
                Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                    return Err(VayuError::Runtime(format!("{} acp exited mid-turn", self.agent)));
                }
                Err(RecvTimeoutError::Timeout) => continue,
            };
            let Ok(obj) = serde_json::from_str::<Value>(line.trim()) else { continue };
            if let Some(ev) = parse_acp_update(&obj) {
                if let AgentEvent::Chunk(ref txt) = ev {
                    reply.push_str(txt);
                }
                if let Some(cb) = on_event {
                    cb(ev);
                }
                continue;
            }
            if obj.get("id").and_then(Value::as_u64) == Some(rid) {
                if let Some(err) = obj.get("error") {
                    return Err(VayuError::Runtime(format!("{} acp prompt error: {err}", self.agent)));
                }
                if let Some(total) = obj.pointer("/result/usage/totalTokens").and_then(Value::as_u64)
                    && let Some(cb) = on_event
                {
                    let inp = obj.pointer("/result/usage/inputTokens").and_then(Value::as_u64).unwrap_or(0);
                    let out = obj.pointer("/result/usage/outputTokens").and_then(Value::as_u64).unwrap_or(0);
                    cb(AgentEvent::Usage { total_tokens: total, input_tokens: inp, output_tokens: out });
                }
                return Ok(reply.trim().to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_acp_chunk_thought_and_tool_updates() {
        let msg = json!({
            "method": "session/update",
            "params": { "update": { "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "hello" } } }
        });
        assert_eq!(parse_acp_update(&msg), Some(AgentEvent::Chunk("hello".into())));

        let th = json!({
            "method": "session/update",
            "params": { "update": { "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "hmm" } } }
        });
        assert_eq!(parse_acp_update(&th), Some(AgentEvent::Thought("hmm".into())));

        let tc = json!({
            "method": "session/update",
            "params": { "update": { "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "rg foo", "status": "in_progress" } }
        });
        assert_eq!(
            parse_acp_update(&tc),
            Some(AgentEvent::ToolCall { id: "c1".into(), title: "rg foo".into(), status: "in_progress".into() })
        );
    }
}
