//! Android backend adapter (Termux Self-ADB `127.0.0.1:5555`, Shizuku/`rish`, root/`su`, or direct `sh`)
//! and bubble RPC method allowlist.

use crate::PlatformBackend;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;
use vayu_core::env::has_binary;
use vayu_core::{CaptureTarget, CapturedFrame, MouseButton, Result, VayuError, WindowInfo};

const FAST_AX_ADDR: &str = "127.0.0.1:7880";

fn connect_fast_ax() -> Option<TcpStream> {
    let addr: SocketAddr = FAST_AX_ADDR.parse().ok()?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_millis(120)).ok()?;
    let _ = stream.set_nodelay(true);
    Some(stream)
}

fn fast_ax_auth_header() -> String {
    let tok = vayu_core::config::Config::load().daemon.auth_token;
    let tok = tok.trim();
    if tok.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {tok}\r\n")
    }
}

/// RPC methods permitted from the Android floating bubble surface.
pub const BUBBLE_ALLOWLIST_METHODS: &[&str] = &[
    "state",
    "swarm",
    "swarm_worker_session",
    "listen",
    "stop",
    "hide",
    "show",
    "ping",
    "pair_exchange",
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
    "discover_artifacts",
    "install_discovered_artifact",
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
    "live_camera",
    "live_push_frame",
    "live_send_file",
    "get_live_config",
    "set_live_config",
    "set_api_key",
    "get_system_info",
    "check_readiness",
    "self_update",
    "agent_login",
    "list_dots",
    "get_dot",
    "create_dot",
    "update_dot",
    "delete_dot",
    "bind_dot_project",
    "unbind_dot_project",
    "dot_mem_ls",
    "dot_mem_add",
    "dot_mem_forget",
    "dot_mem_rebuild",
    "cancel_grace",
    "route_status",
    "set_route_config",
    "server_status",
    "resume_from_seq",
    "abort",
    "confirm_reply",
    "list_permission_rules",
    "delete_permission_rule",
    "list_agent_models",
    "export_config",
    "get_app_config",
    "list_files",
    "pair_code",
    "set_app_config",
    "set_autostart",
    "stage_attachment",
    "toggle_hud",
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

    /// Build JSON body for `POST /gesture` on bearer-authenticated loopback `127.0.0.1:7880`.
    pub fn build_gesture_payload(pts: &[(i32, i32, u64)]) -> String {
        let dur_ms: u64 = pts.iter().map(|p| p.2).sum::<u64>().clamp(40, 3500);
        let arr: Vec<String> = pts.iter().map(|(x, y, _)| format!("[{x},{y}]")).collect();
        format!("{{\"points\":[{}],\"duration_ms\":{dur_ms}}}", arr.join(","))
    }

    /// Build a single-shell `input motionevent DOWN/MOVE/UP` fallback command (Android 10+),
    /// downsampling to `max_pts` so shell execution stays responsive.
    pub fn build_motionevent_cmd(pts: &[(i32, i32, u64)], max_pts: usize) -> Option<String> {
        if pts.len() < 2 {
            return None;
        }
        let cap = max_pts.max(2);
        let picked: Vec<(i32, i32)> = if pts.len() <= cap {
            pts.iter().map(|&(x, y, _)| (x, y)).collect()
        } else {
            let last = pts.len() - 1;
            (0..cap)
                .map(|i| {
                    let idx = (i * last) / (cap - 1);
                    (pts[idx].0, pts[idx].1)
                })
                .collect()
        };
        let mut parts = Vec::with_capacity(picked.len() + 1);
        parts.push(format!("input motionevent DOWN {} {}", picked[0].0, picked[0].1));
        for &(x, y) in &picked[1..picked.len() - 1] {
            parts.push(format!("input motionevent MOVE {x} {y}"));
        }
        let last = picked[picked.len() - 1];
        parts.push(format!("input motionevent MOVE {} {}", last.0, last.1));
        parts.push(format!("input motionevent UP {} {}", last.0, last.1));
        Some(parts.join(" && "))
    }

    /// Send a smooth multi-point gesture via bearer-authenticated loopback `127.0.0.1:7880`.
    fn post_gesture_bridge(pts: &[(i32, i32, u64)]) -> Option<()> {
        let body = Self::build_gesture_payload(pts);
        let dur_ms: u64 = pts.iter().map(|p| p.2).sum::<u64>().clamp(40, 3500);
        let mut stream = connect_fast_ax()?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(dur_ms + 900)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(200)));
        let auth = fast_ax_auth_header();
        let req = format!(
            "POST /gesture HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(req.as_bytes()).ok()?;
        let mut raw = String::new();
        stream.read_to_string(&mut raw).ok()?;
        let resp_body = Self::parse_http_ok_body(&raw)?;
        resp_body.contains("\"ok\":true").then_some(())
    }

    /// Fetch XML hierarchy through bearer-authenticated loopback `127.0.0.1:7880`.
    fn fetch_fast_ax_bridge() -> Option<String> {
        let mut stream = connect_fast_ax()?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));
        let auth = fast_ax_auth_header();
        let req = format!(
            "GET /dump HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Connection: close\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).ok()?;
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
    pub fn run_android_cmd(shell_cmd: &str) -> Result<Vec<u8>> {
        let mut last_err = String::new();
        // 0. Fast path: direct ADB server TCP socket (no `adb` subprocess spawn).
        if let Some(res) = crate::adb_socket::exec_raw("127.0.0.1:5555", shell_cmd) {
            match res {
                Ok(out) => return Ok(out),
                Err(e) => {
                    let msg = e.to_string();
                    if !msg.contains("not found") && !msg.contains("no devices") {
                        last_err = format!("adb-sock: {msg}");
                    }
                }
            }
        }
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
            "dpad_center" | "dpad-center" | "select" | "ok" => "23",
            "play_pause" | "media_play_pause" | "play-pause" => "85",
            "media_play" | "media-play" | "play" => "126",
            "media_pause" | "media-pause" | "pause" => "127",
            "media_next" | "media-next" | "next" => "87",
            "media_prev" | "media-prev" | "prev" | "previous" => "88",
            "rewind" => "89",
            "fast_forward" | "fast-forward" => "90",
            "channel_up" | "channel-up" => "166",
            "channel_down" | "channel-down" => "167",
            "captions" => "175",
            "guide" => "172",
            "info" => "165",
            "sleep" => "223",
            "wakeup" => "224",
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

    pub fn is_unicode_text(text: &str) -> bool {
        !text.is_ascii()
    }

    /// Returns true when Android shell output indicates a Binder/clipboard failure.
    pub fn has_android_shell_error(output: &str) -> bool {
        let low = output.to_ascii_lowercase();
        low.contains("failure calling service")
            || low.contains("no shell command implementation")
            || low.contains("broken pipe")
            || low.contains("failed transaction")
            || low.contains("securityexception")
    }

    /// Splits an ASCII line into `input text` chunks of at most 12 chars (keeping `%s` intact).
    pub fn build_type_cmds(text: &str) -> Vec<String> {
        const MAX_CHUNK: usize = 12;
        let mut cmds = Vec::new();
        let lines: Vec<&str> = text.split('\n').collect();
        for (i, line) in lines.iter().enumerate() {
            let clean = line.trim_end_matches('\r');
            let chars: Vec<char> = clean.chars().collect();
            let mut pos = 0;
            while pos < chars.len() {
                let end = (pos + MAX_CHUNK).min(chars.len());
                let slice: String = chars[pos..end].iter().collect();
                let escaped = slice.replace(' ', "%s").replace('\'', "'\\''");
                cmds.push(format!("input text '{escaped}'"));
                pos = end;
            }
            if i + 1 < lines.len() {
                cmds.push("input keyevent 66".into());
            }
        }
        cmds
    }

    fn set_termux_clipboard(text: &str) -> Result<()> {
        let mut child = Command::new("termux-clipboard-set")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| {
                VayuError::Unsupported(format!(
                    "Unicode text requires termux-api (`termux-clipboard-set`): {e}. Alternatively use URL-encoded deep links or ADBKeyboard."
                ))
            })?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes())?;
        }
        let status = child.wait()?;
        if !status.success() {
            return Err(VayuError::Runtime("termux-clipboard-set failed".into()));
        }
        Ok(())
    }

    fn paste_via_clipboard(text: &str) -> Result<()> {
        // Prefer `cmd clipboard set-text` over ADB (fast, zero Termux:API hang); fall back to termux-clipboard-set.
        // Never call `termux-clipboard-get` here — it hangs in the background on Android 10+.
        let escaped = text.replace('\'', "'\\''");
        let cmd_ok = Self::run_android_cmd(&format!("cmd clipboard set-text '{escaped}'"))
            .ok()
            .is_some_and(|out| !Self::has_android_shell_error(&String::from_utf8_lossy(&out)));
        if !cmd_ok {
            Self::set_termux_clipboard(text)?;
        }
        Self::run_android_cmd("input keyevent 279")?;
        Ok(())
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

    fn stroke_points(&self, pts: &[(i32, i32, u64)]) -> Result<()> {
        if pts.len() < 2 {
            return Ok(());
        }
        // Prefer in-process AccessibilityService.dispatchGesture() (~1-3 ms vsync-aligned smooth path).
        if Self::post_gesture_bridge(pts).is_some() {
            return Ok(());
        }
        // Fallback: single shell invocation batching downsampled `input motionevent` (Android 10+).
        if let Some(cmd) = Self::build_motionevent_cmd(pts, 24) {
            if Self::run_android_cmd(&cmd).is_ok() {
                return Ok(());
            }
        }
        let (x1, y1, _) = pts[0];
        let (x2, y2, _) = pts[pts.len() - 1];
        self.drag(x1, y1, x2, y2)
    }

    fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
        Self::run_android_cmd(&Self::build_scroll_cmd(x, y, dx, dy))?;
        Ok(())
    }

    fn type_text(&self, text: &str) -> Result<()> {
        if text.contains('\t') {
            return Err(VayuError::InvalidArgs(
                "horizontal tab (\\t) is unsupported by Android input text; use press_key(\"tab\") instead".into(),
            ));
        }
        if Self::is_unicode_text(text) {
            return Self::paste_via_clipboard(text);
        }
        // Prefer clipboard paste for 16+ char single-line ASCII, falling back to paced 12-char chunks.
        if !text.contains('\n') && text.len() >= 16 && Self::paste_via_clipboard(text).is_ok() {
            return Ok(());
        }
        for (idx, cmd) in Self::build_type_cmds(text).into_iter().enumerate() {
            if idx > 0 {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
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
#[path = "android_tests.rs"]
mod tests;
