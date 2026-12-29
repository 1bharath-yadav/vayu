//! Cross-platform perception adapter discovery, `oa` deep-arg forwarding,
//! `uv`-managed RapidOCR execution, and `llama.cpp` multimodal (`llama-mtmd-cli`) VLM grounding
//! (Linux Iris Xe OpenVINO, Windows DirectML/Vulkan, Android/Termux Vulkan/OpenCL/NEON).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use vayu_core::env::{
    find_binary as find_bin, has_binary as has_bin, model_roots, vayu_venv_python, venv_has_module,
};
use vayu_core::{Result, VayuError};

use crate::layout::UiElement;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerceptionAdapterInfo {
    pub id: String,
    pub kind: String,
    pub available: bool,
    pub accelerator: String,
    pub note: String,
}

/// Find a `(model.gguf, mmproj*.gguf)` pair across standard local model directories.
pub fn find_vlm_gguf_pair() -> Option<(PathBuf, PathBuf)> {
    find_vlm_gguf_pair_in(&model_roots())
}

pub fn find_vlm_gguf_pair_in(roots: &[PathBuf]) -> Option<(PathBuf, PathBuf)> {
    let mut models = Vec::new();
    let mut mmprojs = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !name.ends_with(".gguf") {
                continue;
            }
            if name.contains("mmproj") {
                mmprojs.push(p);
            } else {
                models.push(p);
            }
        }
    }
    models.sort();
    mmprojs.sort();

    // llama.cpp projector files generally repeat the model family in their name,
    // while replacing the model quantization with a projector precision (often
    // f16). Never pair arbitrary first entries: mismatched GGUFs fail at runtime
    // or can silently load an unrelated multimodal architecture.
    for model in &models {
        let model_key = vlm_family_key(model, false)?;
        for mmproj in &mmprojs {
            if vlm_family_key(mmproj, true).as_deref() == Some(model_key.as_str()) {
                return Some((model.clone(), mmproj.clone()));
            }
        }
    }
    None
}

fn vlm_family_key(path: &Path, is_mmproj: bool) -> Option<String> {
    let file = path.file_name()?.to_str()?.to_ascii_lowercase();
    let stem = file.strip_suffix(".gguf")?;
    let stem = if is_mmproj {
        stem.strip_prefix("mmproj-")
            .or_else(|| stem.strip_prefix("mmproj_"))
            .unwrap_or(stem)
    } else {
        stem
    };

    let mut key = Vec::new();
    let mut in_quant_suffix = false;
    for token in stem.split(['-', '_']).filter(|part| !part.is_empty()) {
        let quant_start = token
            .strip_prefix('q')
            .is_some_and(|rest| rest.chars().next().is_some_and(|c| c.is_ascii_digit()));
        if quant_start || matches!(token, "f16" | "fp16" | "bf16" | "f32" | "fp32") {
            in_quant_suffix = true;
        }
        if !in_quant_suffix {
            key.push(token);
        }
    }
    (!key.is_empty()).then(|| key.join("-"))
}

fn has_any_gguf_in(roots: &[PathBuf]) -> bool {
    roots.iter().any(|root| {
        std::fs::read_dir(root).ok().is_some_and(|rd| {
            rd.flatten().any(|e| {
                e.path()
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.to_ascii_lowercase().ends_with(".gguf"))
            })
        })
    })
}

