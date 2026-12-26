//! Android backend adapter (Shizuku/`rish`, root/`su`, or direct `screencap`/`input` when permitted)
//! and bubble RPC method allowlist.

use crate::PlatformBackend;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use vayu_core::{CaptureTarget, FrameRgba, MouseButton, Result, VayuError, WindowInfo};

const CAPTURE_BRIDGE_ADDR: &str = "127.0.0.1:7879";

/// RPC methods permitted from the Android floating bubble surface.
pub const BUBBLE_ALLOWLIST_METHODS: &[&str] = &[
    "state", "swarm", "listen", "stop", "hide", "show", "ping",
];

/// Return true if `method` is allowed over the Android bubble channel.
pub fn is_bubble_method_allowed(method: &str) -> bool {
    BUBBLE_ALLOWLIST_METHODS.contains(&method)
}

/// Android backend that automatically uses direct shell, Shizuku (`rish`), or root (`su`)
/// when available, and returns actionable `Unsupported` errors inside unprivileged Termux.
#[derive(Debug, Default)]
pub struct AndroidBackend;

impl AndroidBackend {
    pub fn new() -> Self {
        Self
    }

    fn has_tool(name: &str) -> bool {
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                if dir.join(name).is_file() {
                    return true;
                }
            }
        }
        false
    }

    fn find_rish() -> Option<PathBuf> {
        let mut cands = Vec::new();
        if let Some(paths) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&paths) {
                cands.push(dir.join("rish"));
            }
        }
        if let Some(prefix) = std::env::var_os("PREFIX") {
            cands.push(PathBuf::from(prefix).join("bin/rish"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(home);
            cands.push(h.join("rish"));
            cands.push(h.join(".local/bin/rish"));
            cands.push(h.join("bin/rish"));
        }
        cands.into_iter().find(|p| p.is_file())
    }

    /// Fetch `/screen.png` or `/size` from Vayu app's MediaProjection loopback bridge (IPv4 or IPv6 `:7879`).
    fn fetch_capture_bridge(path: &str) -> Option<Vec<u8>> {
        for host in [CAPTURE_BRIDGE_ADDR, "[::1]:7879"] {
            let Ok(addr) = host.parse::<SocketAddr>() else { continue };
            let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) else {
                continue;
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
            let req = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
            if stream.write_all(req.as_bytes()).is_err() {
                continue;
            }
            let mut resp = Vec::new();
            if stream.read_to_end(&mut resp).is_err() {
                continue;
            }
            let Some(split) = resp.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&resp[..split]);
            if head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200") {
                return Some(resp[split + 4..].to_vec());
            }
        }
        None
    }

    /// Run a privileged Android shell command via Shizuku (`rish`), root (`su -c`), or direct `sh -c`.
    fn run_android_cmd(shell_cmd: &str) -> Result<Vec<u8>> {
        let mut last_err = String::new();
        // 1. Prefer Shizuku rish (works with wireless debugging / no root).
        if let Some(rish) = Self::find_rish() {
            match Command::new(&rish)
                .env("RISH_APPLICATION_ID", "com.termux")
                .args(["-c", shell_cmd])
                .output()
            {
                Ok(out) if out.status.success() && !out.stdout.is_empty() => return Ok(out.stdout),
                Ok(out) if out.status.success() => return Ok(Vec::new()),
                Ok(out) => {
                    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    last_err = format!("rish: {}", if msg.is_empty() { out.status.to_string() } else { msg });
                }
                Err(e) => last_err = format!("rish: {e}"),
            }
        }
        // 2. Try root `su -c` (skipping Termux stub output cleanly).
        if Self::has_tool("su") {
            match Command::new("su").args(["-c", shell_cmd]).output() {
                Ok(out) if out.status.success() && !out.stdout.is_empty() => return Ok(out.stdout),
                Ok(out) if out.status.success() => return Ok(Vec::new()),
                Ok(out) => {
                    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if !msg.is_empty() && !msg.contains("does not supply tools for rooting") {
                        last_err = format!("su: {msg}");
                    }
                }
                Err(e) => last_err = format!("su: {e}"),
            }
        }
        // 3. Direct shell (works inside `adb shell`).
        if Self::has_tool("sh") {
            match Command::new("sh").args(["-c", shell_cmd]).output() {
                Ok(out) if out.status.success() && !out.stdout.is_empty() => return Ok(out.stdout),
                Ok(out) if out.status.success() => return Ok(Vec::new()),
                Ok(out) => {
                    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if !msg.is_empty() && last_err.is_empty() {
                        last_err = format!("sh: {msg}");
                    }
                }
                Err(e) => {
                    if last_err.is_empty() {
                        last_err = format!("sh: {e}");
                    }
                }
            }
        }
        let detail = if last_err.is_empty() {
            "no MediaProjection bridge (:7879), rish, or root available".into()
        } else {
            last_err
        };
        Err(VayuError::Unsupported(format!(
            "android `{shell_cmd}` blocked ({detail}); tap 'Allow Screen' in Vayu app (MediaProjection, no root), export Shizuku `rish` to $PREFIX/bin/, or connect desktop `vayu daemon`"
        )))
    }

    fn unsupported<T>(op: &str) -> Result<T> {
        Err(VayuError::Unsupported(format!(
            "android backend does not yet support `{op}` (use Shizuku/adb shell or desktop `vayu`)"
        )))
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn decode_png(bytes: &[u8]) -> Result<FrameRgba> {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder
            .read_info()
            .map_err(|e| VayuError::Runtime(format!("invalid PNG from screencap: {e}")))?;
        let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
        let info = reader
            .next_frame(&mut buf)
            .map_err(|e| VayuError::Runtime(format!("PNG frame decode failed: {e}")))?;
        let data = &buf[..info.buffer_size()];
        let pixels = match info.color_type {
            png::ColorType::Rgba => data.to_vec(),
            png::ColorType::Rgb => data
                .chunks_exact(3)
                .flat_map(|c| [c[0], c[1], c[2], 255])
                .collect(),
            png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::GrayscaleAlpha => data
                .chunks_exact(2)
                .flat_map(|c| [c[0], c[0], c[0], c[1]])
                .collect(),
            other => {
                return Err(VayuError::Runtime(format!(
                    "unsupported screencap PNG color type: {other:?}"
                )));
            }
        };
        Ok(FrameRgba {
            width: info.width,
            height: info.height,
            pixels,
        })
    }

    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    fn decode_png(_bytes: &[u8]) -> Result<FrameRgba> {
        Self::unsupported("decode_png")
    }

    pub fn parse_wm_size(text: &str) -> Option<(u32, u32)> {
        let line = text
            .lines()
            .find(|l| l.contains("Override size:"))
            .or_else(|| text.lines().find(|l| l.contains("Physical size:")))?;
        let dims = line.split(':').nth(1)?.trim();
        let (w, h) = dims.split_once('x')?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    }

    fn crop_frame(frame: FrameRgba, x: i32, y: i32, w: u32, h: u32) -> FrameRgba {
        let x0 = x.max(0) as u32;
        let y0 = y.max(0) as u32;
        let cw = w.min(frame.width.saturating_sub(x0));
        let ch = h.min(frame.height.saturating_sub(y0));
        if cw == 0 || ch == 0 {
            return frame;
        }
        let mut pixels = Vec::with_capacity((cw * ch * 4) as usize);
        for row in y0..(y0 + ch) {
            let start = ((row * frame.width + x0) * 4) as usize;
            let end = start + (cw * 4) as usize;
            pixels.extend_from_slice(&frame.pixels[start..end]);
        }
        FrameRgba { width: cw, height: ch, pixels }
    }
}

