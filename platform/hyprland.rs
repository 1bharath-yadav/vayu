//! Pure-stdlib Hyprland IPC client over `.socket.sock` (no GPL crates).

use serde::Deserialize;
use std::path::PathBuf;
use vayu_core::{Result, VayuError, WindowInfo};

/// Locate `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.socket.sock`.
pub fn socket_path() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")?;
    let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    if runtime.is_empty() || sig.is_empty() {
        return None;
    }
    Some(
        PathBuf::from(runtime)
            .join("hypr")
            .join(sig)
            .join(".socket.sock"),
    )
}

/// Return true when a live Hyprland IPC socket is present.
pub fn is_available() -> bool {
    #[cfg(unix)]
    {
        socket_path().is_some_and(|p| p.exists())
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Send a raw command string to Hyprland's IPC socket and return the full reply.
#[cfg(unix)]
pub fn request(cmd: &str) -> Result<String> {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let path = socket_path()
        .ok_or_else(|| VayuError::Unsupported("Hyprland socket env not set".into()))?;
    let mut stream = UnixStream::connect(&path)?;
    let timeout = Some(Duration::from_secs(3));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    stream.write_all(cmd.as_bytes())?;
    stream.flush()?;
    let mut buf = String::new();
    stream.read_to_string(&mut buf)?;
    Ok(buf)
}

#[cfg(not(unix))]
pub fn request(_cmd: &str) -> Result<String> {
    Err(VayuError::Unsupported(
        "Hyprland IPC is only available on Unix".into(),
    ))
}

/// Execute a Hyprland `dispatch <cmd>` request and verify an `"ok"` response.
pub fn dispatch(cmd: &str) -> Result<()> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return Err(VayuError::InvalidArgs("empty Hyprland dispatch command".into()));
    }
    let payload = if trimmed.starts_with("dispatch ") {
        trimmed.to_string()
    } else {
        format!("dispatch {trimmed}")
    };
    let reply = request(&payload)?;
    let ok = reply.trim().eq_ignore_ascii_case("ok");
    if ok {
        Ok(())
    } else {
        Err(VayuError::Runtime(format!(
            "Hyprland dispatch `{trimmed}` failed: {}",
            reply.trim()
        )))
    }
}

/// Format the cursor-move dispatcher command (`hl.dsp.cursor.move` for Hyprland >= 0.57 Lua IPC).
pub fn cursor_move_cmd(x: i32, y: i32) -> String {
    format!("hl.dsp.cursor.move({{x={x}, y={y}}})")
}

fn lua_quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\0' => {}
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn dispatch_dual(lua_cmd: &str, legacy_cmd: &str) -> Result<()> {
    match dispatch(lua_cmd) {
        Ok(()) => Ok(()),
        Err(lua_err) => dispatch(legacy_cmd).map_err(|legacy_err| {
            VayuError::Runtime(format!("hyprland dispatch failed; lua: {lua_err}; legacy: {legacy_err}"))
        }),
    }
}

pub fn focus_window_cmd(id: &str) -> String {
    format!("hl.dsp.focus({{ window = {} }})", lua_quote(&format!("address:{id}")))
}

pub fn close_window_cmd(id: &str) -> String {
    format!("hl.dsp.window.close({{ window = {} }})", lua_quote(&format!("address:{id}")))
}

pub fn move_window_cmd(id: &str, ws: &str) -> String {
    format!(
        "hl.dsp.window.move({{ workspace = {}, follow = false, window = {} }})",
        lua_quote(ws),
        lua_quote(&format!("address:{id}"))
    )
}

pub fn switch_workspace_cmd(target: &str) -> String {
    format!("hl.dsp.focus({{ workspace = {} }})", lua_quote(target))
}

pub fn focus_window(id: &str) -> Result<()> {
    dispatch_dual(&focus_window_cmd(id), &format!("focuswindow address:{id}"))
}

pub fn close_window(id: &str) -> Result<()> {
    dispatch_dual(&close_window_cmd(id), &format!("closewindow address:{id}"))
}

pub fn move_window_to_workspace(id: &str, ws: &str) -> Result<()> {
    dispatch_dual(&move_window_cmd(id, ws), &format!("movetoworkspacesilent {ws},address:{id}"))
}

pub fn switch_workspace(target: &str) -> Result<()> {
    dispatch_dual(&switch_workspace_cmd(target), &format!("workspace {target}"))
}

