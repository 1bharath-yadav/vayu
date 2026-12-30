//! Unix-socket HUD/annotation event listener and fire-and-forget daemon replies.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::OverlayHandle;
use serde::Deserialize;

use crate::annotate::{AnnotateItem, SharedAnnotate};
use crate::hud;
use crate::hud_shell::{AnnotateState, ConfirmPrompt, HudState, MAX_LEVELS, SharedHud};
use crate::models;
use crate::rpc::{self};
use crate::swarm_view::{LinkPulse, WorkerNode};

fn default_ui_ttl_ms() -> u64 {
    5000
}

#[cfg(all(unix, not(target_os = "android")))]
fn socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("vayu.sock")
}

#[cfg(all(unix, not(target_os = "android")))]
fn read_config_auth_token(raw: &str) -> String {
    let mut in_daemon = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_daemon = trimmed == "[daemon]";
            continue;
        }
        if in_daemon
            && let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == "auth_token"
        {
            return v.trim().trim_matches('"').trim_matches('\'').trim().to_string();
        }
    }
    String::new()
}

#[cfg(all(unix, not(target_os = "android")))]
fn resolve_hud_token() -> String {
    let ui_tok = models::UiPrefs::load().token.trim().to_string();
    if !ui_tok.is_empty() {
        return ui_tok;
    }
    if let Some(home) = std::env::var_os("HOME") {
        let cfg_path = PathBuf::from(home).join(".config/vayu/config.toml");
        if let Ok(raw) = std::fs::read_to_string(cfg_path) {
            return read_config_auth_token(&raw);
        }
    }
    String::new()
}

#[cfg(all(unix, not(target_os = "android")))]
fn build_subscribe_payload(token: &str) -> Vec<u8> {
    let mut req = serde_json::json!({ "id": "ui", "method": "subscribe", "params": {} });
    if !token.trim().is_empty() {
        req["token"] = serde_json::Value::String(token.trim().to_string());
    }
    let mut bytes = serde_json::to_vec(&req).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

#[cfg(all(unix, not(target_os = "android")))]
pub(super) fn send_daemon_fire_and_forget(method: &'static str, params: serde_json::Value, delay_ms: u64) {
    let tok = resolve_hud_token();
    std::thread::spawn(move || {
        use std::os::unix::net::UnixStream;
        if delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(delay_ms));
        }
        if let Ok(mut stream) = UnixStream::connect(socket_path()) {
            let _ = stream.set_write_timeout(Some(Duration::from_millis(60)));
            let mut req = serde_json::json!({ "id": "ui-ack", "method": method, "params": params });
            if !tok.is_empty() {
                req["token"] = serde_json::Value::String(tok);
            }
            if let Ok(mut bytes) = serde_json::to_vec(&req) {
                bytes.push(b'\n');
                let _ = stream.write_all(&bytes);
                let _ = stream.flush();
            }
        }
    });
}

#[cfg(all(unix, not(target_os = "android")))]
pub(super) fn send_daemon_live_toggle(shared: Arc<Mutex<SharedHud>>, method: &'static str) {
    let tok = resolve_hud_token();
    std::thread::spawn(move || {
        use std::os::unix::net::UnixStream;
        let err_msg = match UnixStream::connect(socket_path()) {
            Ok(mut stream) => {
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
                let mut req = serde_json::json!({ "id": "hud-live", "method": method, "params": {} });
                if !tok.is_empty() {
                    req["token"] = serde_json::Value::String(tok);
                }
                match serde_json::to_vec(&req) {
                    Ok(mut bytes) => {
                        bytes.push(b'\n');
                        if let Err(e) = stream.write_all(&bytes).and_then(|()| stream.flush()) {
                            Some(format!("Live request failed: {e}"))
                        } else {
                            let mut line = String::new();
                            if BufReader::new(stream).read_line(&mut line).is_ok()
                                && let Ok(resp) = serde_json::from_str::<serde_json::Value>(line.trim())
                                && resp.get("ok").and_then(serde_json::Value::as_bool) == Some(false)
                            {
                                resp.pointer("/error/message")
                                    .and_then(serde_json::Value::as_str)
                                    .map(|m| m.to_string())
                            } else {
                                None
                            }
                        }
                    }
                    Err(e) => Some(format!("Live request encode failed: {e}")),
                }
            }
            Err(e) => Some(format!("Daemon offline: {e}")),
        };
        if let Some(msg) = err_msg
            && let Ok(mut st) = shared.lock()
        {
            st.reply_text = msg;
        }
    });
}