impl PlatformBackend for AndroidBackend {
    fn name(&self) -> &'static str {
        "android"
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        Self::unsupported("list_windows")
    }

    fn active_workspace(&self) -> Result<Option<String>> {
        Self::unsupported("active_workspace")
    }

    fn focus_window(&self, _id: &str) -> Result<()> {
        Self::unsupported("focus_window")
    }

    fn close_window(&self, _id: &str) -> Result<()> {
        Self::unsupported("close_window")
    }

    fn move_window_to_workspace(&self, _id: &str, _ws: &str) -> Result<()> {
        Self::unsupported("move_window_to_workspace")
    }

    fn switch_workspace(&self, _target: &str) -> Result<()> {
        Self::unsupported("switch_workspace")
    }

    fn capture_frame(&self, target: CaptureTarget) -> Result<FrameRgba> {
        let png_bytes = if let Some(bytes) = Self::fetch_capture_bridge("/screen.png") {
            bytes
        } else {
            Self::run_android_cmd("screencap -p")?
        };
        if !png_bytes.starts_with(b"\x89PNG") {
            return Err(VayuError::Unsupported(
                "screen capture returned non-PNG output (tap 'Allow Screen' in Vayu app for MediaProjection, export Shizuku `rish` to $PREFIX/bin/, or connect desktop `vayu`)"
                    .into(),
            ));
        }
        let frame = Self::decode_png(&png_bytes)?;
        match target {
            CaptureTarget::Region { x, y, w, h } => Ok(Self::crop_frame(frame, x, y, w, h)),
            _ => Ok(frame),
        }
    }

    fn click(&self, x: i32, y: i32, _button: MouseButton, clicks: u8) -> Result<()> {
        for _ in 0..clicks.max(1) {
            Self::run_android_cmd(&format!("input tap {x} {y}"))?;
        }
        Ok(())
    }

    fn drag(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> Result<()> {
        Self::run_android_cmd(&format!("input swipe {x1} {y1} {x2} {y2} 300"))?;
        Ok(())
    }

    fn scroll(&self, x: i32, y: i32, _dx: i32, dy: i32) -> Result<()> {
        let y2 = (y + dy * 40).max(0);
        Self::run_android_cmd(&format!("input swipe {x} {y} {x} {y2} 200"))?;
        Ok(())
    }

    fn type_text(&self, text: &str) -> Result<()> {
        let escaped = text.replace(' ', "%s").replace('\'', "'\\''");
        Self::run_android_cmd(&format!("input text '{escaped}'"))?;
        Ok(())
    }

    fn press_key(&self, key: &str) -> Result<()> {
        let lower = key.to_ascii_lowercase();
        let code = match lower.as_str() {
            "enter" | "return" => "66",
            "esc" | "escape" => "111",
            "back" => "4",
            "home" => "3",
            "tab" => "61",
            "backspace" => "67",
            other => other,
        };
        Self::run_android_cmd(&format!("input keyevent {code}"))?;
        Ok(())
    }

    fn key_combo(&self, _mods: &[&str], key: &str) -> Result<()> {
        self.press_key(key)
    }

    fn display_size(&self) -> Result<(u32, u32)> {
        if let Some(out) = Self::fetch_capture_bridge("/size")
            && let Some(sz) = Self::parse_wm_size(&String::from_utf8_lossy(&out))
        {
            return Ok(sz);
        }
        let out = Self::run_android_cmd("wm size")?;
        let text = String::from_utf8_lossy(&out);
        Self::parse_wm_size(&text)
            .ok_or_else(|| VayuError::Unsupported("could not parse Android `wm size` output".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bubble_allowlist_accepts_only_expected_methods() {
        for m in ["state", "swarm", "listen", "stop", "hide", "show", "ping"] {
            assert!(is_bubble_method_allowed(m), "expected `{m}` allowed");
        }
        for m in ["", "exec", "click", "type_text", "State", " listen", "shutdown"] {
            assert!(!is_bubble_method_allowed(m), "expected `{m}` denied");
        }
    }

    #[test]
    fn parses_android_wm_size() {
        let sample = "Physical size: 1220x2712\nOverride size: 1080x2400\n";
        assert_eq!(AndroidBackend::parse_wm_size(sample), Some((1080, 2400)));
        assert_eq!(AndroidBackend::parse_wm_size("Physical size: 1220x2712\n"), Some((1220, 2712)));
        assert_eq!(AndroidBackend::parse_wm_size("garbage"), None);
    }

    #[test]
    fn android_backend_reports_unsupported_for_window_ops() {
        let backend = AndroidBackend::new();
        assert_eq!(backend.name(), "android");
        assert!(matches!(backend.list_windows(), Err(VayuError::Unsupported(_))));
    }
}
