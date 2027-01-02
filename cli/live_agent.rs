//! Dual-loop Live Agent session adapter (`provider = "agent"`).
//! Connects Vayu's existing STT/TTS speech pipeline (`build_ollama_speech_hooks`) directly
//! to any coding/reasoning CLI agent (`codex`, `claude`, `opencode`, `omp`, `agy`) with:
//! - Energy-based VAD utterance segmentation (half-duplex & echo-gated full-duplex barge-in)
//! - Zero-LLM reflex bypass (`should_skip_llm`)
//! - Per-agent Live Speech overrides (`model`, `effort`, `fast`, `extra_args`)
//! - Streaming speculative sentence-chunked TTS (`split_tts_sentences`) + cancellation

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde_json::Value;
use tokio::sync::{Mutex, mpsc};
use vayu_core::config::{Config, LiveAgentProfile};
use vayu_core::{Result, VayuError};
use vayu_live::LiveEvent;
use vayu_live::ollama::OllamaSpeechHooks;

use crate::live_audio::LIVE_INPUT_RATE;

const MAX_SPOKEN_HISTORY: usize = 4;
const VAD_RMS_ONSET: f32 = 0.024;
const VAD_RMS_BARGE_IN: f32 = 0.085;
const VAD_RMS_CONTINUE: f32 = 0.016;
const VAD_FLOOR_MIN: f32 = 0.002;
const VAD_FLOOR_MAX: f32 = 0.045;
const VAD_CALIB_FRAMES: u8 = 6;
const VAD_HANGOVER_MS: u64 = 650;
const VAD_MIN_SPEECH_MS: u64 = 220;
const VAD_BARGE_IN_MS: u64 = 120;
const VAD_MAX_SPEECH_MS: u64 = 10_000;
const AGENT_TIMEOUT_SEC: u64 = 90;

/// Compute the warm-pool tag for Live Agent mode:
/// - `None` when the effective model and latency settings match chat's (shares its warm process).
/// - `Some("live:...")` when any differ, so chat's settings are never silently reused.
fn live_pool_tag(base: &Config, patched: &Config, agent: &str) -> Option<String> {
    let settings = |cfg: &Config| -> Option<String> {
        let a = &cfg.agents;
        let parts: Vec<&str> = match agent {
            "codex" => vec![&a.codex.model, &a.codex.effort, &a.codex.service_tier, &a.codex.reasoning_summary],
            "omp" => vec![&a.omp.model, &a.omp.thinking],
            "opencode" => {
                vec![&a.opencode.model, &a.opencode.effort, if a.opencode.thinking { "thinking" } else { "" }]
            }
            "agy" => vec![&a.agy.model, &a.agy.effort],
            _ => return None,
        };
        Some(parts.iter().map(|p| p.trim()).collect::<Vec<_>>().join("|"))
    };
    let live = settings(patched)?;
    (settings(base)? != live).then(|| format!("live:{live}"))
}

/// True when `extra_args` only contains flags already honored by warm sessions (`--ephemeral` or empty).
fn extra_args_warm_compatible(cfg: &Config, agent: &str) -> bool {
    let Some(prof) = cfg.live.agent_profiles.get(agent) else {
        return true;
    };
    prof.extra_args
        .iter()
        .all(|a| matches!(a.trim(), "" | "--ephemeral"))
}

/// Apply `cfg.live.agent_profiles[agent]` overrides onto a cloned `Config` for Live turns.
/// When `fast = true`, maps to the lowest-latency supported flags without overriding explicit values.
pub fn apply_live_agent_overrides(cfg: &Config, agent: &str) -> Config {
    let mut out = cfg.clone();
    let key = agent.trim().to_ascii_lowercase();
    let profile: LiveAgentProfile = cfg
        .live
        .agent_profiles
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let model = profile.model.trim();
    let effort = profile.effort.trim().to_ascii_lowercase();
    match key.as_str() {
        "codex" => {
            if !model.is_empty() {
                out.agents.codex.model = model.to_string();
            }
            if !effort.is_empty() {
                // gpt-6-luna rejects `--effort minimal` with HTTP 400; normalize to `low`.
                out.agents.codex.effort = if effort == "minimal" { "low".into() } else { effort };
            } else if profile.fast && out.agents.codex.effort.trim().is_empty() {
                out.agents.codex.effort = "low".into();
            }
            if profile.fast {
                if out.agents.codex.service_tier.trim().is_empty() {
                    out.agents.codex.service_tier = "fast".into();
                }
                if out.agents.codex.reasoning_summary.trim().is_empty() {
                    out.agents.codex.reasoning_summary = "none".into();
                }
            }
            out.agents.codex.extra_args.extend(profile.extra_args);
        }
        "omp" => {
            if !model.is_empty() {
                out.agents.omp.model = model.to_string();
            }
            if !effort.is_empty() {
                out.agents.omp.thinking = effort;
            } else if profile.fast && out.agents.omp.thinking.trim().is_empty() {
                out.agents.omp.thinking = "low".into();
            }
            out.agents.omp.extra_args.extend(profile.extra_args);
        }
        "claude" => {
            if !model.is_empty() {
                out.agents.claude.model = model.to_string();
            }
            if !effort.is_empty() {
                out.agents.claude.effort = effort;
            } else if profile.fast && out.agents.claude.effort.trim().is_empty() {
                out.agents.claude.effort = "low".into();
            }
            out.agents.claude.extra_args.extend(profile.extra_args);
        }
        "opencode" => {
            if !model.is_empty() {
                out.agents.opencode.model = model.to_string();
            }
            if !effort.is_empty() {
                out.agents.opencode.effort = effort;
            }
            if profile.fast {
                out.agents.opencode.thinking = false;
            }
            out.agents.opencode.extra_args.extend(profile.extra_args);
        }
        "agy" => {
            if !model.is_empty() {
                out.agents.agy.model = model.to_string();
            }
            if !effort.is_empty() {
                out.agents.agy.effort = effort;
            } else if profile.fast && out.agents.agy.effort.trim().is_empty() {
                out.agents.agy.effort = "low".into();
            }
            out.agents.agy.extra_args.extend(profile.extra_args);
        }
        _ => {}
    }
    out
}