/// Probe which perception adapters and vision models are usable on the current host.
pub fn probe_perception_adapters() -> Vec<PerceptionAdapterInfo> {
    let has_rapidocr = venv_has_module("rapidocr_onnxruntime");
    let has_tess = has_bin("tesseract");
    let has_mtmd = find_bin("llama-mtmd-cli").is_some();
    let has_llama = find_bin("llama-cli").is_some() || find_bin("llama-server").is_some();
    let vlm_pair = find_vlm_gguf_pair();
    let any_gguf = has_any_gguf_in(&model_roots());

    let llama_accel = if cfg!(target_os = "android") {
        "Vulkan / OpenCL / ARM NEON (GGUF)"
    } else if cfg!(target_os = "windows") {
        "Vulkan / DirectML / CPU (GGUF)"
    } else {
        "Vulkan / CPU (GGUF)"
    };
    let llama_note = match (has_mtmd, has_llama, &vlm_pair, any_gguf) {
        (true, _, Some((m, mm)), _) => format!(
            "llama-mtmd-cli ready ({} + {})",
            m.file_name().and_then(|n| n.to_str()).unwrap_or("model.gguf"),
            mm.file_name().and_then(|n| n.to_str()).unwrap_or("mmproj.gguf"),
        ),
        (true, _, None, true) => {
            "llama-mtmd-cli found; add matching mmproj*.gguf (e.g. SmolVLM2 or Qwen2.5-VL) in ~/.local/share/vayu/models".into()
        }
        (true, _, None, false) => {
            "llama-mtmd-cli found; download VLM .gguf + mmproj*.gguf into ~/.local/share/vayu/models".into()
        }
        (false, true, _, _) => {
            "llama.cpp installed (text only); update package for llama-mtmd-cli + add VLM mmproj*.gguf".into()
        }
        (false, false, _, _) => {
            "Install: `pkg install -y llama-cpp llama-cpp-backend-vulkan` (Termux) or build with Vulkan".into()
        }
    };

    vec![
        PerceptionAdapterInfo {
            id: "llama-mtmd-vlm".into(),
            kind: "vlm+grounding".into(),
            available: has_mtmd && vlm_pair.is_some(),
            accelerator: llama_accel.into(),
            note: llama_note,
        },
        PerceptionAdapterInfo {
            id: "rapidocr-uv".into(),
            kind: "ocr".into(),
            available: has_rapidocr,
            accelerator: if cfg!(target_os = "windows") {
                "ONNX Runtime (DirectML/CPU)"
            } else {
                "ONNX Runtime (CPU)"
            }
            .into(),
            note: if has_rapidocr {
                "Loaded from ~/.local/share/vayu/venv".into()
            } else {
                "Optional: `uv pip install rapidocr-onnxruntime` into ~/.local/share/vayu/venv"
                    .into()
            },
        },
        PerceptionAdapterInfo {
            id: "tesseract".into(),
            kind: "ocr".into(),
            available: has_tess,
            accelerator: "CPU".into(),
            note: if has_tess {
                "Native TSV OCR ready".into()
            } else {
                "Install: `pkg install -y tesseract` (Termux) / `pacman -S tesseract` (Arch)".into()
            },
        },
        PerceptionAdapterInfo {
            id: "raw-grid".into(),
            kind: "capture+dhash".into(),
            available: true,
            accelerator: "CPU".into(),
            note: "Always available: CapturedFrame (Rgb8/Rgba8), dhash, A1..H8 cells, dirty_tiles"
                .into(),
        },
    ]
}

/// Concise next-step hint for `vayu observe` (standalone, no external `oa` dependency).
pub fn observe_next_hint() -> String {
    if find_bin("llama-mtmd-cli").is_some() && find_vlm_gguf_pair().is_some() {
        return "Use `vayu act click-text \"<label>\"` for 1-turn clicks or `--deep` for VLM"
            .into();
    }
    if cfg!(target_os = "android") && !has_bin("tesseract") {
        return "Enable Fast AX in Vayu Device tab or `pkg install -y tesseract`".into();
    }
    "Use `vayu act click-text \"<label>\"` for 1-turn clicks, or `vayu act click <x> <y>`".into()
}

/// Parse JSON array emitted by the RapidOCR `uv`-venv helper: `[[x,y,w,h,text], ...]`.
pub fn parse_rapidocr_json(raw: &str) -> Result<Vec<UiElement>> {
    let rows: Vec<(i32, i32, u32, u32, String)> = serde_json::from_str(raw.trim())?;
    Ok(rows
        .into_iter()
        .enumerate()
        .filter(|(_, (_, _, w, h, t))| *w > 0 && *h > 0 && !t.trim().is_empty())
        .map(|(i, (x, y, w, h, label))| UiElement {
            id: i + 1,
            label,
            x,
            y,
            w,
            h,
            source: "rapidocr".into(),
        })
        .collect())
}

