//! Built-in zero-dependency stdio MCP server (`vayu mcp`, JSON-RPC 2.0 `2025-03-26`).
//! Exposes Vayu's safety-gated, platform-scoped desktop controls to external coding agents
//! (Claude Code, Codex, OpenCode, OMP, Antigravity, Cursor) without duplicating execution logic.

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use vayu_core::config::Config;
use vayu_core::{Result, VayuError};
use vayu_platform::default_backend;

use crate::{capture, commands, daemon, extras};

pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";

pub fn mcp_tool_catalog(platform: &str) -> Value {
    let is_linux = platform.trim().to_ascii_lowercase().starts_with("linux")
        || platform.to_ascii_lowercase().contains("hyprland");
    let mut tools = vec![
        json!({
            "name": "vayu_status",
            "description": "Return active platform, daemon status, and safety gate mode.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "vayu_windows",
            "description": "List open windows on the active platform backend.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
        json!({
            "name": "vayu_observe",
            "description": "Capture screen with fast OCR grounding, A1..H8 grid cells, and optional dHash.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "find": { "type": "string" },
                    "limit": { "type": "integer", "default": 40, "minimum": 1, "maximum": 200 },
                    "raw": { "type": "boolean", "default": false }
                }
            }
        }),
        json!({
            "name": "vayu_act_click_text",
            "description": "Find a visible element by label (AX/OCR) and click its center (safety-gated).",
            "inputSchema": {
                "type": "object",
                "required": ["text"],
                "properties": { "text": { "type": "string" } }
            }
        }),
        json!({
            "name": "vayu_act_combo",
            "description": "Press a keyboard chord such as `ctrl+t` or `ctrl+l` (safety-gated).",
            "inputSchema": {
                "type": "object",
                "required": ["chord"],
                "properties": { "chord": { "type": "string" } }
            }
        }),
        json!({
            "name": "vayu_act_paste",
            "description": "Atomic clipboard paste with save/restore (Unicode/Indic-safe, safety-gated).",
            "inputSchema": {
                "type": "object",
                "required": ["text"],
                "properties": { "text": { "type": "string" } }
            }
        }),
        json!({
            "name": "vayu_act_draw",
            "description": "Draw vector shape, smoothed freehand pen stroke, or SVG path `d` via Minimum Jerk pointer motion (safety-gated).",
            "inputSchema": {
                "type": "object",
                "required": ["shape"],
                "properties": {
                    "shape": { "type": "string" },
                    "x": { "type": "number", "default": 200 },
                    "y": { "type": "number", "default": 200 },
                    "w": { "type": "number", "default": 160 },
                    "h": { "type": "number", "default": 120 },
                    "svg": { "type": "string" },
                    "speed": { "type": "string", "default": "fast" }
                }
            }
        }),
        json!({
            "name": "vayu_draw_overlay",
            "description": "Draw or clear a click-through overlay annotation in [0..1000] coords.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "clear": { "type": "boolean", "default": false },
                    "kind": { "type": "string", "default": "box" },
                    "x": { "type": "number", "default": 100 },
                    "y": { "type": "number", "default": 100 },
                    "w": { "type": "number", "default": 200 },
                    "h": { "type": "number", "default": 80 },
                    "label": { "type": "string", "default": "" }
                }
            }
        }),
        json!({
            "name": "vayu_safety_check",
            "description": "Evaluate a candidate action against Vayu privacy/risk gate rules.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "app": { "type": "string", "default": "" },
                    "title": { "type": "string", "default": "" },
                    "cmd": { "type": "string", "default": "" },
                    "text": { "type": "string", "default": "" }
                }
            }
        }),
        json!({
            "name": "vayu_stop",
            "description": "Stop active daemon run immediately.",
            "inputSchema": { "type": "object", "properties": {} }
        }),
    ];
    if is_linux {
        tools.push(json!({
            "name": "vayu_workspace_switch",
            "description": "Switch active Linux compositor workspace.",
            "inputSchema": {
                "type": "object",
                "required": ["target"],
                "properties": { "target": { "type": "string" } }
            }
        }));
    }
    Value::Array(tools)
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn rpc_err(id: Value, code: i64, msg: impl Into<String>) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg.into() } })
}

fn tool_result(val: Value, is_error: bool) -> Value {
    json!({
        "content": [{ "type": "text", "text": val.to_string() }],
        "isError": is_error
    })
}

/// Handle pure protocol messages (`initialize`, `ping`, `tools/list`, notifications).
/// Returns `Ok(None)` for notifications, `Ok(Some(resp))` for handled requests,
/// or `Err((id, name, args))` when a `tools/call` must be dispatched.
pub fn handle_protocol_message(msg: &Value, platform: &str) -> std::result::Result<Option<Value>, (Value, String, Value)> {
    let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
    let id = msg.get("id").cloned();
    match method {
        "notifications/initialized" | "notifications/cancelled" => Ok(None),
        "initialize" => Ok(Some(rpc_ok(
            id.unwrap_or(Value::Null),
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "vayu", "version": env!("CARGO_PKG_VERSION") }
            }),
        ))),
        "ping" => Ok(Some(rpc_ok(id.unwrap_or(Value::Null), json!({})))),
        "tools/list" => Ok(Some(rpc_ok(
            id.unwrap_or(Value::Null),
            json!({ "tools": mcp_tool_catalog(platform) }),
        ))),
        "tools/call" => {
            let req_id = id.unwrap_or(Value::Null);
            let name = msg
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let args = msg
                .pointer("/params/arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            if name.is_empty() {
                Ok(Some(rpc_err(req_id, -32602, "missing params.name")))
            } else {
                Err((req_id, name, args))
            }
        }
        other => Ok(id.map(|i| rpc_err(i, -32601, format!("unknown MCP method '{other}'")))),
    }
}

