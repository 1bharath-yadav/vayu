//! Cross-platform perception adapter discovery, `oa` deep-arg forwarding, and optional
//! `uv`-managed RapidOCR execution (Linux Iris Xe, Windows, and Android/Termux).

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

fn has_bin(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| dir.join(name).is_file())
    })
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

/// Probe which perception adapters and vision models are usable on the current host.
pub fn probe_perception_adapters() -> Vec<PerceptionAdapterInfo> {
    let has_oa = has_bin("oa");
    let has_icon_det = resolve_model_path("icon_detect_v3").is_some()
        || resolve_model_path("omniparser_v2_icon").is_some();
    let has_siglip = resolve_model_path("siglip2_icon").is_some();
    let has_rapidocr = venv_has_module("rapidocr_onnxruntime");
    let has_tess = has_bin("tesseract");

    vec![
        PerceptionAdapterInfo {
            id: "oa-openvino".into(),
            kind: "icon+ocr".into(),
            available: has_oa && has_icon_det,
            accelerator: if cfg!(target_os = "linux") { "OpenVINO (GPU/CPU)" } else { "unavailable" }.into(),
            note: if has_oa && has_icon_det {
                format!("oa + icon_detect ready (siglip2: {})", if has_siglip { "yes" } else { "no" })
            } else {
                "Requires `oa` + OpenVINO models (Linux desktop)".into()
            },
        },
        PerceptionAdapterInfo {
            id: "rapidocr-uv".into(),
            kind: "ocr".into(),
            available: has_rapidocr,
            accelerator: "ONNX Runtime (CPU/DirectML/NNAPI)".into(),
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
}
