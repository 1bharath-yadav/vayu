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

#[derive(Debug, Deserialize)]
struct HyprMonitor {
    width: u32,
    height: u32,
    #[serde(default)]
    focused: bool,
    #[serde(default = "default_scale")]
    scale: f32,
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

/// Parse `j/monitors` and return `(logical_w, logical_h, scale)` for the focused monitor.
pub fn parse_focused_monitor_json(raw: &str) -> Result<Option<(u32, u32, f32)>> {
    let monitors: Vec<HyprMonitor> = serde_json::from_str(raw)?;
    let m = monitors
        .iter()
        .find(|m| m.focused)
        .or_else(|| monitors.first());
    Ok(m.map(|mon| (mon.width, mon.height, mon.scale.max(0.1))))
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
            Some((2560, 1440, 1.25))
        );
    }
}
