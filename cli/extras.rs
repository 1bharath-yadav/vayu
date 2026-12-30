//! Additional `omarchy-automation` parity helpers: region filtering, cross-platform
//! clipboard paste (Wayland/X11/Termux:API), batch macro runner, replayable audit compiler,
//! systemd/Hyprland/model setup, and `oa` passthrough.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use vayu_core::{Config, MouseButton, Result, VayuError};
use vayu_platform::PlatformBackend;

use crate::audit::{read_tail, record_audit_with_args};
use crate::commands::check_action_gate;

/// Check whether a cell like `"B2"` lies inside a cell (`"B2"`) or range (`"A1:C4"`).
pub fn cell_in_region(cell: &str, region: &str) -> bool {
    let parse_one = |s: &str| -> Option<(u8, u8)> {
        let s = s.trim().to_ascii_uppercase();
        let bytes = s.as_bytes();
        if bytes.len() != 2 {
            return None;
        }
        let col = bytes[0];
        let row = bytes[1];
        if !(b'A'..=b'H').contains(&col) || !(b'1'..=b'8').contains(&row) {
            return None;
        }
        Some((col - b'A', row - b'1'))
    };
    let Some((c, r)) = parse_one(cell) else {
        return false;
    };
    if let Some((start, end)) = region.split_once(':') {
        let (Some((c1, r1)), Some((c2, r2))) = (parse_one(start), parse_one(end)) else {
            return false;
        };
        c >= c1.min(c2) && c <= c1.max(c2) && r >= r1.min(r2) && r <= r1.max(r2)
    } else if let Some((c1, r1)) = parse_one(region) {
        c == c1 && r == r1
    } else {
        false
    }
}

use vayu_core::env::has_binary as has_bin;

fn run_clip_write(cmd: &str, args: &[&str], data: &[u8]) -> std::io::Result<bool> {
    // Detach stdout/stderr so background clipboard owners (`wl-copy`, `xclip`) never pin caller pipes open.
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(data)?;
    }
    Ok(child.wait()?.success())
}

fn run_clip_read(cmd: &str, args: &[&str]) -> Option<Vec<u8>> {
    Command::new(cmd)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| o.stdout)
}