fn dispatch_tool(cfg: &Config, name: &str, args: &Value) -> Result<Value> {
    let backend = default_backend();
    let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
    match name {
        "vayu_status" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "platform": backend.name(),
            "gate_mode": cfg.gate.mode,
            "daemon_ok": daemon::call_daemon("ping", json!({}), tok).map(|r| r.ok).unwrap_or(false),
        })),
        "vayu_windows" => Ok(json!({
            "platform": backend.name(),
            "windows": backend.list_windows()?,
        })),
        "vayu_observe" => {
            let raw = args.get("raw").and_then(Value::as_bool).unwrap_or(false);
            let frame = backend.capture_frame(vayu_core::CaptureTarget::Screen)?;
            let dhash = format!("{:016x}", vayu_perception::compute_dhash(&frame));
            if raw {
                return Ok(json!({ "width": frame.width(), "height": frame.height(), "dhash": dhash }));
            }
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(40).min(200) as usize;
            let find = args.get("find").and_then(Value::as_str).unwrap_or("").trim();
            if !find.is_empty() {
                let hits = capture::locate_text_candidates(backend.as_ref(), find, None)?;
                let vals: Vec<_> = hits
                    .into_iter()
                    .take(limit)
                    .map(|h| json!({ "provider": h.provider, "label": h.label, "x": h.x, "y": h.y, "norm_x": h.norm_x, "norm_y": h.norm_y }))
                    .collect();
                return Ok(json!({ "dhash": dhash, "elements": vals }));
            }
            let tmp = vayu_core::config::writable_temp_dir().join(format!(
                "vayu-mcp-{}-{}.png",
                std::process::id(),
                crate::sessions::now_ms()
            ));
            let png = vayu_perception::encode_png(&frame)?;
            std::fs::write(&tmp, &png)?;
            let els = vayu_perception::run_tesseract_ocr(&tmp, frame.width(), frame.height())
                .or_else(|_| vayu_perception::run_rapidocr_uv(&tmp))
                .unwrap_or_default();
            let _ = std::fs::remove_file(&tmp);
            let vals: Vec<_> = els.into_iter().take(limit).collect();
            Ok(json!({ "dhash": dhash, "width": frame.width(), "height": frame.height(), "elements": vals }))
        }
        "vayu_act_click_text" => {
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            commands::check_action_gate(cfg, backend.as_ref(), "click", text)?;
            let (prov, matched, cx, cy) = capture::locate_text_element(backend.as_ref(), text)?;
            backend.click(cx, cy, vayu_core::MouseButton::Left, 1)?;
            Ok(json!({ "ok": true, "provider": prov, "matched": matched, "x": cx, "y": cy }))
        }
        "vayu_act_combo" => {
            let chord = args.get("chord").and_then(Value::as_str).unwrap_or("");
            commands::check_action_gate(cfg, backend.as_ref(), "combo", chord)?;
            let parts: Vec<&str> = chord.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
            let Some((key, mods)) = parts.split_last() else {
                return Err(VayuError::InvalidArgs("chord cannot be empty".into()));
            };
            backend.key_combo(mods, key)?;
            Ok(json!({ "ok": true, "chord": chord }))
        }
        "vayu_act_paste" => {
            let text = args.get("text").and_then(Value::as_str).unwrap_or("");
            commands::check_action_gate(cfg, backend.as_ref(), "paste", text)?;
            extras::clipboard_paste(backend.as_ref(), text)
        }
        "vayu_act_draw" => {
            let shape = args.get("shape").and_then(Value::as_str).unwrap_or("rect");
            commands::check_action_gate(cfg, backend.as_ref(), "drag", shape)?;
            let x = args.get("x").and_then(Value::as_f64).unwrap_or(200.0);
            let y = args.get("y").and_then(Value::as_f64).unwrap_or(200.0);
            let w = args.get("w").and_then(Value::as_f64).unwrap_or(160.0);
            let h = args.get("h").and_then(Value::as_f64).unwrap_or(120.0);
            let spd = vayu_core::cursor_geom::CursorSpeed::parse(
                args.get("speed").and_then(Value::as_str).unwrap_or("fast"),
            );
            let mut subpaths = if let Some(svg) = args.get("svg").and_then(Value::as_str) {
                let mut sp = vayu_core::cursor_geom::parse_svg_path_subpaths(svg)?;
                vayu_core::cursor_geom::fit_subpaths_to_bounds(&mut sp, (x, y, x + w, y + h));
                sp
            } else {
                vayu_core::cursor_geom::build_shape_subpaths(shape, x, y, w, h, None, None, 5, 0.0, 180.0, &[])?
            };
            let mut total_pts = 0usize;
            for sp in subpaths.drain(..) {
                let timed: Vec<(i32, i32, u64)> = vayu_core::cursor_geom::sample_minimum_jerk(&sp, spd, 2.0)
                    .into_iter()
                    .map(|p| (p.x, p.y, p.dt_ms))
                    .collect();
                total_pts += timed.len();
                backend.stroke_points(&timed)?;
            }
            Ok(json!({ "ok": true, "shape": shape, "points": total_pts }))
        }
        "vayu_draw_overlay" => {
            let clear = args.get("clear").and_then(Value::as_bool).unwrap_or(false);
            let (method, params) = if clear {
                ("clear_overlay", json!({}))
            } else {
                ("draw", json!({
                    "kind": args.get("kind").and_then(Value::as_str).unwrap_or("box"),
                    "x": args.get("x").and_then(Value::as_f64).unwrap_or(100.0),
                    "y": args.get("y").and_then(Value::as_f64).unwrap_or(100.0),
                    "w": args.get("w").and_then(Value::as_f64).unwrap_or(200.0),
                    "h": args.get("h").and_then(Value::as_f64).unwrap_or(80.0),
                    "label": args.get("label").and_then(Value::as_str).unwrap_or(""),
                }))
            };
            let resp = daemon::call_daemon(method, params, tok)?;
            if resp.ok { Ok(resp.result.unwrap_or(json!({ "ok": true }))) } else { Err(VayuError::Runtime("overlay RPC failed".into())) }
        }
        "vayu_safety_check" => {
            let dec = vayu_core::safety::SafetyPolicy::new(cfg.gate.clone()).evaluate(
                args.get("app").and_then(Value::as_str).unwrap_or(""),
                args.get("title").and_then(Value::as_str).unwrap_or(""),
                args.get("cmd").and_then(Value::as_str).unwrap_or(""),
                args.get("text").and_then(Value::as_str).unwrap_or(""),
            );
            Ok(serde_json::to_value(dec)?)
        }
        "vayu_stop" => {
            let resp = daemon::call_daemon("stop", json!({}), tok)?;
            Ok(resp.result.unwrap_or(json!({ "ok": resp.ok })))
        }
        "vayu_workspace_switch" => {
            if !backend.name().starts_with("linux") {
                return Err(VayuError::Unsupported("workspace switch is Linux-only".into()));
            }
            let target = args.get("target").and_then(Value::as_str).unwrap_or("").trim();
            if !crate::reflex::is_safe_workspace_token(target) {
                return Err(VayuError::InvalidArgs(format!("invalid workspace target '{target}'")));
            }
            backend.switch_workspace(target)?;
            Ok(json!({ "ok": true, "workspace": target }))
        }
        other => Err(VayuError::InvalidArgs(format!("unknown MCP tool '{other}'"))),
    }
}

