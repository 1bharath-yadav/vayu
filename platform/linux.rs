//! Linux backend: Hyprland IPC fast-path with wmctrl/xdotool/grim/scrot/wtype/ydotool fallbacks.

use crate::{PlatformBackend, hyprland};
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use vayu_core::{CaptureTarget, CapturedFrame, MouseButton, PixelFormat, Result, VayuError, WindowInfo};

#[derive(Debug, Default)]
pub struct LinuxBackend;

impl LinuxBackend {
    pub fn new() -> Self {
        Self
    }

    fn run(program: &str, args: &[String], extra_env: &[(&str, PathBuf)]) -> Result<Vec<u8>> {
        let mut cmd = Command::new(program);
        cmd.args(args);
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        let out = cmd.output().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => VayuError::Unsupported(format!("tool `{program}` not installed")),
            _ => VayuError::Io(e),
        })?;
        if !out.status.success() {
            return Err(VayuError::Runtime(format!("`{program}` {}: {}", out.status, String::from_utf8_lossy(&out.stderr).trim())));
        }
        Ok(out.stdout)
    }

    fn ydotool_env() -> Vec<(&'static str, PathBuf)> {
        if std::env::var_os("YDOTOOL_SOCKET").is_some() { return Vec::new(); }
        std::env::var_os("XDG_RUNTIME_DIR")
            .map(|xdg| PathBuf::from(xdg).join(".ydotool_socket"))
            .filter(|sock| sock.exists())
            .map(|sock| vec![("YDOTOOL_SOCKET", sock)])
            .unwrap_or_default()
    }

    fn has_tool(name: &str) -> bool {
        std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
    }

    fn window_region(&self, id: &str) -> Result<(i32, i32, u32, u32)> {
        self.list_windows()?
            .into_iter()
            .find(|w| w.id == id)
            .map(|w| (w.x, w.y, w.w, w.h))
            .ok_or_else(|| VayuError::NotFound(format!("window {id}")))
    }

    fn ydotool(args: Vec<String>) -> Result<()> {
        Self::run("ydotool", &args, &Self::ydotool_env())?;
        Ok(())
    }

    /// Move pointer in exact logical pixels via Hyprland IPC (avoids ydotool libinput 2x accel drift).
    fn move_cursor(x: i32, y: i32) -> Result<()> {
        if hyprland::is_available() {
            return hyprland::move_cursor(x, y);
        }
        Self::ydotool(build_ydotool_move_args(x, y))
    }
}

