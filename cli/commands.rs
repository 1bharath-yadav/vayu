//! TOON/JSON command printers, AXI home dashboard, and safety-gated action runners.

use serde_json::{Value, json};
use vayu_core::config::runtime_socket_path;
use vayu_core::safety::GateAction;
use vayu_core::{Config, Result, SafetyPolicy, VayuError, format_toon};
use vayu_platform::PlatformBackend;
use vayu_swarm::SwarmManager;
use vayu_voice::probe_providers;

use crate::audit::record_audit;
use crate::axi::{display_bin_path, project_fields};
use crate::daemon;

pub fn print_output_with_help(value: &Value, helps: &[&str], as_json: bool) {
    if as_json {
        let mut out = value.clone();
        if !helps.is_empty()
            && let Some(obj) = out.as_object_mut()
        {
            obj.insert("help".into(), json!(helps));
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".into())
        );
    } else {
        print!("{}", format_toon(value, helps));
    }
}

fn enforce_gate_decision(
    decision: vayu_core::GateDecision,
    cmd: &str,
    app: &str,
    skip_ask: bool,
) -> Result<()> {
    match decision.action {
        GateAction::Allow => {
            record_audit(cmd, app, "allow");
            Ok(())
        }
        GateAction::Ask if skip_ask => {
            record_audit(cmd, app, "ask_approved_yes");
            Ok(())
        }
        GateAction::Ask => {
            record_audit(cmd, app, "ask_denied");
            Err(VayuError::Denied(format!(
                "confirmation required ({}) — pass --yes only when explicitly approved",
                decision.reason
            )))
        }
        GateAction::Deny => {
            record_audit(cmd, app, "deny");
            Err(VayuError::Denied(decision.reason))
        }
    }
}

pub fn check_action_gate(
    cfg: &Config,
    backend: &dyn PlatformBackend,
    cmd: &str,
    text: &str,
) -> Result<()> {
    check_action_gate_opt(cfg, backend, cmd, text, false)
}

/// Evaluate the safety gate; when `skip_ask` is true (`--yes`), bypasses only `Ask`, never `Deny`.
pub fn check_action_gate_opt(
    cfg: &Config,
    backend: &dyn PlatformBackend,
    cmd: &str,
    text: &str,
    skip_ask: bool,
) -> Result<()> {
    let (app, title) = backend
        .list_windows()
        .ok()
        .and_then(|ws| ws.into_iter().find(|w| w.focused))
        .map(|w| (w.app, w.title))
        .unwrap_or_default();
    let decision = SafetyPolicy::new(cfg.gate.clone()).evaluate(&app, &title, cmd, text);
    enforce_gate_decision(decision, cmd, &app, skip_ask)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yes_skips_ask_but_never_deny() {
        let pol = SafetyPolicy::new(Config::default().gate);
        let deny = pol.evaluate("1Password", "Vault", "click", "");
        assert!(enforce_gate_decision(deny.clone(), "click", "1Password", false).is_err());
        assert!(enforce_gate_decision(deny, "click", "1Password", true).is_err());

        let ask = pol.evaluate("Foot", "Shell", "combo", "ctrl+alt+del");
        assert!(enforce_gate_decision(ask.clone(), "combo", "Foot", false).is_err());
        assert!(enforce_gate_decision(ask, "combo", "Foot", true).is_ok());
    }
}

pub fn windows_payload(backend: &dyn PlatformBackend, fields: Option<&str>) -> Result<Value> {
    let wins = backend.list_windows()?;
    let active_ws = backend.active_workspace().ok().flatten().unwrap_or_default();
    if wins.is_empty() {
        return Ok(json!({
            "platform": backend.name(),
            "active_ws": active_ws,
            "count": 0,
            "windows": "0 open windows found",
        }));
    }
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
    let total = rows.len();
    let projected = project_fields(rows, fields);
    Ok(json!({
        "platform": backend.name(),
        "active_ws": active_ws,
        "count": total,
        "windows": projected,
    }))
}

pub fn home_status_payload(cfg: &Config, backend: &dyn PlatformBackend) -> Value {
    let wins = backend.list_windows().unwrap_or_default();
    let active_ws = backend.active_workspace().ok().flatten().unwrap_or_default();
    let sock = runtime_socket_path();
    let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
    let daemon_running = daemon::call_daemon("ping", json!({}), tok)
        .map(|r| r.ok)
        .unwrap_or(false);
    let (swarm_backend, worker_count) = match SwarmManager::new(cfg.swarm.clone()) {
        Ok(mut m) => {
            let st = m.server_status();
            let count = m.list().len();
            (st.backend, count)
        }
        Err(_) => ("unavailable".into(), 0),
    };
    let voice = probe_providers(cfg);

    json!({
        "bin": display_bin_path(),
        "description": "Cross-platform Rust desktop automation, swarm orchestration, and floating HUD CLI",
        "platform": backend.name(),
        "active_ws": active_ws,
        "windows": wins.len(),
        "daemon": if daemon_running { "running" } else { "stopped" },
        "socket": sock.display().to_string(),
        "swarm_backend": swarm_backend,
        "swarm_workers": worker_count,
        "voice_stt": voice.stt,
        "voice_tts": voice.tts,
    })
}
