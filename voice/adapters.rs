//! Cross-platform modular voice adapter discovery:
//! primary `sherpa-onnx` (STT+TTS+VAD, Kokoro-82M / Piper te_IN / Parakeet / Whisper int8),
//! `silero-vad`, `moonshine`, optional `whisper-cli`, OpenAI-compatible HTTP (`Speaches`/LAN/`Phonon`),
//! and `sarvam` (Telugu+English codemix cloud). Native Android STT/TTS run in the app.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use vayu_core::env::{find_binary as find_bin, model_roots, venv_has_module as venv_has};
use vayu_core::{Result, VayuError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceAdapterInfo {
    pub id: String,
    pub role: String,
    pub available: bool,
    pub note: String,
}

pub fn find_whisper_model_in(roots: &[PathBuf]) -> Option<PathBuf> {
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if p.is_file() && name.starts_with("ggml-") && name.ends_with(".bin") {
                return Some(p);
            }
        }
    }
    None
}

pub fn find_silero_vad_model() -> Option<PathBuf> {
    for root in model_roots() {
        for rel in ["silero_vad.onnx", "silero_vad/silero_vad.onnx"] {
            let p = root.join(rel);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// Probe which cross-platform voice adapters are currently installed and runnable.
pub fn probe_voice_adapters() -> Vec<VoiceAdapterInfo> {
    let roots = model_roots();
    let sherpa_bin = find_bin("sherpa-onnx-offline").is_some()
        || find_bin("sherpa-onnx-offline-tts").is_some()
        || venv_has("sherpa_onnx");
    let sherpa_models = find_sherpa_transducer_dir_in(&roots).is_some()
        || find_sherpa_whisper_dir_in(&roots).is_some()
        || find_sherpa_kokoro_dir_in(&roots).is_some()
        || find_sherpa_tts_dir_in(&roots).is_some();
    let silero = find_silero_vad_model();
    let moonshine = venv_has("moonshine_onnx");
    let whisper_bin = find_bin("whisper-cli");
    let whisper_model = find_whisper_model_in(&roots);
    let sarvam = crate::sarvam::resolve_sarvam_api_key().is_some();
    let neutts = crate::neutts::is_neutts_available();
    let audio_http = crate::ollama::is_ollama_reachable(crate::ollama::DEFAULT_OLLAMA_URL);

    vec![
        VoiceAdapterInfo {
            id: "sherpa-onnx".into(),
            role: "stt+tts+vad".into(),
            available: sherpa_bin && sherpa_models,
            note: match (sherpa_bin, sherpa_models) {
                (true, true) => "Primary cross-platform runtime (Parakeet/Whisper int8 + Kokoro-82M/Piper te_IN)".into(),
                (true, false) => "Runtime found; download STT/TTS models into ~/.local/share/vayu/models/".into(),
                _ => "Recommended: install sherpa-onnx (zero-daemon, Linux/Windows/Android)".into(),
            },
        },
        VoiceAdapterInfo {
            id: "silero-vad".into(),
            role: "vad".into(),
            available: silero.is_some(),
            note: silero
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "Download silero_vad.onnx into ~/.local/share/vayu/models/".into()),
        },
        VoiceAdapterInfo {
            id: "moonshine".into(),
            role: "stt".into(),
            available: moonshine,
            note: if moonshine {
                "Ready in ~/.local/share/vayu/venv".into()
            } else {
                "Optional fast English STT via `uv pip install useful-moonshine-onnx`".into()
            },
        },
        VoiceAdapterInfo {
            id: "whisper-cli".into(),
            role: "stt".into(),
            available: whisper_bin.is_some() && whisper_model.is_some(),
            note: match (whisper_bin, whisper_model) {
                (Some(_), Some(m)) => format!("model: {}", m.file_name().unwrap_or_default().to_string_lossy()),
                (Some(_), None) => "Optional: whisper-cli found; add ggml-*.bin in ~/.local/share/vayu/models/".into(),
                _ => "Optional STT-only fallback (prefer sherpa-onnx)".into(),
            },
        },
        VoiceAdapterInfo {
            id: "ollama".into(),
            role: "stt+tts".into(),
            available: audio_http,
            note: if audio_http {
                "Reachable on 127.0.0.1:11434 (query /api/show for audio/speech)".into()
            } else {
                "Start Ollama (:11434) with an audio/speech model (gemma4:e2b / lfm3-omni)".into()
            },
        },
        VoiceAdapterInfo {
            id: "sarvam".into(),
            role: "stt+tts".into(),
            available: sarvam,
            note: if sarvam {
                "SARVAM_API_KEY configured (saaras:v4 / bulbul:v4-flash)".into()
            } else {
                "Set SARVAM_API_KEY for cloud Telugu/Indic codemix".into()
            },
        },
        VoiceAdapterInfo {
            id: "neutts".into(),
            role: "tts".into(),
            available: neutts,
            note: if neutts {
                "Local CPU-only NeuTTS ready (Mini 1 / 2M / 2E / Air / Nano)".into()
            } else {
                "Optional CPU TTS: install `neutts` binary or `uv pip install neutts` (gated HF weights)".into()
            },
        },
    ]
}

fn short_stderr(bytes: &[u8]) -> String {
    let raw = String::from_utf8_lossy(bytes);
    let line = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("OfflineRecognizerConfig(") && !l.starts_with("OfflineTtsConfig("))
        .rev()
        .find(|l| l.contains("what():") || l.contains("error") || l.contains("Error") || l.len() > 3)
        .unwrap_or("unknown error");
    // Strip verbose C++ source location prefixes like `/home/runner/work/.../file.cc:Func:123 `.
    let cleaned = if line.starts_with('/') {
        line.split_once(' ').map(|(_, rest)| rest.trim()).filter(|r| !r.is_empty()).unwrap_or(line)
    } else {
        line
    };
    cleaned.chars().take(180).collect()
}

/// Transcribe a WAV audio file using `whisper-cli` (`whisper.cpp`).
pub fn transcribe_with_whisper_cli(wav_path: &Path, model_override: Option<&Path>) -> Result<String> {
    let bin = find_bin("whisper-cli")
        .ok_or_else(|| VayuError::Unsupported("whisper-cli not found on PATH".into()))?;
    let model = model_override
        .map(PathBuf::from)
        .or_else(|| find_whisper_model_in(&model_roots()))
        .ok_or_else(|| {
            VayuError::NotFound(
                "no ggml-*.bin model found in ~/.local/share/vayu/models/ (download e.g. ggml-tiny.bin)".into(),
            )
        })?;
    let out = Command::new(bin)
        .args(["-m", &model.to_string_lossy(), "-f", &wav_path.to_string_lossy(), "-nt", "-np"])
        .output()
        .map_err(VayuError::Io)?;
    if !out.status.success() {
        return Err(VayuError::Runtime(format!(
            "whisper-cli failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Locate a `sherpa-onnx` Whisper model directory containing `*tokens.txt`, `*encoder*.onnx`, `*decoder*.onnx` (prefers `int8`).
pub fn find_sherpa_whisper_dir_in(roots: &[PathBuf]) -> Option<(PathBuf, PathBuf, PathBuf)> {
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let dname = dir.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            // Never mistake a NeMo/Parakeet transducer dir (encoder+decoder+joiner) for a Whisper model.
            if dname.contains("parakeet") || dname.contains("nemo") {
                continue;
            }
            let (mut enc, mut dec, mut tok): (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) =
                (None, None, None);
            let mut has_joiner = false;
            let mut enc_is_int8 = false;
            let mut dec_is_int8 = false;
            if let Ok(files) = std::fs::read_dir(&dir) {
                for f in files.flatten() {
                    let p = f.path();
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
                    if name.ends_with(".onnx") && name.contains("joiner") {
                        has_joiner = true;
                    } else if name.ends_with("tokens.txt") {
                        tok = Some(p);
                    } else if name.ends_with(".onnx") && name.contains("encoder") {
                        let i8 = name.contains("int8");
                        if enc.is_none() || (i8 && !enc_is_int8) {
                            enc = Some(p);
                            enc_is_int8 = i8;
                        }
                    } else if name.ends_with(".onnx") && name.contains("decoder") {
                        let i8 = name.contains("int8");
                        if dec.is_none() || (i8 && !dec_is_int8) {
                            dec = Some(p);
                            dec_is_int8 = i8;
                        }
                    }
                }
            }
            if has_joiner {
                continue;
            }
            if let (Some(e), Some(d), Some(t)) = (enc, dec, tok) {
                return Some((e, d, t));
            }
        }
    }
    None
}

/// Locate a `sherpa-onnx` VITS/Piper TTS model directory containing `tokens.txt` and a `.onnx` model.
pub fn find_sherpa_tts_dir_in(roots: &[PathBuf]) -> Option<(PathBuf, PathBuf, Option<PathBuf>)> {
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            let dir = entry.path();
            if !dir.is_dir() {
                continue;
            }
            let tokens = dir.join("tokens.txt");
            if !tokens.is_file() {
                continue;
            }
            let dname = dir.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            if !(dname.contains("piper") || dname.contains("vits") || dname.contains("kokoro")) {
                continue;
            }
            let model = std::fs::read_dir(&dir).ok()?.flatten().find_map(|f| {
                let p = f.path();
                let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                (n.ends_with(".onnx") && !n.contains("encoder") && !n.contains("decoder")).then_some(p)
            });
            if let Some(m) = model {
                let data_dir = dir.join("espeak-ng-data");
                return Some((m, tokens, data_dir.is_dir().then_some(data_dir)));
            }
        }
    }
    None
}

/// Locate a `sherpa-onnx` Transducer model directory (e.g. Parakeet TDT) with encoder/decoder/joiner + tokens.txt.
pub fn find_sherpa_transducer_dir_in(roots: &[PathBuf]) -> Option<(PathBuf, PathBuf, PathBuf, PathBuf, bool)> {
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        for entry in rd.flatten() {
            let dir = entry.path();
            if !dir.is_dir() { continue; }
            let dname = dir.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            let (mut enc, mut dec, mut join, mut tok) = (None, None, None, None);
            let (mut enc_i8, mut dec_i8, mut join_i8) = (false, false, false);
            if let Ok(files) = std::fs::read_dir(&dir) {
                for f in files.flatten() {
                    let p = f.path();
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
                    let i8 = name.contains("int8");
                    if name.ends_with("tokens.txt") {
                        tok = Some(p);
                    } else if name.ends_with(".onnx") && name.contains("encoder") && (enc.is_none() || (i8 && !enc_i8)) {
                        enc = Some(p); enc_i8 = i8;
                    } else if name.ends_with(".onnx") && name.contains("decoder") && (dec.is_none() || (i8 && !dec_i8)) {
                        dec = Some(p); dec_i8 = i8;
                    } else if name.ends_with(".onnx") && name.contains("joiner") && (join.is_none() || (i8 && !join_i8)) {
                        join = Some(p); join_i8 = i8;
                    }
                }
            }
            if let (Some(e), Some(d), Some(j), Some(t)) = (enc, dec, join, tok) {
                return Some((e, d, j, t, dname.contains("parakeet") || dname.contains("nemo")));
            }
        }
    }
    None
}

/// Locate a `sherpa-onnx` Kokoro TTS model directory (`model*.onnx`, `voices.bin`, `tokens.txt`, `espeak-ng-data`).
pub fn find_sherpa_kokoro_dir_in(roots: &[PathBuf]) -> Option<(PathBuf, PathBuf, PathBuf, Option<PathBuf>, Option<PathBuf>)> {
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
        for entry in rd.flatten() {
            let dir = entry.path();
            if !dir.is_dir() { continue; }
            let dname = dir.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            if !dname.contains("kokoro") { continue; }
            let voices = dir.join("voices.bin");
            let tokens = dir.join("tokens.txt");
            if !voices.is_file() || !tokens.is_file() { continue; }
            let model = std::fs::read_dir(&dir).ok()?.flatten().find_map(|f| {
                let p = f.path();
                let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                (n.ends_with(".onnx") && !n.contains("encoder") && !n.contains("decoder")).then_some(p)
            });
            if let Some(m) = model {
                let data_dir = dir.join("espeak-ng-data");
                let lex = dir.join("lexicon-us-en.txt");
                return Some((m, voices, tokens, data_dir.is_dir().then_some(data_dir), lex.is_file().then_some(lex)));
            }
        }
    }
    None
}

