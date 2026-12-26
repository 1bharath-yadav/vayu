//! Cross-platform perception adapter discovery, `oa` deep-arg forwarding,
//! `uv`-managed RapidOCR execution, and `llama.cpp` multimodal (`llama-mtmd-cli`) VLM grounding
//! (Linux Iris Xe OpenVINO, Windows DirectML/Vulkan, Android/Termux Vulkan/OpenCL/NEON).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use vayu_core::{Result, VayuError};

use crate::layout::{UiElement, resolve_model_path};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PerceptionAdapterInfo {
    pub id: String,
    pub kind: String,
    pub available: bool,
    pub accelerator: String,
    pub note: String,
}

fn find_bin(name: &str) -> Option<PathBuf> {
    let mut cands = Vec::new();
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            cands.push(dir.join(name));
        }
    }
    if let Some(prefix) = std::env::var_os("PREFIX") {
        cands.push(PathBuf::from(prefix).join("bin").join(name));
    }
    if let Some(home) = std::env::var_os("HOME") {
        cands.push(PathBuf::from(home).join(".local/bin").join(name));
    }
    cands.into_iter().find(|p| p.is_file())
}

fn has_bin(name: &str) -> bool {
    find_bin(name).is_some()
}

pub fn vayu_venv_python() -> Option<PathBuf> {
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

fn venv_has_module(module: &str) -> bool {
    let Some(py) = vayu_venv_python() else {
        return false;
    };
    Command::new(py)
        .args(["-c", &format!("import {module}")])
        .output()
        .is_ok_and(|o| o.status.success())
}

fn model_roots() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    vec![
        home.join(".local/share/vayu/models"),
        home.join("models"),
        home.join(".local/share/llama.cpp/models"),
        home.join(".local/share/omarchy-automation/models"),
    ]
}

/// Find a `(model.gguf, mmproj*.gguf)` pair across standard local model directories.
pub fn find_vlm_gguf_pair() -> Option<(PathBuf, PathBuf)> {
    find_vlm_gguf_pair_in(&model_roots())
}

pub fn find_vlm_gguf_pair_in(roots: &[PathBuf]) -> Option<(PathBuf, PathBuf)> {
    let mut models = Vec::new();
    let mut mmprojs = Vec::new();
    for root in roots {
        let Ok(rd) = std::fs::read_dir(root) else { continue };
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
    let mmproj = mmprojs.into_iter().next()?;
    let model = models.into_iter().next()?;
    Some((model, mmproj))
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
    let has_oa = has_bin("oa");
    let has_icon_det = resolve_model_path("icon_detect_v3").is_some()
        || resolve_model_path("omniparser_v2_icon").is_some();
    let has_siglip = resolve_model_path("siglip2_icon").is_some();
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
            id: "oa-openvino".into(),
            kind: "icon+ocr".into(),
            available: cfg!(target_os = "linux") && has_oa && has_icon_det,
            accelerator: if cfg!(target_os = "linux") {
                "OpenVINO (GPU/CPU)"
            } else {
                "Linux desktop only"
            }
            .into(),
            note: if cfg!(target_os = "linux") {
                if has_oa && has_icon_det {
                    format!("oa + icon_detect ready (siglip2: {})", if has_siglip { "yes" } else { "no" })
                } else {
                    "Requires `oa` + OpenVINO models (Linux desktop)".into()
                }
            } else {
                "Not available on Android/Windows; use llama-mtmd-vlm or tesseract".into()
            },
        },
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
                "Optional: `uv pip install rapidocr-onnxruntime` into ~/.local/share/vayu/venv".into()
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
            note: "Always available: FrameRgba, dhash, A1..H8 cells, dirty_tiles".into(),
        },
    ]
}

/// Platform-appropriate next-step hint for `vayu observe` (never suggests OpenVINO on Android/Windows).
pub fn observe_next_hint() -> String {
    if cfg!(target_os = "linux") && has_bin("oa") {
        return "Run `vayu observe --deep --ascii` for icon+OCR grounding via OpenVINO".into();
    }
    if find_bin("llama-mtmd-cli").is_some() && find_vlm_gguf_pair().is_some() {
        return "Run `vayu observe --deep --ascii` for local VLM grounding via llama-mtmd-cli".into();
    }
    if cfg!(target_os = "android") {
        if !has_bin("tesseract") {
            return "Install `pkg install -y tesseract` for OCR labels, or add a VLM .gguf + mmproj for llama-mtmd-cli".into();
        }
        return "Run `vayu setup --models` to inspect llama.cpp VLM + OCR readiness on Android".into();
    }
    "Run `vayu setup --models` to inspect available OCR/VLM adapters on this platform".into()
}