fn s(v: impl ToString) -> String {
    v.to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrimFormat {
    Ppm,
    Png,
}

/// Build `grim` CLI arguments outputting raw PPM (`-t ppm`) or uncompressed PNG (`-l 0`) to stdout.
/// Passes `-o <focused_output>` on full-screen captures so multi-monitor coordinates match `display_size()`.
pub fn build_grim_args(
    output: Option<&str>,
    region: Option<(i32, i32, u32, u32)>,
    format: GrimFormat,
) -> Vec<String> {
    let mut args = match format {
        GrimFormat::Ppm => vec!["-t".into(), "ppm".into()],
        GrimFormat::Png => vec!["-l".into(), "0".into()],
    };
    if let Some((x, y, w, h)) = region {
        args.extend(["-g".into(), format!("{x},{y} {w}x{h}")]);
    } else if let Some(name) = output.filter(|s| !s.trim().is_empty()) {
        args.extend(["-o".into(), name.to_string()]);
    }
    args.push("-".into());
    args
}

/// Pure-Rust binary PPM (`P6`, `maxval == 255`) parser yielding zero-copy `PixelFormat::Rgb8`.
pub fn parse_ppm_p6(
    bytes: &[u8],
    logical_size: (u32, u32),
    origin: (i32, i32),
    scale_factor: f32,
) -> Result<CapturedFrame> {
    let mut i = 0usize;
    let next_token = |pos: &mut usize| -> Result<&[u8]> {
        while *pos < bytes.len() {
            let b = bytes[*pos];
            if b.is_ascii_whitespace() {
                *pos += 1;
            } else if b == b'#' {
                while *pos < bytes.len() && bytes[*pos] != b'\n' {
                    *pos += 1;
                }
            } else {
                break;
            }
        }
        let start = *pos;
        while *pos < bytes.len() && !bytes[*pos].is_ascii_whitespace() && bytes[*pos] != b'#' {
            *pos += 1;
        }
        if *pos == start {
            return Err(VayuError::Runtime("truncated PPM header".into()));
        }
        Ok(&bytes[start..*pos])
    };
    let magic = next_token(&mut i)?;
    if magic != b"P6" {
        return Err(VayuError::Runtime(format!("unsupported PPM magic: {:?}", String::from_utf8_lossy(magic))));
    }
    let parse_u32 = |tok: &[u8], label: &str| -> Result<u32> {
        std::str::from_utf8(tok)
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .filter(|&v| v > 0)
            .ok_or_else(|| VayuError::Runtime(format!("invalid PPM {label}")))
    };
    let w = parse_u32(next_token(&mut i)?, "width")?;
    let h = parse_u32(next_token(&mut i)?, "height")?;
    let maxval = parse_u32(next_token(&mut i)?, "maxval")?;
    if maxval != 255 {
        return Err(VayuError::Runtime(format!("unsupported PPM maxval {maxval} (expected 255)")));
    }
    if i >= bytes.len() || !bytes[i].is_ascii_whitespace() {
        return Err(VayuError::Runtime("missing whitespace separator before PPM pixel data".into()));
    }
    i += 1;
    let expected = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(3))
        .ok_or_else(|| VayuError::Runtime("PPM dimensions overflow".into()))?;
    let rem = bytes.len().saturating_sub(i);
    if rem != expected {
        return Err(VayuError::Runtime(format!(
            "PPM payload length {rem} does not match {w}x{h}x3 ({expected})"
        )));
    }
    let resolved_logical = if logical_size.0 > 0 && logical_size.1 > 0 {
        logical_size
    } else {
        (w, h)
    };
    Ok(CapturedFrame {
        format: PixelFormat::Rgb8,
        pixels: bytes[i..].to_vec(),
        physical_size: (w, h),
        logical_size: resolved_logical,
        origin,
        scale_factor: scale_factor.max(0.1),
    })
}

/// Build `scrot` CLI arguments outputting PNG to the given path.
pub fn build_scrot_args(region: Option<(i32, i32, u32, u32)>, out_path: &str) -> Vec<String> {
    let mut args = vec!["-o".into()];
    if let Some((x, y, w, h)) = region {
        args.extend(["-a".into(), format!("{x},{y},{w},{h}")]);
    }
    args.push(out_path.into());
    args
}

/// Build `xdotool` arguments for clicking at `(x, y)`.
pub fn build_xdotool_click_args(x: i32, y: i32, button: MouseButton, clicks: u8) -> Vec<String> {
    let btn = match button {
        MouseButton::Left => "1",
        MouseButton::Middle => "2",
        MouseButton::Right => "3",
    };
    vec!["mousemove".into(), s(x), s(y), "click".into(), "--repeat".into(), s(clicks.max(1)), btn.into()]
}

/// Build `ydotool` mousemove args using absolute coordinates.
pub fn build_ydotool_move_args(x: i32, y: i32) -> Vec<String> {
    vec!["mousemove".into(), "--absolute".into(), "-x".into(), s(x), "-y".into(), s(y)]
}

/// Build `ydotool` click args (evdev button codes: 0xC0 left, 0xC1 right, 0xC2 middle).
pub fn build_ydotool_click_args(button: MouseButton, clicks: u8) -> Vec<String> {
    let code = match button {
        MouseButton::Left => "0xC0",
        MouseButton::Right => "0xC1",
        MouseButton::Middle => "0xC2",
    };
    vec!["click".into(), "--repeat".into(), s(clicks.max(1)), code.into()]
}

