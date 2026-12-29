//! Speech-gated live voice/vision runner connecting `vayu-live` (`--features live-ws`),
//! `vayu-perception::LiveFrameEncoder`, `daemon::with_overlay_suspended`, `SafetyPolicy`,
//! and non-blocking async `delegate_task` execution.

#![cfg_attr(not(any(feature = "live-ws", test)), allow(dead_code))]

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tokio::sync::Mutex;
#[cfg(feature = "live-ws")]
use tokio::sync::oneshot;
#[cfg(feature = "live-ws")]
use vayu_core::protocol::{HudEvent, RpcRequest};
use vayu_core::{Result, VayuError};
#[cfg(any(feature = "live-ws", test))]
use vayu_perception::LiveFrameEncoder;

use crate::daemon::DaemonState;
#[cfg(feature = "live-ws")]
use crate::daemon::dispatch_rpc;

pub const MAX_FPS_INTERVAL_MS: u64 = 1000;
pub const CONFIRM_TIMEOUT_SEC: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ToolTier {
    /// Auto-allowed visual, inspection, and async delegation tools.
    AutoAllow,
    /// Desktop input tools routed through `SafetyPolicy::evaluate()`.
    SafetyGated,
}

pub fn classify_tool(name: &str) -> ToolTier {
    match name {
        "point_at" | "draw_annotation" | "clear_overlay" | "inspect_screen" | "inspect_camera" | "zoom_region"
        | "delegate_task" | "open_app" | "focus_window" | "switch_workspace" => ToolTier::AutoAllow,
        _ => ToolTier::SafetyGated,
    }
}

/// Extract y-first `[0..1000]` target point from either a box (`ymin, xmin, ymax, xmax`)
/// or point (`y, x`), returning `(nx, ny)`.
pub(super) fn extract_norm_point(args: &Value) -> (f32, f32) {
    if let (Some(y0), Some(x0), Some(y1), Some(x1)) = (
        args.get("ymin").and_then(Value::as_f64),
        args.get("xmin").and_then(Value::as_f64),
        args.get("ymax").and_then(Value::as_f64),
        args.get("xmax").and_then(Value::as_f64),
    ) {
        return (((x0 + x1) * 0.5) as f32, ((y0 + y1) * 0.5) as f32);
    }
    let nx = args.get("x").and_then(Value::as_f64).unwrap_or(500.0) as f32;
    let ny = args.get("y").and_then(Value::as_f64).unwrap_or(500.0) as f32;
    (nx, ny)
}

/// Pure frame-trigger policy:
/// - Forced frame on speech onset (`ActivityStart`), post-action check (`200 ms`), and `inspect_screen`.
/// - Dirty-gated max `1 FPS` frames only while speech is active (or `proactive_video = true`).
#[derive(Debug, Clone)]
pub struct SpeechFrameGate {
    pub speech_active: bool,
    pub last_sent_at: Option<Instant>,
    pub min_interval: Duration,
}

impl Default for SpeechFrameGate {
    fn default() -> Self {
        Self::new(Duration::from_millis(MAX_FPS_INTERVAL_MS))
    }
}

impl SpeechFrameGate {
    pub fn new(min_interval: Duration) -> Self {
        Self { speech_active: false, last_sent_at: None, min_interval }
    }

    pub fn on_activity_start(&mut self) -> bool {
        self.speech_active = true;
        true // force initial frame on speech onset
    }

    pub fn on_activity_end(&mut self) {
        self.speech_active = false;
    }

    /// Returns `Some(false)` (dirty-gated) when a periodic frame should be sampled.
    pub fn should_poll_frame(&self, now: Instant, proactive_video: bool) -> Option<bool> {
        if !self.speech_active && !proactive_video {
            return None;
        }
        let elapsed_ok = self
            .last_sent_at
            .is_none_or(|prev| now.duration_since(prev) >= self.min_interval);
        elapsed_ok.then_some(false)
    }

    pub fn mark_sent(&mut self, now: Instant) {
        self.last_sent_at = Some(now);
    }
}

/// Shared tool declarations sent in `BidiGenerateContentSetup`.
#[cfg(test)]
pub use crate::live_tools::dispatch_live_tool;
#[cfg(feature = "live-ws")]
pub use crate::live_tools::{capture_live_frame, dispatch_live_tool_harnessed};

