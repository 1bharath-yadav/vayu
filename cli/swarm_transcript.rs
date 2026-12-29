//! Structured chat-transcript loader for Swarm workers.
//! Prefers real provider transcripts (`~/.local/share/opencode/opencode.db` via read-only `sqlite3`)
//! and saved Vayu worker sessions, appends inter-agent `swarm_links`, and falls back to the
//! opening task prompt so every worker opens as a normal chat with clear sender attribution.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};
use vayu_swarm::WorkerRecord;

fn sql_escape(s: &str) -> String {
    s.replace('\0', "").replace('\'', "''")
}

fn opencode_db_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("OPENCODE_DB_PATH") {
        let pb = PathBuf::from(p);
        if pb.is_file() {
            return Some(pb);
        }
    }
    let home = std::env::var_os("HOME")?;
    let pb = PathBuf::from(home).join(".local/share/opencode/opencode.db");
    pb.is_file().then_some(pb)
}

fn sqlite_json(db: &PathBuf, sql: &str) -> Option<Vec<Value>> {
    let out = Command::new("sqlite3")
        .args(["-readonly", "-json"])
        .arg(db)
        .arg(sql)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = String::from_utf8(out.stdout).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Some(Vec::new());
    }
    serde_json::from_str::<Vec<Value>>(trimmed).ok()
}

fn tool_title_from_part(data: &Value) -> String {
    let name = data.get("name").and_then(Value::as_str).unwrap_or("tool");
    let input = data.pointer("/state/input");
    let detail = input
        .and_then(|v| {
            v.get("command")
                .or_else(|| v.get("filePath"))
                .or_else(|| v.get("path"))
                .or_else(|| v.get("pattern"))
                .or_else(|| v.get("query"))
                .or_else(|| v.get("description"))
                .and_then(Value::as_str)
        })
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("")
        .trim();
    if detail.is_empty() {
        name.to_string()
    } else {
        let clip: String = detail.chars().take(120).collect();
        format!("{name}: {clip}")
    }
}

