//! Cross-platform local mic capture, STT transcription, TTS synthesis, and audio playback.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use vayu_core::config::{Config, writable_temp_dir};
use vayu_core::env::find_binary;
use vayu_core::{Result, VayuError};
use vayu_voice::ollama::{DEFAULT_OLLAMA_URL, ollama_speak_wav, ollama_transcribe};
use vayu_voice::{
    strip_markdown_for_tts, stt_transcribe_file, synthesize_with_sherpa_onnx_voice,
    transcribe_with_sherpa_onnx_model, transcribe_with_whisper_cli, tts_synthesize,
};

/// Minimum finalized WAV size for Parakeet TDT (44-byte header + 1600 samples = 100 ms @ 16 kHz mono s16).
pub const MIN_WAV_BYTES: u64 = 3244;

/// Convert a 16-bit little-endian mono PCM window into a normalized [0.0, 1.0] dBFS speech level.
pub fn compute_pcm_dbfs_norm(pcm: &[u8]) -> f32 {
    let mut sum_sq = 0.0f64;
    let mut n = 0usize;
    for chunk in pcm.chunks_exact(2) {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / 32768.0;
        sum_sq += f64::from(s * s);
        n += 1;
    }
    if n == 0 {
        return 0.0;
    }
    let rms = (sum_sq / n as f64).sqrt() as f32;
    let db = 20.0 * rms.max(1e-6).log10();
    ((db + 52.0) / 42.0).clamp(0.0, 1.0).powf(0.8)
}

pub fn has_mic_recorder() -> bool {
    find_binary("pw-record").is_some() || find_binary("arecord").is_some()
}

