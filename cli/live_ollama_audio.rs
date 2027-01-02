//! PCM16 ↔ WAV conversion and `OllamaSpeechHooks` wiring for `vayu-live`'s Ollama adapter.
//! Bridges `vayu-voice` STT/TTS providers (`sherpa-onnx` default, `ollama`, `sarvam`) into
//! 16 kHz input / 24 kHz output PCM16 mono streams.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use vayu_core::config::Config;
use vayu_core::config::writable_temp_dir;
use vayu_core::{Result, VayuError};
use vayu_live::ollama::OllamaSpeechHooks;

use crate::live_audio::LIVE_INPUT_RATE;
use crate::live_audio::{LIVE_OUTPUT_RATE, f32_to_pcm16_le, resample_mono_f32};

static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(1);

struct TempWav(PathBuf);

impl Drop for TempWav {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn temp_wav_path(prefix: &str) -> TempWav {
    let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    TempWav(writable_temp_dir().join(format!("{prefix}-{}-{id}.wav", std::process::id())))
}

/// Encode mono signed 16-bit LE PCM into a minimal 44-byte RIFF/WAVE file.
pub fn encode_pcm16_wav(pcm: &[u8], sample_rate: u32) -> Vec<u8> {
    let data_len = (pcm.len() & !1) as u32;
    let byte_rate = sample_rate * 2;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&pcm[..data_len as usize]);
    out
}

/// Decode a PCM16 WAV buffer (mono or multi-channel, any sample rate) to 24 kHz mono s16 LE PCM.
pub fn decode_wav_to_pcm24k(wav: &[u8]) -> Result<Vec<u8>> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err(VayuError::Runtime("TTS output is not a valid RIFF/WAVE buffer".into()));
    }
    let mut channels = 1u16;
    let mut sample_rate = LIVE_OUTPUT_RATE;
    let mut bits_per_sample = 16u16;
    let mut audio_format = 1u16;
    let mut data: Option<&[u8]> = None;
    let mut pos = 12usize;
    while pos + 8 <= wav.len() {
        let tag = &wav[pos..pos + 4];
        let raw_sz = u32::from_le_bytes([wav[pos + 4], wav[pos + 5], wav[pos + 6], wav[pos + 7]]);
        let payload_start = pos + 8;
        let available = wav.len() - payload_start;
        let sz = if raw_sz == u32::MAX || raw_sz == i32::MAX as u32 {
            available
        } else {
            (raw_sz as usize).min(available)
        };
        let chunk = &wav[payload_start..payload_start + sz];
        if tag == b"fmt " && chunk.len() >= 16 {
            audio_format = u16::from_le_bytes([chunk[0], chunk[1]]);
            channels = u16::from_le_bytes([chunk[2], chunk[3]]).max(1);
            sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]).max(1);
            bits_per_sample = u16::from_le_bytes([chunk[14], chunk[15]]);
        } else if tag == b"data" {
            data = Some(chunk);
            break;
        }
        pos = payload_start.saturating_add(sz).saturating_add(sz & 1);
    }
    let data = data.ok_or_else(|| VayuError::Runtime("WAV missing data chunk".into()))?;
    if audio_format != 1 || bits_per_sample != 16 {
        return Err(VayuError::Unsupported(format!(
            "unsupported TTS WAV format (fmt={audio_format}, bits={bits_per_sample})"
        )));
    }
    let ch = channels as usize;
    let frame_bytes = ch * 2;
    let mut mono = Vec::with_capacity(data.len() / frame_bytes);
    for frame in data.chunks_exact(frame_bytes) {
        let mut sum = 0.0_f32;
        for c in 0..ch {
            let s = i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]);
            sum += f32::from(s) / 32768.0;
        }
        mono.push(sum / ch as f32);
    }
    let resampled = resample_mono_f32(&mono, sample_rate, LIVE_OUTPUT_RATE);
    Ok(f32_to_pcm16_le(&resampled))
}

