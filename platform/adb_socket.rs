//! Direct TCP client for the local ADB server (`127.0.0.1:5037`).
//! Avoids spawning an `adb` CLI subprocess on every Android tap, key, or capture.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

const ADB_DEFAULT_PORT: u16 = 5037;
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const IO_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_PAYLOAD_BYTES: usize = 32 * 1024 * 1024;
const EXIT_MARKER: &str = "__VAYU_ADB_EXIT=";

/// Encodes one ADB protocol packet (`<4-lowercase-hex-len><payload>`).
pub fn encode_packet(payload: &str) -> Option<Vec<u8>> {
    if payload.len() > 0xFFFF {
        return None;
    }
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(format!("{:04x}", payload.len()).as_bytes());
    out.extend_from_slice(payload.as_bytes());
    Some(out)
}

/// Parses a 4-hex-digit ADB ASCII length prefix.
pub fn parse_hex_len(raw: &[u8; 4]) -> Option<usize> {
    let s = std::str::from_utf8(raw).ok()?;
    usize::from_str_radix(s, 16).ok()
}

/// Resolves `ADB_SERVER_SOCKET` / `ANDROID_ADB_SERVER_PORT` to a TCP address.
/// Returns `None` for non-TCP specs (e.g. `localfilesystem:`).
pub fn resolve_server_addr(
    server_socket: Option<&str>,
    server_port: Option<&str>,
) -> Option<SocketAddr> {
    if let Some(raw) = server_socket.map(str::trim).filter(|s| !s.is_empty()) {
        let rest = raw.strip_prefix("tcp:")?.trim();
        if rest.is_empty() {
            return None;
        }
        return rest.to_socket_addrs().ok()?.next();
    }
    let port = server_port
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(ADB_DEFAULT_PORT);
    Some(SocketAddr::from(([127, 0, 0, 1], port)))
}

fn send_packet(stream: &mut TcpStream, payload: &str) -> std::io::Result<()> {
    let pkt = encode_packet(payload)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "adb packet too large"))?;
    stream.write_all(&pkt)?;
    let mut status = [0u8; 4];
    stream.read_exact(&mut status)?;
    if &status == b"OKAY" {
        return Ok(());
    }
    if &status == b"FAIL" {
        let mut len_buf = [0u8; 4];
        if stream.read_exact(&mut len_buf).is_ok()
            && let Some(n) = parse_hex_len(&len_buf)
            && n <= 8192
        {
            let mut msg = vec![0u8; n];
            let _ = stream.read_exact(&mut msg);
            return Err(std::io::Error::other(
                String::from_utf8_lossy(&msg).into_owned(),
            ));
        }
        return Err(std::io::Error::other("adb server returned FAIL"));
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("unexpected adb status: {:?}", String::from_utf8_lossy(&status)),
    ))
}

fn read_all_bounded(stream: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            break;
        }
        if out.len() + n > MAX_PAYLOAD_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "adb payload exceeded size limit",
            ));
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}

/// Runs a binary-safe command (`exec:<cmd>`) against `serial` via the local ADB server.
pub fn exec_raw(serial: &str, shell_cmd: &str) -> Option<std::io::Result<Vec<u8>>> {
    let addr = resolve_server_addr(
        std::env::var("ADB_SERVER_SOCKET").ok().as_deref(),
        std::env::var("ANDROID_ADB_SERVER_PORT").ok().as_deref(),
    )?;
    let mut stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).ok()?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let res = (|| {
        send_packet(&mut stream, &format!("host:transport:{serial}"))?;
        // For non-binary commands we append an exit marker so failures aren't silently ok.
        let is_binary = shell_cmd.trim_start().starts_with("screencap");
        if is_binary {
            send_packet(&mut stream, &format!("exec:{shell_cmd}"))?;
            return read_all_bounded(&mut stream);
        }
        let wrapped = format!("shell:{shell_cmd}; printf '\\n{EXIT_MARKER}%s\\n' $?");
        send_packet(&mut stream, &wrapped)?;
        let raw = read_all_bounded(&mut stream)?;
        let text = String::from_utf8_lossy(&raw);
        let (body, code) = split_exit_marker(&text);
        if code.is_some_and(|c| c != 0) {
            return Err(std::io::Error::other(format!(
                "exit {}: {}",
                code.unwrap_or(1),
                body.trim()
            )));
        }
        Ok(body.into_bytes())
    })();
    Some(res)
}

fn split_exit_marker(text: &str) -> (String, Option<i32>) {
    if let Some(idx) = text.rfind(EXIT_MARKER) {
        let code_str = text[idx + EXIT_MARKER.len()..].lines().next().unwrap_or("").trim();
        let code = code_str.parse::<i32>().ok();
        let body = text[..idx].trim_end_matches(['\r', '\n']).to_string();
        return (body, code);
    }
    (text.to_string(), None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn encodes_and_parses_adb_packets_and_addrs() {
        assert_eq!(encode_packet("host:version").unwrap(), b"000chost:version");
        assert_eq!(parse_hex_len(b"000c"), Some(12));
        assert_eq!(parse_hex_len(b"zzzz"), None);
        assert!(encode_packet(&"a".repeat(0x10000)).is_none());

        assert_eq!(
            resolve_server_addr(None, Some("5038")),
            Some(SocketAddr::from(([127, 0, 0, 1], 5038)))
        );
        assert_eq!(
            resolve_server_addr(Some("tcp:127.0.0.1:5040"), None),
            Some(SocketAddr::from(([127, 0, 0, 1], 5040)))
        );
        assert!(resolve_server_addr(Some("localfilesystem:/tmp/adb"), None).is_none());
    }

    #[test]
    fn splits_exit_marker_cleanly() {
        let (body, code) = split_exit_marker("hello\r\n__VAYU_ADB_EXIT=0\r\n");
        assert_eq!(body, "hello");
        assert_eq!(code, Some(0));
        let (body_err, code_err) = split_exit_marker("boom\n__VAYU_ADB_EXIT=127\n");
        assert_eq!(body_err, "boom");
        assert_eq!(code_err, Some(127));
    }

    #[test]
    fn talks_to_loopback_adb_wire_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut len = [0u8; 4];
            s.read_exact(&mut len).unwrap();
            let n = parse_hex_len(&len).unwrap();
            let mut buf = vec![0u8; n];
            s.read_exact(&mut buf).unwrap();
            assert_eq!(std::str::from_utf8(&buf).unwrap(), "host:transport:127.0.0.1:5555");
            s.write_all(b"OKAY").unwrap();

            s.read_exact(&mut len).unwrap();
            let n2 = parse_hex_len(&len).unwrap();
            let mut buf2 = vec![0u8; n2];
            s.read_exact(&mut buf2).unwrap();
            assert!(std::str::from_utf8(&buf2).unwrap().starts_with("shell:wm size"));
            s.write_all(b"OKAYPhysical size: 1080x2400\n__VAYU_ADB_EXIT=0\n").unwrap();
        });

        let mut stream = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).unwrap();
        send_packet(&mut stream, "host:transport:127.0.0.1:5555").unwrap();
        send_packet(&mut stream, &format!("shell:wm size; printf '\\n{EXIT_MARKER}%s\\n' $?")).unwrap();
        let raw = read_all_bounded(&mut stream).unwrap();
        let (body, code) = split_exit_marker(&String::from_utf8_lossy(&raw));
        assert_eq!(body, "Physical size: 1080x2400");
        assert_eq!(code, Some(0));
        handle.join().unwrap();
    }
}