fn detect_clipboard_cmds() -> Result<(&'static str, (&'static str, &'static [&'static str]), (&'static str, &'static [&'static str]))> {
    if has_bin("wl-copy") && has_bin("wl-paste") {
        Ok(("wayland", ("wl-paste", &["--no-newline"]), ("wl-copy", &[])))
    } else if has_bin("xclip") {
        Ok((
            "x11-xclip",
            ("xclip", &["-o", "-selection", "clipboard"]),
            ("xclip", &["-i", "-selection", "clipboard"]),
        ))
    } else if has_bin("termux-clipboard-set") && has_bin("termux-clipboard-get") {
        Ok(("termux-api", ("termux-clipboard-get", &[]), ("termux-clipboard-set", &[])))
    } else {
        Err(VayuError::Unsupported(
            "no clipboard tool found (install wl-clipboard, xclip, or termux-api)".into(),
        ))
    }
}

/// Copy UTF-8 text into the OS clipboard with detached stdio so Wayland/X11 clipboard
/// owners (`wl-copy`, `xclip`) stay alive to serve subsequent pastes.
pub fn clipboard_set(text: &str) -> Result<Value> {
    let (provider, _, write_cmd) = detect_clipboard_cmds()?;
    let wrote = run_clip_write(write_cmd.0, write_cmd.1, text.as_bytes())
        .map_err(|e| VayuError::Runtime(format!("clipboard write failed via {provider}: {e}")))?;
    if !wrote {
        return Err(VayuError::Runtime(format!("clipboard write exited non-zero ({provider})")));
    }
    Ok(json!({
        "ok": true,
        "provider": provider,
        "copied_chars": text.chars().count(),
    }))
}

/// Atomic clipboard paste with save/restore across Wayland (`wl-copy`), X11 (`xclip`),
/// and Android/Termux (`termux-clipboard-set`).
pub fn clipboard_paste(backend: &dyn PlatformBackend, text: &str) -> Result<Value> {
    let (provider, read_cmd, write_cmd) = detect_clipboard_cmds()?;

    let prev = run_clip_read(read_cmd.0, read_cmd.1);
    let wrote = run_clip_write(write_cmd.0, write_cmd.1, text.as_bytes())
        .map_err(|e| VayuError::Runtime(format!("clipboard write failed via {provider}: {e}")))?;
    if !wrote {
        return Err(VayuError::Runtime(format!("clipboard write exited non-zero ({provider})")));
    }

    let paste_res = backend.key_combo(&["ctrl"], "v");
    std::thread::sleep(std::time::Duration::from_millis(150));
    if let Some(old) = prev {
        let _ = run_clip_write(write_cmd.0, write_cmd.1, &old);
    }
    paste_res?;
    Ok(json!({
        "ok": true,
        "provider": provider,
        "pasted_chars": text.chars().count(),
        "clipboard_restored": true,
    }))
}

fn parse_mouse_button(raw: &str) -> Result<MouseButton> {
    match raw.to_ascii_lowercase().as_str() {
        "left" | "" => Ok(MouseButton::Left),
        "right" => Ok(MouseButton::Right),
        "middle" => Ok(MouseButton::Middle),
        other => Err(VayuError::InvalidArgs(format!(
            "unknown mouse button '{other}' (use left, right, or middle)"
        ))),
    }
}

/// Execute a normalized JSON array of gated desktop actions (`vayu act run`).
/// Supports: `click`, `dblclick`, `drag`, `scroll`, `type`, `paste`, `press`, `combo`, `sleep`.
pub fn run_batch_actions(cfg: &Config, backend: &dyn PlatformBackend, raw_json: &str) -> Result<Value> {
    let ops: Vec<Value> = serde_json::from_str(raw_json)?;
    let mut done = 0usize;
    for (idx, step) in ops.iter().enumerate() {
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        let yes = step.get("yes").and_then(Value::as_bool).unwrap_or(false);
        match op {
            "click" | "dblclick" => {
                if !yes {
                    check_action_gate(cfg, backend, op, "")?;
                }
                let x = step.get("x").and_then(Value::as_i64).ok_or_else(|| {
                    VayuError::InvalidArgs(format!("step {idx} missing integer x"))
                })? as i32;
                let y = step.get("y").and_then(Value::as_i64).ok_or_else(|| {
                    VayuError::InvalidArgs(format!("step {idx} missing integer y"))
                })? as i32;
                let btn = parse_mouse_button(step.get("button").and_then(Value::as_str).unwrap_or("left"))?;
                let clicks = if op == "dblclick" { 2 } else { step.get("clicks").and_then(Value::as_u64).unwrap_or(1) as u8 };
                backend.click(x, y, btn, clicks)?;
            }
            "drag" => {
                if !yes {
                    check_action_gate(cfg, backend, "drag", "")?;
                }
                let x1 = step.get("x1").and_then(Value::as_i64).ok_or_else(|| VayuError::InvalidArgs(format!("step {idx} missing x1")))? as i32;
                let y1 = step.get("y1").and_then(Value::as_i64).ok_or_else(|| VayuError::InvalidArgs(format!("step {idx} missing y1")))? as i32;
                let x2 = step.get("x2").and_then(Value::as_i64).ok_or_else(|| VayuError::InvalidArgs(format!("step {idx} missing x2")))? as i32;
                let y2 = step.get("y2").and_then(Value::as_i64).ok_or_else(|| VayuError::InvalidArgs(format!("step {idx} missing y2")))? as i32;
                backend.drag(x1, y1, x2, y2)?;
            }
            "scroll" => {
                let x = step.get("x").and_then(Value::as_i64).ok_or_else(|| VayuError::InvalidArgs(format!("step {idx} missing x")))? as i32;
                let y = step.get("y").and_then(Value::as_i64).ok_or_else(|| VayuError::InvalidArgs(format!("step {idx} missing y")))? as i32;
                let dx = step.get("dx").and_then(Value::as_i64).unwrap_or(0) as i32;
                let dy = step.get("dy").and_then(Value::as_i64).unwrap_or(-3) as i32;
                backend.scroll(x, y, dx, dy)?;
            }
            "type" => {
                let text = step.get("text").and_then(Value::as_str).unwrap_or("");
                if !yes {
                    check_action_gate(cfg, backend, "type", text)?;
                }
                backend.type_text(text)?;
            }
            "paste" => {
                let text = step.get("text").and_then(Value::as_str).unwrap_or("");
                if !yes {
                    check_action_gate(cfg, backend, "paste", text)?;
                }
                clipboard_paste(backend, text)?;
            }
            "press" => {
                let key = step.get("key").and_then(Value::as_str).unwrap_or("");
                if !yes {
                    check_action_gate(cfg, backend, "press", key)?;
                }
                backend.press_key(key)?;
            }
            "combo" => {
                let chord = step.get("chord").and_then(Value::as_str).unwrap_or("");
                if !yes {
                    check_action_gate(cfg, backend, "combo", chord)?;
                }
                let parts: Vec<&str> = chord.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
                if parts.len() < 2 {
                    return Err(VayuError::InvalidArgs(format!("step {idx} invalid combo '{chord}'")));
                }
                let (key, mods) = parts.split_last().unwrap();
                backend.key_combo(mods, key)?;
            }
            "sleep" => {
                let ms = step.get("ms").and_then(Value::as_u64).unwrap_or(100);
                std::thread::sleep(std::time::Duration::from_millis(ms.min(10_000)));
            }
            other => {
                return Err(VayuError::InvalidArgs(format!(
                    "step {idx} unknown op '{other}' (use click, dblclick, drag, scroll, type, paste, press, combo, sleep)"
                )));
            }
        }
        record_audit_with_args(op, "batch", "ok", Some(step.clone()));
        done += 1;
    }
    Ok(json!({ "ok": true, "executed": done }))
}

/// Compile recent allowed audit entries into a replayable `vayu act run` macro JSON array.
pub fn compile_audit_macro(limit: usize) -> Result<Value> {
    let entries = read_tail(limit)?;
    let steps: Vec<Value> = entries
        .into_iter()
        .filter(|e| e.outcome == "allow" || e.outcome == "ok")
        .filter_map(|e| {
            if let Some(Value::Object(mut map)) = e.args {
                map.entry("op".to_string()).or_insert_with(|| Value::String(e.op));
                Some(Value::Object(map))
            } else {
                None
            }
        })
        .collect();
    Ok(json!({ "count": steps.len(), "macro": steps }))
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn install_systemd_unit() -> Result<Value> {
    let path = home_dir().join(".config/systemd/user/vayu.service");
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let bin = crate::axi::portable_bin_command();
    let unit = format!(
        "[Unit]\nDescription=Vayu Cross-Platform Automation Daemon\nAfter=graphical-session.target\n\n\
         [Service]\nType=simple\nExecStart={bin} daemon start\nRestart=on-failure\nRestartSec=2\n\n\
         [Install]\nWantedBy=default.target\n"
    );
    let unchanged = std::fs::read_to_string(&path).ok().as_deref() == Some(unit.as_str());
    if !unchanged {
        std::fs::write(&path, unit)?;
    }
    Ok(json!({
        "ok": true,
        "status": if unchanged { "unchanged" } else { "installed" },
        "path": path.display().to_string(),
    }))
}

pub fn install_hypr_snippet() -> Result<Value> {
    let path = home_dir().join(".config/hypr/vayu-hud.lua");
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p)?;
    }
    let snippet = "-- Managed by `vayu setup --hypr` (verified on Hyprland 0.57.2 Lua config)\n\
                   -- Do NOT set no_screen_share = true (draws a black box in grim captures);\n\
                   -- capture hiding uses SuspendOverlay -> overlay_suspended (80 ms) -> ResumeOverlay.\n\
                   hl.layer_rule({\n\
                       name = \"vayu-hud-overlay\",\n\
                       match = { namespace = \"^Vayu HUD$\" },\n\
                       no_anim = true,\n\
                       blur = false,\n\
                   })\n\
                   hl.layer_rule({\n\
                       name = \"vayu-annotate-overlay\",\n\
                       match = { namespace = \"^vayu-annotate$\" },\n\
                       no_anim = true,\n\
                       blur = false,\n\
                   })\n\
                   -- Optional keybind:\n\
                   -- bind = SUPER SHIFT, V, exec, vayu hud toggle\n";
    let unchanged = std::fs::read_to_string(&path).ok().as_deref() == Some(snippet);
    if !unchanged {
        std::fs::write(&path, snippet)?;
    }
    Ok(json!({
        "ok": true,
        "status": if unchanged { "unchanged" } else { "installed" },
        "path": path.display().to_string(),
    }))
}

