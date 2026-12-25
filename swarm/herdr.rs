//! Pure-stdlib AF_UNIX JSON-RPC client for Herdr (protocol 22).

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};
use vayu_core::{Result, VayuError};

/// Resolves Herdr's control socket path (`$HERDR_SOCKET` or `$XDG_RUNTIME_DIR/herdr/herdr.sock`).
pub fn socket_path() -> PathBuf {
    if let Some(env) = std::env::var_os("HERDR_SOCKET")
        && !env.is_empty()
    {
        return PathBuf::from(env);
    }
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    runtime.join("herdr").join("herdr.sock")
}

/// Builds a Herdr JSON-RPC request object.
pub fn build_request(id: &str, method: &str, params: Value) -> Value {
    json!({
        "id": id,
        "method": method,
        "params": params,
    })
}

/// Parses a Herdr JSON-RPC response, unwrapping `.result` when present.
pub fn unwrap_response(raw: &str) -> Result<Value> {
    let parsed: Value = serde_json::from_str(raw.trim())?;
    if let Some(err) = parsed.get("error").filter(|v| !v.is_null()) {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| err.to_string());
        return Err(VayuError::Runtime(format!("herdr rpc error: {msg}")));
    }
    if parsed.get("ok").and_then(Value::as_bool) == Some(false) {
        return Err(VayuError::Runtime(format!("herdr rpc failed: {parsed}")));
    }
    if let Some(res) = parsed.get("result") {
        Ok(res.clone())
    } else {
        Ok(parsed)
    }
}

/// Returns true if the `herdr` executable is available on `PATH`.
fn has_herdr_binary() -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    let bin = if cfg!(windows) { "herdr.exe" } else { "herdr" };
    std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file())
}

/// Returns true if the Herdr server control socket exists and accepts connections.
pub fn is_server_alive() -> bool {
    is_socket_alive(&socket_path())
}

/// Returns true if the `herdr` CLI exists and its control socket accepts connections.
pub fn is_available() -> bool {
    has_herdr_binary() && is_server_alive()
}

#[cfg(unix)]
fn is_socket_alive(path: &Path) -> bool {
    use std::os::unix::net::UnixStream;
    path.exists() && UnixStream::connect(path).is_ok()
}

#[cfg(not(unix))]
fn is_socket_alive(_path: &Path) -> bool {
    false
}

/// Sends a single newline-delimited JSON-RPC request to the configured Herdr socket.
pub fn rpc_call(method: &str, params: Value) -> Result<Value> {
    rpc_call_at(&socket_path(), method, params)
}

/// Sends a single newline-delimited JSON-RPC request to an explicit socket path.
#[cfg(unix)]
pub fn rpc_call_at(sock_path: &Path, method: &str, params: Value) -> Result<Value> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::time::Duration;

    let mut stream = UnixStream::connect(sock_path).map_err(|e| {
        VayuError::Runtime(format!(
            "cannot connect to herdr socket {}: {e}",
            sock_path.display()
        ))
    })?;
    let timeout = Duration::from_secs(5);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let req = build_request("vayu-swarm", method, params);
    let mut line = serde_json::to_string(&req)?;
    line.push('\n');
    stream.write_all(line.as_bytes())?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    let read = reader.read_line(&mut resp)?;
    if read == 0 {
        return Err(VayuError::Runtime("herdr closed socket without reply".into()));
    }
    unwrap_response(&resp)
}

#[cfg(not(unix))]
pub fn rpc_call_at(_sock_path: &Path, _method: &str, _params: Value) -> Result<Value> {
    Err(VayuError::Unsupported(
        "herdr AF_UNIX RPC is only supported on Unix".into(),
    ))
}

/// Ensures a persistent `herdr server` is accepting connections on `socket_path()`.
pub fn ensure_server() -> Result<()> {
    if is_server_alive() {
        return Ok(());
    }
    if !has_herdr_binary() {
        return Err(VayuError::NotFound("herdr binary not found on PATH".into()));
    }
    Command::new("herdr")
        .arg("server")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| VayuError::Runtime(format!("failed to start herdr server: {e}")))?;

    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if is_server_alive() {
            return Ok(());
        }
    }
    Err(VayuError::Runtime(format!(
        "herdr server did not open {}",
        socket_path().display()
    )))
}