/// Build arguments for `oa observe --no-daemon --json ...`, forwarding all matching selectors.
pub fn build_oa_deep_args(
    target: &str,
    ascii: bool,
    find: Option<&str>,
    region: Option<&str>,
) -> Vec<String> {
    let mut args = vec!["observe".into(), "--no-daemon".into(), "--json".into()];
    if let Some(addr) = target.strip_prefix("window:") {
        args.push("--window".into());
        args.push(addr.to_string());
    }
    if ascii {
        args.push("--ascii".into());
    }
    if let Some(q) = find.filter(|s| !s.trim().is_empty()) {
        args.push("--find".into());
        args.push(q.to_string());
    }
    if let Some(r) = region.filter(|s| !s.trim().is_empty()) {
        args.push("--region".into());
        args.push(r.to_string());
    }
    args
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
/// Coordinates are treated as pixels when any value exceeds 1000, or normalized `0..=1000` otherwise.
pub fn parse_vlm_elements_json(raw: &str, width: u32, height: u32) -> Result<Vec<UiElement>> {
    let start = raw.find('[').ok_or_else(|| {
        VayuError::Runtime("llama-mtmd-cli output did not contain a JSON array".into())
    })?;
    let end = raw.rfind(']').ok_or_else(|| {
        VayuError::Runtime("llama-mtmd-cli JSON array was truncated".into())
    })?;
    let items: Vec<serde_json::Value> = serde_json::from_str(&raw[start..=end])?;
    let max_coord = items
        .iter()
        .filter_map(|v| v.get("box").and_then(|b| b.as_array()))
        .flatten()
        .filter_map(|n| n.as_f64())
        .fold(0.0_f64, f64::max);
    let normalized = max_coord <= 1000.0 && (width > 1000 || height > 1000);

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
        VayuError::Unsupported("llama-mtmd-cli not found (install `pkg install -y llama-cpp`)".into())
    })?;
    let (model, mmproj) = find_vlm_gguf_pair().ok_or_else(|| {
        VayuError::Unsupported(
            "no GGUF VLM pair (model.gguf + mmproj*.gguf) found in ~/.local/share/vayu/models".into(),
        )
    })?;
    let prompt = "List visible interactive UI controls as strict JSON array only: \
                  [{\"label\":\"text\",\"box\":[x1,y1,x2,y2]}] using 0-1000 normalized coords.";
    let out = Command::new(bin)
        .arg("-m")
        .arg(model)
        .arg("--mmproj")
        .arg(mmproj)
        .arg("--image")
        .arg(png_path)
        .args(["-n", "384", "--temp", "0", "--no-display-prompt", "-p", prompt])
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
    fn builds_oa_deep_args_with_window_find_region() {
        let args = build_oa_deep_args("window:0xabc", true, Some("Save"), Some("A1:D4"));
        assert_eq!(
            args,
            vec![
                "observe", "--no-daemon", "--json",
                "--window", "0xabc",
                "--ascii",
                "--find", "Save",
                "--region", "A1:D4",
            ]
        );
    }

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
        let raw = "```json\n[{\"label\":\"Allow Screen\",\"box\":[100,500,400,560]}]\n```";
        let elems = parse_vlm_elements_json(raw, 1200, 2000).unwrap();
        assert_eq!(elems.len(), 1);
        assert_eq!(elems[0].label, "Allow Screen");
        assert_eq!((elems[0].x, elems[0].y, elems[0].w, elems[0].h), (120, 1000, 360, 120));
        assert_eq!(elems[0].source, "llama-mtmd-vlm");
    }

    #[test]
    fn finds_vlm_gguf_pair_in_dir() {
        let dir = std::env::temp_dir().join(format!("vayu-vlm-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("qwen2.5-vl-3b-q4.gguf"), b"m").unwrap();
        std::fs::write(dir.join("mmproj-qwen2.5-vl-f16.gguf"), b"p").unwrap();
        let pair = find_vlm_gguf_pair_in(&[dir.clone()]).unwrap();
        assert!(pair.0.ends_with("qwen2.5-vl-3b-q4.gguf"));
        assert!(pair.1.ends_with("mmproj-qwen2.5-vl-f16.gguf"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn probe_includes_llama_mtmd_adapter() {
        let adapters = probe_perception_adapters();
        assert!(adapters.iter().any(|a| a.id == "llama-mtmd-vlm"));
        assert!(adapters.iter().any(|a| a.id == "raw-grid" && a.available));
    }
}
