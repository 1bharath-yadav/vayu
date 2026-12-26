//! Cross-platform local voice model adapter discovery (`whisper.cpp`, `sherpa-onnx`,
//! `silero-vad`, `moonshine` via `uv` venv, `termux-api`, `hex`, and Sarvam AI).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use vayu_core::{Result, VayuError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceAdapterInfo {
    pub id: String,
    pub role: String,
    pub available: bool,
    pub note: String,
}

fn find_bin(name: &str) -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let local = PathBuf::from(home).join(".local/bin").join(name);
        if local.is_file() {
            return Some(local);
        }
    }
    None
}

fn model_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        let b = PathBuf::from(xdg);
        roots.push(b.join("vayu/models"));
        roots.push(b.join("omarchy-automation/models"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let b = PathBuf::from(home).join(".local/share");
        for rel in ["vayu/models", "omarchy-automation/models"] {
            let p = b.join(rel);
            if !roots.contains(&p) {
                roots.push(p);
            }
        }
    }
    roots
}

fn venv_python() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let unix = home.join(".local/share/vayu/venv/bin/python");
    if unix.is_file() {
        return Some(unix);
    }
    let win = home.join(".local/share/vayu/venv/Scripts/python.exe");
    if win.is_file() {
        return Some(win);
    }
    None
}

fn venv_has(module: &str) -> bool {
    let Some(py) = venv_python() else {
        return false;
    };
    Command::new(py)
        .args(["-c", &format!("import {module}")])
        .output()
        .is_ok_and(|o| o.status.success())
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

/// Probe which voice model adapters are currently installed and runnable.
pub fn probe_voice_adapters() -> Vec<VoiceAdapterInfo> {
    let whisper_bin = find_bin("whisper-cli");
    let whisper_model = find_whisper_model_in(&model_roots());
    let sherpa_bin = find_bin("sherpa-onnx-offline").is_some() || venv_has("sherpa_onnx");
    let moonshine = venv_has("moonshine_onnx");
    let silero = find_silero_vad_model();
    let termux_stt = find_bin("termux-speech-to-text").is_some();
    let hex = find_bin("hex").is_some();
    let sarvam = crate::sarvam::resolve_sarvam_api_key().is_some();

    vec![
        VoiceAdapterInfo {
            id: "whisper-cli".into(),
            role: "stt".into(),
            available: whisper_bin.is_some() && whisper_model.is_some(),
            note: match (whisper_bin, whisper_model) {
                (Some(_), Some(m)) => format!("model: {}", m.file_name().unwrap_or_default().to_string_lossy()),
                (Some(_), None) => "whisper-cli ready; download ggml-*.bin into ~/.local/share/vayu/models/".into(),
                _ => "Not installed (Termux: pkg/cmake whisper.cpp)".into(),
            },
        },
        VoiceAdapterInfo {
            id: "sherpa-onnx".into(),
            role: "stt+tts".into(),
            available: sherpa_bin,
            note: if sherpa_bin {
                "Ready (supports Silero VAD + Moonshine + Piper)".into()
            } else {
                "Install in ~/.local/share/vayu/venv via uv or termux-shared release".into()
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
                "Install useful-moonshine-onnx via uv venv".into()
            },
        },
        VoiceAdapterInfo {
            id: "sarvam".into(),
            role: "stt+tts".into(),
            available: sarvam,
            note: if sarvam {
                "SARVAM_API_KEY configured (saaras:v4 / bulbul:v4-flash)".into()
            } else {
                "Set SARVAM_API_KEY for Telugu/Indic codemix".into()
            },
        },
        VoiceAdapterInfo {
            id: "termux-api".into(),
            role: "stt+tts".into(),
            available: termux_stt,
            note: if termux_stt {
                "termux-speech-to-text / termux-tts-speak ready".into()
            } else {
                "Android only (Termux:API)".into()
            },
        },
        VoiceAdapterInfo {
            id: "hex".into(),
            role: "stt".into(),
            available: hex,
            note: if hex {
                "Local Hex warm STT ready".into()
            } else {
                "Desktop Linux only".into()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_ggml_whisper_model_file() {
        let dir = std::env::temp_dir().join(format!("vayu-whisper-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let model = dir.join("ggml-tiny.bin");
        std::fs::write(&model, b"ok").unwrap();
        assert_eq!(find_whisper_model_in(&[dir.clone()]), Some(model));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_voice_adapters_lists_core_entries() {
        let list = probe_voice_adapters();
        let ids: Vec<&str> = list.iter().map(|a| a.id.as_str()).collect();
        for want in ["whisper-cli", "sherpa-onnx", "silero-vad", "moonshine", "sarvam", "termux-api", "hex"] {
            assert!(ids.contains(&want), "missing adapter {want}");
        }
    }
}