/// Move the compositor cursor directly to logical `(x, y)` bypassing libinput pointer acceleration.
/// Uses Lua `hl.dsp.cursor.move` first and falls back to legacy `movecursor x y` for pre-0.57 Hyprland.
pub fn move_cursor(x: i32, y: i32) -> Result<()> {
    dispatch_dual(&cursor_move_cmd(x, y), &format!("movecursor {x} {y}"))
}

#[derive(Debug, Deserialize)]
struct HyprWorkspaceRef {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HyprClient {
    address: String,
    #[serde(default)]
    class: String,
    #[serde(default)]
    initial_class: String,
    #[serde(default)]
    title: String,
    workspace: HyprWorkspaceRef,
    #[serde(default)]
    at: [i32; 2],
    #[serde(default)]
    size: [i32; 2],
    #[serde(default, rename = "focusHistoryID")]
    focus_history_id: i32,
    #[serde(default)]
    mapped: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct HyprActiveWorkspace {
    #[serde(default)]
    id: Option<i64>,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct HyprMonitorInfo {
    pub name: String,
    pub physical_size: (u32, u32),
    pub logical_size: (u32, u32),
    pub origin: (i32, i32),
    pub scale: f32,
    pub transform: u32,
}

#[derive(Debug, Deserialize)]
struct HyprMonitor {
    #[serde(default)]
    name: String,
    width: u32,
    height: u32,
    #[serde(default)]
    x: i32,
    #[serde(default)]
    y: i32,
    #[serde(default)]
    focused: bool,
    #[serde(default = "default_scale")]
    scale: f32,
    #[serde(default)]
    transform: u32,
}

fn default_scale() -> f32 {
    1.0
}

/// Parse the output of `j/clients` into normalized `WindowInfo` records.
pub fn parse_clients_json(raw: &str) -> Result<Vec<WindowInfo>> {
    let clients: Vec<HyprClient> = serde_json::from_str(raw)?;
    let mut windows = Vec::with_capacity(clients.len());
    for c in clients {
        if c.mapped == Some(false) {
            continue;
        }
        let app = if !c.class.is_empty() {
            c.class
        } else {
            c.initial_class
        };
        let workspace = if !c.workspace.name.is_empty() {
            c.workspace.name
        } else {
            c.workspace.id.map(|id| id.to_string()).unwrap_or_default()
        };
        windows.push(WindowInfo {
            id: c.address,
            app,
            title: c.title,
            workspace,
            focused: c.focus_history_id == 0,
            x: c.at[0],
            y: c.at[1],
            w: c.size[0].max(0) as u32,
            h: c.size[1].max(0) as u32,
            scale: 1.0,
        });
    }
    Ok(windows)
}

/// Parse the output of `j/activeworkspace` into its display name or numeric id.
pub fn parse_active_workspace_json(raw: &str) -> Result<Option<String>> {
    let ws: HyprActiveWorkspace = serde_json::from_str(raw)?;
    if !ws.name.is_empty() {
        return Ok(Some(ws.name));
    }
    Ok(ws.id.map(|id| id.to_string()))
}

/// Parse `j/monitors` and return full physical/logical metadata for the focused monitor.
/// Divides by `scale` and swaps logical dimensions when `transform % 2 == 1` (`90°`/`270°`).
pub fn parse_focused_monitor_info(raw: &str) -> Result<Option<HyprMonitorInfo>> {
    let monitors: Vec<HyprMonitor> = serde_json::from_str(raw)?;
    let Some(mon) = monitors.iter().find(|m| m.focused).or_else(|| monitors.first()) else {
        return Ok(None);
    };
    let scale = mon.scale.max(0.1);
    let mut lw = ((mon.width as f32 / scale).round() as u32).max(1);
    let mut lh = ((mon.height as f32 / scale).round() as u32).max(1);
    if mon.transform % 2 == 1 {
        std::mem::swap(&mut lw, &mut lh);
    }
    Ok(Some(HyprMonitorInfo {
        name: mon.name.clone(),
        physical_size: (mon.width, mon.height),
        logical_size: (lw, lh),
        origin: (mon.x, mon.y),
        scale,
        transform: mon.transform,
    }))
}

/// Parse `j/monitors` and return `(logical_w, logical_h, scale)` for the focused monitor.
pub fn parse_focused_monitor_json(raw: &str) -> Result<Option<(u32, u32, f32)>> {
    Ok(parse_focused_monitor_info(raw)?.map(|m| (m.logical_size.0, m.logical_size.1, m.scale)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENTS_FIXTURE: &str = r#"[
        {
            "address": "0x55a8f1234560",
            "mapped": true,
            "at": [12, 48],
            "size": [1260, 980],
            "workspace": { "id": 2, "name": "2" },
            "class": "foot",
            "initialClass": "foot",
            "title": "vayu — nvim",
            "focusHistoryID": 0
        },
        {
            "address": "0x55a8f9876540",
            "mapped": true,
            "at": [1284, 48],
            "size": [624, 980],
            "workspace": { "id": 2, "name": "code" },
            "class": "",
            "initialClass": "chromium",
            "title": "Docs",
            "focusHistoryID": 1
        },
        {
            "address": "0x55a8f0000001",
            "mapped": false,
            "at": [0, 0],
            "size": [100, 100],
            "workspace": { "id": -99, "name": "special:scratch" },
            "class": "hidden",
            "title": "Hidden",
            "focusHistoryID": 5
        }
    ]"#;

    #[test]
    fn parses_clients_fixture_and_skips_unmapped() {
        let wins = parse_clients_json(CLIENTS_FIXTURE).expect("valid fixture");
        assert_eq!(wins.len(), 2);
        assert_eq!(wins[0].id, "0x55a8f1234560");
        assert_eq!(wins[0].app, "foot");
        assert_eq!(wins[0].workspace, "2");
        assert!(wins[0].focused);
        assert_eq!((wins[0].x, wins[0].y, wins[0].w, wins[0].h), (12, 48, 1260, 980));
        assert_eq!(wins[1].app, "chromium");
        assert_eq!(wins[1].workspace, "code");
        assert!(!wins[1].focused);
    }

    #[test]
    fn parses_active_workspace_name_and_id_fallback() {
        let named = r#"{"id": 3, "name": "web", "monitor": "DP-1"}"#;
        assert_eq!(parse_active_workspace_json(named).unwrap(), Some("web".into()));

        let id_only = r#"{"id": 5, "name": ""}"#;
        assert_eq!(parse_active_workspace_json(id_only).unwrap(), Some("5".into()));

        let empty = r#"{}"#;
        assert_eq!(parse_active_workspace_json(empty).unwrap(), None);
    }

    #[test]
    fn parses_focused_monitor() {
        let raw = r#"[
            {"width": 1920, "height": 1080, "focused": false, "scale": 1.0},
            {"width": 2560, "height": 1440, "focused": true, "scale": 1.25}
        ]"#;
        assert_eq!(
            parse_focused_monitor_json(raw).unwrap(),
            Some((2048, 1152, 1.25))
        );

        let scaled = r#"[
            {"name":"DP-1","width":2560,"height":1440,"x":0,"y":0,"scale":1.0,"focused":false,"transform":0},
            {"name":"eDP-1","width":1920,"height":1080,"x":2560,"y":120,"scale":1.25,"focused":true,"transform":0}
        ]"#;
        let info = parse_focused_monitor_info(scaled).unwrap().unwrap();
        assert_eq!(info.name, "eDP-1");
        assert_eq!(info.physical_size, (1920, 1080));
        assert_eq!(info.logical_size, (1536, 864));
        assert_eq!(info.origin, (2560, 120));
        assert_eq!(parse_focused_monitor_json(scaled).unwrap(), Some((1536, 864, 1.25)));

        let rotated = r#"[{"name":"DP-2","width":1920,"height":1080,"x":0,"y":0,"scale":1.25,"focused":true,"transform":1}]"#;
        let rinfo = parse_focused_monitor_info(rotated).unwrap().unwrap();
        assert_eq!(rinfo.logical_size, (864, 1536));
    }

    #[test]
    fn formats_lua_cursor_move_command() {
        assert_eq!(cursor_move_cmd(768, 432), "hl.dsp.cursor.move({x=768, y=432})");
        assert_eq!(cursor_move_cmd(0, 0), "hl.dsp.cursor.move({x=0, y=0})");
        assert_eq!(focus_window_cmd("0xabc"), r#"hl.dsp.focus({ window = "address:0xabc" })"#);
        assert_eq!(close_window_cmd("0xabc"), r#"hl.dsp.window.close({ window = "address:0xabc" })"#);
        assert_eq!(
            move_window_cmd("0xabc", "2"),
            r#"hl.dsp.window.move({ workspace = "2", follow = false, window = "address:0xabc" })"#
        );
        assert_eq!(
            switch_workspace_cmd("1\");evil()--"),
            r#"hl.dsp.focus({ workspace = "1\");evil()--" })"#
        );
    }
}