/// Build `ydotool` wheel args with `--` separator so negative deltas are not parsed as flags.
pub fn build_ydotool_wheel_args(dx: i32, dy: i32) -> Vec<String> {
    vec!["mousemove".into(), "--wheel".into(), "--".into(), s(dx), s(dy)]
}

/// Map common aliases onto exact XKB keysym names for `wtype -k`
/// (`esc`, `enter`, `super`, `pageup` and literal punctuation are not keysyms).
pub fn normalize_wtype_key(key: &str) -> String {
    let lower = key.to_ascii_lowercase();
    let canonical = match lower.as_str() {
        "esc" | "escape" => "Escape",
        "enter" | "return" => "Return",
        "tab" => "Tab",
        "space" | "spacebar" => "space",
        "backspace" | "bs" => "BackSpace",
        "delete" | "del" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "page_up" | "pgup" | "prior" => "Prior",
        "pagedown" | "page_down" | "pgdn" | "next" => "Next",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "print" | "prtsc" | "printscreen" => "Print",
        "grave" | "backtick" | "`" => "grave",
        "comma" | "," => "comma",
        "period" | "dot" | "." => "period",
        "slash" | "/" => "slash",
        "backslash" | "\\" => "backslash",
        "semicolon" | ";" => "semicolon",
        "apostrophe" | "quote" | "'" => "apostrophe",
        "bracketleft" | "[" => "bracketleft",
        "bracketright" | "]" => "bracketright",
        "equal" | "=" => "equal",
        "minus" | "-" => "minus",
        "plus" | "+" => "plus",
        "super" | "meta" | "win" | "logo" => "Super_L",
        f if f.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n)) => {
            return f.to_ascii_uppercase();
        }
        _ => return key.to_string(),
    };
    canonical.to_string()
}

/// Map modifier aliases onto the names `wtype -M` accepts.
pub fn normalize_wtype_mod(modifier: &str) -> String {
    let canonical = match modifier.to_ascii_lowercase().as_str() {
        "super" | "meta" | "cmd" | "command" | "logo" | "mod4" => "logo",
        "control" | "ctrl" => "ctrl",
        "alt" | "option" | "mod1" => "alt",
        "shift" => "shift",
        "win" => "win",
        "altgr" => "altgr",
        "capslock" => "capslock",
        _ => return modifier.to_string(),
    };
    canonical.to_string()
}

/// Split `"super+shift+w"` into modifiers and key; a literal `+` key stays a key.
pub fn split_key_chord(chord: &str) -> (Vec<&str>, &str) {
    let (mods, key) = if let Some(mods) = chord.strip_suffix("++") {
        (mods, "+")
    } else {
        match chord.rsplit_once('+') {
            Some((mods, key)) if !key.trim().is_empty() => (mods, key.trim()),
            _ => return (Vec::new(), chord),
        }
    };
    (mods.split('+').map(str::trim).filter(|m| !m.is_empty()).collect(), key)
}

/// Build `wtype` arguments for a modifier chord plus key.
pub fn build_wtype_combo_args(mods: &[&str], key: &str) -> Vec<String> {
    let mut args = Vec::with_capacity(mods.len() * 4 + 2);
    for m in mods {
        args.extend(["-M".into(), normalize_wtype_mod(m)]);
    }
    args.extend(["-k".into(), normalize_wtype_key(key)]);
    for m in mods.iter().rev() {
        args.extend(["-m".into(), normalize_wtype_mod(m)]);
    }
    args
}