/// Compact live system prompt (<150 tokens before the window list) for local Ollama VLMs so
/// prompt + compact tools + 1024px frame fit Ollama's 4096 default context window.
/// Cites only tools from `live_tools_compact_for_platform`.
pub fn build_compact_ollama_prompt(
    platform: &str,
    windows: &[vayu_core::WindowInfo],
    size: (u32, u32),
) -> String {
    let win_list: Vec<String> = windows
        .iter()
        .take(3)
        .map(|w| {
            let title: String = w.title.chars().take(24).collect();
            let mark = if w.focused { "*" } else { "" };
            format!("{mark}{} ({title})", w.app)
        })
        .collect();
    let open = if win_list.is_empty() {
        "none".to_string()
    } else {
        win_list.join("; ")
    };
    let extra = match crate::live_context_store::normalize_platform(platform) {
        "linux" => ", focus_window, switch_workspace",
        "windows" => ", focus_window",
        _ => "",
    };
    format!(
        "You are Vayu, live voice assistant on {platform} ({}x{}). Reply in 1-2 short plain sentences. \
         Prefer one call: press_key (shortcut), open_app{extra}; else click (x,y in 0..1000) from the screenshot grid (click_text where offered on AX). \
         Slow work: say \"Starting that now.\" and call delegate_task; never wait inline. \
         Say done only after a screenshot confirms. Check the focused window before closing. \
         Confirm before payments, deletes, sends, power or system changes. Open (*=focused): {open}.",
        size.0, size.1
    )
}