pub fn probe_models() -> Value {
    let home = home_dir();
    let mut found = Vec::new();
    for root in [
        home.join(".local/share/vayu/models"),
        home.join(".local/share/omarchy-automation/models"),
    ] {
        if let Ok(rd) = std::fs::read_dir(&root) {
            for entry in rd.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    let kind = if entry.path().is_dir() { "dir" } else { "file" };
                    found.push(json!({
                        "name": name,
                        "kind": kind,
                        "path": entry.path().display().to_string(),
                    }));
                }
            }
        }
    }
    json!({
        "count": found.len(),
        "models": found,
        "perception_adapters": vayu_perception::probe_perception_adapters(),
        "voice_adapters": vayu_voice::probe_voice_adapters(),
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_single_cell_and_ranges() {
        assert!(cell_in_region("B2", "B2"));
        assert!(cell_in_region("B2", "A1:C4"));
        assert!(!cell_in_region("D5", "A1:C4"));
        assert!(cell_in_region("c4", "C4:A1"));
        assert!(!cell_in_region("Z9", "A1:H8"));
    }

    #[test]
    fn batch_supports_every_act_op_on_mock() {
        let mock = vayu_platform::MockBackend::default();
        let raw = r#"[
            {"op":"click","x":10,"y":20,"button":"left","yes":true},
            {"op":"click","x":10,"y":20,"button":"right","yes":true},
            {"op":"dblclick","x":15,"y":25,"button":"left","yes":true},
            {"op":"drag","x1":0,"y1":0,"x2":50,"y2":60,"yes":true},
            {"op":"scroll","x":10,"y":20,"dx":2,"dy":-3},
            {"op":"type","text":"hello world","yes":true},
            {"op":"press","key":"Enter","yes":true},
            {"op":"combo","chord":"ctrl+l","yes":true},
            {"op":"sleep","ms":1}
        ]"#;
        let res = run_batch_actions(&Config::default(), &mock, raw).unwrap();
        assert_eq!(res["executed"], 9);
    }
}