/// Full rules: sent on the first turn and whenever the warm thread may not hold them yet.
const AGENT_SPEECH_RULES: &str = "\
Reply in 1–2 short plain English sentences unless the user asked for another language; no markdown, code or diffs. \
For slow or background work, first say \"I am starting that right now.\" on its own line, then call `delegate_task` \
(if you lack that tool, run it detached) and end the turn. No sleeps or full dumps. \
Without live tools, act with `vayu act combo|click|type` (`click-text` on Android/Windows AX), `vayu window focus <id>` or (Linux) `vayu workspace switch <n>`; \
prefer a shortcut over clicking. Check the focused window before closing anything. \
Confirm destructive, payment or send actions first. Say done only after a fresh screenshot shows it.\n";

/// One-line stand-in once a warm session already holds `AGENT_SPEECH_RULES`.
const AGENT_SPEECH_REMINDER: &str = "Same live voice rules: 1–2 short spoken sentences; \
confirm destructive, payment or send actions first; say done only after a fresh screenshot.\n";

/// Shortest first TTS chunk, so cues like "Starting that now." speak immediately.
const FIRST_CHUNK_MIN_WORDS: usize = 2;
const NEXT_CHUNK_MIN_WORDS: usize = 8;
/// Sentences synthesized ahead of the one being emitted.
const TTS_PREFETCH: usize = 1;

static NEXT_FRAME_ID: AtomicU64 = AtomicU64::new(0);

fn next_frame_path() -> std::path::PathBuf {
    let id = NEXT_FRAME_ID.fetch_add(1, Ordering::Relaxed);
    vayu_core::config::writable_temp_dir().join(format!("vayu-live-agent-frame-{}-{id}.jpg", std::process::id()))
}

/// Build an asymmetric compact voice prompt sharing the same live system context
/// and latest captured screen/camera frame as Gemini Live / OpenAI Realtime.
pub fn build_agent_live_prompt(
    platform: &str,
    system_instruction: &str,
    include_full_context: bool,
    rules_primed: bool,
    frame_info: Option<(&std::path::Path, u64)>,
    context_notes: &[String],
    history: &[(String, String)],
    user_text: &str,
) -> String {
    let mut out = if include_full_context && !system_instruction.trim().is_empty() {
        format!(
            "{}\n\n[LIVE AGENT SPEECH MODE]\n{AGENT_SPEECH_RULES}",
            system_instruction.trim()
        )
    } else {
        let rules = if rules_primed { AGENT_SPEECH_REMINDER } else { AGENT_SPEECH_RULES };
        format!("Live voice mode on {platform}. {rules}")
    };
    if let Some((path, age_sec)) = frame_info {
        out.push_str(&format!(
            "\nLatest screen frame ([0..1000] X/Y coordinate rulers, updated {age_sec}s ago): {}\n\
             Inspect this image file whenever answering about or acting on what is on screen.\n",
            path.display()
        ));
    }
    if !context_notes.is_empty() {
        out.push_str("\nContext notes:\n");
        for note in context_notes {
            out.push_str(&format!("- {note}\n"));
        }
    }
    let recent_start = history.len().saturating_sub(MAX_SPOKEN_HISTORY);
    if recent_start < history.len() {
        out.push_str("\nRecent spoken turns:\n");
        for (u, a) in &history[recent_start..] {
            out.push_str(&format!("User: {u}\nAssistant: {a}\n"));
        }
    }
    out.push_str(&format!("\nUser: {user_text}"));
    out
}

