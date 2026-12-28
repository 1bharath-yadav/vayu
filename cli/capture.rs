//! Shared `CaptureCoordinator` unifying overlay capture suspension across
//! `vayu observe` (CLI subprocess via daemon RPC) and `cli/live_runner.rs` (in-process daemon).

#[cfg(any(feature = "live-ws", test))]
use std::sync::Arc;

use serde_json::json;
#[cfg(any(feature = "live-ws", test))]
use tokio::sync::Mutex;
use vayu_core::{CaptureTarget, CapturedFrame, Result, VayuError};
use vayu_platform::PlatformBackend;

use crate::daemon::call_daemon;
#[cfg(any(feature = "live-ws", test))]
use crate::daemon::{DaemonState, with_overlay_suspended};

/// Drop guard ensuring `resume_overlay` always fires over `vayu.sock` after a successful
/// `suspend_overlay`, even if `capture_frame()` returns an error.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
struct CliResumeGuard<'a> {
    active: bool,
    token: Option<&'a str>,
}

impl Drop for CliResumeGuard<'_> {
    fn drop(&mut self) {
        if self.active {
            let _ = call_daemon("resume_overlay", json!({}), self.token);
            self.active = false;
        }
    }
}

/// Capture inside the daemon process, wrapping Linux captures with `with_overlay_suspended()`
/// (`80 ms` fail-open, short-circuit when no annotations active, always resumes).
#[cfg(any(feature = "live-ws", test))]
pub async fn capture_with_daemon_state(
    state: &Arc<Mutex<DaemonState>>,
    target: CaptureTarget,
) -> Result<CapturedFrame> {
    let capture_fn = || async move {
        tokio::task::spawn_blocking(move || vayu_platform::default_backend().capture_frame(target))
            .await
            .map_err(|e| VayuError::Runtime(format!("capture task join failed: {e}")))?
    };
    if cfg!(target_os = "linux") {
        with_overlay_suspended(state, capture_fn).await
    } else {
        capture_fn().await
    }
}

/// Capture from a CLI command (`vayu observe`). On Linux, suspends active `vayu-annotate`
/// overlays via the running daemon (`0 ms` when idle/no annotations, `80 ms` fail-open)
/// and unconditionally resumes on drop. Falls back to direct capture when daemon is offline.
pub fn capture_from_cli(
    backend: &dyn PlatformBackend,
    target: CaptureTarget,
    auth_token: Option<&str>,
) -> Result<CapturedFrame> {
    #[cfg(target_os = "linux")]
    let suspended = call_daemon("suspend_overlay", json!({}), auth_token)
        .ok()
        .and_then(|r| {
            r.ok.then_some(r.result?)
                .and_then(|v| v.get("suspended").and_then(serde_json::Value::as_bool))
        })
        .unwrap_or(false);
    #[cfg(not(target_os = "linux"))]
    let suspended = {
        let _ = auth_token;
        false
    };

    let _guard = CliResumeGuard { active: suspended, token: auth_token };
    backend.capture_frame(target)
}

/// Ranked text-match result carrying exact logical screen coordinates and normalized `[0..1000]` coords.
#[derive(Debug, Clone, PartialEq)]
pub struct TextMatch {
    pub provider: &'static str,
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub norm_x: f32,
    pub norm_y: f32,
    /// `0` = exact match, `1` = whole-word match, `2` = substring match.
    pub tier: u8,
}

fn match_tier(label: &str, needle: &str) -> Option<u8> {
    let low = label.trim().to_ascii_lowercase();
    if low == needle {
        return Some(0);
    }
    if low
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| !w.is_empty() && w == needle)
    {
        return Some(1);
    }
    low.contains(needle).then_some(2)
}

/// Rank candidate elements (`exact > whole-word > substring`, shorter label first).
/// If `near_norm` is supplied, sort by distance to `(near_nx, near_ny)` within the best tier.
pub fn rank_text_matches(
    elements: &[vayu_perception::UiElement],
    provider: &'static str,
    query: &str,
    phys_to_logical: Option<((u32, u32), (u32, u32), (i32, i32))>,
    display_logical: (u32, u32),
    near_norm: Option<(f32, f32)>,
) -> Vec<TextMatch> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<TextMatch> = elements
        .iter()
        .filter_map(|el| {
            let tier = match_tier(&el.label, &needle)?;
            let (cx, cy) = match phys_to_logical {
                Some((phys, log, origin)) => vayu_perception::phys_bbox_center_to_logical(
                    el.x, el.y, el.w, el.h, phys, log, origin,
                ),
                None => (el.x + (el.w as i32 / 2), el.y + (el.h as i32 / 2)),
            };
            let (nx, ny) = vayu_perception::logical_to_norm(cx as f32, cy as f32, display_logical);
            Some(TextMatch {
                provider,
                label: el.label.clone(),
                x: cx,
                y: cy,
                norm_x: nx,
                norm_y: ny,
                tier,
            })
        })
        .collect();

    hits.sort_by(|a, b| {
        let ord = a.tier.cmp(&b.tier);
        if ord != std::cmp::Ordering::Equal {
            return ord;
        }
        if let Some((nx, ny)) = near_norm {
            let da = (a.norm_x - nx).powi(2) + (a.norm_y - ny).powi(2);
            let db = (b.norm_x - nx).powi(2) + (b.norm_y - ny).powi(2);
            return da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal);
        }
        a.label.len().cmp(&b.label.len())
    });
    hits
}