/// Transcribe a 16 kHz mono WAV file using `sherpa-onnx-offline` (Parakeet/NeMo transducer or Whisper int8).
pub fn transcribe_with_sherpa_onnx(wav_path: &Path) -> Result<String> {
    transcribe_with_sherpa_onnx_model(wav_path, None)
}

/// Variant honoring an explicit model hint (`"whisper"` or `"parakeet"` / `"nemo"`).
pub fn transcribe_with_sherpa_onnx_model(wav_path: &Path, model_hint: Option<&str>) -> Result<String> {
    let bin = find_bin("sherpa-onnx-offline")
        .ok_or_else(|| VayuError::Unsupported("sherpa-onnx-offline not found on PATH".into()))?;
    let roots = model_roots();
    let hint = model_hint.unwrap_or("").trim().to_ascii_lowercase();
    let prefer_whisper = hint.contains("whisper");
    let mut cmd = Command::new(bin);
    if prefer_whisper {
        if let Some((enc, dec, tokens)) = find_sherpa_whisper_dir_in(&roots) {
            cmd.args([
                format!("--whisper-encoder={}", enc.display()),
                format!("--whisper-decoder={}", dec.display()),
                format!("--tokens={}", tokens.display()),
            ]);
        } else {
            return Err(VayuError::NotFound("no sherpa-onnx whisper model dir found in ~/.local/share/vayu/models/".into()));
        }
    } else if let Some((enc, dec, join, tokens, is_nemo)) = find_sherpa_transducer_dir_in(&roots) {
        cmd.args([
            format!("--encoder={}", enc.display()),
            format!("--decoder={}", dec.display()),
            format!("--joiner={}", join.display()),
            format!("--tokens={}", tokens.display()),
        ]);
        if is_nemo {
            cmd.arg("--model-type=nemo_transducer");
        }
    } else if let Some((enc, dec, tokens)) = find_sherpa_whisper_dir_in(&roots) {
        cmd.args([
            format!("--whisper-encoder={}", enc.display()),
            format!("--whisper-decoder={}", dec.display()),
            format!("--tokens={}", tokens.display()),
        ]);
    } else {
        return Err(VayuError::NotFound(
            "no sherpa-onnx STT model dir found in ~/.local/share/vayu/models/ (expected Parakeet transducer or Whisper + tokens.txt)".into(),
        ));
    }
    let out = cmd.arg(wav_path).output().map_err(VayuError::Io)?;
    if !out.status.success() {
        return Err(VayuError::Runtime(format!(
            "sherpa-onnx-offline failed: {}",
            short_stderr(&out.stderr)
        )));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // sherpa-onnx prints JSON `{"text": "..."}` or raw transcript lines; extract cleanly.
    let transcript = text
        .lines()
        .rev()
        .find_map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with('{')
                && let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed)
                && let Some(t) = v.get("text").and_then(serde_json::Value::as_str)
            {
                return Some(t.trim().to_string());
            }
            (!trimmed.is_empty() && !trimmed.starts_with("----")).then(|| trimmed.to_string())
        })
        .unwrap_or_default();
    Ok(transcript)
}