/// Run the stdio JSON-RPC 2.0 MCP server loop until EOF.
pub fn run_stdio(cfg: &Config) -> Result<()> {
    let platform = default_backend().name().to_string();
    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
            let err = rpc_err(Value::Null, -32700, "parse error");
            writeln!(stdout, "{err}")?;
            stdout.flush()?;
            continue;
        };
        let resp = match handle_protocol_message(&msg, &platform) {
            Ok(Some(r)) => Some(r),
            Ok(None) => None,
            Err((id, name, args)) => match dispatch_tool(cfg, &name, &args) {
                Ok(val) => Some(rpc_ok(id, tool_result(val, false))),
                Err(e) => Some(rpc_ok(id, tool_result(json!({ "error": e.to_string() }), true))),
            },
        };
        if let Some(r) = resp {
            writeln!(stdout, "{r}")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_catalog_gates_workspace_tool_to_linux() {
        let lin = mcp_tool_catalog("linux-hyprland");
        assert!(lin.as_array().unwrap().iter().any(|t| t["name"] == "vayu_workspace_switch"));
        let win = mcp_tool_catalog("windows");
        assert!(!win.as_array().unwrap().iter().any(|t| t["name"] == "vayu_workspace_switch"));
        let and = mcp_tool_catalog("android");
        assert!(!and.as_array().unwrap().iter().any(|t| t["name"] == "vayu_workspace_switch"));
    }

    #[test]
    fn mcp_protocol_handles_init_ping_list_and_call() {
        let init = handle_protocol_message(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize" }), "linux")
            .unwrap()
            .unwrap();
        assert_eq!(init["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);
        assert!(handle_protocol_message(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), "linux")
            .unwrap()
            .is_none());
        let list = handle_protocol_message(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }), "linux")
            .unwrap()
            .unwrap();
        assert!(list["result"]["tools"].as_array().unwrap().len() >= 10);
        let call = handle_protocol_message(
            &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "vayu_status", "arguments": {} } }),
            "linux",
        );
        assert!(matches!(call, Err((_, n, _)) if n == "vayu_status"));
    }
}
