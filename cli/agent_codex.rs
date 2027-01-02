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

use crate::agent_permissions::{ApprovalHandler, ApprovalRequest, PermissionDecision, check_rule};
use crate::agent_stream::{AgentEvent, EventSink, configure_process_group, drain_stderr_bg, kill_child_group};

pub struct WarmCodexSession {
    child: Child,
    stdin: ChildStdin,
    stdout_rx: Receiver<Option<String>>,
    next_id: u64,
    thread_id: String,
    active_turn_id: Option<String>,
    /// Latency settings sent with every `turn/start` (`thread/start` does not accept them).
    turn_overrides: Vec<(&'static str, String)>,
}

/// Non-empty `effort` / `summary` / `serviceTier` overrides from the codex config.
fn codex_turn_overrides(cfg: &vayu_core::config::CodexAgentConfig) -> Vec<(&'static str, String)> {
    let effort = cfg.effort.trim();
    // Same normalization as Live profiles: some models reject `minimal`.
    let effort = if effort.eq_ignore_ascii_case("minimal") { "low" } else { effort };
    [
        ("effort", effort),
        ("summary", cfg.reasoning_summary.trim()),
        ("serviceTier", cfg.service_tier.trim()),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_empty())
    .map(|(k, v)| (k, v.to_string()))
    .collect()
}

impl Drop for WarmCodexSession {
    fn drop(&mut self) {
        kill_child_group(&mut self.child);
    }
}

/// Handle inbound `codex app-server` approval and `requestUserInput` server requests.
fn build_codex_server_response(
    obj: &Value,
    on_approval: Option<&ApprovalHandler>,
) -> Option<Value> {
    let method = obj.get("method").and_then(Value::as_str)?;
    let id = obj.get("id")?.clone();
    let params = obj.get("params").unwrap_or(&Value::Null);
    match method {
        "item/commandExecution/requestApproval" | "execCommandApproval" => {
            let cmd = params
                .get("command")
                .and_then(|v| v.as_str().map(String::from).or_else(|| {
                    v.as_array().map(|a| {
                        a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" ")
                    })
                }))
                .unwrap_or_else(|| "command".into());
            let reason = params.get("reason").and_then(Value::as_str).unwrap_or("Command approval requested").to_string();
            let req = ApprovalRequest {
                tool: "bash".into(),
                target: cmd.clone(),
                summary: format!("Run command: {cmd}"),
                reason,
                kind: "permission",
                options: Vec::new(),
            };
            let decision = resolve_with_rules(&req, on_approval);
            let wire = match decision {
                PermissionDecision::AllowAlways => "acceptForSession",
                PermissionDecision::AllowOnce | PermissionDecision::Answer(_) => "accept",
                PermissionDecision::Deny => "decline",
            };
            Some(json!({ "jsonrpc": "2.0", "id": id, "result": { "decision": wire } }))
        }
        "item/fileChange/requestApproval" | "applyPatchApproval" => {
            let target = params
                .get("grantRoot")
                .or_else(|| params.get("itemId"))
                .and_then(Value::as_str)
                .unwrap_or("files")
                .to_string();
            let reason = params.get("reason").and_then(Value::as_str).unwrap_or("File change approval requested").to_string();
            let req = ApprovalRequest {
                tool: "edit".into(),
                target: target.clone(),
                summary: format!("Modify files: {target}"),
                reason,
                kind: "permission",
                options: Vec::new(),
            };
            let decision = resolve_with_rules(&req, on_approval);
            let wire = match decision {
                PermissionDecision::AllowAlways => "acceptForSession",
                PermissionDecision::AllowOnce | PermissionDecision::Answer(_) => "accept",
                PermissionDecision::Deny => "decline",
            };
            Some(json!({ "jsonrpc": "2.0", "id": id, "result": { "decision": wire } }))
        }
        "item/permissions/requestApproval" => {
            let target = params.get("cwd").and_then(Value::as_str).unwrap_or("*").to_string();
            let reason = params.get("reason").and_then(Value::as_str).unwrap_or("Additional permissions requested").to_string();
            let req = ApprovalRequest {
                tool: "permissions".into(),
                target,
                summary: "Approve extra permissions".into(),
                reason,
                kind: "permission",
                options: Vec::new(),
            };
            let decision = resolve_with_rules(&req, on_approval);
            let perms = if decision.is_allowed() {
                params.get("permissions").cloned().unwrap_or_else(|| json!({}))
            } else {
                json!({})
            };
            Some(json!({ "jsonrpc": "2.0", "id": id, "result": { "permissions": perms } }))
        }
        "item/tool/requestUserInput" => {
            let qs = params.get("questions").and_then(Value::as_array)?;
            let mut answers = serde_json::Map::new();
            for q in qs {
                let qid = q.get("id").and_then(Value::as_str).unwrap_or("q");
                let text = q.get("question").and_then(Value::as_str).unwrap_or("Input required");
                let header = q.get("header").and_then(Value::as_str).unwrap_or("Question");
                let opts: Vec<String> = q
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|o| o.get("label").and_then(Value::as_str).map(String::from))
                            .collect()
                    })
                    .unwrap_or_default();
                let req = ApprovalRequest {
                    tool: "question".into(),
                    target: qid.to_string(),
                    summary: header.to_string(),
                    reason: text.to_string(),
                    kind: "question",
                    options: opts.clone(),
                };
                let chosen = match on_approval.map(|cb| cb(&req)) {
                    Some(PermissionDecision::Answer(a)) => vec![a],
                    Some(PermissionDecision::AllowOnce | PermissionDecision::AllowAlways) => {
                        opts.first().cloned().into_iter().collect()
                    }
                    _ => Vec::new(),
                };
                answers.insert(qid.to_string(), json!({ "answers": chosen }));
            }
            Some(json!({ "jsonrpc": "2.0", "id": id, "result": { "answers": answers } }))
        }
        _ => None,
    }
}

