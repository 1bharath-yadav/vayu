//! Async daemon stream handler, voice/prompt RPC runners, and overlay capture synchronization.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{Mutex, oneshot};
use vayu_core::fsm::VoicePhase;
use vayu_core::protocol::{HudEvent, RpcRequest, RpcResponse};

use crate::daemon::{DaemonState, MAX_RPC_LINE_BYTES, SUSPEND_ACK_TIMEOUT_MS, dispatch_rpc};
use crate::daemon_config::*;

/// Expose only bubble clients and safe prompt/voice streams over TCP.
pub(crate) fn tcp_method_allowed(method: &str) -> bool {
    !matches!(method, "pair_code")
        && (matches!(method, "subscribe" | "speak" | "prompt")
            || vayu_platform::android::is_bubble_method_allowed(method))
}

static NEXT_APPROVAL_REQ_ID: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

pub(crate) fn next_approval_req_id() -> String {
    let seq = NEXT_APPROVAL_REQ_ID.fetch_add(1, Ordering::Relaxed);
    format!("ag-cf-{}-{seq}", crate::sessions::now_ms())
}

pub async fn suspend_overlay_for_capture(state: &Arc<Mutex<DaemonState>>) -> (Option<u64>, bool) {
    let (ack_id, rx) = {
        let mut st = state.lock().await;
        if !st.has_active_annotations() {
            return (None, false);
        }
        st.suspend_ack_seq = st.suspend_ack_seq.wrapping_add(1).max(1);
        let id = st.suspend_ack_seq;
        let (tx, rx) = oneshot::channel();
        st.pending_suspend_acks.insert(id, tx);
        let _ = st.tx.send(HudEvent::SuspendOverlay { ack_id: id });
        (id, rx)
    };
    match tokio::time::timeout(Duration::from_millis(SUSPEND_ACK_TIMEOUT_MS), rx).await {
        Ok(Ok(())) => (Some(ack_id), false),
        _ => {
            let mut st = state.lock().await;
            st.pending_suspend_acks.remove(&ack_id);
            (Some(ack_id), true)
        }
    }
}

pub async fn resume_overlay_after_capture(state: &Arc<Mutex<DaemonState>>, ack_id: Option<u64>) {
    if ack_id.is_some() {
        let st = state.lock().await;
        let _ = st.tx.send(HudEvent::ResumeOverlay);
    }
}

#[allow(dead_code)]
pub async fn with_overlay_suspended<F, Fut, T>(state: &Arc<Mutex<DaemonState>>, capture: F) -> T
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let (ack_id, _) = suspend_overlay_for_capture(state).await;
    let out = capture().await;
    resume_overlay_after_capture(state, ack_id).await;
    out
}