/// Parse an integer speaker ID from `"3"` or `"3:af_heart"`.
pub fn parse_voice_sid(raw: Option<&str>) -> Option<u32> {
    let s = raw?.trim();
    if s.is_empty() {
        return None;
    }
    let head = s.split(':').next().unwrap_or(s).trim();
    head.parse::<u32>().ok()
}

/// Synthesize speech to `out_wav` using `sherpa-onnx-offline-tts` (default speaker ID).
pub fn synthesize_with_sherpa_onnx(text: &str, out_wav: &Path) -> Result<Vec<u8>> {
    synthesize_with_sherpa_onnx_voice(text, out_wav, None)
}

/// Synthesize speech to `out_wav` using `sherpa-onnx-offline-tts` (Kokoro or VITS/Piper, v1.13.8 flags)
/// with an optional speaker ID (`"3"` or `"3:af_heart"`).
pub fn synthesize_with_sherpa_onnx_voice(text: &str, out_wav: &Path, voice: Option<&str>) -> Result<Vec<u8>> {
    let bin = find_bin("sherpa-onnx-offline-tts")
        .ok_or_else(|| VayuError::Unsupported("sherpa-onnx-offline-tts not found on PATH".into()))?;
    let roots = model_roots();
    let mut cmd = Command::new(bin);
    if let Some((model, voices, tokens, data_dir, lex)) = find_sherpa_kokoro_dir_in(&roots) {
        cmd.args([
            format!("--kokoro-model={}", model.display()),
            format!("--kokoro-voices={}", voices.display()),
            format!("--kokoro-tokens={}", tokens.display()),
            format!("--output-filename={}", out_wav.display()),
        ]);
        if let Some(d) = data_dir {
            cmd.arg(format!("--kokoro-data-dir={}", d.display()));
        }
        if let Some(l) = lex {
            cmd.arg(format!("--kokoro-lexicon={}", l.display()));
        }
    } else if let Some((model, tokens, data_dir)) = find_sherpa_tts_dir_in(&roots) {
        cmd.args([
            format!("--vits-model={}", model.display()),
            format!("--vits-tokens={}", tokens.display()),
            format!("--output-filename={}", out_wav.display()),
        ]);
        if let Some(d) = data_dir {
            cmd.arg(format!("--vits-data-dir={}", d.display()));
        }
    } else {
        return Err(VayuError::NotFound(
            "no sherpa-onnx TTS model dir found in ~/.local/share/vayu/models/ (expected Kokoro or Piper/VITS + tokens.txt)".into(),
        ));
    }
    if let Some(sid) = parse_voice_sid(voice) {
        cmd.arg(format!("--sid={sid}"));
    }
    cmd.arg(text);
    let out = cmd.output().map_err(VayuError::Io)?;
    if !out.status.success() {
        return Err(VayuError::Runtime(format!(
            "sherpa-onnx-offline-tts failed: {}",
            short_stderr(&out.stderr)
        )));
    }
    std::fs::read(out_wav).map_err(VayuError::Io)
}