/// Parse VLM UI-grounding JSON (`[{"label":"...","box":[x1,y1,x2,y2]}]`), tolerating markdown fences.
/// Coordinates in `0..=1000` are treated as normalized, independent of image size.
/// The prompt sent to the VLM requests normalized coordinates, so a small image
/// must not cause a normalized box to be mistaken for pixel coordinates.
pub fn parse_vlm_elements_json(raw: &str, width: u32, height: u32) -> Result<Vec<UiElement>> {
    let start = raw.find('[').ok_or_else(|| {
        VayuError::Runtime("llama-mtmd-cli output did not contain a JSON array".into())
    })?;
    let end = raw
        .rfind(']')
        .ok_or_else(|| VayuError::Runtime("llama-mtmd-cli JSON array was truncated".into()))?;
    let items: Vec<serde_json::Value> = serde_json::from_str(&raw[start..=end])?;
    let mut out = Vec::new();
    for item in items {
        let Some(label) = item
            .get("label")
            .or_else(|| item.get("text"))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let Some(b) = item.get("box").and_then(|v| v.as_array()) else {
            continue;
        };
        if b.len() != 4 {
            continue;
        }
        let coords: Vec<f64> = b.iter().filter_map(|n| n.as_f64()).collect();
        if coords.len() != 4 {
            continue;
        }
        let normalized = coords.iter().all(|n| (0.0..=1000.0).contains(n));
        let (x1, y1, x2, y2) = if normalized {
            (
                (coords[0] / 1000.0) * width as f64,
                (coords[1] / 1000.0) * height as f64,
                (coords[2] / 1000.0) * width as f64,
                (coords[3] / 1000.0) * height as f64,
            )
        } else {
            (coords[0], coords[1], coords[2], coords[3])
        };
        if width == 0 || height == 0 || x2 <= x1 || y2 <= y1 {
            continue;
        }
        let x1 = x1.clamp(0.0, width as f64);
        let y1 = y1.clamp(0.0, height as f64);
        let x2 = x2.clamp(0.0, width as f64);
        let y2 = y2.clamp(0.0, height as f64);
        if x2 <= x1 || y2 <= y1 {
            continue;
        }
        let w = (x2 - x1).round().max(1.0) as u32;
        let h = (y2 - y1).round().max(1.0) as u32;
        out.push(UiElement {
            id: out.len() + 1,
            label: label.to_string(),
            x: x1.round().max(0.0) as i32,
            y: y1.round().max(0.0) as i32,
            w,
            h,
            source: "llama-mtmd-vlm".into(),
        });
    }
    Ok(out)
}

