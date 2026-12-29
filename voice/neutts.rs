//! Local CPU-only Neuphonic NeuTTS adapter (v2.1.0, NeuTTS Mini 1 / 2M / 2E / Air / Nano).
//! Supports either the native C++20 GGML `neutts` CLI binary OR the zero-PyTorch Python
//! `neutts` package (`NeuTTSMini`, 80 MB, 9 languages, AVX2 CPU-only). Never installs CUDA/PyTorch.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use vayu_core::env::{find_binary, has_binary, venv_has_module};
use vayu_core::{Result, VayuError};

use crate::filter::{is_speakable_text, strip_markdown_for_tts};

pub const DEFAULT_NEUTTS_MODEL: &str = "neutts-mini-1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NeuTtsRuntime {
    /// Native C++20 GGML binary (`neutts` on `PATH`).
    NativeCli(PathBuf),
    /// Python `neutts` module (`NeuTTSMini`, zero PyTorch/GPU).
    PythonModule(PathBuf),
}

/// Optional paths for the C++20 GGML `neutts` binary (discovered via env vars or `models/neutts/`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NeuTtsPaths {
    pub backbone: Option<PathBuf>,
    pub decoder: Option<PathBuf>,
    pub voice_mtv: Option<PathBuf>,
    pub voice_text: Option<String>,
    pub data_dir: Option<PathBuf>,
}

fn find_python_with_neutts() -> Option<PathBuf> {
    if venv_has_module("neutts")
        && let Some(py) = vayu_core::env::vayu_venv_python()
    {
        return Some(py);
    }
    if let Some(py) = find_binary("python3")
        && let Ok(out) = Command::new(&py).args(["-c", "import neutts"]).output()
        && out.status.success()
    {
        return Some(py);
    }
    None
}

/// Detect whether the C++20 GGML `neutts` binary or Python `neutts` module is available.
pub fn probe_neutts_runtime() -> Option<NeuTtsRuntime> {
    if let Some(bin) = find_binary("neutts") {
        return Some(NeuTtsRuntime::NativeCli(bin));
    }
    find_python_with_neutts().map(NeuTtsRuntime::PythonModule)
}

/// Fast availability check suitable for UI/CLI status probes.
pub fn is_neutts_available() -> bool {
    has_binary("neutts") || venv_has_module("neutts")
}

/// Build safe argv for the native C++20 GGML `neutts` CLI binary (no shell interpolation).
pub fn build_neutts_cli_args(text: &str, out_wav: &Path, paths: &NeuTtsPaths) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(p) = &paths.backbone {
        args.push("--backbone".into());
        args.push(p.to_string_lossy().into_owned());
    }
    if let Some(p) = &paths.decoder {
        args.push("--decoder".into());
        args.push(p.to_string_lossy().into_owned());
    }
    if let Some(p) = &paths.voice_mtv {
        args.push("--voice".into());
        args.push(p.to_string_lossy().into_owned());
    }
    if let Some(vt) = paths.voice_text.as_deref().filter(|s| !s.trim().is_empty()) {
        args.push("--voice-text".into());
        args.push(vt.to_string());
    }
    if let Some(d) = &paths.data_dir {
        args.push("--data".into());
        args.push(d.to_string_lossy().into_owned());
    }
    args.push("--text".into());
    args.push(text.to_string());
    args.push("--stream".into());
    args.push("--out".into());
    args.push(out_wav.to_string_lossy().into_owned());
    args
}

/// Discover optional GGML model paths from `NEUTTS_*` env vars and `~/.local/share/vayu/models/neutts/`.
pub fn discover_neutts_paths() -> NeuTtsPaths {
    let env_path = |k: &str| {
        std::env::var_os(k)
            .map(PathBuf::from)
            .filter(|p| p.exists())
    };
    let mut paths = NeuTtsPaths {
        backbone: env_path("NEUTTS_BACKBONE"),
        decoder: env_path("NEUTTS_DECODER"),
        voice_mtv: env_path("NEUTTS_VOICE"),
        voice_text: std::env::var("NEUTTS_VOICE_TEXT").ok().filter(|s| !s.trim().is_empty()),
        data_dir: env_path("NEUTTS_DATA_DIR"),
    };
    for root in vayu_core::env::model_roots() {
        let base = root.join("neutts");
        if !base.is_dir() {
            continue;
        }
        if paths.data_dir.is_none() && base.join("neutts-data").is_dir() {
            paths.data_dir = Some(base.join("neutts-data"));
        }
        if let Ok(rd) = std::fs::read_dir(&base) {
            for entry in rd.flatten() {
                let p = entry.path();
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
                if paths.backbone.is_none() && name.contains("backbone") && name.ends_with(".gguf") {
                    paths.backbone = Some(p);
                } else if paths.decoder.is_none() && name.contains("decoder") && name.ends_with(".gguf") {
                    paths.decoder = Some(p);
                } else if paths.voice_mtv.is_none() && name.ends_with(".mtv") {
                    paths.voice_mtv = Some(p);
                }
            }
        }
    }
    paths
}

