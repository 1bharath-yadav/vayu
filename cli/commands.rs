//! TOON/JSON command printers and safety-gated action runners for the `vayu` CLI.

use serde_json::{Value, json};
use vayu_core::{Config, Result, SafetyPolicy, VayuError, format_toon};
use vayu_core::safety::GateAction;
use vayu_platform::PlatformBackend;

pub fn print_output(value: &Value, as_json: bool) {
    if as_json {
        println!("{}", serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".into()));
    } else {
        println!("{}", format_toon(value, &[]));
    }
}

pub fn check_action_gate(cfg: &Config, backend: &dyn PlatformBackend, cmd: &str, text: &str) -> Result<()> {
    let (app, title) = backend
        .list_windows()
        .ok()
        .and_then(|ws| ws.into_iter().find(|w| w.focused))
        .map(|w| (w.app, w.title))
        .unwrap_or_default();
    let decision = SafetyPolicy::new(cfg.gate.clone()).evaluate(&app, &title, cmd, text);
    match decision.action {
        GateAction::Allow => Ok(()),
        GateAction::Ask => Err(VayuError::Denied(format!(
            "confirmation required ({}) — pass --yes only when explicitly approved",
            decision.reason
        ))),
        GateAction::Deny => Err(VayuError::Denied(decision.reason)),
    }
}

pub fn windows_payload(backend: &dyn PlatformBackend) -> Result<Value> {
    let wins = backend.list_windows()?;
    let active_ws = backend.active_workspace().ok().flatten().unwrap_or_default();
    let rows: Vec<Value> = wins
        .iter()
        .map(|w| {
            json!({
                "id": w.id,
                "app": w.app,
                "title": w.title,
                "ws": w.workspace,
                "focused": w.focused,
            })
        })
        .collect();
    Ok(json!({
        "platform": backend.name(),
        "active_ws": active_ws,
        "count": rows.len(),
        "windows": rows,
    }))
}
