//! Android backend adapter (Termux Self-ADB `127.0.0.1:5555`, Shizuku/`rish`, root/`su`, or direct `sh`)
//! and bubble RPC method allowlist.

use crate::PlatformBackend;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use vayu_core::env::has_binary;
use vayu_core::{CaptureTarget, CapturedFrame, MouseButton, Result, VayuError, WindowInfo};

const FAST_AX_ADDR: &str = "127.0.0.1:7880";

/// RPC methods permitted from the Android floating bubble surface.
pub const BUBBLE_ALLOWLIST_METHODS: &[&str] = &[
    "state",
    "swarm",
    "listen",
    "stop",
    "hide",
    "show",
    "ping",
    "reset_session",
    "get_history",
    "list_sessions",
    "switch_session",
    "delete_session",
    "rename_session",
    "pin_session",
    "update_session_memory",
    "search_sessions",
    "export_session",
    "get_catalog",
    "install_catalog_item",
    "list_projects",
    "get_project",
    "create_project",
    "update_project",
    "delete_project",
    "list_skills",
    "toggle_skill",
    "install_skill",
    "delete_skill",
    "get_agent_config",
    "set_agent_config",
    "get_swarm_config",
    "set_swarm_config",
    "list_artifacts",
    "get_artifact",
    "install_artifact",
    "delete_artifact",
    "preview_artifact_job",
    "run_artifact_job",
    "install_artifact_dep",
    "save_artifact_preset",
    "delete_artifact_preset",
    "artifact_storage",
    "clean_artifact_storage",
    "list_jobs",
    "get_job",
    "cancel_job",
    "live_status",
    "live_start",
    "live_stop",
    "get_live_config",
    "set_live_config",
    "set_api_key",
    "get_system_info",
    "check_readiness",
    "search_sessions",
    "update_project",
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
        has_binary(name)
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

    /// Extract HTTP response body when status line indicates `200 OK`.
    pub fn parse_http_ok_body(resp: &str) -> Option<String> {
        let (head, body) = resp.split_once("\r\n\r\n")?;
        if head.lines().next()?.contains("200") {
            Some(body.to_string())
        } else {
            None
        }
    }

    /// Fetch sub-30 ms XML hierarchy from the in-process Vayu AccessibilityService (`127.0.0.1:7880/dump`).
    fn fetch_fast_ax_bridge() -> Option<String> {
        let addr: SocketAddr = FAST_AX_ADDR.parse().ok()?;
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(120)).ok()?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));
        stream
            .write_all(b"GET /dump HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .ok()?;
        let mut raw = String::new();
        stream.read_to_string(&mut raw).ok()?;
        let body = Self::parse_http_ok_body(&raw)?;
        if body.contains("<hierarchy") && body.contains("<node ") {
            Some(body)
        } else {
            None
        }
    }

    /// Return true when Termux self-ADB is connected on `127.0.0.1:5555`.
    fn self_adb_connected() -> bool {
        Self::has_tool("adb")
            && Command::new("adb")
                .args(["-s", "127.0.0.1:5555", "get-state"])
                .output()
                .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "device")
    }

    /// Run a privileged Android shell command via Termux self-ADB (`127.0.0.1:5555`),
    /// Shizuku (`rish`), root (`su -c`), or direct `sh -c`.
    fn run_android_cmd(shell_cmd: &str) -> Result<Vec<u8>> {
        let mut last_err = String::new();
        // 1. Prefer Termux self-ADB pinned on 127.0.0.1:5555 (zero extra app; survives Wi-Fi drops).
        if Self::has_tool("adb") {
            match Command::new("adb")
                .args(["-s", "127.0.0.1:5555", "exec-out", shell_cmd])
                .output()
            {
                Ok(out) if out.status.success() && !out.stdout.is_empty() => return Ok(out.stdout),
                Ok(out) if out.status.success() => return Ok(Vec::new()),
                Ok(out) => {
                    let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if !msg.is_empty() && !msg.contains("not found") && !msg.contains("no devices") {
                        last_err = format!("adb: {msg}");
                    }
                }
                Err(e) => last_err = format!("adb: {e}"),
            }
        }
        // 2. Fallback to Shizuku rish (wireless debugging / no root).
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
            "no self-ADB (:5555), rish, or root available".into()
        } else {
            last_err
        };
        Err(VayuError::Unsupported(format!(
            "android `{shell_cmd}` blocked ({detail}); pair Self-ADB in Vayu Device tab (adb tcpip 5555) or export Shizuku `rish`"
        )))
    }

    fn unsupported<T>(op: &str) -> Result<T> {
        Err(VayuError::Unsupported(format!(
            "android backend does not yet support `{op}` (use Shizuku/adb shell or desktop `vayu`)"
        )))
    }

    /// Parse raw Android `screencap` output validating `PIXEL_FORMAT_RGBA_8888 (1)` and
    /// header length `12` (pre-Android-11) or `16` (Android 11+ / HyperOS / colorspace).
    pub fn parse_raw_screencap(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
        if bytes.len() < 16 {
            return Err(VayuError::Runtime("raw screencap output too short".into()));
        }
        let w = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        let h = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let fmt = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        if fmt != 1 || w == 0 || h == 0 {
            return Err(VayuError::Runtime(format!(
                "unsupported raw screencap header w={w} h={h} fmt={fmt}"
            )));
        }
        let pixel_len = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| VayuError::Runtime("raw screencap dimensions overflow".into()))?;
        let header_len = bytes
            .len()
            .checked_sub(pixel_len)
            .ok_or_else(|| VayuError::Runtime("truncated raw screencap payload".into()))?;
        if header_len != 12 && header_len != 16 {
            return Err(VayuError::Runtime(format!(
                "unexpected raw screencap header length {header_len} (expected 12 or 16)"
            )));
        }
        Ok((w, h, bytes[header_len..].to_vec()))
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn decode_png(bytes: &[u8]) -> Result<CapturedFrame> {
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
        Ok(CapturedFrame::rgba_identity(info.width, info.height, pixels))
    }

    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    fn decode_png(_bytes: &[u8]) -> Result<CapturedFrame> {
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

    /// Map common key names (desktop or Android) to Android `KEYCODE_*` numeric strings.
    pub fn android_keycode(key: &str) -> Option<String> {
        let lower = key.trim().to_ascii_lowercase();
        let code = match lower.as_str() {
            "enter" | "return" => "66",
            "esc" | "escape" => "111",
            "back" => "4",
            "home" => "3",
            "recents" | "overview" | "app_switch" => "187",
            "menu" => "82",
            "search" => "84",
            "tab" => "61",
            "space" => "62",
            "backspace" => "67",
            "del" | "delete" => "112",
            "up" => "19",
            "down" => "20",
            "left" => "21",
            "right" => "22",
            "page_up" | "pageup" => "92",
            "page_down" | "pagedown" => "93",
            "move_home" => "122",
            "move_end" | "end" => "123",
            "power" => "26",
            "vol_up" | "volume_up" => "24",
            "vol_down" | "volume_down" => "25",
            "mute" => "164",
            "play_pause" | "media_play_pause" => "85",
            "copy" => "278",
            "paste" => "279",
            "cut" => "277",
            "ctrl" | "control" => "113",
            "alt" => "57",
            "shift" => "59",
            "meta" | "super" | "win" => "117",
            _ if lower.len() == 1 => {
                let b = lower.as_bytes()[0];
                if b.is_ascii_lowercase() {
                    return Some((29 + (b - b'a') as u32).to_string());
                }
                if b.is_ascii_digit() {
                    return Some((7 + (b - b'0') as u32).to_string());
                }
                return None;
            }
            _ if lower.starts_with('f') => {
                let n: u32 = lower[1..].parse().ok()?;
                if (1..=12).contains(&n) {
                    return Some((130 + n).to_string());
                }
                return None;
            }
            _ if !lower.is_empty() && lower.bytes().all(|b| b.is_ascii_digit()) => {
                return Some(lower);
            }
            _ => return None,
        };
        Some(code.to_string())
    }

    pub fn build_click_cmd(x: i32, y: i32, button: MouseButton) -> String {
        match button {
            // Long-press mimics right-click context menus on Android.
            MouseButton::Right => format!("input swipe {x} {y} {x} {y} 600"),
            MouseButton::Left | MouseButton::Middle => format!("input tap {x} {y}"),
        }
    }

    pub fn build_scroll_cmd(x: i32, y: i32, dx: i32, dy: i32) -> String {
        let x2 = (x + dx * 40).max(0);
        let y2 = (y + dy * 40).max(0);
        format!("input swipe {x} {y} {x2} {y2} 200")
    }

    pub fn build_key_combo_cmd(mods: &[&str], key: &str) -> Result<String> {
        let key_l = key.trim().to_ascii_lowercase();
        let single_ctrl = mods.len() == 1
            && matches!(mods[0].trim().to_ascii_lowercase().as_str(), "ctrl" | "control");
        if single_ctrl {
            match key_l.as_str() {
                "c" => return Ok("input keyevent 278".into()),
                "v" => return Ok("input keyevent 279".into()),
                "x" => return Ok("input keyevent 277".into()),
                _ => {}
            }
        }
        let mut codes = Vec::with_capacity(mods.len() + 1);
        for m in mods {
            let code = Self::android_keycode(m)
                .ok_or_else(|| VayuError::InvalidArgs(format!("unknown android modifier `{m}`")))?;
            codes.push(code);
        }
        let key_code = Self::android_keycode(&key_l)
            .ok_or_else(|| VayuError::InvalidArgs(format!("unknown android key `{key}`")))?;
        codes.push(key_code);
        Ok(format!("input keycombination {}", codes.join(" ")))
    }

    pub fn build_type_cmds(text: &str) -> Vec<String> {
        let mut cmds = Vec::new();
        let lines: Vec<&str> = text.split('\n').collect();
        for (i, line) in lines.iter().enumerate() {
            let clean = line.trim_end_matches('\r');
            if !clean.is_empty() {
                let escaped = clean.replace(' ', "%s").replace('\'', "'\\''");
                cmds.push(format!("input text '{escaped}'"));
            }
            if i + 1 < lines.len() {
                cmds.push("input keyevent 66".into());
            }
        }
        cmds
    }

}