fn ensure_workspace(workspace: &str, cwd: &Path) -> Result<String> {
    if let Ok(list) = rpc_call("workspace.list", json!({}))
        && let Some(items) = list
            .get("workspaces")
            .and_then(Value::as_array)
            .or_else(|| list.as_array())
    {
        for ws in items {
            let label = ws.get("label").and_then(Value::as_str).unwrap_or("");
            let id = ws
                .get("workspace_id")
                .or_else(|| ws.get("id"))
                .and_then(Value::as_str);
            if label == workspace
                && let Some(ws_id) = id
            {
                return Ok(ws_id.to_string());
            }
        }
    }
    let created = rpc_call(
        "workspace.create",
        json!({
            "label": workspace,
            "cwd": cwd.to_string_lossy(),
            "focus": false,
        }),
    )?;
    created
        .get("workspace_id")
        .or_else(|| created.get("id"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| VayuError::Runtime(format!("herdr workspace.create returned {created}")))
}

/// Spawns a tab inside `workspace`, optionally running `cmd`, and returns its pane/tab target ID.
pub fn spawn_tab(workspace: &str, name: &str, cwd: &Path, cmd: &str) -> Result<String> {
    let ws_id = ensure_workspace(workspace, cwd)?;
    let res = rpc_call(
        "tab.create",
        json!({
            "workspace_id": ws_id,
            "label": name,
            "cwd": cwd.to_string_lossy(),
            "focus": false,
        }),
    )?;
    let target = res
        .get("pane_id")
        .or_else(|| res.get("tab_id"))
        .or_else(|| res.get("id"))
        .and_then(Value::as_str)
        .ok_or_else(|| VayuError::Runtime(format!("herdr tab.create returned {res}")))?
        .to_string();

    if !cmd.trim().is_empty() {
        let mut line = cmd.trim_end_matches('\n').to_string();
        line.push('\n');
        send_text(&target, &line)?;
    }
    Ok(target)
}

/// Reads recent text output from a Herdr pane target.
pub fn peek(target: &str, lines: usize) -> Result<String> {
    let res = rpc_call(
        "pane.read",
        json!({
            "pane_id": target,
            "source": "recent",
            "lines": lines,
            "format": "text",
            "strip_ansi": true,
        }),
    )?;
    if let Some(text) = res.as_str() {
        return Ok(text.to_string());
    }
    if let Some(text) = res
        .get("text")
        .or_else(|| res.get("content"))
        .or_else(|| res.get("output"))
        .and_then(Value::as_str)
    {
        return Ok(text.to_string());
    }
    Ok(res.to_string())
}

/// Sends raw text to a Herdr pane target.
pub fn send_text(target: &str, text: &str) -> Result<()> {
    let _ = rpc_call(
        "pane.send_text",
        json!({
            "pane_id": target,
            "text": text,
        }),
    )?;
    Ok(())
}

/// Closes a Herdr pane target.
pub fn stop_target(target: &str) -> Result<()> {
    let _ = rpc_call("pane.close", json!({ "pane_id": target }))?;
    Ok(())
}

/// Sets a display-only Herdr agent view grouping (protocol 22 `agent.view.set`).
pub fn set_view(target: &str, name: &str, title: &str, _body: &str) -> Result<()> {
    let source = if name.is_empty() { target } else { name };
    let label = if title.is_empty() { source } else { title };
    let _ = rpc_call(
        "agent.view.set",
        json!({
            "source": source,
            "label": label,
        }),
    )?;
    Ok(())
}

/// Clears a display-only Herdr agent view grouping (protocol 22 `agent.view.clear`).
pub fn clear_view(target: &str, name: &str) -> Result<()> {
    let source = if name.is_empty() { target } else { name };
    let _ = rpc_call("agent.view.clear", json!({ "source": source }))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_builder_matches_protocol() {
        let req = build_request("r1", "pane.read", json!({"pane_id": "p1"}));
        assert_eq!(req["id"], "r1");
        assert_eq!(req["method"], "pane.read");
        assert_eq!(req["params"]["pane_id"], "p1");
    }

    #[test]
    fn unwrap_bare_and_wrapped_responses() {
        let bare = unwrap_response(r#"{"pane_id":"p1","text":"ok"}"#).unwrap();
        assert_eq!(bare["pane_id"], "p1");

        let wrapped = unwrap_response(r#"{"id":"1","result":{"text":"hello"}}"#).unwrap();
        assert_eq!(wrapped["text"], "hello");

        let scalar = unwrap_response(r#"{"id":"2","result":"done"}"#).unwrap();
        assert_eq!(scalar, "done");

        assert!(unwrap_response(r#"{"id":"3","error":{"message":"boom"}}"#).is_err());
        assert!(unwrap_response(r#"{"ok":false}"#).is_err());
        assert!(unwrap_response("not-json").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rpc_call_at_roundtrip_over_unix_socket() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;

        let sock = std::env::temp_dir().join(format!("vayu-herdr-test-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();

        let handle = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&conn).read_line(&mut line).unwrap();
            let req: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(req["method"], "agent.view.set");
            writeln!(conn, r#"{{"id":"vayu-swarm","result":{{"status":"ok"}}}}"#).unwrap();
        });

        let res = rpc_call_at(&sock, "agent.view.set", json!({"source": "vayu-swarm"})).unwrap();
        assert_eq!(res["status"], "ok");
        handle.join().unwrap();
        let _ = std::fs::remove_file(&sock);
    }
}