/// Parse `wmctrl -lGx` stdout into `WindowInfo` records.
pub fn parse_wmctrl_windows(raw: &str) -> Vec<WindowInfo> {
    raw.lines()
        .filter_map(|line| {
            let mut p = line.split_whitespace();
            let (id, ws, x, y, w, h, class) = (p.next()?, p.next()?, p.next()?, p.next()?, p.next()?, p.next()?, p.next()?);
            let _host = p.next();
            Some(WindowInfo {
                id: id.to_string(),
                app: class.to_string(),
                title: p.collect::<Vec<_>>().join(" "),
                workspace: ws.to_string(),
                focused: false,
                x: x.parse().unwrap_or(0),
                y: y.parse().unwrap_or(0),
                w: w.parse().unwrap_or(0),
                h: h.parse().unwrap_or(0),
                scale: 1.0,
            })
        })
        .collect()
}

/// Parse `wmctrl -d` stdout to find the active workspace id/name.
pub fn parse_wmctrl_active_ws(raw: &str) -> Option<String> {
    raw.lines().find_map(|line| {
        let mut p = line.split_whitespace();
        let (id, marker) = (p.next()?, p.next()?);
        (marker == "*").then(|| id.to_string())
    })
}

/// Decode a PNG byte buffer into 8-bit RGBA `CapturedFrame`.
pub fn decode_png_rgba(bytes: &[u8]) -> Result<CapturedFrame> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| VayuError::Runtime(format!("png header decode failed: {e}")))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| VayuError::Runtime("png output buffer size overflow".into()))?;
    let mut buf = vec![0u8; buf_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| VayuError::Runtime(format!("png frame decode failed: {e}")))?;
    let src = &buf[..info.buffer_size()];
    let count = (info.width as usize)
        .checked_mul(info.height as usize)
        .ok_or_else(|| VayuError::Runtime("png dimensions overflow".into()))?;
    let pixels = match info.color_type {
        png::ColorType::Rgba => src.to_vec(),
        png::ColorType::Rgb => src.chunks_exact(3).fold(Vec::with_capacity(count * 4), |mut a, c| { a.extend_from_slice(&[c[0], c[1], c[2], 255]); a }),
        png::ColorType::GrayscaleAlpha => src.chunks_exact(2).fold(Vec::with_capacity(count * 4), |mut a, c| { a.extend_from_slice(&[c[0], c[0], c[0], c[1]]); a }),
        png::ColorType::Grayscale => src.iter().fold(Vec::with_capacity(count * 4), |mut a, &g| { a.extend_from_slice(&[g, g, g, 255]); a }),
        other => return Err(VayuError::Runtime(format!("unsupported PNG color type: {other:?}"))),
    };
    Ok(CapturedFrame::rgba_identity(info.width, info.height, pixels))
}