pub(crate) async fn handle_stream<R, W>(
    reader: R,
    mut writer: W,
    state: Arc<Mutex<DaemonState>>,
    is_tcp: bool,
) where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let mut buf_reader = BufReader::new(reader);
    loop {
        let mut line = String::new();
        let n = match tokio::io::AsyncReadExt::take(&mut buf_reader, (MAX_RPC_LINE_BYTES + 1) as u64)
            .read_line(&mut line)
            .await
        {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if n > MAX_RPC_LINE_BYTES && !line.ends_with('\n') {
            let resp = RpcResponse::err(
                "?",
                "invalid_args",
                format!("request exceeds {MAX_RPC_LINE_BYTES} byte limit"),
                None,
            );
            let _ = write_json_line(&mut writer, &resp).await;
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: RpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let resp = RpcResponse::err("?", "invalid_json", e.to_string(), None);
                if write_json_line(&mut writer, &resp).await.is_err() {
                    break;
                }
                continue;
            }
        };

        if is_tcp {
            let token_ok = if req.method == "pair_exchange" {
                // Pair exchange authenticates with a short-lived, single-use code
                // and is rate limited in the RPC handler. It is the only bootstrap
                // request allowed without an existing bearer token.
                true
            } else {
                let st = state.lock().await;
                verify_tcp_token(&st.cfg, req.token.as_deref())
            };
            if !token_ok {
                let resp = RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None);
                if write_json_line(&mut writer, &resp).await.is_err() { break; }
                continue;
            }
            if !tcp_method_allowed(&req.method) {
                let resp = RpcResponse::err(&req.id, "forbidden_tcp", "method is not available over TCP", None);
                if write_json_line(&mut writer, &resp).await.is_err() { break; }
                continue;
            }
        }

        if req.method == "subscribe" {
            let token_ok = {
                let st = state.lock().await;
                verify_token(&st.cfg, req.token.as_deref())
            };
            if !token_ok {
                let resp = RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None);
                let _ = write_json_line(&mut writer, &resp).await;
                continue;
            }
            let (mut rx, init_state, init_workers, init_hidden) = {
                let st = state.lock().await;
                let s = HudEvent::State {
                    session: st.session.clone(),
                    voice: voice_state_str(st.fsm.state).into(),
                    phase: voice_phase_str(st.fsm.phase).into(),
                    ducked: st.ducked,
                    turn_id: st.fsm.turn_id,
                    text: st.last_text.clone(),
                    user_text: String::new(),
                    hub_seq: st.hub_seq,
                };
                let w = load_swarm_nodes_for_session(&st.cfg, &st.session);
                (st.tx.subscribe(), s, w, st.hud_hidden)
            };
            if write_json_line(&mut writer, &init_state).await.is_err() {
                break;
            }
            if !init_workers.is_empty()
                && write_json_line(&mut writer, &HudEvent::Swarm { workers: init_workers })
                    .await
                    .is_err()
            {
                break;
            }
            if write_json_line(&mut writer, &HudEvent::HudHidden { hide: init_hidden })
                .await
                .is_err()
            {
                break;
            }
            while let Ok(ev) = rx.recv().await {
                if write_json_line(&mut writer, &ev).await.is_err() {
                    break;
                }
            }
            break;
        }

        if req.method == "prompt" {
            let want_stream = req.params.get("stream").and_then(Value::as_bool).unwrap_or(false);
            let resp = if want_stream {
                let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel::<crate::agent_stream::AgentEvent>();
                let req_id = req.id.clone();
                let prompt_fut = handle_prompt_rpc(&state, &req, is_tcp, Some(ev_tx));
                tokio::pin!(prompt_fut);
                let mut write_err = false;
                let mut rx_open = true;
                let final_resp = loop {
                    tokio::select! {
                        maybe_ev = ev_rx.recv(), if rx_open => {
                            match maybe_ev {
                                Some(aev) => {
                                    let ev = aev.to_wire_json(&req_id);
                                    if write_json_line(&mut writer, &ev).await.is_err() {
                                        write_err = true;
                                    }
                                }
                                None => rx_open = false,
                            }
                        }
                        res = &mut prompt_fut => break res,
                    }
                };
                if write_err {
                    break;
                }
                while let Ok(aev) = ev_rx.try_recv() {
                    let ev = aev.to_wire_json(&req_id);
                    if write_json_line(&mut writer, &ev).await.is_err() {
                        break;
                    }
                }
                final_resp
            } else {
                handle_prompt_rpc(&state, &req, is_tcp, None).await
            };
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "listen" && req.params.get("record").and_then(Value::as_bool).unwrap_or(false) {
            let resp = handle_listen_rpc(&state, &req, is_tcp).await;
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "speak" {
            let resp = handle_speak_rpc(&state, &req, is_tcp).await;
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "live_start" {
            let token_ok = {
                let st = state.lock().await;
                verify_token(&st.cfg, req.token.as_deref())
            };
            let resp = if !token_ok {
                RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None)
            } else {
                match crate::live_runner::start_live_session(&state).await {
                    Ok(v) => RpcResponse::ok(&req.id, v),
                    Err(e) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
                }
            };
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "suspend_overlay" && !is_tcp {
            let token_ok = {
                let st = state.lock().await;
                verify_token(&st.cfg, req.token.as_deref())
            };
            let resp = if !token_ok {
                RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None)
            } else {
                let (ack_id, timed_out) = suspend_overlay_for_capture(&state).await;
                if timed_out {
                    // Fail-open guardrail: ensure ResumeOverlay still fires so UI never stays hidden.
                    resume_overlay_after_capture(&state, ack_id).await;
                }
                RpcResponse::ok(
                    &req.id,
                    json!({
                        "ok": true,
                        "suspended": ack_id.is_some() && !timed_out,
                        "ack_id": ack_id,
                        "timed_out": timed_out,
                    }),
                )
            };
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        if req.method == "check_readiness" {
            let refresh = req.params.get("refresh").and_then(Value::as_bool).unwrap_or(false);
            let (token_ok, cached, cfg_clone) = {
                let st = state.lock().await;
                (
                    verify_token(&st.cfg, req.token.as_deref()),
                    if refresh { None } else { st.readiness_cache.clone() },
                    st.cfg.clone(),
                )
            };
            let resp = if !token_ok {
                RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None)
            } else if let Some(c) = cached {
                RpcResponse::ok(&req.id, c)
            } else {
                // Probe external tools off the RPC lock so vayu.sock stays responsive.
                let probed = tokio::task::spawn_blocking(move || crate::sys_rpc::probe_readiness(&cfg_clone))
                    .await
                    .unwrap_or_else(|e| json!({ "checks": [], "error": e.to_string() }));
                let mut st = state.lock().await;
                st.readiness_cache = Some(probed.clone());
                RpcResponse::ok(&req.id, probed)
            };
            if write_json_line(&mut writer, &resp).await.is_err() {
                break;
            }
            continue;
        }

        let resp = {
            let mut st = state.lock().await;
            dispatch_rpc(&mut st, &req, is_tcp)
        };
        if write_json_line(&mut writer, &resp).await.is_err() {
            break;
        }
    }
}

