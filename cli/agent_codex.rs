//! Persistent warm stdio JSON-RPC client for `codex app-server`.
//! Streams `item/agentMessage/delta`, tool items, and exact `thread/tokenUsage/updated`.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vayu_core::{Result, VayuError};

use crate::agent_stream::{AgentEvent, EventSink};

pub struct WarmCodexSession {
    child: Child,
    stdin: ChildStdin,
    stdout_rx: Receiver<Option<String>>,
    next_id: u64,
    thread_id: String,
    active_turn_id: Option<String>,
}

impl Drop for WarmCodexSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn parse_codex_event(obj: &Value) -> Option<AgentEvent> {
    let method = obj.get("method").and_then(Value::as_str)?;
    let params = obj.get("params")?;
    match method {
        "item/agentMessage/delta" => {
            let delta = params.get("delta").and_then(Value::as_str)?;
            (!delta.is_empty()).then(|| AgentEvent::Chunk(delta.to_string()))
        }
        "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
            let delta = params.get("delta").and_then(Value::as_str)?;
            (!delta.is_empty()).then(|| AgentEvent::Thought(delta.to_string()))
        }
        "item/started" | "item/completed" => {
            let item = params.get("item")?;
            let itype = item.get("type").and_then(Value::as_str)?;
            if matches!(itype, "userMessage" | "agentMessage" | "reasoning") {
                return None;
            }
            let id = item.get("id").and_then(Value::as_str).unwrap_or("tool").to_string();
            let title = item.get("command")
                .or_else(|| item.get("name"))
                .or_else(|| item.get("title"))
                .and_then(Value::as_str)
                .unwrap_or(itype)
                .to_string();
            let status = if method == "item/completed" { "completed" } else { "running" }.to_string();
            Some(AgentEvent::ToolCall { id, title, status })
        }
        "thread/tokenUsage/updated" => {
            let tot = params.pointer("/tokenUsage/total")?;
            let total_tokens = tot.get("totalTokens").and_then(Value::as_u64)?;
            let input_tokens = tot.get("inputTokens").and_then(Value::as_u64).unwrap_or(0);
            let output_tokens = tot.get("outputTokens").and_then(Value::as_u64)
                .unwrap_or_else(|| total_tokens.saturating_sub(input_tokens));
            Some(AgentEvent::Usage { total_tokens, input_tokens, output_tokens })
        }
        _ => None,
    }
}

impl WarmCodexSession {
    pub fn spawn_and_init(bin: &Path, cwd: &Path) -> Result<Self> {
        let mut child = Command::new(bin)
            .arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| VayuError::Runtime(format!("failed to spawn codex app-server: {e}")))?;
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
            child,
            stdin,
            stdout_rx,
            next_id: 1,
            thread_id: String::new(),
            active_turn_id: None,
        };
        sess.rpc_call(
            "initialize",
            json!({ "clientInfo": { "name": "vayu", "version": env!("CARGO_PKG_VERSION") } }),
            Duration::from_secs(12),
        )?;
        let _ = sess.send_json(&json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }));
        let cwd_str = cwd.to_string_lossy().into_owned();
        let tr = sess.rpc_call(
            "thread/start",
            json!({ "cwd": cwd_str, "ephemeral": true }),
            Duration::from_secs(15),
        )?;
        let tid = tr
            .pointer("/thread/id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| VayuError::Runtime("codex thread/start missing thread.id".into()))?;
        sess.thread_id = tid.to_string();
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
            .map_err(|e| VayuError::Runtime(format!("codex app-server write failed: {e}")))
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
                    return Err(VayuError::Runtime(format!("codex app-server exited during {method}")));
                }
                Err(RecvTimeoutError::Timeout) => continue,
            };
            let Ok(obj) = serde_json::from_str::<Value>(line.trim()) else { continue };
            if obj.get("id").and_then(Value::as_u64) == Some(rid) {
                if let Some(err) = obj.get("error") {
                    return Err(VayuError::Runtime(format!("codex {method} error: {err}")));
                }
                return Ok(obj.get("result").cloned().unwrap_or(Value::Null));
            }
        }
        Err(VayuError::Runtime(format!("codex {method} timed out")))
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
            "method": "turn/start",
            "params": {
                "threadId": self.thread_id,
                "input": [{ "type": "text", "text": prompt }],
            }
        }))?;
        let deadline = Instant::now() + timeout;
        let mut reply = String::new();
        loop {
            if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                if let Some(tid) = self.active_turn_id.take() {
                    let _ = self.send_json(&json!({
                        "jsonrpc": "2.0",
                        "method": "turn/interrupt",
                        "params": { "threadId": self.thread_id, "turnId": tid },
                    }));
                }
                return Err(VayuError::Runtime("agent 'codex' aborted by user".into()));
            }
            if Instant::now() >= deadline {
                return Err(VayuError::Runtime(format!("agent 'codex' timed out after {}s", timeout.as_secs())));
            }
            let line = match self.stdout_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Some(l)) => l,
                Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                    return Err(VayuError::Runtime("codex app-server exited mid-turn".into()));
                }
                Err(RecvTimeoutError::Timeout) => continue,
            };
            let Ok(obj) = serde_json::from_str::<Value>(line.trim()) else { continue };
            if obj.get("id").and_then(Value::as_u64) == Some(rid) {
                if let Some(err) = obj.get("error") {
                    return Err(VayuError::Runtime(format!("codex turn/start error: {err}")));
                }
                self.active_turn_id = obj.pointer("/result/turn/id").and_then(Value::as_str).map(String::from);
                continue;
            }
            if let Some(ev) = parse_codex_event(&obj) {
                if let AgentEvent::Chunk(ref d) = ev {
                    reply.push_str(d);
                }
                if let Some(cb) = on_event {
                    cb(ev);
                }
                continue;
            }
            if obj.get("method").and_then(Value::as_str) == Some("turn/completed") {
                self.active_turn_id = None;
                return Ok(reply.trim().to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_codex_delta_tool_and_usage_events() {
        let d = json!({ "method": "item/agentMessage/delta", "params": { "delta": "ok" } });
        assert_eq!(parse_codex_event(&d), Some(AgentEvent::Chunk("ok".into())));

        let tc = json!({ "method": "item/started", "params": { "item": { "id": "i1", "type": "commandExecution", "command": "ls" } } });
        assert_eq!(
            parse_codex_event(&tc),
            Some(AgentEvent::ToolCall { id: "i1".into(), title: "ls".into(), status: "running".into() })
        );

        let u = json!({ "method": "thread/tokenUsage/updated", "params": { "tokenUsage": { "total": { "totalTokens": 13603, "inputTokens": 13598 } } } });
        assert_eq!(
            parse_codex_event(&u),
            Some(AgentEvent::Usage { total_tokens: 13603, input_tokens: 13598, output_tokens: 5 })
        );
    }
}