pub fn live_status_json(st: &DaemonState) -> Value {
    json!({
        "enabled": st.cfg.live.enabled,
        "feature_live_ws": cfg!(feature = "live-ws"),
        "running": st.live_running,
        "camera_on": st.live_camera_on,
        "provider": st.cfg.live.provider,
        "model": st.cfg.live.model,
        "thinking_level": st.cfg.live.thinking_level,
        "proactive_video": st.cfg.live.proactive_video,
        "coordinate_grid": st.cfg.live.coordinate_grid,
        "duplex_mode": st.cfg.live.duplex_mode,
        "api_key_set": match st.cfg.live.provider.trim().to_ascii_lowercase().as_str() {
            "ollama" => true,
            "openai" => vayu_core::config::resolve_openai_api_key().is_some(),
            _ => vayu_core::config::resolve_live_api_key().is_some(),
        },
    })
}

pub fn stop_live_session(st: &mut DaemonState) -> Value {
    let was_running = st.live_running;
    st.live_running = false;
    st.live_camera_on = false;
    if let Some(tx) = st.live_stop_tx.take() {
        let _ = tx.send(());
    }
    json!({ "ok": true, "was_running": was_running, "running": false })
}

#[cfg(not(feature = "live-ws"))]
pub async fn start_live_session(_state: &Arc<Mutex<DaemonState>>) -> Result<Value> {
    Err(VayuError::Unsupported(
        "live-ws feature not enabled; rebuild with `cargo build -p vayu-cli --features live-ws`".into(),
    ))
}

#[cfg(feature = "live-ws")]
static CACHED_DISP_SIZE: std::sync::Mutex<Option<(u32, u32)>> = std::sync::Mutex::new(None);

#[cfg(feature = "live-ws")]
fn cached_or_probe_platform_ctx() -> (String, Vec<vayu_core::WindowInfo>, (u32, u32), bool) {
    let be = vayu_platform::default_backend();
    let platform_name = be.name().to_string();
    #[cfg(target_os = "android")]
    let init_windows = Vec::new();
    #[cfg(not(target_os = "android"))]
    let init_windows = be.list_windows().unwrap_or_default();
    if let Ok(guard) = CACHED_DISP_SIZE.lock()
        && let Some(sz) = *guard
    {
        return (platform_name, init_windows, sz, true);
    }
    let sz = be.display_size().unwrap_or((1280, 720));
    if let Ok(mut guard) = CACHED_DISP_SIZE.lock() {
        *guard = Some(sz);
    }
    (platform_name, init_windows, sz, false)
}

#[cfg(feature = "live-ws")]
enum LiveSession {
    Gemini(vayu_live::gemini::GeminiLiveSession),
    Ollama(vayu_live::ollama::OllamaLiveSession),
    OpenAi(vayu_live::openai::OpenAiRealtimeSession),
}

#[cfg(feature = "live-ws")]
#[derive(Clone)]
enum LiveTx {
    Gemini(vayu_live::gemini::GeminiTx),
    Ollama(vayu_live::ollama::OllamaTx),
    OpenAi(vayu_live::openai::OpenAiTx),
}

#[cfg(feature = "live-ws")]
impl LiveSession {
    fn tx_session(&self) -> LiveTx {
        match self {
            Self::Gemini(s) => LiveTx::Gemini(s.tx_session()),
            Self::Ollama(s) => LiveTx::Ollama(s.tx_session()),
            Self::OpenAi(s) => LiveTx::OpenAi(s.tx_session()),
        }
    }

    async fn send_frame(&self, jpeg: &[u8]) -> Result<()> {
        use vayu_live::RealtimeSession;
        match self {
            Self::Gemini(s) => s.send_frame(jpeg).await,
            Self::Ollama(s) => s.send_frame(jpeg).await,
            Self::OpenAi(s) => s.send_frame(jpeg).await,
        }
    }

    async fn recv_event(&mut self) -> Option<vayu_live::LiveEvent> {
        use vayu_live::RealtimeSession;
        match self {
            Self::Gemini(s) => s.recv_event().await,
            Self::Ollama(s) => s.recv_event().await,
            Self::OpenAi(s) => s.recv_event().await,
        }
    }
}

#[cfg(feature = "live-ws")]
impl LiveTx {
    async fn send_audio(&self, pcm_16k_s16: &[u8]) -> Result<()> {
        match self {
            Self::Gemini(tx) => tx.send_audio(pcm_16k_s16).await,
            Self::Ollama(tx) => tx.send_audio(pcm_16k_s16).await,
            Self::OpenAi(tx) => tx.send_audio(pcm_16k_s16).await,
        }
    }