async fn handle_listen_rpc(
    state: &Arc<Mutex<DaemonState>>,
    req: &RpcRequest,
    _is_tcp: bool,
) -> RpcResponse {
    let (cfg, token_ok) = {
        let st = state.lock().await;
        (st.cfg.clone(), verify_token(&st.cfg, req.token.as_deref()))
    };
    if !token_ok {
        return RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None);
    }
    let provider = req.params.get("stt_provider").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&cfg.voice.stt_provider).to_string();
    let model = req.params.get("stt_model").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(String::from);
    let lang = req.params.get("lang").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&cfg.voice.stt_language).to_string();
    let seconds = req.params.get("seconds").and_then(Value::as_u64).unwrap_or(4).clamp(1, 15) as u32;
    {
        let mut st = state.lock().await;
        let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(VoicePhase::Recording), "Listening…");
        st.last_text = "Listening…".into();
        st.emit_state();
    }
    let level_tx = state.lock().await.tx.clone();
    let p_clone = provider.clone();
    let l_clone = lang.clone();
    let res = tokio::task::spawn_blocking(move || {
        crate::voice_io::record_and_transcribe_with_levels(&cfg, &p_clone, model.as_deref(), &l_clone, seconds, move |value| {
            let _ = level_tx.send(HudEvent::Level { value });
        })
    }).await;
    let mut st = state.lock().await;
    match res {
        Ok(Ok(transcript)) => {
            let trimmed = transcript.trim().to_string();
            let note = if trimmed.is_empty() { "No speech detected".to_string() } else { trimmed.clone() };
            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), &note);
            st.last_text = note.clone();
            st.emit_state();
            RpcResponse::ok(&req.id, json!({ "mic_available": true, "stt_provider": provider, "transcript": trimmed, "text": note }))
        }
        Ok(Err(e)) => {
            let msg = e.to_string();
            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), &msg);
            st.last_text = msg.clone();
            st.emit_state();
            RpcResponse::err(&req.id, e.code(), msg, None)
        }
        Err(e) => {
            let msg = format!("mic task failed: {e}");
            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), &msg);
            st.emit_state();
            RpcResponse::err(&req.id, "runtime", msg, None)
        }
    }
}