/// Build STT/TTS hooks honoring `[voice]`/`[tts]` config (`sherpa-onnx` default for non-audio VLMs
/// such as `qwen3-vl:4b-instruct`, or `ollama` / `sarvam` when explicitly selected).
pub fn build_ollama_speech_hooks(cfg: &Config, platform: &str) -> OllamaSpeechHooks {
    let ollama_explicit = vayu_core::config::resolve_ollama_base_url().unwrap_or_default();
    let ollama_url = vayu_live::ollama::resolve_ollama_url(&ollama_explicit);
    let stt_provider = cfg.voice.stt_provider.trim().to_ascii_lowercase();
    let vad_mode = cfg.voice.vad.trim().to_ascii_lowercase();
    let use_silero_vad = !matches!(vad_mode.as_str(), "off" | "energy" | "none");
    let voice_cfg = cfg.voice.clone();
    let stt_url = ollama_url.clone();
    let stt = Arc::new(move |pcm16k: &[u8]| -> Result<String> {
        let wav = temp_wav_path("vayu-live-stt");
        std::fs::write(&wav.0, encode_pcm16_wav(pcm16k, LIVE_INPUT_RATE)).map_err(VayuError::Io)?;
        let vad_wav = temp_wav_path("vayu-live-vad");
        let stt_path = if use_silero_vad {
            match vayu_voice::silero_vad_filter_wav(&wav.0, &vad_wav.0) {
                Ok(true) => {
                    tracing::debug!(raw_bytes = pcm16k.len(), "silero-vad kept speech segment");
                    &vad_wav.0
                }
                Ok(false) => {
                    tracing::debug!(raw_bytes = pcm16k.len(), "silero-vad dropped non-speech chunk");
                    return Ok(String::new());
                }
                Err(e) => {
                    tracing::debug!(error = %e, "silero-vad unavailable; using raw energy-gated WAV");
                    &wav.0
                }
            }
        } else {
            &wav.0
        };
        match stt_provider.as_str() {
            "ollama" => vayu_voice::ollama_transcribe(stt_path, None, &stt_url),
            "sarvam" => vayu_voice::stt_transcribe_file(stt_path, &voice_cfg),
            "whisper-cli" | "whisper-cpp" => vayu_voice::transcribe_with_whisper_cli(stt_path, None),
            _ => vayu_voice::transcribe_with_sherpa_onnx_model(stt_path, None),
        }
    });

    let tts_provider = cfg.tts.provider.trim().to_ascii_lowercase();
    let tts_cfg = cfg.tts.clone();
    let tts_url = ollama_url;
    let tts = Arc::new(move |text: &str| -> Result<Vec<u8>> {
        let clean = vayu_voice::strip_markdown_for_tts(text);
        if !vayu_voice::is_speakable_text(&clean) {
            return Ok(Vec::new());
        }
        let wav_bytes = match tts_provider.as_str() {
            "ollama" => vayu_voice::ollama_speak_wav(&clean, None, Some("default"), &tts_url)?,
            "neutts" => {
                let wav = temp_wav_path("vayu-live-tts");
                vayu_voice::neutts_speak_wav(&clean, &wav.0, Some(&tts_cfg.voice))?
            }
            "sarvam" => vayu_voice::tts_synthesize(&clean, &tts_cfg)?,
            _ => {
                let wav = temp_wav_path("vayu-live-tts");
                vayu_voice::synthesize_with_sherpa_onnx_voice(&clean, &wav.0, None)?
            }
        };
        if wav_bytes.is_empty() {
            return Ok(Vec::new());
        }
        decode_wav_to_pcm24k(&wav_bytes)
    });

    let plat = platform.to_string();
    let should_skip_llm = Arc::new(move |text: &str| {
        matches!(
            crate::reflex::match_reflex_for_platform(text, &plat),
            Some(
                crate::reflex::ReflexAction::Stop
                    | crate::reflex::ReflexAction::ClearOverlay
                    | crate::reflex::ReflexAction::HideHud
                    | crate::reflex::ReflexAction::ShowHud
                    | crate::reflex::ReflexAction::OpenApp { .. }
                    | crate::reflex::ReflexAction::SwitchWorkspace { .. }
                    | crate::reflex::ReflexAction::KeyCombo { .. }
                    | crate::reflex::ReflexAction::Scroll { .. }
                    | crate::reflex::ReflexAction::ScrollDx { .. }
            )
        )
    });
    OllamaSpeechHooks {
        stt: Some(stt),
        tts: Some(tts),
        should_skip_llm: Some(should_skip_llm),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_pcm16_wav_and_resamples_to_24k() {
        let samples: Vec<u8> = (0..160)
            .flat_map(|i| (((i as f32 * 0.1).sin() * 10000.0) as i16).to_le_bytes())
            .collect();
        let wav = encode_pcm16_wav(&samples, 16_000);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        let pcm24 = decode_wav_to_pcm24k(&wav).unwrap();
        // 160 samples @ 16 kHz -> 240 samples (480 bytes) @ 24 kHz.
        assert_eq!(pcm24.len(), 480);
    }

    #[test]
    fn decodes_streaming_wav_placeholder_size() {
        let mut wav = encode_pcm16_wav(&vec![0u8; 480], 24_000);
        wav[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        wav[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        let pcm24 = decode_wav_to_pcm24k(&wav).unwrap();
        assert_eq!(pcm24.len(), 480);
    }

    #[tokio::test]
    #[ignore = "live E2E voice pipeline requiring sherpa-onnx models + local Ollama qwen3-vl:4b-instruct"]
    async fn live_e2e_tts_wav_to_ollama_to_audio_out() {
        use std::time::{Duration, Instant};
        use vayu_live::ollama::{DEFAULT_OLLAMA_LIVE_MODEL, DEFAULT_OLLAMA_URL, OllamaLiveSession};
        use vayu_live::{LiveEvent, LiveSessionConfig, LiveToolSpec, RealtimeSession};

        let cfg = Config::default();
        let hooks = build_ollama_speech_hooks(&cfg, "linux-hyprland");

        // 1. Synthesize spoken user prompt using local Kokoro TTS -> 16 kHz mono PCM chunks.
        let wav_tmp = temp_wav_path("vayu-e2e-prompt");
        let wav_bytes = vayu_voice::synthesize_with_sherpa_onnx_voice(
            "Hello Vayu, reply in one short sentence confirming you can hear me.",
            &wav_tmp.0,
            None,
        )
        .expect("Kokoro TTS should synthesize prompt WAV");
        let pcm24 = decode_wav_to_pcm24k(&wav_bytes).expect("decode WAV");
        let mono24 = crate::live_audio::pcm16_le_to_f32(&pcm24);
        let mono16 = resample_mono_f32(&mono24, LIVE_OUTPUT_RATE, LIVE_INPUT_RATE);
        let pcm16 = f32_to_pcm16_le(&mono16);

        // 2. Build full production Linux live system prompt + all platform tools + synthetic 1024x576 JPEG.
        let tools: Vec<LiveToolSpec> = crate::live_tool_defs::live_tools_compact_for_platform("linux-hyprland")
            .into_iter()
            .map(|(name, description, parameters)| LiveToolSpec { name, description, parameters })
            .collect();
        let sys_prompt = build_compact_ollama_prompt("linux-hyprland", &[], (1920, 1080));
        let jpeg_path = writable_temp_dir().join("vayu-e2e-frame.jpg");
        let _ = std::process::Command::new("magick")
            .args(["-size", "512x288", "xc:#111827", "-quality", "75"])
            .arg(&jpeg_path)
            .status();
        let jpeg = std::fs::read(&jpeg_path).unwrap_or_default();
        let _ = std::fs::remove_file(&jpeg_path);

        let mut session = OllamaLiveSession::connect(
            LiveSessionConfig {
                api_key: String::new(),
                base_url: DEFAULT_OLLAMA_URL.into(),
                model: DEFAULT_OLLAMA_LIVE_MODEL.into(),
                thinking_level: "minimal".into(),
                system_instruction: sys_prompt,
                tools,
            },
            hooks,
        )
        .await
        .expect("Ollama connect should succeed");
        assert!(matches!(session.recv_event().await, Some(LiveEvent::SetupComplete)));
        if !jpeg.is_empty() {
            session.send_frame(&jpeg).await.unwrap();
        }

        // 3. Stream silence lead-in (200 ms) + spoken PCM16 + trailing silence (1100 ms) to trigger VAD.
        let t0 = Instant::now();
        let chunk_bytes = 1280; // 40 ms @ 16 kHz s16 LE
        for _ in 0..5 {
            session.send_audio(&vec![0u8; chunk_bytes]).await.unwrap();
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        for chunk in pcm16.chunks(chunk_bytes) {
            session.send_audio(chunk).await.unwrap();
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        for _ in 0..28 {
            session.send_audio(&vec![0u8; chunk_bytes]).await.unwrap();
            tokio::time::sleep(Duration::from_millis(40)).await;
        }

        // 4. Verify ActivityStart -> ActivityEnd -> User Transcript -> Model Transcript -> AudioOut -> TurnComplete.
        let (mut saw_start, mut saw_end, mut saw_user, mut saw_model, mut audio_bytes) =
            (false, false, String::new(), String::new(), 0usize);
        let mut saw_err = None;
        while let Ok(Some(ev)) = tokio::time::timeout(Duration::from_secs(90), session.recv_event()).await {
            match ev {
                LiveEvent::ActivityStart => {
                    println!("[{:.0}ms] ActivityStart", t0.elapsed().as_secs_f64() * 1000.0);
                    saw_start = true;
                }
                LiveEvent::ActivityEnd => {
                    println!("[{:.0}ms] ActivityEnd", t0.elapsed().as_secs_f64() * 1000.0);
                    saw_end = true;
                }
                LiveEvent::Transcript { text, is_user: true, .. } => {
                    println!("[{:.0}ms] USER: {text}", t0.elapsed().as_secs_f64() * 1000.0);
                    saw_user = text;
                }
                LiveEvent::Transcript { text, is_user: false, .. } => {
                    println!("[{:.0}ms] MODEL: {text}", t0.elapsed().as_secs_f64() * 1000.0);
                    saw_model = text;
                }
                LiveEvent::AudioOut(pcm) => {
                    println!("[{:.0}ms] AUDIO_OUT: {} bytes", t0.elapsed().as_secs_f64() * 1000.0, pcm.len());
                    audio_bytes += pcm.len();
                }
                LiveEvent::Error(e) => {
                    println!("[{:.0}ms] ERROR: {e}", t0.elapsed().as_secs_f64() * 1000.0);
                    saw_err = Some(e);
                    break;
                }
                LiveEvent::TurnComplete => {
                    println!("[{:.0}ms] TurnComplete", t0.elapsed().as_secs_f64() * 1000.0);
                    break;
                }
                _ => {}
            }
        }
        assert!(saw_err.is_none(), "E2E error: {saw_err:?}");
        assert!(saw_start && saw_end, "expected VAD ActivityStart and ActivityEnd");
        assert!(!saw_user.is_empty(), "expected non-empty STT user transcript");
        assert!(!saw_model.is_empty(), "expected non-empty model transcript");
        assert!(audio_bytes > 0, "expected non-empty 24 kHz AudioOut PCM from Kokoro TTS");
    }
}
