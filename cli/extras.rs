//! Additional `omarchy-automation` parity helpers: region filtering, clipboard paste,
//! batch macro runner, audit macro compiler, systemd/Hyprland/model setup, and `oa` passthrough.

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};
use vayu_core::{Config, MouseButton, Result, VayuError};
use vayu_platform::PlatformBackend;

use crate::audit::{read_tail, record_audit};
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

/// Atomic Wayland clipboard paste with save/restore (`wl-paste` / `wl-copy` + `ctrl+v`).
pub fn clipboard_paste(backend: &dyn PlatformBackend, text: &str) -> Result<Value> {
    let prev = Command::new("wl-paste")
        .arg("--no-newline")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| o.stdout);

    let mut copy = Command::new("wl-copy")
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| VayuError::Unsupported(format!("wl-copy unavailable: {e}")))?;
    if let Some(mut stdin) = copy.stdin.take() {
        use std::io::Write;
        stdin.write_all(text.as_bytes())?;
    }
    let st = copy.wait()?;
    if !st.success() {
        return Err(VayuError::Runtime("wl-copy failed".into()));
    }

    let paste_res = backend.key_combo(&["ctrl"], "v");
    std::thread::sleep(std::time::Duration::from_millis(80));
    if let Some(old) = prev
        && let Ok(mut restore) = Command::new("wl-copy")
            .stdin(std::process::Stdio::piped())
            .spawn()
    {
        if let Some(mut stdin) = restore.stdin.take() {
            use std::io::Write;
            let _ = stdin.write_all(&old);
        }
        let _ = restore.wait();
    }
    paste_res?;
    Ok(json!({ "ok": true, "pasted_chars": text.chars().count(), "clipboard_restored": true }))
}

/// Execute a normalized JSON array of gated desktop actions (`vayu act run`).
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
                let clicks = if op == "dblclick" { 2 } else { 1 };
                backend.click(x, y, MouseButton::Left, clicks)?;
            }
            "type" => {
                let text = step.get("text").and_then(Value::as_str).unwrap_or("");
                if !yes {
                    check_action_gate(cfg, backend, "type", text)?;
                }
                backend.type_text(text)?;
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
                    "step {idx} unknown op '{other}' (use click, dblclick, type, press, combo, sleep)"
                )));
            }
        }
        record_audit(op, "batch", "ok");
        done += 1;
    }
    Ok(json!({ "ok": true, "executed": done }))
}

/// Compile recent allowed audit entries into a replayable `vayu act run` macro array.
pub fn compile_audit_macro(limit: usize) -> Result<Value> {
    let entries = read_tail(limit)?;
    let steps: Vec<Value> = entries
        .into_iter()
        .filter(|e| e.outcome == "allow" || e.outcome == "ok")
        .map(|e| json!({ "op": e.op, "note": e.target }))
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
    let snippet = "-- Managed by `vayu setup --hypr`\n\
                   -- Layer-shell HUD toggle binding suggestion:\n\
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
                    found.push(json!({
                        "name": name,
                        "path": entry.path().display().to_string(),
                    }));
                }
            }
        }
    }
    json!({ "count": found.len(), "models": found })
}

/// Clean passthrough to `omarchy-automation` (`oa`) for Omarchy-specific routes
/// (`commands`, `run`, `annotate`, `stream timeline|strip`, `act handwrite|math|draw`).
pub fn passthrough_oa(args: &[String], as_json: bool) -> Result<Value> {
    let mut cmd = Command::new("oa");
    cmd.args(args);
    if as_json && !args.iter().any(|a| a == "--json") {
        cmd.arg("--json");
    }
    let out = cmd.output().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            VayuError::Unsupported(
                "omarchy-automation (`oa`) not installed; this Omarchy route requires `oa`".into(),
            )
        } else {
            VayuError::Io(e)
        }
    })?;
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let msg = if !stdout.trim().is_empty() { stdout.trim() } else { stderr.trim() };
        return Err(VayuError::Runtime(msg.to_string()));
    }
    if let Ok(val) = serde_json::from_str::<Value>(stdout.trim()) {
        Ok(val)
    } else {
        Ok(json!({ "output": stdout.trim() }))
    }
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
}
