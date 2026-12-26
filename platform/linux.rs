//! Linux backend: Hyprland IPC fast-path with wmctrl/xdotool/grim/scrot/wtype/ydotool fallbacks.

use crate::{PlatformBackend, hyprland};
use std::io::Cursor;
use std::path::PathBuf;
use std::process::Command;
use vayu_core::{CaptureTarget, FrameRgba, MouseButton, Result, VayuError, WindowInfo};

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
}

fn s(v: impl ToString) -> String {
    v.to_string()
}

/// Build `grim` CLI arguments outputting fast uncompressed PNG (`-l 0`) to stdout (`-`).
pub fn build_grim_args(region: Option<(i32, i32, u32, u32)>) -> Vec<String> {
    match region {
        Some((x, y, w, h)) => vec!["-l".into(), "0".into(), "-g".into(), format!("{x},{y} {w}x{h}"), "-".into()],
        None => vec!["-l".into(), "0".into(), "-".into()],
    }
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

/// Build `wtype` arguments for a modifier chord plus key.
pub fn build_wtype_combo_args(mods: &[&str], key: &str) -> Vec<String> {
    let mut args = Vec::with_capacity(mods.len() * 4 + 2);
    for m in mods {
        args.extend(["-M".into(), (*m).to_string()]);
    }
    args.extend(["-k".into(), key.to_string()]);
    for m in mods.iter().rev() {
        args.extend(["-m".into(), (*m).to_string()]);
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

/// Decode a PNG byte buffer into 8-bit RGBA `FrameRgba`.
pub fn decode_png_rgba(bytes: &[u8]) -> Result<FrameRgba> {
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
    Ok(FrameRgba { width: info.width, height: info.height, pixels })
}

impl PlatformBackend for LinuxBackend {
    fn name(&self) -> &'static str {
        if hyprland::is_available() { "linux-hyprland" } else { "linux-fallback" }
    }

    fn capture_method(&self) -> &'static str {
        if Self::has_tool("grim") {
            "grim"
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
        if hyprland::is_available() { return hyprland::dispatch(&format!("focuswindow address:{id}")); }
        let (tool, flag) = if Self::has_tool("wmctrl") { ("wmctrl", "-ia") } else { ("xdotool", "windowactivate") };
        Self::run(tool, &[flag.into(), id.into()], &[]).map(|_| ())
    }

    fn close_window(&self, id: &str) -> Result<()> {
        if hyprland::is_available() { return hyprland::dispatch(&format!("closewindow address:{id}")); }
        Self::run("wmctrl", &["-ic".into(), id.into()], &[]).map(|_| ())
    }

    fn move_window_to_workspace(&self, id: &str, ws: &str) -> Result<()> {
        if hyprland::is_available() { return hyprland::dispatch(&format!("movetoworkspacesilent {ws},address:{id}")); }
        Self::run("wmctrl", &["-ir".into(), id.into(), "-t".into(), ws.into()], &[]).map(|_| ())
    }

    fn switch_workspace(&self, target: &str) -> Result<()> {
        if hyprland::is_available() { return hyprland::dispatch(&format!("workspace {target}")); }
        Self::run("wmctrl", &["-s".into(), target.into()], &[]).map(|_| ())
    }

    fn capture_frame(&self, target: CaptureTarget) -> Result<FrameRgba> {
        let region = match target {
            CaptureTarget::Screen => None,
            CaptureTarget::Window(id) => Some(self.window_region(&id)?),
            CaptureTarget::Region { x, y, w, h } => Some((x, y, w, h)),
        };
        if Self::has_tool("grim") {
            return decode_png_rgba(&Self::run("grim", &build_grim_args(region), &[])?);
        }
        if Self::has_tool("scrot") {
            let tmp = vayu_core::config::writable_temp_dir().join(format!("vayu-cap-{}.png", std::process::id()));
            let run_res = Self::run("scrot", &build_scrot_args(region, &tmp.to_string_lossy()), &[]);
            let read_res = run_res.and_then(|_| std::fs::read(&tmp).map_err(VayuError::Io));
            let _ = std::fs::remove_file(&tmp);
            return decode_png_rgba(&read_res?);
        }
        Err(VayuError::Unsupported("neither `grim` nor `scrot` is installed".into()))
    }

    fn click(&self, x: i32, y: i32, button: MouseButton, clicks: u8) -> Result<()> {
        if Self::has_tool("ydotool") {
            Self::ydotool(build_ydotool_move_args(x, y))?;
            return Self::ydotool(build_ydotool_click_args(button, clicks));
        }
        Self::run("xdotool", &build_xdotool_click_args(x, y, button, clicks), &[])?;
        Ok(())
    }

    fn drag(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> Result<()> {
        if Self::has_tool("ydotool") {
            Self::ydotool(build_ydotool_move_args(x1, y1))?;
            Self::ydotool(vec!["click".into(), "0x40".into()])?;
            Self::ydotool(build_ydotool_move_args(x2, y2))?;
            return Self::ydotool(vec!["click".into(), "0x80".into()]);
        }
        let args = ["mousemove", &s(x1), &s(y1), "mousedown", "1", "mousemove", &s(x2), &s(y2), "mouseup", "1"]
            .into_iter().map(String::from).collect::<Vec<_>>();
        Self::run("xdotool", &args, &[])?;
        Ok(())
    }

    fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
        if Self::has_tool("ydotool") {
            Self::ydotool(build_ydotool_move_args(x, y))?;
            return Self::ydotool(vec!["mousemove".into(), "--wheel".into(), "-x".into(), s(dx), "-y".into(), s(dy)]);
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
        if Self::has_tool("wtype") { Self::run("wtype", &["-k".into(), key.into()], &[]).map(|_| ()) }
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
        assert_eq!(build_grim_args(None), vec!["-l", "0", "-"]);
        assert_eq!(build_grim_args(Some((10, 20, 300, 200))), vec!["-l", "0", "-g", "10,20 300x200", "-"]);
        assert_eq!(build_scrot_args(Some((1, 2, 3, 4)), "/tmp/a.png"), vec!["-o", "-a", "1,2,3,4", "/tmp/a.png"]);
        assert_eq!(build_xdotool_click_args(100, 200, MouseButton::Right, 2), vec!["mousemove", "100", "200", "click", "--repeat", "2", "3"]);
        assert_eq!(build_ydotool_move_args(5, 9), vec!["mousemove", "--absolute", "-x", "5", "-y", "9"]);
        assert_eq!(build_ydotool_click_args(MouseButton::Middle, 1), vec!["click", "--repeat", "1", "0xC2"]);
        assert_eq!(build_wtype_combo_args(&["ctrl", "shift"], "c"), vec!["-M", "ctrl", "-M", "shift", "-k", "c", "-m", "shift", "-m", "ctrl"]);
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
        assert_eq!((frame.width, frame.height, frame.pixels), (2, 1, vec![255, 0, 12, 255, 3, 45, 250, 255]));
    }
}