fn spawn_level_tailer<F>(wav_path: &Path, stop: Arc<AtomicBool>, mut on_level: F) -> std::thread::JoinHandle<()>
where
    F: FnMut(f32) + Send + 'static,
{
    let path = wav_path.to_path_buf();
    std::thread::spawn(move || {
        let mut cursor = 44u64;
        let mut smoothed = 0.0f32;
        let mut buf = Vec::with_capacity(2048);
        while !stop.load(Ordering::Relaxed) {
            if let Ok(mut f) = std::fs::File::open(&path)
                && let Ok(meta) = f.metadata()
            {
                let len = meta.len();
                if len > cursor + 64 {
                    let avail = len - cursor;
                    // Read at most the most recent ~32 ms window (1024 bytes = 512 s16 samples @ 16 kHz).
                    let start = if avail > 1024 { len - 1024 } else { cursor };
                    let start = if (start - 44) % 2 == 1 { start + 1 } else { start };
                    if len > start && f.seek(SeekFrom::Start(start)).is_ok() {
                        buf.clear();
                        let take = (len - start).min(2048) as usize;
                        buf.resize(take, 0);
                        if f.read_exact(&mut buf).is_ok() {
                            let target = compute_pcm_dbfs_norm(&buf);
                            let alpha = if target > smoothed { 0.45 } else { 0.15 };
                            smoothed += (target - smoothed) * alpha;
                            on_level(smoothed);
                        }
                        cursor = len;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(28));
        }
        on_level(0.0);
    })
}

pub fn record_wav_with_levels<F>(out_wav: &Path, seconds: u32, on_level: F) -> Result<()>
where
    F: FnMut(f32) + Send + 'static,
{
    let secs = seconds.clamp(1, 15);
    let stop = Arc::new(AtomicBool::new(false));
    let tailer = spawn_level_tailer(out_wav, stop.clone(), on_level);
    let rec_res = if let Some(bin) = find_binary("pw-record") {
        // Send SIGINT (not SIGKILL) so pw-record flushes & finalizes the RIFF WAV data size.
        if let Some(timeout_bin) = find_binary("timeout") {
            let _ = Command::new(timeout_bin)
                .args(["--signal=INT", "--kill-after=2s", &format!("{secs}s")])
                .arg(&bin)
                .args(["--rate", "16000", "--channels", "1", "--format", "s16"])
                .arg(out_wav)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(VayuError::Io)?;
        } else {
            let mut child = Command::new(bin)
                .args(["--rate", "16000", "--channels", "1", "--format", "s16"])
                .arg(out_wav)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(VayuError::Io)?;
            let deadline = Instant::now() + Duration::from_secs(u64::from(secs));
            while Instant::now() < deadline {
                if child.try_wait().map_err(VayuError::Io)?.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            let _ = Command::new("kill").args(["-INT", &child.id().to_string()]).status();
            let _ = child.wait();
        }
        if out_wav.is_file() && out_wav.metadata().map(|m| m.len()).unwrap_or(0) > 44 {
            Ok(())
        } else {
            Err(VayuError::Runtime("pw-record captured empty audio".into()))
        }
    } else if let Some(bin) = find_binary("arecord") {
        let status = Command::new(bin)
            .args(["-q", "-f", "S16_LE", "-r", "16000", "-c", "1", "-d", &secs.to_string()])
            .arg(out_wav)
            .status()
            .map_err(VayuError::Io)?;
        if status.success() && out_wav.is_file() {
            Ok(())
        } else {
            Err(VayuError::Runtime("arecord failed to capture audio".into()))
        }
    } else {
        Err(VayuError::Unsupported(
            "no mic recorder found (install pipewire `pw-record` or alsa-utils `arecord`)".into(),
        ))
    };
    stop.store(true, Ordering::Relaxed);
    let _ = tailer.join();
    rec_res
}

pub fn play_wav(wav: &Path) -> Result<()> {
    for (name, args) in [
        ("pw-play", vec![wav.to_string_lossy().into_owned()]),
        ("aplay", vec!["-q".into(), wav.to_string_lossy().into_owned()]),
        ("paplay", vec![wav.to_string_lossy().into_owned()]),
        ("ffplay", vec!["-nodisp".into(), "-autoexit".into(), "-loglevel".into(), "quiet".into(), wav.to_string_lossy().into_owned()]),
    ] {
        if let Some(bin) = find_binary(name) {
            let st = Command::new(bin).args(&args).status().map_err(VayuError::Io)?;
            if st.success() {
                return Ok(());
            }
        }
    }
    Err(VayuError::Unsupported("no audio player found (pw-play / aplay / paplay / ffplay)".into()))
}

pub fn record_and_transcribe_with_levels<F>(
    cfg: &Config,
    provider: &str,
    model: Option<&str>,
    lang: &str,
    seconds: u32,
    on_level: F,
) -> Result<String>
where
    F: FnMut(f32) + Send + 'static,
{
    let wav = writable_temp_dir().join(format!("vayu-mic-{}.wav", std::process::id()));
    let _ = std::fs::remove_file(&wav);
    if let Err(e) = record_wav_with_levels(&wav, seconds, on_level) {
        let _ = std::fs::remove_file(&wav);
        return Err(e);
    }
    // Guard against clips < 100 ms: Parakeet TDT's subsampling convs crash with `{0,128}` on 0 frames.
    if wav.metadata().map(|m| m.len()).unwrap_or(0) < MIN_WAV_BYTES {
        let _ = std::fs::remove_file(&wav);
        return Ok(String::new());
    }
    let res = match provider.trim().to_ascii_lowercase().as_str() {
        "whisper-cli" | "whisper-cpp" => transcribe_with_whisper_cli(&wav, None),
        "ollama" => ollama_transcribe(&wav, model, DEFAULT_OLLAMA_URL),
        "sarvam" => {
            let mut vcfg = cfg.voice.clone();
            vcfg.sarvam_stt_language_code = if lang.is_empty() || lang == "auto" { "unknown".into() } else { lang.into() };
            stt_transcribe_file(&wav, &vcfg)
        }
        "sherpa-onnx" | "" => transcribe_with_sherpa_onnx_model(&wav, model),
        other => Err(VayuError::Unsupported(format!("unknown STT provider '{other}' (expected sherpa-onnx, whisper-cli, ollama, or sarvam)"))),
    };
    let _ = std::fs::remove_file(&wav);
    res
}

pub fn speak_text(
    cfg: &Config,
    provider: &str,
    model: Option<&str>,
    voice: Option<&str>,
    lang: &str,
    text: &str,
) -> Result<()> {
    let clean = strip_markdown_for_tts(text);
    if clean.trim().is_empty() {
        return Ok(());
    }
    let wav = writable_temp_dir().join(format!("vayu-tts-{}.wav", std::process::id()));
    let _ = std::fs::remove_file(&wav);
    let mut tcfg = cfg.tts.clone();
    tcfg.provider = provider.into();
    if !lang.is_empty() && lang != "auto" {
        tcfg.sarvam_language_code = lang.into();
    }
    let synth = match provider.trim().to_ascii_lowercase().as_str() {
        "sarvam" => tts_synthesize(&clean, &tcfg)
            .and_then(|bytes| std::fs::write(&wav, bytes).map_err(VayuError::Io)),
        "ollama" => ollama_speak_wav(&clean, model, voice.or(Some("default")), DEFAULT_OLLAMA_URL)
            .and_then(|bytes| std::fs::write(&wav, bytes).map_err(VayuError::Io)),
        "neutts" => vayu_voice::neutts_speak_wav(&clean, &wav, voice).map(|_| ()),
        "sherpa-onnx" | "" => synthesize_with_sherpa_onnx_voice(&clean, &wav, voice).map(|_| ()),
        other => Err(VayuError::Unsupported(format!(
            "unknown TTS provider '{other}' (expected sherpa-onnx, neutts, ollama, or sarvam)"
        ))),
    };
    if let Err(e) = synth {
        let _ = std::fs::remove_file(&wav);
        return Err(e);
    }
    let played = play_wav(&wav);
    let _ = std::fs::remove_file(&wav);
    played
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pcm_dbfs_maps_silence_to_zero_and_loud_tone_high() {
        let silence = vec![0u8; 640];
        assert_eq!(compute_pcm_dbfs_norm(&silence), 0.0);

        let mut loud = Vec::with_capacity(640);
        for i in 0..320 {
            let s = ((i as f32 * 0.2).sin() * 14000.0) as i16;
            loud.extend_from_slice(&s.to_le_bytes());
        }
        let lvl = compute_pcm_dbfs_norm(&loud);
        assert!(lvl > 0.7 && lvl <= 1.0, "expected loud tone > 0.7, got {lvl}");
    }
}