async fn handle_speak_rpc(
    state: &Arc<Mutex<DaemonState>>,
    req: &RpcRequest,
    _is_tcp: bool,
) -> RpcResponse {
    let (cfg, token_ok) = {
        let st = state.lock().await;
        (st.cfg.clone(), verify_token(&st.cfg, req.token.as_deref()))
    };
    if !token_ok {
        return RpcResponse::err(&req.id, "unauthorized", "missing or invalid bearer token", None);
    }
    let text = req.params.get("text").and_then(Value::as_str).unwrap_or("").trim().to_string();
    if text.is_empty() {
        return RpcResponse::err(&req.id, "invalid_args", "missing 'text' for speak", None);
    }
    let provider = req.params.get("tts_provider").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&cfg.tts.provider).to_string();
    let model = req.params.get("tts_model").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(String::from);
    let voice = req.params.get("tts_voice").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(String::from);
    let lang = req.params.get("lang").and_then(Value::as_str).filter(|s| !s.trim().is_empty()).unwrap_or(&cfg.tts.sarvam_language_code).to_string();
    {
        let mut st = state.lock().await;
        let _ = st.fsm.transition(vayu_core::VoiceState::Speaking, Some(VoicePhase::Speaking), &preview_for_hud(&text));
        st.last_text = preview_for_hud(&text);
        st.emit_state();
    }
    let p_clone = provider.clone();
    let t_clone = text.clone();
    let res = tokio::task::spawn_blocking(move || {
        crate::voice_io::speak_text(&cfg, &p_clone, model.as_deref(), voice.as_deref(), &lang, &t_clone)
    }).await;
    let mut st = state.lock().await;
    let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), "Ready");
    st.last_text = "Ready".into();
    st.emit_state();
    match res {
        Ok(Ok(())) => RpcResponse::ok(&req.id, json!({ "played": true, "tts_provider": provider, "text": text })),
        Ok(Err(e)) => RpcResponse::err(&req.id, e.code(), e.to_string(), None),
        Err(e) => RpcResponse::err(&req.id, "runtime", format!("tts task failed: {e}"), None),
    }
}