#[cfg(any(not(unix), target_os = "android"))]
pub(super) fn send_daemon_live_toggle(_shared: Arc<Mutex<SharedHud>>, _method: &'static str) {}

#[cfg(any(not(unix), target_os = "android"))]
pub(super) fn send_daemon_fire_and_forget(_method: &'static str, _params: serde_json::Value, _delay_ms: u64) {}

#[cfg(all(unix, not(target_os = "android")))]
pub(super) fn spawn_hud_listener(
    shared: Arc<Mutex<SharedHud>>,
    shared_ann: Arc<Mutex<SharedAnnotate>>,
    shared_levels: Arc<Mutex<Vec<f32>>>,
    ui_ev_tx: Option<std::sync::mpsc::Sender<rpc::UiEvent>>,
    overlay_handle: Option<OverlayHandle<HudState>>,
    ann_handles: Vec<OverlayHandle<AnnotateState>>,
) {
    use std::os::unix::net::UnixStream;
    std::thread::spawn(move || loop {
        let sub_payload = build_subscribe_payload(&resolve_hud_token());
        if let Ok(mut stream) = UnixStream::connect(socket_path())
            && stream.write_all(&sub_payload).is_ok()
        {
            let _ = stream.flush();
            for line in BufReader::new(stream).lines().map_while(|r| r.ok()) {
                if let Ok(ev) = serde_json::from_str::<IncomingEvent>(line.trim()) {
                    let mut hide_change = None;
                    let mut clear_levels = false;
                    let mut push_level = None;
                    let mut wake_ann = false;
                    let mut wake_hud = true;
                    match ev {
                        IncomingEvent::DrawOverlay { id, kind, x, y, w, h, label, color, ttl_ms } => {
                            if let Ok(mut a) = shared_ann.lock() {
                                let k = if kind.is_empty() { "box".into() } else { kind };
                                a.apply_draw(AnnotateItem { id, kind: k, x, y, w, h, label, color, expires_at: None }, ttl_ms);
                            }
                            wake_ann = true;
                            wake_hud = false;
                        }
                        IncomingEvent::ClearOverlay { id } => {
                            if let Ok(mut a) = shared_ann.lock() {
                                a.apply_clear(id.as_deref());
                            }
                            wake_ann = true;
                            wake_hud = false;
                        }
                        IncomingEvent::SuspendOverlay { ack_id } => {
                            let immediate_ack = shared_ann.lock().ok().is_some_and(|mut a| a.suspend(ack_id));
                            if immediate_ack {
                                send_daemon_fire_and_forget("overlay_suspended", serde_json::json!({ "ack_id": ack_id }), 0);
                            } else {
                                wake_ann = true;
                            }
                            wake_hud = false;
                        }
                        IncomingEvent::ResumeOverlay => {
                            if let Ok(mut a) = shared_ann.lock() {
                                a.resume();
                            }
                            wake_ann = true;
                            wake_hud = false;
                        }
                        other_ev => {
                            if let Ok(mut st) = shared.lock() {
                                match other_ev {
                                    IncomingEvent::State { voice, text, user_text } => {
                                        st.voice = voice;
                                        if hud::is_displayable_pill_text(&user_text) { st.user_text = user_text; }
                                        if hud::is_displayable_pill_text(&text) { st.reply_text = text; }
                                        else if !hud::is_active_voice(&st.voice) { st.user_text.clear(); st.reply_text.clear(); }
                                        if !hud::is_active_voice(&st.voice) && !st.levels.is_empty() {
                                            st.levels.clear();
                                            st.level_seq += 1;
                                            clear_levels = true;
                                        }
                                    }
                                    IncomingEvent::Swarm { workers } => st.workers = workers,
                                    IncomingEvent::SwarmLink { from, to } => {
                                        let t = st.clock;
                                        st.pulses.push(LinkPulse { from, to, started_at: t });
                                        st.pulses.retain(|p| (t - p.started_at) < 2.2);
                                    }
                                    IncomingEvent::HudHidden { hide } => if st.hidden != hide { st.hidden = hide; hide_change = Some(hide); },
                                    IncomingEvent::Level { value } => {
                                        let v = value.clamp(0.0, 1.0);
                                        st.levels.push(v);
                                        if st.levels.len() > MAX_LEVELS {
                                            let drop_n = st.levels.len() - MAX_LEVELS;
                                            st.levels.drain(..drop_n);
                                        }
                                        st.level_seq += 1;
                                        push_level = Some(v);
                                    }
                                    IncomingEvent::ConfirmRequest { req_id, summary, reason, confirm_id, expires_at_ms, tool, target, kind, options } => {
                                        let _ = expires_at_ms;
                                        st.confirm = Some(ConfirmPrompt {
                                            req_id: req_id.clone(),
                                            summary: summary.clone(),
                                            reason: reason.clone(),
                                            confirm_id: confirm_id.clone(),
                                            tool: tool.clone(),
                                            target: target.clone(),
                                            kind: kind.clone(),
                                            options: options.clone(),
                                        });
                                        if let Some(tx) = &ui_ev_tx {
                                            let _ = tx.send(rpc::UiEvent::ConfirmRequest {
                                                req_id,
                                                summary,
                                                reason,
                                                confirm_id,
                                                tool,
                                                target,
                                                kind,
                                                options,
                                            });
                                        }
                                        if st.hidden {
                                            st.hidden = false;
                                            hide_change = Some(false);
                                        }
                                    }
                                    IncomingEvent::ConfirmResolved { req_id, .. } => {
                                        if st.confirm.as_ref().is_some_and(|c| c.req_id == req_id) {
                                            st.confirm = None;
                                        }
                                        if let Some(tx) = &ui_ev_tx {
                                            let _ = tx.send(rpc::UiEvent::ConfirmResolved { req_id });
                                        }
                                    }
                                    IncomingEvent::LiveTranscript { turn_id, role, text, is_final } => {
                                        if !text.trim().is_empty() {
                                            if role.eq_ignore_ascii_case("user") {
                                                st.user_text = text.clone();
                                            } else {
                                                st.reply_text = text.clone();
                                            }
                                            if let Some(tx) = &ui_ev_tx {
                                                let _ = tx.send(rpc::UiEvent::LiveTranscript {
                                                    turn_id,
                                                    role,
                                                    text,
                                                    is_final,
                                                });
                                            }
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    if clear_levels && let Ok(mut lv) = shared_levels.lock() {
                        lv.clear();
                    }
                    if let Some(v) = push_level && let Ok(mut lv) = shared_levels.lock() {
                        lv.push(v);
                        if lv.len() > MAX_LEVELS {
                            let drop_n = lv.len() - MAX_LEVELS;
                            lv.drain(..drop_n);
                        }
                    }
                    if wake_ann {
                        for ah in &ann_handles {
                            ah.update(|_, tx| tx.instant());
                        }
                    }
                    if wake_hud && let Some(handle) = &overlay_handle {
                        match hide_change {
                            Some(true) => {
                                eprintln!("vayu-hud: hidden by daemon state (run `vayu hud show` to reveal)");
                                handle.hide();
                            }
                            Some(false) => handle.show(),
                            None => handle.update(|_, tx| tx.animated()),
                        }
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    });
}

#[cfg(any(not(unix), target_os = "android"))]
pub(super) fn spawn_hud_listener(
    _: Arc<Mutex<SharedHud>>,
    _: Arc<Mutex<SharedAnnotate>>,
    _: Arc<Mutex<Vec<f32>>>,
    _: Option<std::sync::mpsc::Sender<rpc::UiEvent>>,
    _: Option<OverlayHandle<HudState>>,
    _: Vec<OverlayHandle<AnnotateState>>,
) {}


#[derive(Debug, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum IncomingEvent {
    State { voice: String, #[serde(default)] text: String, #[serde(default)] user_text: String },
    Swarm { workers: Vec<WorkerNode> },
    SwarmLink { from: String, to: String },
    HudHidden { hide: bool },
    Level { value: f32 },
    DrawOverlay {
        id: String,
        #[serde(default)] kind: String,
        x: f32,
        y: f32,
        #[serde(default)] w: f32,
        #[serde(default)] h: f32,
        #[serde(default)] label: String,
        #[serde(default)] color: String,
        #[serde(default = "default_ui_ttl_ms")] ttl_ms: u64,
    },
    ClearOverlay {
        #[serde(default)] id: Option<String>,
    },
    SuspendOverlay {
        ack_id: u64,
    },
    ResumeOverlay,
    ConfirmRequest {
        req_id: String,
        summary: String,
        #[serde(default)] reason: String,
        #[serde(default)] confirm_id: Option<String>,
        #[serde(default)] expires_at_ms: Option<u64>,
        #[serde(default)] tool: Option<String>,
        #[serde(default)] target: Option<String>,
        #[serde(default)] kind: Option<String>,
        #[serde(default)] options: Vec<String>,
    },
    ConfirmResolved {
        req_id: String,
    },
    LiveTranscript {
        #[serde(default)] turn_id: u64,
        #[serde(default)] role: String,
        #[serde(default)] text: String,
        #[serde(default)] is_final: bool,
    },
    #[serde(other)]
    Other,
}

#[cfg(all(test, unix, not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn subscribe_payload_includes_bearer_token_and_reads_config_toml() {
        let with_tok: serde_json::Value =
            serde_json::from_slice(&build_subscribe_payload("abc123")).unwrap();
        assert_eq!(with_tok["method"], "subscribe");
        assert_eq!(with_tok["token"], "abc123");

        let without_tok: serde_json::Value =
            serde_json::from_slice(&build_subscribe_payload("   ")).unwrap();
        assert!(without_tok.get("token").is_none());

        let parsed = read_config_auth_token(
            "[live]\nprovider = \"gemini\"\n[daemon]\nauth_token = \"tok_xyz\"\n",
        );
        assert_eq!(parsed, "tok_xyz");
    }
}