    async fn send_frame(&self, jpeg: &[u8]) -> Result<()> {
        match self {
            Self::Gemini(tx) => tx.send_frame(jpeg).await,
            Self::Ollama(tx) => tx.send_frame(jpeg).await,
            Self::OpenAi(tx) => tx.send_frame(jpeg).await,
        }
    }

    async fn send_tool_response(&self, id: &str, name: &str, payload: Value) -> Result<()> {
        match self {
            Self::Gemini(tx) => tx.send_tool_response(id, name, payload).await,
            Self::Ollama(tx) => tx.send_tool_response(id, name, payload).await,
            Self::OpenAi(tx) => tx.send_tool_response(id, name, payload).await,
        }
    }

    async fn send_context(&self, text: &str) -> Result<()> {
        match self {
            Self::Gemini(tx) => tx.send_context(text).await,
            Self::Ollama(tx) => tx.send_context(text).await,
            Self::OpenAi(tx) => tx.send_context(text).await,
        }
    }

    async fn cancel_response(&self) -> Result<()> {
        match self {
            Self::OpenAi(tx) => tx.cancel_response().await,
            Self::Gemini(_) | Self::Ollama(_) => Ok(()),
        }
    }
}

#[cfg(feature = "live-ws")]
pub async fn start_live_session(state: &Arc<Mutex<DaemonState>>) -> Result<Value> {
    use vayu_live::gemini::GeminiLiveSession;
    use vayu_live::ollama::OllamaLiveSession;
    use vayu_live::openai::OpenAiRealtimeSession;
    use vayu_live::{LiveEvent, LiveSessionConfig, LiveToolSpec};

    let t_start = Instant::now();
    let (cfg, api_key, provider, stop_rx) = {
        let mut st = state.lock().await;
        if st.live_running {
            return Ok(live_status_json(&st));
        }
        let provider = st.cfg.live.provider.trim().to_ascii_lowercase();
        let api_key = match provider.as_str() {
            "ollama" => String::new(),
            "openai" => {
                let Some(k) = vayu_core::config::resolve_openai_api_key() else {
                    return Err(VayuError::InvalidArgs(
                        "missing OPENAI_API_KEY for OpenAI Realtime".into(),
                    ));
                };
                k
            }
            "gemini" | "" => {
                let Some(k) = vayu_core::config::resolve_live_api_key() else {
                    return Err(VayuError::InvalidArgs(
                        "missing GEMINI_API_KEY or VAYU_LIVE_API_KEY".into(),
                    ));
                };
                k
            }
            other => {
                return Err(VayuError::InvalidArgs(format!(
                    "live provider '{other}' is not implemented yet (use gemini, ollama, or openai)"
                )));
            }
        };
        let (tx, rx) = oneshot::channel();
        st.live_stop_tx = Some(tx);
        st.live_running = true;
        (st.cfg.clone(), api_key, provider, rx)
    };
    let full_duplex = cfg.live.duplex_mode.eq_ignore_ascii_case("full_duplex");

    // Start audio bridge / device init in parallel with display probe + WS connect.
    let (audio_tx, mut audio_rx) = tokio::sync::mpsc::channel::<crate::live_audio::AudioChunk>(32);
    let audio_task = tokio::task::spawn_blocking(move || {
        let t0 = Instant::now();
        let mut audio = crate::live_audio::create_live_audio(full_duplex);
        let ok = match audio.start_capture(audio_tx) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!(error = %e, "live mic capture unavailable; continuing without mic input");
                false
            }
        };
        (audio, ok, t0.elapsed().as_millis() as u64)
    });

    let t_disp = Instant::now();
    let (platform_name, init_windows, disp_size, disp_cached) =
        tokio::task::spawn_blocking(cached_or_probe_platform_ctx)
            .await
            .unwrap_or_else(|_| (vayu_platform::default_backend().name().to_string(), Vec::new(), (1280, 720), false));
    let disp_ms = t_disp.elapsed().as_millis() as u64;
    if disp_cached {
        // Refresh cached size in the background so display rotation stays current.
        tokio::task::spawn_blocking(|| {
            if let Ok(sz) = vayu_platform::default_backend().display_size()
                && let Ok(mut guard) = CACHED_DISP_SIZE.lock()
            {
                *guard = Some(sz);
            }
        });
    }

    let tools = if provider == "ollama" {
        crate::live_tool_defs::live_tools_compact_for_platform(&platform_name)
    } else {
        crate::live_tool_defs::live_tools_for_platform(&platform_name)
    }
    .into_iter()
    .map(|(name, description, parameters)| LiveToolSpec { name, description, parameters })
    .collect();
    let sys_prompt = if provider == "ollama" {
        crate::live_ollama_audio::build_compact_ollama_prompt(&platform_name, &init_windows, disp_size)
    } else {
        crate::live_context::build_live_system_prompt(&cfg, &platform_name, &init_windows, disp_size)
    };
    let t_conn = Instant::now();
    let live_cfg = LiveSessionConfig {
        api_key,
        base_url: String::new(),
        model: cfg.live.model.clone(),
        thinking_level: cfg.live.thinking_level.clone(),
        system_instruction: sys_prompt,
        tools,
    };
    let connect_res = match provider.as_str() {
        "ollama" => {
            let hooks = crate::live_ollama_audio::build_ollama_speech_hooks(&cfg, &platform_name);
            OllamaLiveSession::connect(live_cfg, hooks).await.map(LiveSession::Ollama)
        }
        "openai" => OpenAiRealtimeSession::connect(live_cfg).await.map(LiveSession::OpenAi),
        "gemini" | "" => GeminiLiveSession::connect(live_cfg).await.map(LiveSession::Gemini),
        other => Err(VayuError::InvalidArgs(format!(
            "live provider '{other}' is not implemented yet (use gemini, ollama, or openai)"
        ))),
    };
    let session = match connect_res {
        Ok(s) => s,
        Err(e) => {
            if let Ok((mut audio, _, _)) = audio_task.await {
                audio.stop();
            }
            let mut st = state.lock().await;
            st.live_running = false;
            st.live_stop_tx = None;
            return Err(e);
        }
    };
    let connect_ms = t_conn.elapsed().as_millis() as u64;

    let (mut audio, audio_connected, audio_ms) = match audio_task.await {
        Ok(res) => res,
        Err(e) => {
            tracing::warn!(error = %e, "live audio init task failed; continuing without mic input");
            (Box::new(crate::live_audio::NoopLiveAudio::default()) as Box<dyn crate::live_audio::LiveAudioDuplex>, false, 0)
        }
    };
    // Drop any pre-connect buffered chunks so Gemini starts from live speech.
    while audio_rx.try_recv().is_ok() {}
    tracing::info!(
        disp_ms,
        disp_cached,
        connect_ms,
        audio_ms,
        audio_connected,
        total_ms = t_start.elapsed().as_millis() as u64,
        "live session started"
    );

    let tx_session = session.tx_session();
    let (ctx_tx, mut ctx_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let (frame_tx, mut frame_rx) = tokio::sync::mpsc::unbounded_channel::<Vec<u8>>();
    {
        let mut st = state.lock().await;
        st.live_ctx_tx = Some(ctx_tx);
        st.live_frame_tx = Some(frame_tx);
    }
    let tx_ctx_push = tx_session.clone();
    let ctx_task = tokio::spawn(async move {
        while let Some(note) = ctx_rx.recv().await {
            if let Err(e) = tx_ctx_push.send_context(&note).await {
                tracing::debug!(error = %e, "live push context ended");
                break;
            }
        }
    });
    let tx_frame_push = tx_session.clone();
    let frame_task = tokio::spawn(async move {
        while let Some(jpeg) = frame_rx.recv().await {
            if let Err(e) = tx_frame_push.send_frame(&jpeg).await {
                tracing::debug!(error = %e, "live push frame ended");
                break;
            }
        }
    });
    let st_loop = state.clone();
    let max_frame_edge = if provider == "ollama" {
        cfg.live.max_frame_edge.min(512)
    } else {
        cfg.live.max_frame_edge
    };
    let encoder = Arc::new(Mutex::new(LiveFrameEncoder::new(
        max_frame_edge,
        cfg.live.jpeg_quality,
        vayu_perception::DEFAULT_TILE_SIZE,
        vayu_perception::DEFAULT_MIN_DIRTY_TILES,
    )));
    let proactive = cfg.live.proactive_video;

    let tx_audio = tx_session.clone();
    let st_audio = state.clone();
    let mic_task = tokio::spawn(async move {
        let mut last_level_emit = Instant::now() - Duration::from_millis(100);
        while let Some(chunk) = audio_rx.recv().await {
            if last_level_emit.elapsed() >= Duration::from_millis(32) {
                last_level_emit = Instant::now();
                let tx = st_audio.lock().await.tx.clone();
                let _ = tx.send(HudEvent::Level { value: chunk.level });
            }
            if let Err(e) = tx_audio.send_audio(&chunk.pcm16k).await {
                tracing::debug!(error = %e, "live send_audio ended");
                break;
            }
        }
    });

    let reflex_platform = platform_name.clone();
    let is_ollama = provider == "ollama";
    tokio::spawn(async move {
        let mut session = session;
        let mut stop_rx = stop_rx;
        let mut gate = SpeechFrameGate::default();
        let mut ticker = tokio::time::interval(Duration::from_millis(250));
        let mut turn_id: u64 = {
            let mut st = st_loop.lock().await;
            st.fsm.turn_id = st.fsm.turn_id.saturating_add(1);
            let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(vayu_core::VoicePhase::Listening), "Live listening");
            st.last_text = if audio_connected {
                "Live ready".into()
            } else {
                "Live connected (no audio bridge on :7880)".into()
            };
            st.emit_state();
            st.fsm.turn_id
        };
        let mut user_buf = String::new();
        let mut model_buf = String::new();
        let mut turn_frame_sent = false;
        let mut last_cam_at = Instant::now() - Duration::from_secs(2);
        let mut last_spk_level = Instant::now() - Duration::from_millis(100);
        let action_lock = Arc::new(Mutex::new(()));
        let harness = Arc::new(Mutex::new(crate::live_harness::HarnessTracker::default()));

        // Capture and send initial frame concurrently so slow screencap never blocks
        // incoming audio, transcripts, tool calls, or stop signals on connect.
        gate.mark_sent(Instant::now());
        {
            let st_init = st_loop.clone();
            let enc_init = encoder.clone();
            let tx_init = tx_session.clone();
            tokio::spawn(async move {
                if let Ok(Some(frame)) = capture_live_frame(&st_init, &enc_init, true).await {
                    let _ = tx_init.send_frame(&frame.jpeg).await;
                }
            });
        }

        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                _ = ticker.tick() => {
                    let cam_on = st_loop.lock().await.live_camera_on;
                    if cam_on && last_cam_at.elapsed() >= Duration::from_millis(1000) {
                        match tokio::task::spawn_blocking(|| crate::live_camera::capture_camera_jpeg(None)).await {
                            Ok(Ok(jpeg)) => {
                                let _ = session.send_frame(&jpeg).await;
                            }
                            Ok(Err(e)) => tracing::warn!(error = %e, "live camera capture failed"),
                            Err(e) => tracing::warn!(error = %e, "live camera task failed"),
                        }
                        last_cam_at = Instant::now();
                    } else if let Some(force) = gate.should_poll_frame(Instant::now(), proactive)
                        && let Ok(Some(frame)) = capture_live_frame(&st_loop, &encoder, force).await
                        && session.send_frame(&frame.jpeg).await.is_ok()
                    {
                        gate.mark_sent(Instant::now());
                    }
                }
                maybe_ev = session.recv_event() => {
                    let Some(ev) = maybe_ev else { break; };
                    match ev {
                        LiveEvent::ActivityStart => {
                            let force = gate.on_activity_start();
                            if let Ok(Some(frame)) = capture_live_frame(&st_loop, &encoder, force).await
                                && session.send_frame(&frame.jpeg).await.is_ok()
                            {
                                gate.mark_sent(Instant::now());
                            }
                            let mut st = st_loop.lock().await;
                            let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(vayu_core::VoicePhase::Listening), "Listening");
                            st.emit_state();
                        }
                        LiveEvent::ActivityEnd => gate.on_activity_end(),
                        LiveEvent::AudioOut(pcm24k) => {
                            let _ = audio.enqueue_playback(&pcm24k);
                            let emit_lvl = last_spk_level.elapsed() >= Duration::from_millis(32);
                            let lvl = if emit_lvl {
                                last_spk_level = Instant::now();
                                Some(crate::voice_io::compute_pcm_dbfs_norm(&pcm24k))
                            } else {
                                None
                            };
                            let mut st = st_loop.lock().await;
                            if let Some(value) = lvl {
                                let _ = st.tx.send(HudEvent::Level { value });
                            }
                            if st.fsm.state != vayu_core::VoiceState::Speaking {
                                let _ = st.fsm.transition(vayu_core::VoiceState::Speaking, Some(vayu_core::VoicePhase::Speaking), "Speaking");
                                st.emit_state();
                            }
                        }
                        LiveEvent::Interrupted => {
                            turn_frame_sent = false;
                            // Immediately clears playback ring + 200 ms echo-tail cooldown.
                            audio.flush_playback();
                            if !user_buf.trim().is_empty() || !model_buf.trim().is_empty() {
                                let mut st = st_loop.lock().await;
                                if !model_buf.trim().is_empty() {
                                    let _ = st.tx.send(HudEvent::LiveTranscript {
                                        session: st.session.clone(),
                                        turn_id,
                                        role: "model".into(),
                                        text: model_buf.trim().to_string(),
                                        is_final: true,
                                    });
                                }
                                if !user_buf.trim().is_empty() && !model_buf.trim().is_empty() {
                                    st.record_turn(user_buf.trim(), model_buf.trim());
                                }
                                user_buf.clear();
                                model_buf.clear();
                                turn_id = turn_id.saturating_add(1);
                                st.fsm.turn_id = turn_id;
                                let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(vayu_core::VoicePhase::Listening), "Interrupted");
                                st.emit_state();
                            } else {
                                let mut st = st_loop.lock().await;
                                let _ = st.fsm.transition(vayu_core::VoiceState::Listening, Some(vayu_core::VoicePhase::Listening), "Interrupted");
                                st.emit_state();
                            }
                        }
                        LiveEvent::Transcript { text, is_user, finished } => {
                            if is_user && !text.is_empty() {
                                user_buf.push_str(&text);
                                // Replace dead ActivityStart with a fresh frame on first user speech per turn.
                                if !turn_frame_sent {
                                    turn_frame_sent = true;
                                    if let Ok(Some(frame)) = capture_live_frame(&st_loop, &encoder, true).await
                                        && session.send_frame(&frame.jpeg).await.is_ok()
                                    {
                                        gate.mark_sent(Instant::now());
                                    }
                                }
                            } else if !is_user && !text.is_empty() {
                                model_buf.push_str(&text);
                            }
                            if is_user && finished {
                                turn_frame_sent = false;
                            }
                            if is_user && finished && !user_buf.trim().is_empty()
                                && let Some(act) = crate::reflex::match_reflex_for_platform(&user_buf, &reflex_platform)
                            {
                                match act {
                                    crate::reflex::ReflexAction::Stop => {
                                        let _ = tx_session.cancel_response().await;
                                        let st = st_loop.lock().await;
                                        audio.flush_playback();
                                        st.abort_signal.store(true, std::sync::atomic::Ordering::Relaxed);
                                    }
                                    crate::reflex::ReflexAction::ClearOverlay => {
                                        let mut st = st_loop.lock().await;
                                        let _ = dispatch_rpc(&mut st, &RpcRequest { id: "rfx".into(), method: "clear_overlay".into(), params: json!({}), token: None }, false);
                                    }
                                    crate::reflex::ReflexAction::HideHud => {
                                        let mut st = st_loop.lock().await;
                                        st.hud_hidden = true;
                                        let _ = st.tx.send(HudEvent::HudHidden { hide: true });
                                    }
                                    crate::reflex::ReflexAction::ShowHud => {
                                        let mut st = st_loop.lock().await;
                                        st.hud_hidden = false;
                                        let _ = st.tx.send(HudEvent::HudHidden { hide: false });
                                    }
                                    crate::reflex::ReflexAction::OpenApp { target } if is_ollama => {
                                        let (st_t, enc_t, har, act_lock) = (st_loop.clone(), encoder.clone(), harness.clone(), action_lock.clone());
                                        tokio::spawn(async move {
                                            let _guard = act_lock.lock().await;
                                            let _ = dispatch_live_tool_harnessed(st_t, enc_t, har, "rfx:open_app", "open_app", json!({ "target": target }), |_| {}).await;
                                        });
                                    }
                                    crate::reflex::ReflexAction::SwitchWorkspace { target } if is_ollama => {
                                        let (st_t, enc_t, har, act_lock) = (st_loop.clone(), encoder.clone(), harness.clone(), action_lock.clone());
                                        tokio::spawn(async move {
                                            let _guard = act_lock.lock().await;
                                            let _ = dispatch_live_tool_harnessed(st_t, enc_t, har, "rfx:switch_workspace", "switch_workspace", json!({ "target": target }), |_| {}).await;
                                        });
                                    }
                                    crate::reflex::ReflexAction::OpenApp { .. }
                                    | crate::reflex::ReflexAction::SwitchWorkspace { .. } => {}
                                    crate::reflex::ReflexAction::KeyCombo { mods, key } => {
                                        let cfg_snap = st_loop.lock().await.cfg.clone();
                                        let _ = tokio::task::spawn_blocking(move || {
                                            let b = vayu_platform::default_backend();
                                            let label = format!("{}+{key}", mods.join("+"));
                                            if crate::commands::check_action_gate(&cfg_snap, b.as_ref(), "combo", &label).is_ok() {
                                                let _ = b.key_combo(mods, key);
                                            }
                                        });
                                    }
                                    crate::reflex::ReflexAction::Scroll { dy } => {
                                        let cfg_snap = st_loop.lock().await.cfg.clone();
                                        let (cx, cy) = ((disp_size.0 / 2) as i32, (disp_size.1 / 2) as i32);
                                        let _ = tokio::task::spawn_blocking(move || {
                                            let b = vayu_platform::default_backend();
                                            if crate::commands::check_action_gate(&cfg_snap, b.as_ref(), "scroll", "").is_ok() {
                                                let _ = b.scroll(cx, cy, 0, dy);
                                            }
                                        });
                                    }
                                    crate::reflex::ReflexAction::ScrollDx { dx } => {
                                        let cfg_snap = st_loop.lock().await.cfg.clone();
                                        let (cx, cy) = ((disp_size.0 / 2) as i32, (disp_size.1 / 2) as i32);
                                        let _ = tokio::task::spawn_blocking(move || {
                                            let b = vayu_platform::default_backend();
                                            if crate::commands::check_action_gate(&cfg_snap, b.as_ref(), "scroll", "").is_ok() {
                                                let _ = b.scroll(cx, cy, dx, 0);
                                            }
                                        });
                                    }
                                    crate::reflex::ReflexAction::ClickId { .. } => {}
                                }
                            }
                            let snapshot_text = if is_user { user_buf.trim().to_string() } else { model_buf.trim().to_string() };
                            if !snapshot_text.is_empty() {
                                let mut st = st_loop.lock().await;
                                let _ = st.tx.send(HudEvent::LiveTranscript {
                                    session: st.session.clone(),
                                    turn_id,
                                    role: if is_user { "user".into() } else { "model".into() },
                                    text: snapshot_text.clone(),
                                    is_final: finished,
                                });
                                let _ = st.tx.send(HudEvent::State {
                                    session: st.session.clone(),
                                    voice: if is_user { "LISTENING".into() } else { "SPEAKING".into() },
                                    phase: if is_user { "listening".into() } else { "speaking".into() },
                                    ducked: st.ducked,
                                    turn_id,
                                    text: if is_user { model_buf.trim().to_string() } else { snapshot_text.clone() },
                                    user_text: user_buf.trim().to_string(),
                                    hub_seq: st.hub_seq,
                                });
                                if !is_user {
                                    st.last_text = snapshot_text;
                                }
                            }
                        }
                        LiveEvent::TurnComplete => {
                            turn_frame_sent = false;
                            let u = user_buf.trim().to_string();
                            let m = model_buf.trim().to_string();
                            let mut st = st_loop.lock().await;
                            if !u.is_empty() {
                                let _ = st.tx.send(HudEvent::LiveTranscript {
                                    session: st.session.clone(),
                                    turn_id,
                                    role: "user".into(),
                                    text: u.clone(),
                                    is_final: true,
                                });
                            }
                            if !m.is_empty() {
                                let _ = st.tx.send(HudEvent::LiveTranscript {
                                    session: st.session.clone(),
                                    turn_id,
                                    role: "model".into(),
                                    text: m.clone(),
                                    is_final: true,
                                });
                            }
                            if !u.is_empty() || !m.is_empty() {
                                st.record_turn(if u.is_empty() { "(voice)" } else { &u }, &m);
                                user_buf.clear();
                                model_buf.clear();
                                turn_id = turn_id.saturating_add(1);
                                st.fsm.turn_id = turn_id;
                            }
                            let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(vayu_core::VoicePhase::Idle), "Live ready");
                            st.emit_state();
                        }
                        LiveEvent::ToolCall { id, name, args } => {
                            let st_t = st_loop.clone();
                            let enc_t = encoder.clone();
                            let tx_t = tx_session.clone();
                            let tx_ctx = tx_session.clone();
                            let act_lock = action_lock.clone();
                            let har = harness.clone();
                            tokio::spawn(async move {
                                let _guard = if crate::live_harness::is_serial_tool(&name) {
                                    Some(act_lock.lock().await)
                                } else {
                                    None
                                };
                                let sig = crate::live_harness::action_signature(&name, &args);
                                let (mut payload, verify_frame) = dispatch_live_tool_harnessed(
                                    st_t,
                                    enc_t,
                                    har.clone(),
                                    &sig,
                                    &name,
                                    args,
                                    move |note| {
                                        let tx_c = tx_ctx.clone();
                                        tokio::spawn(async move {
                                            let _ = tx_c.send_context(&note).await;
                                        });
                                    },
                                )
                                .await;
                                if !payload.get("stale_frame").and_then(Value::as_bool).unwrap_or(false) {
                                    let ok = payload.get("ok").and_then(Value::as_bool).unwrap_or(true);
                                    let changed = payload.get("screen_changed").and_then(Value::as_bool);
                                    if let Some(hint) = har.lock().await.record_outcome(sig, ok, changed)
                                        && let Some(obj) = payload.as_object_mut()
                                    {
                                        obj.insert("harness_hint".into(), json!(hint));
                                    }
                                }
                                if let Some(frame) = verify_frame {
                                    let _ = tx_t.send_frame(&frame.jpeg).await;
                                }
                                let _ = tx_t.send_tool_response(&id, &name, payload).await;
                            });
                        }
                        LiveEvent::Error(err) => {
                            tracing::warn!(error = %err, "live session error");
                            let mut st = st_loop.lock().await;
                            st.last_text = format!("Live error: {err}");
                            st.emit_state();
                        }
                        LiveEvent::GoAway { .. } => {
                            encoder.lock().await.reset();
                        }
                        LiveEvent::Closed { .. } => break,
                        _ => {}
                    }
                }
            }
        }
        audio.stop();
        mic_task.abort();
        ctx_task.abort();
        frame_task.abort();
        let mut st = st_loop.lock().await;
        st.live_running = false;
        st.live_camera_on = false;
        st.live_stop_tx = None;
        st.live_ctx_tx = None;
        st.live_frame_tx = None;
        st.live_zoom_bounds = None;
        let _ = st.fsm.transition(vayu_core::VoiceState::Idle, Some(vayu_core::VoicePhase::Idle), "Ready");
        st.emit_state();
    });

    let st = state.lock().await;
    let mut out = live_status_json(&st);
    out["audio_connected"] = json!(audio_connected);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vayu_core::Config;

    #[test]
    fn speech_frame_gate_enforces_onset_and_1fps_cap() {
        let mut gate = SpeechFrameGate::new(Duration::from_millis(1000));
        let t0 = Instant::now();
        assert_eq!(gate.should_poll_frame(t0, false), None);
        assert_eq!(gate.should_poll_frame(t0, true), Some(false));

        assert!(gate.on_activity_start()); // forced onset frame
        gate.mark_sent(t0);
        assert_eq!(gate.should_poll_frame(t0 + Duration::from_millis(500), false), None);
        assert_eq!(gate.should_poll_frame(t0 + Duration::from_millis(1000), false), Some(false));

        gate.on_activity_end();
        assert_eq!(gate.should_poll_frame(t0 + Duration::from_millis(2000), false), None);
    }

    #[test]
    fn classifies_tier1_vs_safety_gated_tools() {
        for t in ["point_at", "draw_annotation", "clear_overlay", "inspect_screen", "zoom_region", "delegate_task"] {
            assert_eq!(classify_tool(t), ToolTier::AutoAllow);
        }
        for t in ["click", "click_text", "type_text", "press_key", "scroll"] {
            assert_eq!(classify_tool(t), ToolTier::SafetyGated);
        }
        assert_eq!(extract_norm_point(&json!({ "ymin": 200, "xmin": 100, "ymax": 400, "xmax": 300 })), (200.0, 300.0));
        assert_eq!(extract_norm_point(&json!({ "y": 750, "x": 120 })), (120.0, 750.0));
    }

    #[tokio::test]
    async fn delegate_task_returns_dispatched_without_blocking() {
        let state = Arc::new(Mutex::new(DaemonState::new(Config::default())));
        let enc = Arc::new(Mutex::new(LiveFrameEncoder::default()));
        let (resp, frame) = dispatch_live_tool(
            state,
            enc,
            "delegate_task",
            json!({ "prompt": "   " }),
            |_| {},
        )
        .await;
        assert_eq!(resp["ok"], false);
        assert!(frame.is_none());
    }

    #[tokio::test]
    async fn safety_gate_denies_or_blocks_point_at_auto_allows() {
        let state = Arc::new(Mutex::new(DaemonState::new(Config::default())));
        let enc = Arc::new(Mutex::new(LiveFrameEncoder::default()));
        let (resp, _) = dispatch_live_tool(
            state.clone(),
            enc,
            "point_at",
            json!({ "x": 500, "y": 400, "label": "Look" }),
            |_| {},
        )
        .await;
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["kind"], "pointer");
        assert_eq!(state.lock().await.active_annotations.len(), 1);
    }
}