fn parse_opencode_rows(
    worker_id: &str,
    default_sender: &str,
    msg_rows: &[Value],
    part_rows: &[Value],
) -> Vec<Value> {
    let mut parts_by_msg: HashMap<String, Vec<&Value>> = HashMap::new();
    for p in part_rows {
        if let Some(mid) = p.get("message_id").and_then(Value::as_str) {
            parts_by_msg.entry(mid.to_string()).or_default().push(p);
        }
    }

    let mut out = Vec::new();
    let mut user_idx = 0usize;

    for row in msg_rows {
        let kind = row.get("type").and_then(Value::as_str).unwrap_or("");
        let mid = row.get("id").and_then(Value::as_str).unwrap_or("");
        let raw_data = row.get("data").and_then(Value::as_str).unwrap_or("{}");
        let data: Value = serde_json::from_str(raw_data).unwrap_or(Value::Null);

        match kind {
            "user" => {
                let text = data.get("text").and_then(Value::as_str).unwrap_or("").trim();
                if text.is_empty() {
                    continue;
                }
                let sender = if user_idx == 0 { default_sender } else { "user" };
                user_idx += 1;
                out.push(json!({
                    "sender": sender,
                    "from_user": true,
                    "text": text,
                    "meta": "",
                    "thought": "",
                    "tools": [],
                    "duration_ms": 0,
                }));
            }
            "assistant" => {
                let parts = parts_by_msg.get(mid).map(Vec::as_slice).unwrap_or(&[]);
                let mut texts: Vec<String> = Vec::new();
                let mut thoughts: Vec<String> = Vec::new();
                let mut tools: Vec<Value> = Vec::new();
                for p in parts {
                    let ptype = p.get("type").and_then(Value::as_str).unwrap_or("");
                    let pdata: Value = p
                        .get("data")
                        .and_then(Value::as_str)
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or(Value::Null);
                    match ptype {
                        "text" => {
                            if let Some(t) = pdata.get("text").and_then(Value::as_str)
                                && !t.trim().is_empty()
                            {
                                texts.push(t.trim().to_string());
                            }
                        }
                        "reasoning" => {
                            if let Some(t) = pdata.get("text").and_then(Value::as_str)
                                && !t.trim().is_empty()
                            {
                                thoughts.push(t.trim().to_string());
                            }
                        }
                        "tool" => {
                            let tid = pdata.get("id").and_then(Value::as_str).unwrap_or("tool");
                            let status = pdata
                                .pointer("/state/status")
                                .and_then(Value::as_str)
                                .unwrap_or("completed");
                            tools.push(json!([tid, tool_title_from_part(&pdata), status]));
                        }
                        _ => {}
                    }
                }
                if texts.is_empty() && thoughts.is_empty() && tools.is_empty() {
                    continue;
                }
                let model = data
                    .pointer("/model/id")
                    .and_then(Value::as_str)
                    .unwrap_or("opencode");
                let created = data.pointer("/time/created").and_then(Value::as_u64).unwrap_or(0);
                let completed = data.pointer("/time/completed").and_then(Value::as_u64).unwrap_or(0);
                let duration_ms = completed.saturating_sub(created);
                let text = texts.join("\n\n");
                let thought = thoughts.join("\n\n");

                // Merge consecutive tool/thought-only assistant steps into one clean reply turn.
                let can_merge = text.is_empty()
                    && out.last().is_some_and(|prev: &Value| {
                        prev.get("from_user").and_then(Value::as_bool) == Some(false)
                            && prev.get("meta").and_then(Value::as_str) != Some("error")
                            && prev.get("text").and_then(Value::as_str).is_some_and(str::is_empty)
                    });
                if can_merge && let Some(prev) = out.last_mut() {
                    if !thought.is_empty() {
                        let cur = prev.get("thought").and_then(Value::as_str).unwrap_or("");
                        let merged = if cur.is_empty() {
                            thought
                        } else {
                            format!("{cur}\n\n{thought}")
                        };
                        prev["thought"] = json!(merged);
                    }
                    if let Some(arr) = prev.get_mut("tools").and_then(Value::as_array_mut) {
                        arr.extend(tools);
                    }
                    let prev_ms = prev.get("duration_ms").and_then(Value::as_u64).unwrap_or(0);
                    prev["duration_ms"] = json!(prev_ms.saturating_add(duration_ms));
                } else {
                    out.push(json!({
                        "sender": worker_id,
                        "from_user": false,
                        "text": text,
                        "meta": model,
                        "thought": thought,
                        "tools": tools,
                        "duration_ms": duration_ms,
                    }));
                }
            }
            "idle" => {
                if data.get("outcome").and_then(Value::as_str) == Some("failed") {
                    let msg = data
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("Worker stopped with an error.");
                    out.push(json!({
                        "sender": worker_id,
                        "from_user": false,
                        "text": msg,
                        "meta": "error",
                        "thought": "",
                        "tools": [],
                        "duration_ms": 0,
                    }));
                }
            }
            _ => {}
        }
    }
    out
}

fn load_opencode_messages(worker: &WorkerRecord, default_sender: &str) -> Vec<Value> {
    let Some(db) = opencode_db_path() else {
        return Vec::new();
    };
    let wt = worker.worktree.trim().trim_end_matches('/');
    if wt.is_empty() {
        return Vec::new();
    }
    let wt_esc = sql_escape(wt);
    let sess_sql = format!(
        "SELECT id FROM session_v2 WHERE rtrim(directory, '/') = '{wt_esc}' ORDER BY time_updated DESC LIMIT 1;"
    );
    let Some(sess_rows) = sqlite_json(&db, &sess_sql) else {
        return Vec::new();
    };
    let Some(sid) = sess_rows.first().and_then(|r| r.get("id")).and_then(Value::as_str) else {
        return Vec::new();
    };
    let sid_esc = sql_escape(sid);
    let msg_sql = format!(
        "SELECT id, type, seq, data FROM session_message WHERE session_id = '{sid_esc}' ORDER BY seq ASC LIMIT 200;"
    );
    let part_sql = format!(
        "SELECT message_id, ordinal, type, data FROM session_part WHERE session_id = '{sid_esc}' ORDER BY time_created ASC, ordinal ASC LIMIT 600;"
    );
    let msgs = sqlite_json(&db, &msg_sql).unwrap_or_default();
    let parts = sqlite_json(&db, &part_sql).unwrap_or_default();
    parse_opencode_rows(&worker.id, default_sender, &msgs, &parts)
}