/// Drain complete sentence chunks from a streaming buffer by byte offset so trailing
/// whitespace in the unconsumed tail is preserved (never glues `"Next "` + `"I"` -> `"NextI"`).
fn drain_complete_sentences(buf: &mut String, min_words: usize) -> Vec<String> {
    let min_w = min_words.max(1);
    let mut out = Vec::new();
    let mut cut_at = 0usize;
    let mut iter = buf.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        // At end-of-buffer a `.` may still be a decimal point, so only unambiguous marks close.
        let at_boundary = match iter.peek() {
            Some((_, n)) => ch == '\n' || n.is_whitespace(),
            None => matches!(ch, '\n' | '?' | '!' | '।'),
        };
        if matches!(ch, '.' | '?' | '!' | '\n' | '।') && at_boundary {
            let end = idx + ch.len_utf8();
            let piece = buf[cut_at..end].trim();
            if piece.split_whitespace().count() >= min_w {
                out.push(piece.to_string());
                cut_at = end;
            }
        }
    }
    if cut_at > 0 {
        let rest_start = buf[cut_at..].find(|c: char| !c.is_whitespace()).map_or(buf.len(), |o| cut_at + o);
        buf.drain(..rest_start);
    }
    out
}

fn pcm_rms(pcm: &[u8]) -> f32 {
    let mut sum = 0.0_f64;
    let mut n = 0usize;
    for chunk in pcm.chunks_exact(2) {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0;
        sum += f64::from(s * s);
        n += 1;
    }
    if n == 0 { 0.0 } else { (sum / n as f64).sqrt() as f32 }
}

fn bytes_to_ms(bytes: usize) -> u64 {
    let samples = (bytes / 2) as u64;
    samples.saturating_mul(1000) / u64::from(LIVE_INPUT_RATE)
}

#[derive(Debug, Default)]
struct VadStep {
    started: bool,
    barge_in: bool,
    ended: Option<Vec<u8>>,
}

#[derive(Default)]
struct VadBuffer {
    active: bool,
    noise_floor: f32,
    init_frames: u8,
    buf: Vec<u8>,
    speech_bytes: usize,
    silence_bytes: usize,
    barge_in_bytes: usize,
    barge_in_fired: bool,
}

impl VadBuffer {
    fn reset_utterance(&mut self) {
        self.active = false;
        self.buf.clear();
        self.speech_bytes = 0;
        self.silence_bytes = 0;
        self.barge_in_bytes = 0;
        self.barge_in_fired = false;
    }

    fn push(&mut self, chunk: &[u8], speaking: bool, full_duplex: bool) -> VadStep {
        let rms = pcm_rms(chunk);
        if speaking && !full_duplex {
            // Clear any pre-TTS partial utterance so it is never stitched onto post-TTS speech.
            self.reset_utterance();
            return VadStep::default();
        }
        // Calibrate room/laptop fan noise floor, clamped so speaking on frame 0–5 never deafens VAD.
        if self.init_frames < VAD_CALIB_FRAMES && !speaking {
            let clamped = rms.clamp(VAD_FLOOR_MIN, VAD_FLOOR_MAX);
            self.noise_floor = if self.init_frames == 0 {
                clamped
            } else {
                (self.noise_floor * 0.5 + clamped * 0.5).clamp(VAD_FLOOR_MIN, VAD_FLOOR_MAX)
            };
            self.init_frames += 1;
            return VadStep::default();
        }
        let onset = if speaking && full_duplex {
            (self.noise_floor * 3.0).max(VAD_RMS_BARGE_IN)
        } else {
            (self.noise_floor * 2.0).clamp(VAD_RMS_ONSET, 0.095)
        };
        let cont = if speaking && full_duplex {
            onset * 0.72
        } else {
            (self.noise_floor * 1.4).clamp(VAD_RMS_CONTINUE, 0.07)
        };
        let mut step = VadStep::default();
        if !self.active {
            if rms >= onset {
                self.active = true;
                self.buf.clear();
                self.buf.extend_from_slice(chunk);
                self.speech_bytes = chunk.len();
                self.silence_bytes = 0;
                self.barge_in_bytes = if speaking { chunk.len() } else { 0 };
                self.barge_in_fired = false;
                step.started = true;
                tracing::debug!(rms, onset, floor = self.noise_floor, "live agent VAD onset");
            } else if !speaking {
                let sample = rms.clamp(VAD_FLOOR_MIN, VAD_FLOOR_MAX);
                self.noise_floor = (self.noise_floor * 0.92 + sample * 0.08).clamp(VAD_FLOOR_MIN, VAD_FLOOR_MAX);
            }
            return step;
        }
        self.buf.extend_from_slice(chunk);
        if rms >= cont {
            self.speech_bytes += chunk.len();
            self.silence_bytes = 0;
            if speaking && !self.barge_in_fired {
                self.barge_in_bytes += chunk.len();
                if bytes_to_ms(self.barge_in_bytes) >= VAD_BARGE_IN_MS {
                    self.barge_in_fired = true;
                    step.barge_in = true;
                }
            }
        } else {
            self.silence_bytes += chunk.len();
        }
        let finished = bytes_to_ms(self.silence_bytes) >= VAD_HANGOVER_MS
            || bytes_to_ms(self.buf.len()) >= VAD_MAX_SPEECH_MS;
        if !finished {
            return step;
        }
        let utt = std::mem::take(&mut self.buf);
        let speech_ms = bytes_to_ms(self.speech_bytes);
        let total_ms = bytes_to_ms(utt.len());
        let valid = speech_ms >= VAD_MIN_SPEECH_MS;
        self.reset_utterance();
        tracing::debug!(speech_ms, total_ms, valid, "live agent VAD utterance ended");
        step.ended = valid.then_some(utt);
        step
    }
}