impl PlatformBackend for LinuxBackend {
    fn name(&self) -> &'static str {
        if hyprland::is_available() { "linux-hyprland" } else { "linux-fallback" }
    }

    fn capture_method(&self) -> &'static str {
        if Self::has_tool("grim") {
            "grim-ppm"
        } else if Self::has_tool("scrot") {
            "scrot"
        } else {
            "unavailable"
        }
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        if hyprland::is_available() { return hyprland::parse_clients_json(&hyprland::request("j/clients")?); }
        Ok(parse_wmctrl_windows(&String::from_utf8_lossy(&Self::run("wmctrl", &["-lGx".into()], &[])?)))
    }

    fn active_workspace(&self) -> Result<Option<String>> {
        if hyprland::is_available() { return hyprland::parse_active_workspace_json(&hyprland::request("j/activeworkspace")?); }
        Ok(parse_wmctrl_active_ws(&String::from_utf8_lossy(&Self::run("wmctrl", &["-d".into()], &[])?)))
    }

    fn focus_window(&self, id: &str) -> Result<()> {
        if hyprland::is_available() { return hyprland::focus_window(id); }
        let (tool, flag) = if Self::has_tool("wmctrl") { ("wmctrl", "-ia") } else { ("xdotool", "windowactivate") };
        Self::run(tool, &[flag.into(), id.into()], &[]).map(|_| ())
    }

    fn close_window(&self, id: &str) -> Result<()> {
        if hyprland::is_available() { return hyprland::close_window(id); }
        Self::run("wmctrl", &["-ic".into(), id.into()], &[]).map(|_| ())
    }

    fn move_window_to_workspace(&self, id: &str, ws: &str) -> Result<()> {
        if hyprland::is_available() { return hyprland::move_window_to_workspace(id, ws); }
        Self::run("wmctrl", &["-ir".into(), id.into(), "-t".into(), ws.into()], &[]).map(|_| ())
    }

    fn switch_workspace(&self, target: &str) -> Result<()> {
        if hyprland::is_available() { return hyprland::switch_workspace(target); }
        Self::run("wmctrl", &["-s".into(), target.into()], &[]).map(|_| ())
    }

    fn capture_frame(&self, target: CaptureTarget) -> Result<CapturedFrame> {
        let region = match target {
            CaptureTarget::Screen => None,
            CaptureTarget::Window(id) => Some(self.window_region(&id)?),
            CaptureTarget::Region { x, y, w, h } => Some((x, y, w, h)),
        };
        let mon = if hyprland::is_available() {
            hyprland::request("j/monitors")
                .ok()
                .and_then(|raw| hyprland::parse_focused_monitor_info(&raw).ok().flatten())
        } else {
            None
        };
        let scale = mon.as_ref().map_or(1.0, |m| m.scale);
        let (logical_size, origin) = match (region, &mon) {
            (Some((x, y, w, h)), _) => ((w, h), (x, y)),
            (None, Some(m)) => (m.logical_size, m.origin),
            (None, None) => ((0, 0), (0, 0)),
        };
        if Self::has_tool("grim") {
            let output_name = mon.as_ref().map(|m| m.name.as_str());
            if let Ok(ppm) = Self::run("grim", &build_grim_args(output_name, region, GrimFormat::Ppm), &[])
                && let Ok(frame) = parse_ppm_p6(&ppm, logical_size, origin, scale)
            {
                return Ok(frame);
            }
            let png = Self::run("grim", &build_grim_args(output_name, region, GrimFormat::Png), &[])?;
            let mut frame = decode_png_rgba(&png)?;
            frame.logical_size = if logical_size.0 > 0 && logical_size.1 > 0 {
                logical_size
            } else {
                frame.physical_size
            };
            frame.origin = origin;
            frame.scale_factor = scale;
            return Ok(frame);
        }
        if Self::has_tool("scrot") {
            let tmp = vayu_core::config::writable_temp_dir().join(format!("vayu-cap-{}.png", std::process::id()));
            let run_res = Self::run("scrot", &build_scrot_args(region, &tmp.to_string_lossy()), &[]);
            let read_res = run_res.and_then(|_| std::fs::read(&tmp).map_err(VayuError::Io));
            let _ = std::fs::remove_file(&tmp);
            let mut frame = decode_png_rgba(&read_res?)?;
            frame.origin = origin;
            return Ok(frame);
        }
        Err(VayuError::Unsupported("neither `grim` nor `scrot` is installed".into()))
    }

    fn click(&self, x: i32, y: i32, button: MouseButton, clicks: u8) -> Result<()> {
        if Self::has_tool("ydotool") {
            Self::move_cursor(x, y)?;
            return Self::ydotool(build_ydotool_click_args(button, clicks));
        }
        Self::run("xdotool", &build_xdotool_click_args(x, y, button, clicks), &[])?;
        Ok(())
    }

    fn drag(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> Result<()> {
        self.stroke_points(&[(x1, y1, 0), (x2, y2, 0)])
    }

    fn stroke_points(&self, pts: &[(i32, i32, u64)]) -> Result<()> {
        if pts.len() < 2 {
            return Ok(());
        }
        if Self::has_tool("ydotool") {
            Self::move_cursor(pts[0].0, pts[0].1)?;
            Self::ydotool(vec!["click".into(), "0x40".into()])?;
            let mut move_err = None;
            for &(x, y, dt_ms) in &pts[1..] {
                if dt_ms > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(dt_ms.min(50)));
                }
                if let Err(e) = Self::move_cursor(x, y) {
                    move_err = Some(e);
                    break;
                }
            }
            let up_res = Self::ydotool(vec!["click".into(), "0x80".into()]);
            if let Some(e) = move_err {
                return Err(e);
            }
            return up_res;
        }
        let mut args = vec!["mousemove".into(), s(pts[0].0), s(pts[0].1), "mousedown".into(), "1".into()];
        for &(x, y, _) in &pts[1..] {
            args.extend(["mousemove".into(), s(x), s(y)]);
        }
        args.extend(["mouseup".into(), "1".into()]);
        Self::run("xdotool", &args, &[])?;
        Ok(())
    }

    fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
        if Self::has_tool("ydotool") {
            Self::move_cursor(x, y)?;
            return Self::ydotool(build_ydotool_wheel_args(dx, dy));
        }
        let mut args = vec!["mousemove".into(), s(x), s(y)];
        for (delta, neg_btn, pos_btn) in [(dy, "4", "5"), (dx, "6", "7")] {
            if delta != 0 {
                let btn = if delta < 0 { neg_btn } else { pos_btn };
                args.extend(["click".into(), "--repeat".into(), s(delta.unsigned_abs()), btn.into()]);
            }
        }
        Self::run("xdotool", &args, &[])?;
        Ok(())
    }

    fn type_text(&self, text: &str) -> Result<()> {
        if Self::has_tool("wtype") { Self::run("wtype", &["--".into(), text.into()], &[]).map(|_| ()) }
        else if Self::has_tool("ydotool") { Self::ydotool(vec!["type".into(), "--".into(), text.into()]) }
        else { Self::run("xdotool", &["type".into(), "--clearmodifiers".into(), "--".into(), text.into()], &[]).map(|_| ()) }
    }

    fn press_key(&self, key: &str) -> Result<()> {
        let (mods, base) = split_key_chord(key);
        if !mods.is_empty() {
            return self.key_combo(&mods, base);
        }
        if Self::has_tool("wtype") { Self::run("wtype", &["-k".into(), normalize_wtype_key(key)], &[]).map(|_| ()) }
        else { Self::run("xdotool", &["key".into(), key.into()], &[]).map(|_| ()) }
    }

    fn key_combo(&self, mods: &[&str], key: &str) -> Result<()> {
        if Self::has_tool("wtype") { return Self::run("wtype", &build_wtype_combo_args(mods, key), &[]).map(|_| ()); }
        let chord = if mods.is_empty() { key.to_string() } else { format!("{}+{key}", mods.join("+")) };
        Self::run("xdotool", &["key".into(), chord], &[]).map(|_| ())
    }

    fn display_size(&self) -> Result<(u32, u32)> {
        if hyprland::is_available()
            && let Some((w, h, _)) = hyprland::parse_focused_monitor_json(&hyprland::request("j/monitors")?)?
        {
            return Ok((w, h));
        }
        let out = Self::run("xdotool", &["getdisplaygeometry".into()], &[])?;
        let text = String::from_utf8_lossy(&out);
        let mut p = text.split_whitespace();
        let w = p.next().and_then(|v| v.parse().ok()).ok_or_else(|| VayuError::Runtime("invalid display width".into()))?;
        let h = p.next().and_then(|v| v.parse().ok()).ok_or_else(|| VayuError::Runtime("invalid display height".into()))?;
        Ok((w, h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_capture_and_input_args() {
        assert_eq!(build_grim_args(Some("eDP-1"), None, GrimFormat::Ppm), vec!["-t", "ppm", "-o", "eDP-1", "-"]);
        assert_eq!(build_grim_args(None, None, GrimFormat::Png), vec!["-l", "0", "-"]);
        assert_eq!(build_grim_args(Some("eDP-1"), Some((10, 20, 300, 200)), GrimFormat::Ppm), vec!["-t", "ppm", "-g", "10,20 300x200", "-"]);
        assert_eq!(build_scrot_args(Some((1, 2, 3, 4)), "/tmp/a.png"), vec!["-o", "-a", "1,2,3,4", "/tmp/a.png"]);

        let mut ppm = b"P6\n# comment\n2 2\n255\n".to_vec();
        ppm.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
        let parsed = parse_ppm_p6(&ppm, (2, 2), (10, 20), 1.25).unwrap();
        assert_eq!(parsed.format, PixelFormat::Rgb8);
        assert_eq!(parsed.physical_size, (2, 2));
        assert_eq!(parsed.origin, (10, 20));
        assert_eq!(parsed.scale_factor, 1.25);
        assert!(parse_ppm_p6(b"P5\n1 1\n255\n\x00", (1, 1), (0, 0), 1.0).is_err());
        assert!(parse_ppm_p6(b"P6\n2 2\n255\n\x00\x01", (2, 2), (0, 0), 1.0).is_err());
        assert_eq!(build_xdotool_click_args(100, 200, MouseButton::Right, 2), vec!["mousemove", "100", "200", "click", "--repeat", "2", "3"]);
        assert_eq!(build_ydotool_move_args(5, 9), vec!["mousemove", "--absolute", "-x", "5", "-y", "9"]);
        assert_eq!(build_ydotool_click_args(MouseButton::Middle, 1), vec!["click", "--repeat", "1", "0xC2"]);
        assert_eq!(build_ydotool_wheel_args(0, -3), vec!["mousemove", "--wheel", "--", "0", "-3"]);
        assert_eq!(build_wtype_combo_args(&["ctrl", "shift"], "c"), vec!["-M", "ctrl", "-M", "shift", "-k", "c", "-m", "shift", "-m", "ctrl"]);
    }

    #[test]
    fn normalizes_wtype_aliases_and_splits_chords() {
        for (raw, want) in [
            ("esc", "Escape"), ("ENTER", "Return"), ("print", "Print"), ("pgdn", "Next"), ("`", "grave"),
            (",", "comma"), ("[", "bracketleft"), ("=", "equal"), ("super", "Super_L"), ("f9", "F9"),
            ("a", "a"), ("A", "A"), ("XF86AudioPlay", "XF86AudioPlay"), ("f99", "f99"),
        ] {
            assert_eq!(normalize_wtype_key(raw), want, "{raw}");
        }
        assert_eq!(normalize_wtype_mod("Super"), "logo");
        assert_eq!(normalize_wtype_mod("control"), "ctrl");
        assert_eq!(split_key_chord("super+shift+w"), (vec!["super", "shift"], "w"));
        assert_eq!(split_key_chord("ctrl++"), (vec!["ctrl"], "+"));
        assert_eq!(split_key_chord("+"), (vec![], "+"));
        assert_eq!(split_key_chord("Return"), (vec![], "Return"));
        assert_eq!(
            build_wtype_combo_args(&["super"], "enter"),
            vec!["-M", "logo", "-k", "Return", "-m", "logo"]
        );
    }

    #[test]
    fn parses_wmctrl_and_decodes_png() {
        let wins = parse_wmctrl_windows("0x02a00001  0 10 20 800 600 foot.Foot host Terminal title\n");
        assert_eq!(wins.len(), 1);
        assert_eq!((wins[0].id.as_str(), wins[0].app.as_str(), wins[0].title.as_str()), ("0x02a00001", "foot.Foot", "Terminal title"));
        assert_eq!(parse_wmctrl_active_ws("0  - DG: 1920x1080\n1  * DG: 1920x1080\n"), Some("1".into()));

        let mut buf = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut buf, 2, 1);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().expect("header").write_image_data(&[255, 0, 12, 3, 45, 250]).expect("pixels");
        }
        let frame = decode_png_rgba(&buf).expect("decode");
        assert_eq!((frame.width(), frame.height(), frame.pixels), (2, 1, vec![255, 0, 12, 255, 3, 45, 250, 255]));
    }
}