/// Build structured chat messages for a Swarm worker session view.
pub fn load_worker_messages(
    worker: &WorkerRecord,
    saved_history: &[(String, String)],
    links: &[(String, String, u64)],
) -> Vec<Value> {
    let default_sender = if worker.parent_id.trim().is_empty() {
        "firstmate"
    } else {
        worker.parent_id.trim()
    };

    let mut messages = if worker.agent.eq_ignore_ascii_case("opencode") {
        load_opencode_messages(worker, default_sender)
    } else {
        Vec::new()
    };

    if messages.is_empty() && !saved_history.is_empty() {
        for (idx, (u, a)) in saved_history.iter().enumerate() {
            if !u.trim().is_empty() {
                messages.push(json!({
                    "sender": if idx == 0 { default_sender } else { "user" },
                    "from_user": true,
                    "text": u,
                    "meta": "",
                    "thought": "",
                    "tools": [],
                    "duration_ms": 0,
                }));
            }
            if !a.trim().is_empty() {
                messages.push(json!({
                    "sender": worker.id,
                    "from_user": false,
                    "text": a,
                    "meta": worker.agent,
                    "thought": "",
                    "tools": [],
                    "duration_ms": 0,
                }));
            }
        }
    }

    if messages.is_empty() && !worker.task.trim().is_empty() {
        messages.push(json!({
            "sender": default_sender,
            "from_user": true,
            "text": worker.task.trim(),
            "meta": "",
            "thought": "",
            "tools": [],
            "duration_ms": 0,
        }));
    }

    for (from, to, _seq) in links {
        if from == &worker.id || to == &worker.id {
            messages.push(json!({
                "sender": from,
                "from_user": false,
                "text": format!("{from} → {to}"),
                "meta": "link",
                "thought": "",
                "tools": [],
                "duration_ms": 0,
            }));
        }
    }

    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_opencode_user_merged_tools_reply_and_error() {
        let msgs = vec![
            json!({ "id": "m1", "type": "user", "seq": 1, "data": r#"{"text":"Port eza natively"}"# }),
            json!({ "id": "m2", "type": "assistant", "seq": 2, "data": r#"{"model":{"id":"big-pickle"},"time":{"created":1000,"completed":3000}}"# }),
            json!({ "id": "m3", "type": "assistant", "seq": 3, "data": r#"{"model":{"id":"big-pickle"},"time":{"created":3100,"completed":4100}}"# }),
            json!({ "id": "m4", "type": "assistant", "seq": 4, "data": r#"{"model":{"id":"big-pickle"},"time":{"created":4200,"completed":5200}}"# }),
            json!({ "id": "m5", "type": "idle", "seq": 5, "data": r#"{"outcome":"failed","error":{"message":"Free usage limit reached."}}"# }),
        ];
        let parts = vec![
            json!({ "message_id": "m2", "ordinal": 0, "type": "reasoning", "data": r#"{"text":"Check env first"}"# }),
            json!({ "message_id": "m2", "ordinal": 1, "type": "tool", "data": r#"{"id":"t1","name":"shell","state":{"status":"completed","input":{"command":"cargo -Vv"}}}"# }),
            json!({ "message_id": "m3", "ordinal": 0, "type": "tool", "data": r#"{"id":"t2","name":"shell","state":{"status":"completed","input":{"command":"ls -la"}}}"# }),
            json!({ "message_id": "m4", "ordinal": 0, "type": "text", "data": r#"{"text":"Inspecting upstream repo."}"# }),
        ];
        let out = parse_opencode_rows("eza", "firstmate", &msgs, &parts);
        assert_eq!(out.len(), 4);
        assert_eq!(out[0]["sender"], "firstmate");
        assert_eq!(out[0]["from_user"], true);
        assert_eq!(out[1]["tools"].as_array().unwrap().len(), 2);
        assert_eq!(out[1]["duration_ms"], 3000);
        assert_eq!(out[2]["text"], "Inspecting upstream repo.");
        assert_eq!(out[3]["meta"], "error");
        assert_eq!(out[3]["text"], "Free usage limit reached.");
    }
}