/// Filter a 16 kHz mono WAV through `sherpa-onnx-vad` (`silero_vad.onnx`).
/// Returns `Ok(true)` when speech was written to `output_wav`, `Ok(false)` when pure silence/noise
/// (44-byte header only), or `Err` when `sherpa-onnx-vad` or `silero_vad.onnx` is unavailable.
pub fn silero_vad_filter_wav(input_wav: &Path, output_wav: &Path) -> Result<bool> {
    let bin = find_bin("sherpa-onnx-vad")
        .ok_or_else(|| VayuError::NotFound("sherpa-onnx-vad not found on PATH".into()))?;
    let model = find_silero_vad_model()
        .ok_or_else(|| VayuError::NotFound("silero_vad.onnx not found".into()))?;
    let out = Command::new(bin)
        .arg(format!("--silero-vad-model={}", model.display()))
        .arg("--silero-vad-threshold=0.45")
        .arg("--silero-vad-min-silence-duration=0.45")
        .arg("--silero-vad-min-speech-duration=0.2")
        .arg("--print-args=false")
        .arg(input_wav)
        .arg(output_wav)
        .output()
        .map_err(|e| VayuError::Runtime(format!("sherpa-onnx-vad spawn failed: {e}")))?;
    if !out.status.success() {
        return Err(VayuError::Runtime(format!(
            "sherpa-onnx-vad failed: {}",
            short_stderr(&out.stderr)
        )));
    }
    let size = std::fs::metadata(output_wav).map(|m| m.len()).unwrap_or(0);
    Ok(size > 44)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_ggml_whisper_model_file() {
        let dir = std::env::temp_dir().join(format!("vayu-whisper-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ggml-tiny.bin"), b"stub").unwrap();
        let found = find_whisper_model_in(&[dir.clone()]).unwrap();
        assert!(found.ends_with("ggml-tiny.bin"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_voice_adapters_excludes_hex_and_includes_core() {
        let list = probe_voice_adapters();
        let ids: Vec<&str> = list.iter().map(|a| a.id.as_str()).collect();
        assert!(!ids.contains(&"hex"));
        assert!(!ids.contains(&"openai-http"));
        assert!(ids.contains(&"sherpa-onnx"));
        assert!(ids.contains(&"ollama"));
        assert!(ids.contains(&"sarvam"));
        assert!(!ids.contains(&"termux-api"));
    }

    #[test]
    fn whisper_finder_skips_parakeet_transducer_dirs() {
        let base = std::env::temp_dir().join(format!("vayu-whisper-skip-pk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let pk = base.join("a-sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8");
        let wh = base.join("z-sherpa-onnx-whisper-tiny");
        std::fs::create_dir_all(&pk).unwrap();
        std::fs::create_dir_all(&wh).unwrap();
        for p in [
            pk.join("encoder.int8.onnx"),
            pk.join("decoder.int8.onnx"),
            pk.join("joiner.int8.onnx"),
            pk.join("tokens.txt"),
            wh.join("tiny-encoder.int8.onnx"),
            wh.join("tiny-decoder.int8.onnx"),
            wh.join("tiny-tokens.txt"),
        ] {
            std::fs::write(p, b"stub").unwrap();
        }
        let (enc, _, _) = find_sherpa_whisper_dir_in(&[base.clone()]).unwrap();
        assert!(enc.to_string_lossy().contains("whisper-tiny"), "picked {enc:?} instead of whisper-tiny");
        let cleaned = short_stderr(b"/home/runner/work/sherpa-onnx/csrc/foo.cc:Init:355 'n_mels' missing\n");
        assert_eq!(cleaned, "'n_mels' missing");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn discovers_sherpa_whisper_and_piper_model_dirs() {
        let base = std::env::temp_dir().join(format!("vayu-sherpa-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let stt_dir = base.join("sherpa-onnx-whisper-tiny");
        let tts_dir = base.join("vits-piper-en_US-lessac-medium-int8");
        std::fs::create_dir_all(tts_dir.join("espeak-ng-data")).unwrap();
        std::fs::create_dir_all(&stt_dir).unwrap();
        for p in [
            stt_dir.join("tiny-tokens.txt"),
            stt_dir.join("tiny-encoder.onnx"),
            stt_dir.join("tiny-encoder.int8.onnx"),
            stt_dir.join("tiny-decoder.onnx"),
            stt_dir.join("tiny-decoder.int8.onnx"),
            tts_dir.join("tokens.txt"),
            tts_dir.join("en_US-lessac-medium.onnx"),
        ] {
            std::fs::write(p, b"stub").unwrap();
        }
        let (enc, dec, tok) = find_sherpa_whisper_dir_in(&[base.clone()]).unwrap();
        assert!(enc.ends_with("tiny-encoder.int8.onnx"));
        assert!(dec.ends_with("tiny-decoder.int8.onnx"));
        assert!(tok.ends_with("tiny-tokens.txt"));
        let (m, mtok, data) = find_sherpa_tts_dir_in(&[base.clone()]).unwrap();
        assert!(m.ends_with("en_US-lessac-medium.onnx"));
        assert!(mtok.ends_with("tokens.txt"));
        assert!(data.is_some());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn discovers_parakeet_transducer_and_kokoro_dirs() {
        let base = std::env::temp_dir().join(format!("vayu-pk-kok-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let pk = base.join("sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8");
        let ko = base.join("kokoro-int8-multi-lang-v1_0");
        std::fs::create_dir_all(&pk).unwrap();
        std::fs::create_dir_all(ko.join("espeak-ng-data")).unwrap();
        for p in [
            pk.join("encoder.int8.onnx"),
            pk.join("decoder.int8.onnx"),
            pk.join("joiner.int8.onnx"),
            pk.join("tokens.txt"),
            ko.join("model.int8.onnx"),
            ko.join("voices.bin"),
            ko.join("tokens.txt"),
            ko.join("lexicon-us-en.txt"),
        ] {
            std::fs::write(p, b"stub").unwrap();
        }
        let (_, _, _, _, is_nemo) = find_sherpa_transducer_dir_in(&[base.clone()]).unwrap();
        assert!(is_nemo);
        let (km, _, _, kd, kl) = find_sherpa_kokoro_dir_in(&[base.clone()]).unwrap();
        assert!(km.ends_with("model.int8.onnx"));
        assert!(kd.is_some());
        assert!(kl.is_some());
        let _ = std::fs::remove_dir_all(&base);
    }
}