impl PlatformBackend for AndroidBackend {
    fn name(&self) -> &'static str {
        "android"
    }

    fn capture_method(&self) -> &'static str {
        if self.capture_transport().is_some() {
            "screencap-raw"
        } else {
            "unavailable"
        }
    }

    fn capture_transport(&self) -> Option<&'static str> {
        if Self::self_adb_connected() {
            Some("self-adb")
        } else if Self::find_rish().is_some() {
            Some("shizuku-rish")
        } else if Self::has_tool("su") {
            Some("root-su")
        } else if Self::has_tool("sh") {
            Some("direct-sh")
        } else {
            None
        }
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

    fn capture_frame(&self, target: CaptureTarget) -> Result<CapturedFrame> {
        if let CaptureTarget::Window(id) = &target {
            return Err(VayuError::Unsupported(format!(
                "Android window capture by id '{id}' is unsupported; use screen or --cell/region"
            )));
        }
        let frame = if let Ok(raw) = Self::run_android_cmd("screencap")
            && let Ok((w, h, pixels)) = Self::parse_raw_screencap(&raw)
        {
            CapturedFrame::rgba_identity(w, h, pixels)
        } else {
            let png_bytes = Self::run_android_cmd("screencap -p")?;
            if !png_bytes.starts_with(b"\x89PNG") {
                return Err(VayuError::Unsupported(
                    "screen capture returned non-PNG output (pair Self-ADB in Vayu Device tab or export Shizuku `rish`)"
                        .into(),
                ));
            }
            Self::decode_png(&png_bytes)?
        };
        match target {
            CaptureTarget::Region { x, y, w, h } => frame.crop_region(x, y, w, h),
            _ => Ok(frame),
        }
    }

    fn click(&self, x: i32, y: i32, button: MouseButton, clicks: u8) -> Result<()> {
        let cmd = Self::build_click_cmd(x, y, button);
        for _ in 0..clicks.max(1) {
            Self::run_android_cmd(&cmd)?;
        }
        Ok(())
    }

    fn drag(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> Result<()> {
        Self::run_android_cmd(&format!("input swipe {x1} {y1} {x2} {y2} 300"))?;
        Ok(())
    }

    fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
        Self::run_android_cmd(&Self::build_scroll_cmd(x, y, dx, dy))?;
        Ok(())
    }

    fn type_text(&self, text: &str) -> Result<()> {
        for cmd in Self::build_type_cmds(text) {
            Self::run_android_cmd(&cmd)?;
        }
        Ok(())
    }

    fn press_key(&self, key: &str) -> Result<()> {
        let code = Self::android_keycode(key)
            .ok_or_else(|| VayuError::InvalidArgs(format!("unknown android key `{key}`")))?;
        Self::run_android_cmd(&format!("input keyevent {code}"))?;
        Ok(())
    }

    fn key_combo(&self, mods: &[&str], key: &str) -> Result<()> {
        let cmd = Self::build_key_combo_cmd(mods, key)?;
        Self::run_android_cmd(&cmd)?;
        Ok(())
    }

    fn display_size(&self) -> Result<(u32, u32)> {
        let out = Self::run_android_cmd("wm size")?;
        let text = String::from_utf8_lossy(&out);
        Self::parse_wm_size(&text)
            .ok_or_else(|| VayuError::Unsupported("could not parse Android `wm size` output".into()))
    }

    fn dump_accessibility_raw(&self) -> Result<Option<(String, String)>> {
        // In-process VayuAccessibilityService loopback bridge (~19-46 ms).
        // `uiautomator dump` was removed (2.5 s+ and empty on HyperOS/Android 17).
        Ok(Self::fetch_fast_ax_bridge().map(|xml| ("android-xml".into(), xml)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_android_raw_screencap_12_and_16_byte_headers() {
        let px = [10u8, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255];
        let mut h12 = Vec::new();
        h12.extend_from_slice(&2u32.to_le_bytes());
        h12.extend_from_slice(&2u32.to_le_bytes());
        h12.extend_from_slice(&1u32.to_le_bytes());
        h12.extend_from_slice(&px);
        let (w, h, out12) = AndroidBackend::parse_raw_screencap(&h12).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(out12, px);

        let mut h16 = Vec::new();
        h16.extend_from_slice(&2u32.to_le_bytes());
        h16.extend_from_slice(&2u32.to_le_bytes());
        h16.extend_from_slice(&1u32.to_le_bytes());
        h16.extend_from_slice(&0u32.to_le_bytes()); // colorspace
        h16.extend_from_slice(&px);
        let (_, _, out16) = AndroidBackend::parse_raw_screencap(&h16).unwrap();
        assert_eq!(out16, px);

        // Wrong format rejected.
        let mut bad_fmt = h16.clone();
        bad_fmt[8] = 2;
        assert!(AndroidBackend::parse_raw_screencap(&bad_fmt).is_err());
        // Truncated payload rejected.
        assert!(AndroidBackend::parse_raw_screencap(&h16[..h16.len() - 1]).is_err());
        assert!(AndroidBackend::parse_raw_screencap(&h12[..h12.len() - 4]).is_err());
        // Unexpected header length (e.g. 20 bytes) rejected.
        let mut h20 = vec![0u8; 4];
        h20.extend_from_slice(&h16);
        assert!(AndroidBackend::parse_raw_screencap(&h20).is_err());
    }

    #[test]
    fn bubble_allowlist_accepts_only_expected_methods() {
        for m in [
            "state",
            "swarm",
            "listen",
            "stop",
            "hide",
            "show",
            "ping",
            "reset_session",
            "get_history",
            "list_sessions",
            "switch_session",
            "delete_session",
            "list_projects",
            "get_project",
            "create_project",
            "update_project",
            "delete_project",
            "list_skills",
            "toggle_skill",
            "install_skill",
            "delete_skill",
            "get_agent_config",
            "set_agent_config",
            "get_swarm_config",
            "set_swarm_config",
            "list_artifacts",
            "get_artifact",
            "install_artifact",
            "delete_artifact",
            "preview_artifact_job",
            "run_artifact_job",
            "install_artifact_dep",
            "save_artifact_preset",
            "delete_artifact_preset",
            "artifact_storage",
            "clean_artifact_storage",
            "list_jobs",
            "get_job",
            "cancel_job",
            "live_status",
            "live_start",
            "live_stop",
            "get_live_config",
            "set_live_config",
            "set_api_key",
        ] {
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

    #[test]
    fn maps_android_keycodes_and_combos() {
        assert_eq!(AndroidBackend::android_keycode("enter").as_deref(), Some("66"));
        assert_eq!(AndroidBackend::android_keycode("recents").as_deref(), Some("187"));
        assert_eq!(AndroidBackend::android_keycode("a").as_deref(), Some("29"));
        assert_eq!(AndroidBackend::android_keycode("z").as_deref(), Some("54"));
        assert_eq!(AndroidBackend::android_keycode("0").as_deref(), Some("7"));
        assert_eq!(AndroidBackend::android_keycode("f5").as_deref(), Some("135"));
        assert_eq!(AndroidBackend::android_keycode("279").as_deref(), Some("279"));
        assert_eq!(AndroidBackend::android_keycode("unknownkey"), None);

        assert_eq!(AndroidBackend::build_key_combo_cmd(&["ctrl"], "v").unwrap(), "input keyevent 279");
        assert_eq!(AndroidBackend::build_key_combo_cmd(&["ctrl"], "c").unwrap(), "input keyevent 278");
        assert_eq!(AndroidBackend::build_key_combo_cmd(&["ctrl"], "x").unwrap(), "input keyevent 277");
        assert_eq!(AndroidBackend::build_key_combo_cmd(&["ctrl"], "l").unwrap(), "input keycombination 113 40");
        assert_eq!(AndroidBackend::build_key_combo_cmd(&["alt"], "tab").unwrap(), "input keycombination 57 61");
    }

    #[test]
    fn builds_click_scroll_and_multiline_type_cmds() {
        assert_eq!(AndroidBackend::build_click_cmd(100, 200, MouseButton::Left), "input tap 100 200");
        assert_eq!(AndroidBackend::build_click_cmd(100, 200, MouseButton::Right), "input swipe 100 200 100 200 600");
        assert_eq!(AndroidBackend::build_scroll_cmd(500, 900, 3, -5), "input swipe 500 900 620 700 200");
        assert_eq!(
            AndroidBackend::build_type_cmds("hi there\nworld"),
            vec!["input text 'hi%sthere'", "input keyevent 66", "input text 'world'"]
        );
    }

    #[test]
    fn parses_fast_ax_http_ok_body() {
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n<hierarchy";
        assert_eq!(AndroidBackend::parse_http_ok_body(ok).as_deref(), Some("<hierarchy"));
        let err = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nnot found";
        assert_eq!(AndroidBackend::parse_http_ok_body(err), None);
    }
}