fn resolve_with_rules(req: &ApprovalRequest, on_approval: Option<&ApprovalHandler>) -> PermissionDecision {
    match check_rule(&req.tool, &req.target) {
        Some(true) => PermissionDecision::AllowOnce,
        Some(false) => PermissionDecision::Deny,
        None => on_approval.map(|cb| cb(req)).unwrap_or(PermissionDecision::AllowOnce),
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
            // Prefer per-turn `last` over cumulative lifetime `total` so replies never show 100k+ thread sums.
            let breakdown = params
                .pointer("/tokenUsage/last")
                .or_else(|| params.pointer("/tokenUsage/total"))?;
            let total_tokens = breakdown.get("totalTokens").and_then(Value::as_u64)?;
            let input_tokens = breakdown.get("inputTokens").and_then(Value::as_u64).unwrap_or(0);
            let output_tokens = breakdown.get("outputTokens").and_then(Value::as_u64)
                .unwrap_or_else(|| total_tokens.saturating_sub(input_tokens));
            Some(AgentEvent::Usage { total_tokens, input_tokens, output_tokens })
        }
        _ => None,
    }
}

impl WarmCodexSession {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn spawn_and_init(
        bin: &Path,
        cwd: &Path,
        codex_cfg: &vayu_core::config::CodexAgentConfig,
    ) -> Result<Self> {
        let mut cmd = Command::new(bin);
        cmd.arg("app-server")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        configure_process_group(&mut cmd);
        let mut child = cmd
            .spawn()
            .map_err(|e| VayuError::Runtime(format!("failed to spawn codex app-server: {e}")))?;
        drain_stderr_bg(child.stderr.take());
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
            turn_overrides: codex_turn_overrides(codex_cfg),
        };
        sess.rpc_call(
            "initialize",
            json!({ "clientInfo": { "name": "vayu", "version": env!("CARGO_PKG_VERSION") } }),
            Duration::from_secs(12),
        )?;
        let _ = sess.send_json(&json!({ "jsonrpc": "2.0", "method": "initialized", "params": {} }));
        let cwd_str = cwd.to_string_lossy().into_owned();
        let mut ts_params = json!({ "cwd": cwd_str, "ephemeral": true });
        if codex_cfg.bypass_approvals_and_sandbox {
            ts_params["approvalPolicy"] = json!("never");
            ts_params["sandbox"] = json!("danger-full-access");
        } else {
            let pol = codex_cfg.approval_policy.trim();
            if matches!(pol, "untrusted" | "on-request" | "never") {
                ts_params["approvalPolicy"] = json!(pol);
            }
            let sb = codex_cfg.sandbox.trim();
            if matches!(sb, "read-only" | "workspace-write" | "danger-full-access") {
                ts_params["sandbox"] = json!(sb);
            }
        }
        let model = codex_cfg.model.trim();
        if !model.is_empty() {
            ts_params["model"] = json!(model);
        }
        let tr = sess.rpc_call("thread/start", ts_params, Duration::from_secs(15))?;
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
        on_approval: Option<&ApprovalHandler>,
    ) -> Result<String> {
        let rid = self.next_id;
        self.next_id += 1;
        let mut params = json!({
            "threadId": self.thread_id,
            "input": [{ "type": "text", "text": prompt }],
        });
        for (key, value) in &self.turn_overrides {
            params[*key] = json!(value);
        }
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "id": rid,
            "method": "turn/start",
            "params": params,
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
            if let Some(resp) = build_codex_server_response(&obj, on_approval) {
                let _ = self.send_json(&resp);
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

        let u = json!({
            "method": "thread/tokenUsage/updated",
            "params": {
                "tokenUsage": {
                    "last": { "totalTokens": 1200, "inputTokens": 1150, "outputTokens": 50 },
                    "total": { "totalTokens": 144489, "inputTokens": 144000, "outputTokens": 489 }
                }
            }
        });
        assert_eq!(
            parse_codex_event(&u),
            Some(AgentEvent::Usage { total_tokens: 1200, input_tokens: 1150, output_tokens: 50 })
        );
    }

    #[test]
    fn answers_codex_command_approval_and_user_input_requests() {
        let cb: ApprovalHandler = std::sync::Arc::new(|req| {
            if req.kind == "question" {
                PermissionDecision::Answer("fast".into())
            } else {
                PermissionDecision::AllowAlways
            }
        });
        let req = json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "item/commandExecution/requestApproval",
            "params": { "command": "cargo test", "reason": "run tests" }
        });
        let resp = build_codex_server_response(&req, Some(&cb)).unwrap();
        assert_eq!(resp.pointer("/result/decision").and_then(Value::as_str), Some("acceptForSession"));

        let q = json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "item/tool/requestUserInput",
            "params": {
                "questions": [{
                    "id": "mode",
                    "header": "Mode",
                    "question": "Pick speed",
                    "options": [{ "label": "fast", "description": "Quick" }]
                }]
            }
        });
        let qresp = build_codex_server_response(&q, Some(&cb)).unwrap();
        assert_eq!(
            qresp.pointer("/result/answers/mode/answers/0").and_then(Value::as_str),
            Some("fast")
        );
    }
}