async fn handle_prompt_rpc(
    state: &Arc<Mutex<DaemonState>>,
    req: &RpcRequest,
    _is_tcp: bool,
    ev_tx: Option<tokio::sync::mpsc::UnboundedSender<crate::agent_stream::AgentEvent>>,
) -> RpcResponse {
    let (cfg, token_ok) = {
        let st = state.lock().await;
        (st.cfg.clone(), verify_token(&st.cfg, req.token.as_deref()))
    };
    if !token_ok {
        return RpcResponse::err(
            &req.id,
            "unauthorized",
            "missing or invalid bearer token",
            Some("Enter the server password/token in Settings → Device or pair via `vayu pair --remote`.".into()),
        );
    }
    let prompt_text = req
        .params
        .get("text")
        .or_else(|| req.params.get("prompt"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if prompt_text.is_empty() {
        return RpcResponse::err(&req.id, "invalid_args", "prompt text is required", None);
    }
    let agent_opt = req
        .params
        .get("agent")
        .and_then(Value::as_str)
        .map(String::from);
    let timeout_sec = req
        .params
        .get("timeout_sec")
        .and_then(Value::as_u64)
        .unwrap_or(120)
        .clamp(5, 300);

    let reset_req = req.params.get("reset").and_then(Value::as_bool).unwrap_or(false);
    let session_req = req.params.get("session").and_then(Value::as_str);
    let project_req = req.params.get("project_id").and_then(Value::as_str);
    let dot_req = req
        .params
        .get("dot_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let grace_ms = req.params.get("grace_ms").and_then(Value::as_u64).unwrap_or(0).min(5000);
    let grace_job_id = req
        .params
        .get("job_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| format!("gr_{}", crate::sessions::now_ms()));

    if let Some(pid) = project_req.map(str::trim).filter(|s| !s.is_empty())
        && crate::sessions::get_project(pid).is_none()
    {
        return RpcResponse::err(&req.id, "not_found", format!("project '{pid}' not found"), None);
    }

    // Optional daemon-side grace window: lets user click [Cancel] before spawning any CLI subprocess.
    if grace_ms > 0 {
        let target_lbl = dot_req.as_deref().unwrap_or_else(|| agent_opt.as_deref().unwrap_or(&cfg.route.mic_target));
        {
            let mut st = state.lock().await;
            st.broker.register_grace(&grace_job_id, target_lbl, grace_ms);
            st.last_text = format!("Sending to {target_lbl}…");
            st.hub_seq += 1;
            st.emit_state();
        }
        let deadline = std::time::Instant::now() + Duration::from_millis(grace_ms);
        while std::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(40)).await;
            let canceled = state.lock().await.broker.is_grace_canceled(&grace_job_id);
            if canceled {
                let mut st = state.lock().await;
                st.broker.finish_grace(&grace_job_id);
                st.last_text = "Canceled".into();
                st.hub_seq += 1;
                st.emit_state();
                return RpcResponse::ok(
                    &req.id,
                    json!({
                        "ok": true,
                        "canceled": true,
                        "job_id": grace_job_id,
                        "state": "canceled",
                    }),
                );
            }
        }
        state.lock().await.broker.finish_grace(&grace_job_id);
    }

    let (full_prompt, effective_agent, project_cwd, scratch_dir, dot_ws, session_id_env, abort_sig) = {
        let mut st = state.lock().await;
        if reset_req || session_req.is_some_and(|s| !s.trim().is_empty() && s.trim() != st.session) {
            st.reset_session_in_project(session_req, project_req);
        } else if let Some(pid) = project_req {
            st.project_id = pid.trim().to_string();
        }
        let active_proj = (!st.project_id.is_empty())
            .then(|| crate::sessions::get_project(&st.project_id))
            .flatten();
        let proj_inst = active_proj.as_ref().map(|p| p.instructions.as_str()).unwrap_or("");
        let proj_agent = active_proj.as_ref().map(|p| p.default_agent.as_str()).unwrap_or("");
        let proj_cwd = active_proj
            .as_ref()
            .filter(|p| !p.cwd.is_empty())
            .map(|p| PathBuf::from(&p.cwd));
        let dot_profile = dot_req
            .as_deref()
            .and_then(|id| {
                let base = vayu_core::config::dots_dir();
                if id == crate::dots::FIRSTMATE_ID {
                    let _ = crate::dots::ensure_firstmate_dot(&cfg.swarm.default_agent);
                }
                crate::dots::get_dot_at(&base, id)
            });
        let dot_agent = dot_profile.as_ref().map(|d| d.default_agent.as_str()).unwrap_or("");
        let effective_hint = if !proj_agent.is_empty() { proj_agent } else { dot_agent };
        let label = resolve_effective_agent(agent_opt.as_deref(), effective_hint, &cfg.voice.default_backend);
        let ui_plugin = req
            .params
            .get("ui_plugin")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let preamble = crate::skills::build_skills_context(st.platform.name(), &prompt_text);
        let fm_note = if cfg.swarm.role.eq_ignore_ascii_case("firstmate") {
            vayu_swarm::SwarmManager::new(cfg.swarm.clone())
                .ok()
                .map(|mut m| m.render_firstmate_context())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let mut sections = vec![preamble];
        if ui_plugin == "openui" && !sections[0].contains("UI plugin `openui` is active") {
            sections.push(crate::skills::openui_prompt_rule().to_string());
        }
        if !fm_note.is_empty() {
            sections.push(fm_note);
        }
        if let Some(d) = &dot_profile {
            if !d.instructions.trim().is_empty() {
                sections.push(format!("Dot '{}' instructions:\n{}", d.id, d.instructions.trim()));
            }
            let mem_ctx = crate::dot_memory::format_dot_context_at(&vayu_core::config::dots_dir(), &d.id, &prompt_text);
            if !mem_ctx.is_empty() {
                sections.push(mem_ctx);
            }
        }
        if !proj_inst.trim().is_empty() {
            sections.push(proj_inst.to_string());
        }
        let raw_atts: Vec<crate::sessions::AttachmentRef> = req
            .params
            .get("attachments")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let valid_atts = crate::sessions::validate_attachments(&raw_atts);
        let att_block = crate::sessions::format_attachments_block(&label, &valid_atts);
        let prompt_with_atts = if att_block.is_empty() {
            prompt_text.clone()
        } else {
            format!("{att_block}\n\n{prompt_text}")
        };
        if let Some(srec) = crate::sessions::load_session(&st.session) {
            if !srec.summary.trim().is_empty() {
                sections.push(format!("Session memory summary:\n{}", srec.summary.trim()));
            }
            if !srec.notes.is_empty() {
                sections.push(format!("Pinned session notes:\n- {}", srec.notes.join("\n- ")));
            }
        }
        let combined_inst = sections.join("\n\n");

        st.aborted = false;
        st.abort_signal.store(false, Ordering::Relaxed);
        let msg = format!("Thinking ({label})...");
        let _ = st.fsm.transition(vayu_core::VoiceState::Processing, Some(VoicePhase::Thinking), &msg);
        st.last_text = msg;
        st.hub_seq += 1;
        st.emit_state();
        let dot_ws = dot_profile
            .as_ref()
            .and_then(|d| crate::dots::dot_workspace_at(&vayu_core::config::dots_dir(), &d.id));
        (
            format_prompt_with_context(&combined_inst, &st.history, &prompt_with_atts),
            label,
            proj_cwd,
            crate::attachments::session_scratch_dir(&st.session),
            dot_ws,
            st.session.clone(),
            Arc::clone(&st.abort_signal),
        )
    };

    let started = std::time::Instant::now();
    let cfg_run = cfg.clone();
    let agent_run = (!effective_agent.is_empty()).then_some(effective_agent);
    let dot_id_env = dot_req.clone();
    let on_event = ev_tx.as_ref().map(|tx| {
        let tx = tx.clone();
        Arc::new(move |ev: crate::agent_stream::AgentEvent| {
            let _ = tx.send(ev);
        }) as crate::agent_stream::EventSink
    });
    let approval_state = Arc::clone(state);
    let approval_ev_tx = ev_tx.clone();
    let rt_handle = tokio::runtime::Handle::current();
    let on_approval: crate::agent_permissions::ApprovalHandler = Arc::new(move |areq| {
        let st_arc = Arc::clone(&approval_state);
        let ev_tx_c = approval_ev_tx.clone();
        let areq_c = areq.clone();
        rt_handle.block_on(async move {
            let req_id = next_approval_req_id();
            let (rx, ttl_sec, confirm_id) = {
                let mut st = st_arc.lock().await;
                let ttl = st.cfg.server.confirm_ttl_sec.clamp(5, 300);
                let ticket = st.broker.open_confirm_with_meta(
                    &req_id,
                    ttl,
                    Some(areq_c.tool.clone()),
                    Some(areq_c.target.clone()),
                );
                let cid = ticket.confirm_id.clone();
                let (tx, rx) = tokio::sync::oneshot::channel();
                st.pending_confirms.insert(cid.clone(), tx);
                st.pending_confirm_reqs.insert(req_id.clone(), cid.clone());
                st.emit_event(HudEvent::ConfirmRequest {
                    req_id: req_id.clone(),
                    summary: areq_c.summary.clone(),
                    reason: areq_c.reason.clone(),
                    confirm_id: Some(ticket.confirm_id),
                    expires_at_ms: Some(ticket.expires_at_ms),
                    tool: Some(areq_c.tool.clone()),
                    target: Some(areq_c.target.clone()),
                    kind: Some(areq_c.kind.to_string()),
                    options: (!areq_c.options.is_empty()).then(|| areq_c.options.clone()),
                });
                (rx, ttl, cid)
            };
            if let Some(tx) = &ev_tx_c {
                let _ = tx.send(crate::agent_stream::AgentEvent::ConfirmRequest {
                    req_id: req_id.clone(),
                    summary: areq_c.summary.clone(),
                    reason: areq_c.reason.clone(),
                    confirm_id: Some(confirm_id.clone()),
                    tool: Some(areq_c.tool.clone()),
                    target: Some(areq_c.target.clone()),
                    kind: Some(areq_c.kind.to_string()),
                    options: areq_c.options.clone(),
                });
            }
            let dec = match tokio::time::timeout(Duration::from_secs(ttl_sec), rx).await {
                Ok(Ok(reply)) => crate::agent_permissions::PermissionDecision::from_wire(
                    Some(&reply.decision),
                    reply.approved,
                    reply.answer.as_deref(),
                ),
                _ => {
                    let mut st = st_arc.lock().await;
                    st.pending_confirms.remove(&confirm_id);
                    st.pending_confirm_reqs.remove(&req_id);
                    crate::agent_permissions::PermissionDecision::Deny
                }
            };
            if let Some(tx) = &ev_tx_c {
                let _ = tx.send(crate::agent_stream::AgentEvent::ConfirmResolved { req_id });
            }
            dec
        })
    });
    let outcome = tokio::task::spawn_blocking(move || {
        crate::agent::run_agent_prompt_with_bridge(
            &cfg_run,
            agent_run.as_deref(),
            &full_prompt,
            timeout_sec,
            Some(&abort_sig),
            project_cwd.as_deref(),
            Some(&scratch_dir),
            dot_id_env.as_deref(),
            dot_ws.as_deref(),
            Some(&session_id_env),
            on_event,
            Some(on_approval),
        )
    })
    .await;
    let latency_ms = started.elapsed().as_millis() as u64;

    match outcome {
        Ok(Ok((resolved_agent, reply))) => {
            let mut st = state.lock().await;
            st.record_turn_by(&prompt_text, &reply, &resolved_agent);
            let preview = preview_for_hud(&reply);
            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(VoicePhase::Idle), &preview);
            st.last_text = preview.clone();
            st.hub_seq += 1;
            st.emit_state();
            let mut snap = st.snapshot_json();
            snap["agent"] = json!(resolved_agent);
            snap["reply"] = json!(reply);
            snap["latency_ms"] = json!(latency_ms);
            RpcResponse::ok(&req.id, snap)
        }
        Ok(Err(e)) => {
            let mut st = state.lock().await;
            let err_msg = preview_for_hud(&e.to_string());
            let _ = st.fsm.transition(vayu_core::VoiceState::Error, Some(VoicePhase::Error), &err_msg);
            st.last_text = err_msg;
            st.hub_seq += 1;
            st.emit_state();
            RpcResponse::err(&req.id, e.code(), e.to_string(), None)
        }
        Err(join_err) => {
            let mut st = state.lock().await;
            let err_msg = format!("agent worker panicked: {join_err}");
            let _ = st.fsm.transition(vayu_core::VoiceState::Error, Some(VoicePhase::Error), &err_msg);
            st.last_text = err_msg.clone();
            st.hub_seq += 1;
            st.emit_state();
            RpcResponse::err(&req.id, "internal_error", err_msg, None)
        }
    }
}

pub(crate) async fn write_json_line<W, T>(writer: &mut W, value: &T) -> std::io::Result<()>
where
    W: tokio::io::AsyncWrite + Unpin,
    T: serde::Serialize,
{
    let mut buf = serde_json::to_vec(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    buf.push(b'\n');
    writer.write_all(&buf).await?;
    writer.flush().await
}