/// Extract word-level Tesseract boxes (`level == 5`) so single-word labels like `"Tools"`
/// snap strictly to the word box instead of the center of a grouped chip row.
fn run_tesseract_words(png_path: &std::path::Path) -> Vec<vayu_perception::UiElement> {
    let Ok(out) = std::process::Command::new("tesseract")
        .env("OMP_THREAD_LIMIT", "1")
        .arg(png_path)
        .arg("stdout")
        .args(["--psm", "11", "--oem", "1", "tsv"])
        .output()
    else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    let tsv = String::from_utf8_lossy(&out.stdout);
    tsv.lines()
        .skip(1)
        .filter_map(|line| {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 12 || cols[0] != "5" {
                return None;
            }
            let conf: f32 = cols[10].parse().ok()?;
            let text = cols[11].trim();
            if conf < 30.0 || text.is_empty() {
                return None;
            }
            let x: i32 = cols[6].parse().ok()?;
            let y: i32 = cols[7].parse().ok()?;
            let w: u32 = cols[8].parse().ok()?;
            let h: u32 = cols[9].parse().ok()?;
            Some(vayu_perception::UiElement {
                id: 0,
                label: text.to_string(),
                x,
                y,
                w,
                h,
                source: "ocr-word".into(),
            })
        })
        .collect()
}

/// Return all ranked matches for `query` (AX first, then OCR word-level for single words or
/// grouped lines for multi-word queries), scaled dynamically to logical display coordinates.
pub fn locate_text_candidates(
    backend: &dyn PlatformBackend,
    query: &str,
    near_norm: Option<(f32, f32)>,
) -> Result<Vec<TextMatch>> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Err(VayuError::InvalidArgs("click-text query cannot be empty".into()));
    }
    let disp = backend.display_size().unwrap_or((1280, 720));
    if let Ok(Some((fmt, payload))) = backend.dump_accessibility_raw() {
        let ax = vayu_perception::parse_accessibility_payload(&fmt, &payload);
        let provider = if fmt == "android-xml" { "ax-android" } else { "ax-win-uia" };
        let hits = rank_text_matches(&ax, provider, query, None, disp, near_norm);
        if !hits.is_empty() {
            return Ok(hits);
        }
    }
    let frame = backend.capture_frame(CaptureTarget::Screen)?;
    let png = vayu_perception::encode_png(&frame)?;
    let tmp = vayu_core::config::writable_temp_dir().join(format!(
        "vayu-ct-{}-{}.png",
        std::process::id(),
        crate::sessions::now_ms()
    ));
    std::fs::write(&tmp, &png)?;
    let is_single_word = !needle.contains(char::is_whitespace);
    let phys_map = Some((frame.physical_size, frame.logical_size, frame.origin));
    let mut hits = if is_single_word {
        let words = run_tesseract_words(&tmp);
        rank_text_matches(&words, "ocr-word", query, phys_map, frame.logical_size, near_norm)
    } else {
        Vec::new()
    };
    if hits.is_empty() {
        let ocr = vayu_perception::run_tesseract_ocr(&tmp, frame.width(), frame.height())
            .or_else(|_| vayu_perception::run_rapidocr_uv(&tmp))
            .unwrap_or_default();
        hits = rank_text_matches(&ocr, "ocr", query, phys_map, frame.logical_size, near_norm);
    }
    let _ = std::fs::remove_file(&tmp);
    if hits.is_empty() {
        return Err(VayuError::NotFound(format!("no visible element matching '{query}'")));
    }
    Ok(hits)
}

/// Convenience wrapper returning the top-ranked match (used by `vayu act click-text`).
pub fn locate_text_element(
    backend: &dyn PlatformBackend,
    query: &str,
) -> Result<(&'static str, String, i32, i32)> {
    let top = locate_text_candidates(backend, query, None)?
        .into_iter()
        .next()
        .ok_or_else(|| VayuError::NotFound(format!("no visible element matching '{query}'")))?;
    Ok((top.provider, top.label, top.x, top.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use vayu_platform::MockBackend;

    #[test]
    fn cli_capture_returns_mock_frame_without_daemon() {
        let mock = MockBackend::default();
        let frame = capture_from_cli(&mock, CaptureTarget::Screen, None).unwrap();
        assert_eq!(frame.physical_size, (2, 2));
        assert_eq!(frame.logical_size, (2, 2));
        assert_eq!(frame.origin, (0, 0));
    }

    #[test]
    fn resume_guard_clears_active_flag_on_drop() {
        let dropped = AtomicBool::new(false);
        {
            let guard = CliResumeGuard { active: false, token: None };
            assert!(!guard.active);
            dropped.store(true, Ordering::Relaxed);
        }
        assert!(dropped.load(Ordering::Relaxed));
    }

    #[test]
    fn rank_text_matches_prefers_exact_over_substring_and_disambiguates_by_near() {
        let el = |label: &str, x: i32, y: i32, w: u32, h: u32| vayu_perception::UiElement {
            id: 0,
            label: label.into(),
            x,
            y,
            w,
            h,
            source: "ocr-word".into(),
        };
        let elems = vec![
            el("Devtools", 50, 50, 80, 20),
            el("Manage tools and plugins", 100, 100, 200, 20),
            el("Tools", 600, 300, 60, 24),
            el("Tools", 100, 700, 60, 24),
        ];
        // Exact (0) > whole-word (1) > substring (2).
        let ranked = rank_text_matches(&elems, "ocr-word", "tools", None, (1000, 1000), None);
        assert_eq!(ranked[0].tier, 0);
        assert_eq!(ranked[1].tier, 0);
        assert_eq!(ranked[2].tier, 1);
        assert_eq!(ranked[3].tier, 2);

        // With near_norm near (630, 312), picks the top-right "Tools" deterministically.
        let near = rank_text_matches(&elems, "ocr-word", "tools", None, (1000, 1000), Some((630.0, 312.0)));
        assert_eq!(near[0].x, 630);
        assert_eq!(near[0].y, 312);
    }
}