struct FrameSlot {
    path: std::path::PathBuf,
    updated_at: Option<std::time::Instant>,
}

struct AgentWorker {
    cfg: Config,
    agent: String,
    platform: String,
    system_instruction: String,
    full_duplex: bool,
    hooks: OllamaSpeechHooks,
    ev_tx: mpsc::UnboundedSender<LiveEvent>,
    vad: Mutex<VadBuffer>,
    history: Mutex<Vec<(String, String)>>,
    context_notes: Mutex<Vec<String>>,
    frame: std::sync::Mutex<FrameSlot>,
    sent_full_context: AtomicBool,
    /// True while the last turn ran in a warm session, which therefore holds the speech rules.
    warm_primed: AtomicBool,
    speaking: AtomicBool,
    cancel: std::sync::Mutex<Arc<AtomicBool>>,
}

impl AgentWorker {
    fn store_frame(&self, jpeg: &[u8]) {
        if jpeg.is_empty() {
            return;
        }
        let Ok(mut slot) = self.frame.lock() else { return };
        let tmp = slot.path.with_extension("jpg.tmp");
        if std::fs::write(&tmp, jpeg).is_ok() && std::fs::rename(&tmp, &slot.path).is_ok() {
            slot.updated_at = Some(std::time::Instant::now());
            tracing::trace!(bytes = jpeg.len(), path = %slot.path.display(), "live agent frame updated");
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    fn current_frame_info(&self) -> Option<(std::path::PathBuf, u64)> {
        let slot = self.frame.lock().ok()?;
        let updated = slot.updated_at?;
        slot.path.is_file().then(|| (slot.path.clone(), updated.elapsed().as_secs()))
    }
    fn cancel_active_sync(&self) {
        self.speaking.store(false, Ordering::SeqCst);
        if let Ok(cur) = self.cancel.lock() {
            cur.store(true, Ordering::SeqCst);
        }
    }

    async fn cancel_active(&self) {
        self.cancel_active_sync();
    }

    fn start_new_cancel(&self) -> Arc<AtomicBool> {
        let next = Arc::new(AtomicBool::new(false));
        if let Ok(mut cur) = self.cancel.lock() {
            cur.store(true, Ordering::SeqCst);
            *cur = next.clone();
        }
        next
    }

    async fn dispatch_utterance(self: &Arc<Self>, audio: Vec<u8>) {
        let Some(stt) = self.hooks.stt.clone() else {
            let _ = self.ev_tx.send(LiveEvent::Error("STT hook unavailable for Live Agent mode".into()));
            return;
        };
        let worker = self.clone();
        tokio::spawn(async move {
            let t0 = std::time::Instant::now();
            let audio_ms = bytes_to_ms(audio.len());
            let text_res = tokio::task::spawn_blocking(move || stt(&audio)).await;
            let text = match text_res {
                Ok(Ok(t)) => t.trim().to_string(),
                Ok(Err(e)) => {
                    tracing::warn!(error = %e, audio_ms, "live agent STT failed");
                    let _ = worker.ev_tx.send(LiveEvent::Error(format!("STT failed: {e}")));
                    return;
                }
                Err(e) => {
                    tracing::warn!(error = %e, audio_ms, "live agent STT task failed");
                    return;
                }
            };
            if text.is_empty() {
                tracing::debug!(audio_ms, stt_ms = t0.elapsed().as_millis() as u64, "live agent STT empty/filtered");
                return;
            }
            tracing::info!(
                audio_ms,
                stt_ms = t0.elapsed().as_millis() as u64,
                chars = text.len(),
                "live agent transcript"
            );
            let _ = worker.ev_tx.send(LiveEvent::Transcript {
                text: text.clone(),
                is_user: true,
                finished: true,
            });
            if worker.hooks.should_skip_llm.as_ref().is_some_and(|f| f(&text)) {
                let _ = worker.ev_tx.send(LiveEvent::TurnComplete);
                return;
            }
            worker.run_turn(text).await;
        });
    }

    async fn handle_audio(self: &Arc<Self>, pcm16k: &[u8]) {
        let is_spk = self.speaking.load(Ordering::SeqCst);
        let step = self.vad.lock().await.push(pcm16k, is_spk, self.full_duplex);
        if step.started {
            let _ = self.ev_tx.send(LiveEvent::ActivityStart);
        }
        if step.barge_in {
            self.cancel_active().await;
            let _ = self.ev_tx.send(LiveEvent::Interrupted);
        }
        if let Some(audio) = step.ended {
            let _ = self.ev_tx.send(LiveEvent::ActivityEnd);
            self.dispatch_utterance(audio).await;
        }
    }

    async fn run_turn(self: &Arc<Self>, user_text: String) {
        let cancel = self.start_new_cancel();
        let include_full = !self.sent_full_context.swap(true, Ordering::SeqCst);
        let frame_own = self.current_frame_info();
        let frame_ref = frame_own.as_ref().map(|(p, age)| (p.as_path(), *age));
        let prompt = {
            let notes = self.context_notes.lock().await;
            let hist = self.history.lock().await;
            build_agent_live_prompt(
                &self.platform,
                &self.system_instruction,
                include_full,
                self.warm_primed.load(Ordering::SeqCst),
                frame_ref,
                &notes,
                &hist,
                &user_text,
            )
        };
        let cfg = apply_live_agent_overrides(&self.cfg, &self.agent);
        let pool_tag = live_pool_tag(&self.cfg, &cfg, &self.agent);
        let use_warm = extra_args_warm_compatible(&self.cfg, &self.agent);
        let agent_name = self.agent.clone();
        let ev_tx = self.ev_tx.clone();
        let tts = self.hooks.tts.clone();
        let (chunk_tx, mut chunk_rx) = mpsc::unbounded_channel::<String>();

        let cancel_tts = cancel.clone();
        let ev_tts = ev_tx.clone();
        let speaking_ref = self.clone();
        let tts_task = tokio::spawn(async move {
            // Synthesis runs ahead of emission; the queue keeps playback order.
            let (queue, mut queued) = mpsc::channel::<tokio::task::JoinHandle<Result<Vec<u8>>>>(TTS_PREFETCH);
            let cancel_emit = cancel_tts.clone();
            let emitter = tokio::spawn(async move {
                while let Some(job) = queued.recv().await {
                    if cancel_emit.load(Ordering::SeqCst) {
                        break;
                    }
                    let wav = job.await;
                    if cancel_emit.load(Ordering::SeqCst) {
                        break;
                    }
                    emit_synthesized(&ev_tts, wav, &speaking_ref);
                }
            });
            let mut buf = String::new();
            let mut first = true;
            while let Some(tok) = chunk_rx.recv().await {
                if cancel_tts.load(Ordering::SeqCst) {
                    return;
                }
                buf.push_str(&tok);
                let min_w = if first { FIRST_CHUNK_MIN_WORDS } else { NEXT_CHUNK_MIN_WORDS };
                for sentence in drain_complete_sentences(&mut buf, min_w) {
                    first = false;
                    queue_synthesis(&queue, tts.as_ref(), sentence).await;
                }
            }
            if !cancel_tts.load(Ordering::SeqCst) && !buf.trim().is_empty() {
                queue_synthesis(&queue, tts.as_ref(), buf.trim().to_string()).await;
            }
            drop(queue);
            let _ = emitter.await;
        });

        let cancel_agent = cancel.clone();
        let ev_stream = ev_tx.clone();
        let streamed_any = Arc::new(AtomicBool::new(false));
        let streamed_flag = streamed_any.clone();
        let sink: crate::agent_stream::EventSink = Arc::new(move |ev: crate::agent_stream::AgentEvent| {
            // A tool call ends the spoken cue even if the agent streamed no trailing newline.
            if matches!(ev, crate::agent_stream::AgentEvent::ToolCall { .. }) {
                let _ = chunk_tx.send("\n".into());
            } else if let crate::agent_stream::AgentEvent::Chunk(txt) = ev {
                let clean = crate::agent::strip_ansi(&txt);
                if !clean.is_empty() && !cancel_agent.load(Ordering::SeqCst) {
                    streamed_flag.store(true, Ordering::SeqCst);
                    // Stream straight to the HUD text pill & chat as soon as each token arrives.
                    let _ = ev_stream.send(LiveEvent::Transcript {
                        text: clean.clone(),
                        is_user: false,
                        finished: false,
                    });
                    let _ = chunk_tx.send(clean);
                }
            }
        });
        let cancel_turn = cancel.clone();
        let primed = self.clone();
        let agent_res = tokio::task::spawn_blocking(move || {
            let t0 = std::time::Instant::now();
            if use_warm
                && let Some(warm_res) = crate::agent_pool::try_run_warm_turn_tagged(
                    &cfg,
                    &agent_name,
                    pool_tag.as_deref(),
                    true,
                    &prompt,
                    AGENT_TIMEOUT_SEC,
                    Some(&cancel_turn),
                    None,
                    Some(&sink),
                    None,
                )
            {
                primed.warm_primed.store(warm_res.is_ok(), Ordering::SeqCst);
                tracing::info!(
                    agent = %agent_name,
                    warm = true,
                    tag = pool_tag.as_deref().unwrap_or("shared"),
                    elapsed_ms = t0.elapsed().as_millis() as u64,
                    "live agent turn complete"
                );
                return warm_res;
            }
            primed.warm_primed.store(false, Ordering::SeqCst);
            let cold_res = crate::agent::run_agent_prompt_cold_events(
                &cfg,
                Some(&agent_name),
                &prompt,
                AGENT_TIMEOUT_SEC,
                Some(&cancel_turn),
                Some(sink),
            );
            tracing::info!(
                agent = %agent_name,
                warm = false,
                elapsed_ms = t0.elapsed().as_millis() as u64,
                "live agent turn complete"
            );
            cold_res
        })
        .await;

        let _ = tts_task.await;
        // Only clear speaking when this turn is still active; cancelled Turn A must not clobber Turn B.
        if cancel.load(Ordering::SeqCst) {
            return;
        }
        self.speaking.store(false, Ordering::SeqCst);
        match agent_res {
            Ok(Ok((_resolved, reply))) => {
                let clean = reply.trim().to_string();
                if !clean.is_empty() {
                    let tail_text = if streamed_any.load(Ordering::SeqCst) {
                        String::new()
                    } else {
                        clean.clone()
                    };
                    let _ = ev_tx.send(LiveEvent::Transcript {
                        text: tail_text,
                        is_user: false,
                        finished: true,
                    });
                    let mut hist = self.history.lock().await;
                    hist.push((user_text, clean));
                    if hist.len() > MAX_SPOKEN_HISTORY {
                        let drop_n = hist.len() - MAX_SPOKEN_HISTORY;
                        hist.drain(..drop_n);
                    }
                }
                let _ = ev_tx.send(LiveEvent::TurnComplete);
            }
            Ok(Err(e)) => {
                let _ = ev_tx.send(LiveEvent::Error(format!("agent '{}' error: {e}", self.agent)));
                let _ = ev_tx.send(LiveEvent::TurnComplete);
            }
            Err(e) => {
                let _ = ev_tx.send(LiveEvent::Error(format!("agent task failed: {e}")));
                let _ = ev_tx.send(LiveEvent::TurnComplete);
            }
        }
    }
}

async fn queue_synthesis(
    queue: &mpsc::Sender<tokio::task::JoinHandle<Result<Vec<u8>>>>,
    tts: Option<&vayu_live::ollama::TtsHook>,
    sentence: String,
) {
    let Some(tts_fn) = tts.cloned() else { return };
    // Reserve first so at most `TTS_PREFETCH` jobs run ahead of the one being awaited.
    if let Ok(slot) = queue.reserve().await {
        slot.send(tokio::task::spawn_blocking(move || tts_fn(&sentence)));
    }
}

fn emit_synthesized(
    ev_tx: &mpsc::UnboundedSender<LiveEvent>,
    wav: std::result::Result<Result<Vec<u8>>, tokio::task::JoinError>,
    worker: &AgentWorker,
) {
    match wav {
        Ok(Ok(pcm24k)) if !pcm24k.is_empty() => {
            worker.speaking.store(true, Ordering::SeqCst);
            let _ = ev_tx.send(LiveEvent::AudioOut(pcm24k));
        }
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!(error = %e, "live agent TTS failed"),
        Err(e) => tracing::warn!(error = %e, "live agent TTS task failed"),
    }
}

impl Drop for AgentWorker {
    fn drop(&mut self) {
        // `AgentLiveTx` clones outlive the session and may rewrite the frame after it drops.
        if let Ok(slot) = self.frame.get_mut() {
            let _ = std::fs::remove_file(&slot.path);
            let _ = std::fs::remove_file(slot.path.with_extension("jpg.tmp"));
        }
    }
}

#[derive(Clone)]
pub struct AgentLiveTx(Arc<AgentWorker>);

impl AgentLiveTx {
    pub async fn send_audio(&self, pcm_16k_s16: &[u8]) -> Result<()> {
        self.0.handle_audio(pcm_16k_s16).await;
        Ok(())
    }

    pub async fn send_frame(&self, jpeg: &[u8]) -> Result<()> {
        self.0.store_frame(jpeg);
        Ok(())
    }

    pub async fn send_tool_response(&self, _id: &str, _name: &str, _payload: Value) -> Result<()> {
        Ok(())
    }

    pub async fn send_context(&self, text: &str) -> Result<()> {
        let t = text.trim();
        if !t.is_empty() {
            let mut notes = self.0.context_notes.lock().await;
            notes.push(t.to_string());
            if notes.len() > MAX_SPOKEN_HISTORY {
                let drop_n = notes.len() - MAX_SPOKEN_HISTORY;
                notes.drain(..drop_n);
            }
        }
        Ok(())
    }

    pub async fn cancel_response(&self) -> Result<()> {
        self.0.cancel_active().await;
        Ok(())
    }
}

pub struct AgentLiveSession {
    worker: Arc<AgentWorker>,
    ev_rx: mpsc::UnboundedReceiver<LiveEvent>,
}

impl AgentLiveSession {
    pub fn connect(
        cfg: Config,
        platform: String,
        system_instruction: String,
        full_duplex: bool,
        hooks: OllamaSpeechHooks,
    ) -> Result<Self> {
        let agent = cfg.live.agent.trim().to_ascii_lowercase();
        let agent = if agent.is_empty() { "codex".to_string() } else { agent };
        if !crate::agent::SUPPORTED_AGENTS.contains(&agent.as_str()) {
            return Err(VayuError::InvalidArgs(format!(
                "unsupported live agent '{agent}' (use: {})",
                crate::agent::SUPPORTED_AGENTS.join(", ")
            )));
        }
        if extra_args_warm_compatible(&cfg, &agent) {
            let patched = apply_live_agent_overrides(&cfg, &agent);
            let tag = live_pool_tag(&cfg, &patched, &agent);
            crate::agent_pool::prewarm_live_agent(patched, agent.clone(), tag);
        }
        let frame_path = next_frame_path();
        let (ev_tx, ev_rx) = mpsc::unbounded_channel();
        let worker = Arc::new(AgentWorker {
            cfg,
            agent,
            platform,
            system_instruction,
            full_duplex,
            hooks,
            ev_tx,
            vad: Mutex::new(VadBuffer::default()),
            history: Mutex::new(Vec::new()),
            context_notes: Mutex::new(Vec::new()),
            frame: std::sync::Mutex::new(FrameSlot { path: frame_path, updated_at: None }),
            sent_full_context: AtomicBool::new(false),
            warm_primed: AtomicBool::new(false),
            speaking: AtomicBool::new(false),
            cancel: std::sync::Mutex::new(Arc::new(AtomicBool::new(false))),
        });
        Ok(Self { worker, ev_rx })
    }

    pub fn tx_session(&self) -> AgentLiveTx {
        AgentLiveTx(self.worker.clone())
    }

    pub async fn send_frame(&self, jpeg: &[u8]) -> Result<()> {
        self.worker.store_frame(jpeg);
        Ok(())
    }

    pub async fn recv_event(&mut self) -> Option<LiveEvent> {
        self.ev_rx.recv().await
    }
}

impl Drop for AgentLiveSession {
    fn drop(&mut self) {
        self.worker.cancel_active_sync();
        if let Ok(slot) = self.worker.frame.lock() {
            let _ = std::fs::remove_file(&slot.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_and_override_profiles_map_per_agent() {
        let mut cfg = Config::default();
        cfg.agents.codex.effort = String::new();
        cfg.agents.codex.service_tier = String::new();
        cfg.live.agent_profiles.insert(
            "codex".into(),
            LiveAgentProfile {
                model: "o4-mini".into(),
                effort: String::new(),
                fast: true,
                extra_args: vec!["--ephemeral".into()],
            },
        );
        let patched = apply_live_agent_overrides(&cfg, "codex");
        assert_eq!(patched.agents.codex.model, "o4-mini");
        assert_eq!(patched.agents.codex.effort, "low");
        assert_eq!(patched.agents.codex.service_tier, "fast");
        assert_eq!(patched.agents.codex.reasoning_summary, "none");
        assert_eq!(patched.agents.codex.extra_args, vec!["--ephemeral"]);

        cfg.live.agent_profiles.insert(
            "omp".into(),
            LiveAgentProfile {
                model: "flash".into(),
                effort: "minimal".into(),
                fast: true,
                extra_args: vec![],
            },
        );
        let omp_patched = apply_live_agent_overrides(&cfg, "omp");
        assert_eq!(omp_patched.agents.omp.model, "flash");
        assert_eq!(omp_patched.agents.omp.thinking, "minimal");

        cfg.agents.agy.effort = String::new();
        cfg.live.agent_profiles.insert(
            "agy".into(),
            LiveAgentProfile { model: String::new(), effort: String::new(), fast: true, extra_args: vec![] },
        );
        let agy_patched = apply_live_agent_overrides(&cfg, "agy");
        assert_eq!(agy_patched.agents.agy.effort, "low");

        cfg.live.agent_profiles.insert(
            "codex".into(),
            LiveAgentProfile {
                model: String::new(),
                effort: "minimal".into(),
                fast: false,
                extra_args: vec![],
            },
        );
        let codex_min = apply_live_agent_overrides(&cfg, "codex");
        assert_eq!(codex_min.agents.codex.effort, "low");
    }

    #[test]
    fn voice_prompt_caps_rolling_history_and_includes_live_context_and_frame() {
        let hist: Vec<(String, String)> = (0..6)
            .map(|i| (format!("u{i}"), format!("a{i}")))
            .collect();
        let notes = vec!["Build finished".to_string()];
        let frame = std::path::Path::new("/tmp/vayu-live-frame.jpg");
        let prompt = build_agent_live_prompt(
            "linux-hyprland",
            "[ROLE & VOICE]\nVayu live context rules",
            true,
            false,
            Some((frame, 2)),
            &notes,
            &hist,
            "Explain auth.rs",
        );
        assert!(prompt.contains("[ROLE & VOICE]\nVayu live context rules"));
        assert!(prompt.contains("Latest screen frame"));
        assert!(prompt.contains("/tmp/vayu-live-frame.jpg"));
        assert!(prompt.contains("updated 2s ago"));
        assert!(prompt.contains("Context notes:\n- Build finished"));
        assert!(!prompt.contains("User: u0"));
        assert!(!prompt.contains("User: u1"));
        assert!(prompt.contains("User: u2"));
        assert!(prompt.contains("User: u5"));
        assert!(prompt.contains("User: Explain auth.rs"));
    }

    #[test]
    fn drain_sentences_preserves_spaces_between_streamed_tokens() {
        let mut buf = "First short sentence is ready. Next ".to_string();
        let first = drain_complete_sentences(&mut buf, 4);
        assert_eq!(first, vec!["First short sentence is ready."]);
        buf.push_str("word arrives now.");
        assert_eq!(buf, "Next word arrives now.");
    }

    #[test]
    fn vad_calibrates_noisy_room_floor_and_handles_barge_in() {
        let mut vad = VadBuffer::default();
        let noise: Vec<u8> = (0..1600).flat_map(|_| (900i16).to_le_bytes()).collect(); // ~0.027 RMS laptop fan
        let loud: Vec<u8> = (0..1600).flat_map(|_| (12000i16).to_le_bytes()).collect(); // ~0.366 RMS speech
        for _ in 0..VAD_CALIB_FRAMES {
            let s = vad.push(&noise, false, false);
            assert!(!s.barge_in && s.ended.is_none());
        }
        // Ambient laptop noise must NOT latch VAD open.
        assert!(!vad.push(&noise, false, false).started);
        assert!(!vad.active);
        // Real speech opens VAD, then half-duplex playback clears pre-TTS buffer.
        assert!(vad.push(&loud, false, false).started);
        assert!(vad.active);
        let _ = vad.push(&loud, true, false);
        assert!(!vad.active);
        assert!(vad.buf.is_empty());
        // Full-duplex triggers barge-in once sustained >= 120 ms.
        assert!(!vad.push(&loud, true, true).barge_in);
        assert!(vad.push(&loud, true, true).barge_in);
    }

    #[test]
    fn vad_clamps_calibration_spike_without_deafening() {
        let mut vad = VadBuffer::default();
        let spike: Vec<u8> = (0..1600).flat_map(|_| (16000i16).to_le_bytes()).collect(); // loud speech on frame 0..5
        let normal: Vec<u8> = (0..1600).flat_map(|_| (4000i16).to_le_bytes()).collect(); // ~0.122 RMS speech
        for _ in 0..VAD_CALIB_FRAMES {
            let _ = vad.push(&spike, false, false);
        }
        assert!(vad.noise_floor <= VAD_FLOOR_MAX);
        // Subsequent normal speech MUST still open VAD (never deafened).
        assert!(vad.push(&normal, false, false).started);
    }

    #[test]
    fn live_pool_tag_shares_chat_slot_unless_model_differs() {
        let mut base = Config::default();
        base.agents.codex.model = "gpt-5".into();
        let same = apply_live_agent_overrides(&base, "codex");
        assert_eq!(live_pool_tag(&base, &same, "codex"), None);

        base.live.agent_profiles.insert(
            "codex".into(),
            LiveAgentProfile { model: "o4-mini".into(), effort: String::new(), fast: true, extra_args: vec![] },
        );
        let diff = apply_live_agent_overrides(&base, "codex");
        assert_eq!(live_pool_tag(&base, &diff, "codex").as_deref(), Some("live:o4-mini|low|fast|none"));
    }

    #[test]
    fn live_pool_tag_separates_latency_settings_with_same_model() {
        for (agent, profile_effort, fast) in
            [("codex", "", true), ("agy", "high", false), ("omp", "low", false), ("opencode", "low", false)]
        {
            let mut base = Config::default();
            base.live.agent_profiles.insert(
                agent.into(),
                LiveAgentProfile { model: String::new(), effort: profile_effort.into(), fast, extra_args: vec![] },
            );
            let patched = apply_live_agent_overrides(&base, agent);
            assert!(live_pool_tag(&base, &patched, agent).is_some(), "{agent} must not reuse chat's slot");
            // Chat configured identically: share one warm process.
            assert_eq!(live_pool_tag(&patched, &patched, agent), None, "{agent}");
        }
    }

    #[test]
    fn short_spoken_cue_drains_on_newline_but_not_on_a_bare_period() {
        let mut buf = "Starting that now.".to_string();
        assert!(drain_complete_sentences(&mut buf, FIRST_CHUNK_MIN_WORDS).is_empty());
        buf.push('\n');
        assert_eq!(drain_complete_sentences(&mut buf, FIRST_CHUNK_MIN_WORDS), vec!["Starting that now."]);
        assert!(buf.is_empty());
        let mut decimal = "Version is 3.".to_string();
        assert!(drain_complete_sentences(&mut decimal, FIRST_CHUNK_MIN_WORDS).is_empty());
        let mut question = "Close it?".to_string();
        assert_eq!(drain_complete_sentences(&mut question, FIRST_CHUNK_MIN_WORDS), vec!["Close it?"]);
    }

    #[test]
    fn follow_up_prompt_shrinks_only_when_the_warm_thread_holds_the_rules() {
        let prompt = |primed| build_agent_live_prompt("linux", "ctx", false, primed, None, &[], &[], "hi");
        assert!(prompt(false).contains(AGENT_SPEECH_RULES));
        assert!(prompt(true).contains(AGENT_SPEECH_REMINDER));
        assert!(prompt(true).len() < prompt(false).len());
    }

    #[test]
    fn frame_paths_are_unique_and_removed_with_the_worker() {
        assert_ne!(next_frame_path(), next_frame_path());
        let mut cfg = Config::default();
        cfg.live.agent = "claude".into(); // not warmable: connect spawns nothing
        let session =
            AgentLiveSession::connect(cfg, "linux".into(), String::new(), false, OllamaSpeechHooks::default())
                .expect("connect");
        let tx = session.tx_session();
        drop(session);
        tx.0.store_frame(b"late frame");
        let path = tx.0.frame.lock().expect("frame slot").path.clone();
        assert!(path.is_file());
        drop(tx);
        assert!(!path.exists());
    }
}