const PYTHON_NEUTTS_SCRIPT: &str = "\
import os, sys, soundfile as sf\n\
from neutts import NeuTTSMini\n\
text = os.environ['VAYU_NEUTTS_TEXT']\n\
out = os.environ['VAYU_NEUTTS_OUT']\n\
voice = os.environ.get('VAYU_NEUTTS_VOICE', '').strip() or None\n\
kw = {}\n\
if voice and os.path.isfile(voice):\n\
    kw['ref_audio'] = voice\n\
    ref_text = os.environ.get('VAYU_NEUTTS_VOICE_TEXT', '').strip()\n\
    if ref_text:\n\
        kw['ref_text'] = ref_text\n\
tts = NeuTTSMini()\n\
wav = tts.infer(text, **kw)\n\
sf.write(out, wav, tts.sample_rate)\n";

/// Synthesize speech to `out_wav` via NeuTTS (C++20 GGML binary or Python `NeuTTSMini`),
/// returning the generated WAV bytes.
pub fn neutts_speak_wav(text: &str, out_wav: &Path, voice: Option<&str>) -> Result<Vec<u8>> {
    let cleaned = strip_markdown_for_tts(text);
    if !is_speakable_text(&cleaned) {
        return Ok(Vec::new());
    }
    let runtime = probe_neutts_runtime().ok_or_else(|| {
        VayuError::NotFound(
            "NeuTTS not installed (build neuphonic/neutts C++20 CLI or run `uv pip install neutts` with HF_TOKEN accepted on Hugging Face)".into(),
        )
    })?;
    let status = match runtime {
        NeuTtsRuntime::NativeCli(bin) => {
            let mut paths = discover_neutts_paths();
            if let Some(v) = voice.map(str::trim).filter(|s| !s.is_empty() && *s != "default") {
                let p = PathBuf::from(v);
                if p.is_file() {
                    paths.voice_mtv = Some(p);
                }
            }
            let args = build_neutts_cli_args(&cleaned, out_wav, &paths);
            Command::new(bin).args(&args).output().map_err(VayuError::Io)?
        }
        NeuTtsRuntime::PythonModule(py) => {
            let mut cmd = Command::new(py);
            cmd.args(["-c", PYTHON_NEUTTS_SCRIPT])
                .env("VAYU_NEUTTS_TEXT", &cleaned)
                .env("VAYU_NEUTTS_OUT", out_wav.to_string_lossy().into_owned());
            if let Some(v) = voice.map(str::trim).filter(|s| !s.is_empty() && *s != "default") {
                cmd.env("VAYU_NEUTTS_VOICE", v);
            }
            if let Ok(vt) = std::env::var("NEUTTS_VOICE_TEXT") {
                cmd.env("VAYU_NEUTTS_VOICE_TEXT", vt);
            }
            cmd.output().map_err(VayuError::Io)?
        }
    };
    if !status.status.success() {
        let stderr = String::from_utf8_lossy(&status.stderr);
        let msg: String = stderr.trim().chars().take(240).collect();
        return Err(VayuError::Runtime(format!("NeuTTS synthesis failed: {msg}")));
    }
    std::fs::read(out_wav).map_err(VayuError::Io)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_neutts_cli_args_without_shell_interpolation() {
        let paths = NeuTtsPaths {
            backbone: Some(PathBuf::from("/models/neutts-backbone-q8_0.gguf")),
            decoder: Some(PathBuf::from("/models/neutts-decoder-q8_0.gguf")),
            voice_mtv: Some(PathBuf::from("/voices/amelia.mtv")),
            voice_text: Some("Reference sample.".into()),
            data_dir: Some(PathBuf::from("/models/neutts-data")),
        };
        let args = build_neutts_cli_args("Hello; $(id)", Path::new("/tmp/out.wav"), &paths);
        assert_eq!(args[0], "--backbone");
        assert!(args.contains(&"--stream".to_string()));
        assert!(args.contains(&"Hello; $(id)".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("/tmp/out.wav"));
    }

    #[test]
    fn neutts_short_circuits_non_speakable_text() {
        let out = Path::new("/tmp/vayu-neutts-never-written.wav");
        let bytes = neutts_speak_wav("... !!!", out, None).unwrap();
        assert!(bytes.is_empty());
        assert!(!out.exists());
    }
}
