//! Cross-platform modular voice adapter discovery:
//! primary `sherpa-onnx` (STT+TTS+VAD, Kokoro-82M / Piper te_IN / Parakeet / Whisper int8),
//! `silero-vad`, `moonshine`, optional `whisper-cli`, OpenAI-compatible HTTP (`Speaches`/LAN/`Phonon`),
//! `sarvam` (Telugu+English codemix cloud), and `termux-api` (Android fallback).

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
    let sherpa_bin = find_bin("sherpa-onnx-offline").is_some()
        || find_bin("sherpa-onnx-offline-tts").is_some()
        || venv_has("sherpa_onnx");
    let silero = find_silero_vad_model();
    let moonshine = venv_has("moonshine_onnx");
    let whisper_bin = find_bin("whisper-cli");
    let whisper_model = find_whisper_model_in(&model_roots());
    let sarvam = crate::sarvam::resolve_sarvam_api_key().is_some();
    let termux_stt = find_bin("termux-speech-to-text").is_some();
    let audio_http = crate::providers::probe_tcp("127.0.0.1", 8880, std::time::Duration::from_millis(120));

    vec![
        VoiceAdapterInfo {
            id: "sherpa-onnx".into(),
            role: "stt+tts+vad".into(),
            available: sherpa_bin,
            note: if sherpa_bin {
                "Primary cross-platform runtime (Parakeet/Whisper int8 + Kokoro-82M/Piper te_IN)".into()
            } else {
                "Recommended: install sherpa-onnx (zero-daemon, Linux/Windows/Android)".into()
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
            id: "openai-http".into(),
            role: "stt+tts".into(),
            available: audio_http,
            note: if audio_http {
                "Reachable on 127.0.0.1:8880 (/v1/audio/speech)".into()
            } else {
                "Optional LAN/local server: Speaches, Phonon, or Ollama audio (:8880)".into()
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
            id: "termux-api".into(),
            role: "stt+tts".into(),
            available: termux_stt,
            note: if termux_stt {
                "termux-speech-to-text / termux-tts-speak ready".into()
            } else {
                "Android zero-download fallback (Termux:API)".into()
            },
        },
    ]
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
            let (mut enc, mut dec, mut tok): (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) =
                (None, None, None);
            let mut enc_is_int8 = false;
            let mut dec_is_int8 = false;
            if let Ok(files) = std::fs::read_dir(&dir) {
                for f in files.flatten() {
                    let p = f.path();
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
                    if name.ends_with("tokens.txt") {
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

/// Transcribe a 16 kHz mono WAV file using `sherpa-onnx-offline` (Whisper int8).
pub fn transcribe_with_sherpa_onnx(wav_path: &Path) -> Result<String> {
    let bin = find_bin("sherpa-onnx-offline")
        .ok_or_else(|| VayuError::Unsupported("sherpa-onnx-offline not found on PATH".into()))?;
    let (enc, dec, tokens) = find_sherpa_whisper_dir_in(&model_roots()).ok_or_else(|| {
        VayuError::NotFound(
            "no sherpa-onnx whisper model dir found in ~/.local/share/vayu/models/ (expected encoder/decoder .onnx + tokens.txt)".into(),
        )
    })?;
    let out = Command::new(bin)
        .args([
            format!("--whisper-encoder={}", enc.display()),
            format!("--whisper-decoder={}", dec.display()),
            format!("--tokens={}", tokens.display()),
        ])
        .arg(wav_path)
        .output()
        .map_err(VayuError::Io)?;
    if !out.status.success() {
        return Err(VayuError::Runtime(format!(
            "sherpa-onnx-offline failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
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

/// Synthesize speech to `out_wav` using `sherpa-onnx-offline-tts` (VITS/Piper, v1.13.8 flags).
pub fn synthesize_with_sherpa_onnx(text: &str, out_wav: &Path) -> Result<Vec<u8>> {
    let bin = find_bin("sherpa-onnx-offline-tts")
        .ok_or_else(|| VayuError::Unsupported("sherpa-onnx-offline-tts not found on PATH".into()))?;
    let (model, tokens, data_dir) = find_sherpa_tts_dir_in(&model_roots()).ok_or_else(|| {
        VayuError::NotFound(
            "no sherpa-onnx TTS model dir found in ~/.local/share/vayu/models/ (expected piper/vits .onnx + tokens.txt)".into(),
        )
    })?;
    let mut cmd = Command::new(bin);
    cmd.args([
        format!("--vits-model={}", model.display()),
        format!("--vits-tokens={}", tokens.display()),
        format!("--output-filename={}", out_wav.display()),
    ]);
    if let Some(d) = data_dir {
        cmd.arg(format!("--vits-data-dir={}", d.display()));
    }
    cmd.arg(text);
    let out = cmd.output().map_err(VayuError::Io)?;
    if !out.status.success() {
        return Err(VayuError::Runtime(format!(
            "sherpa-onnx-offline-tts failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    std::fs::read(out_wav).map_err(VayuError::Io)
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
        assert!(ids.contains(&"sherpa-onnx"));
        assert!(ids.contains(&"openai-http"));
        assert!(ids.contains(&"sarvam"));
        assert!(ids.contains(&"termux-api"));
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
}