/// Run local multimodal UI grounding via `llama-mtmd-cli` (`model.gguf` + `mmproj*.gguf`).
pub fn run_llama_mtmd_vlm(png_path: &Path, width: u32, height: u32) -> Result<Vec<UiElement>> {
    let bin = find_bin("llama-mtmd-cli").ok_or_else(|| {
        VayuError::Unsupported(
            "llama-mtmd-cli not found (install `pkg install -y llama-cpp`)".into(),
        )
    })?;
    let (model, mmproj) = find_vlm_gguf_pair().ok_or_else(|| {
        VayuError::Unsupported(
            "no GGUF VLM pair (model.gguf + mmproj*.gguf) found in ~/.local/share/vayu/models"
                .into(),
        )
    })?;
    let prompt = "List visible interactive UI controls as strict JSON array only: \
                  [{\"label\":\"text\",\"box\":[x1,y1,x2,y2]}] using 0-1000 normalized coords.";
    let max_tokens = std::env::var("VAYU_VLM_MAX_TOKENS")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "android") {
                "64"
            } else {
                "256"
            }
            .into()
        });
    let out = Command::new(bin)
        .arg("-m")
        .arg(model)
        .arg("--mmproj")
        .arg(mmproj)
        .arg("--image")
        .arg(png_path)
        .args([
            "--image-max-tokens",
            &max_tokens,
            "-t",
            "4",
            "-n",
            "384",
            "--temp",
            "0",
            "-p",
            prompt,
        ])
        .output()
        .map_err(VayuError::Io)?;
    if !out.status.success() {
        return Err(VayuError::Runtime(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    parse_vlm_elements_json(&String::from_utf8_lossy(&out.stdout), width, height)
}

/// Run RapidOCR from `~/.local/share/vayu/venv` when installed.
pub fn run_rapidocr_uv(png_path: &Path) -> Result<Vec<UiElement>> {
    let py = vayu_venv_python().ok_or_else(|| {
        VayuError::Unsupported("rapidocr venv not found at ~/.local/share/vayu/venv".into())
    })?;
    let script = "\
import json, sys
from rapidocr_onnxruntime import RapidOCR
ocr = RapidOCR()
res, _ = ocr(sys.argv[1])
out = []
for box, text, _score in (res or []):
    xs = [p[0] for p in box]; ys = [p[1] for p in box]
    x1, y1, x2, y2 = int(min(xs)), int(min(ys)), int(max(xs)), int(max(ys))
    out.append([x1, y1, max(1, x2 - x1), max(1, y2 - y1), str(text)])
print(json.dumps(out))
";
    let out = Command::new(py)
        .args(["-c", script])
        .arg(png_path)
        .output()
        .map_err(VayuError::Io)?;
    if !out.status.success() {
        return Err(VayuError::Runtime(
            String::from_utf8_lossy(&out.stderr).trim().to_string(),
        ));
    }
    parse_rapidocr_json(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rapidocr_json_boxes() {
        let sample = r#"[[10,20,80,24,"Settings"],[0,0,0,10,"skip"]]"#;
        let elems = parse_rapidocr_json(sample).unwrap();
        assert_eq!(elems.len(), 1);
        assert_eq!(elems[0].label, "Settings");
        assert_eq!(elems[0].source, "rapidocr");
    }

    #[test]
    fn parses_vlm_normalized_and_fenced_json() {
        let raw = "```json\n[{\"label\":\"Self-ADB\",\"box\":[100,500,400,560]}]\n```";
        let elems = parse_vlm_elements_json(raw, 1200, 2000).unwrap();
        assert_eq!(elems.len(), 1);
        assert_eq!(elems[0].label, "Self-ADB");
        assert_eq!(
            (elems[0].x, elems[0].y, elems[0].w, elems[0].h),
            (120, 1000, 360, 120)
        );
        assert_eq!(elems[0].source, "llama-mtmd-vlm");
    }

    #[test]
    fn scales_normalized_vlm_boxes_for_small_images() {
        let raw = r#"[{"label":"Settings","box":[100,100,400,300]}]"#;
        let elems = parse_vlm_elements_json(raw, 800, 600).unwrap();
        assert_eq!(elems.len(), 1);
        assert_eq!(
            (elems[0].x, elems[0].y, elems[0].w, elems[0].h),
            (80, 60, 240, 120)
        );
    }

    #[test]
    fn rejects_invalid_and_clamps_out_of_frame_vlm_boxes() {
        let raw = r#"[
            {"label":"valid","box":[-10,10,40,60]},
            {"label":"inverted","box":[80,20,40,50]},
            {"label":"outside","box":[1100,10,1200,50]}
        ]"#;
        let elems = parse_vlm_elements_json(raw, 100, 100).unwrap();
        assert_eq!(elems.len(), 1);
        assert_eq!(elems[0].label, "valid");
        assert_eq!(
            (elems[0].x, elems[0].y, elems[0].w, elems[0].h),
            (0, 10, 40, 50)
        );
    }

    #[test]
    fn finds_vlm_gguf_pair_in_dir() {
        let dir = std::env::temp_dir().join(format!("vayu-vlm-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("qwen2.5-vl-3b-q4.gguf"), b"m").unwrap();
        std::fs::write(dir.join("mmproj-qwen2.5-vl-3b-f16.gguf"), b"p").unwrap();
        let pair = find_vlm_gguf_pair_in(&[dir.clone()]).unwrap();
        assert!(pair.0.ends_with("qwen2.5-vl-3b-q4.gguf"));
        assert!(pair.1.ends_with("mmproj-qwen2.5-vl-3b-f16.gguf"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_compatible_vlm_pair_deterministically() {
        let dir = std::env::temp_dir().join(format!("vayu-vlm-pairs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in [
            "a-mistral-7b-q4_k_m.gguf",
            "z-qwen2.5-vl-3b-instruct-q4_k_m.gguf",
            "mmproj-a-llava-7b-f16.gguf",
            "mmproj-z-qwen2.5-vl-3b-instruct-f16.gguf",
        ] {
            std::fs::write(dir.join(name), b"gguf").unwrap();
        }

        let pair = find_vlm_gguf_pair_in(std::slice::from_ref(&dir)).unwrap();
        assert!(pair.0.ends_with("z-qwen2.5-vl-3b-instruct-q4_k_m.gguf"));
        assert!(pair.1.ends_with("mmproj-z-qwen2.5-vl-3b-instruct-f16.gguf"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn does_not_pair_unrelated_vlm_files() {
        let dir = std::env::temp_dir().join(format!("vayu-vlm-mismatch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("qwen2.5-vl-3b-q4.gguf"), b"gguf").unwrap();
        std::fs::write(dir.join("mmproj-llava-7b-f16.gguf"), b"gguf").unwrap();
        assert!(find_vlm_gguf_pair_in(std::slice::from_ref(&dir)).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_includes_llama_mtmd_adapter() {
        let adapters = probe_perception_adapters();
        assert!(adapters.iter().any(|a| a.id == "llama-mtmd-vlm"));
        assert!(adapters.iter().any(|a| a.id == "raw-grid" && a.available));
    }
}
