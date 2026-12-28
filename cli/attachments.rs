//! Orca-style attachment staging (clipboard PNG, large-text scratch files, raw upload)
//! and bounded workspace file listing for `@path` autocomplete.

use std::path::{Component, Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use vayu_core::{Result, VayuError};

use crate::sessions::AttachmentRef;

const MAX_UPLOAD_BYTES: usize = 16 * 1024 * 1024;
const MAX_LIST_FILES: usize = 60;
const MAX_LIST_DEPTH: usize = 3;

fn stamp_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn sanitize_filename(raw: &str, fallback: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(fallback);
    let cleaned: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        fallback.to_string()
    } else {
        cleaned.chars().take(96).collect()
    }
}

pub fn session_scratch_dir(session_id: &str) -> PathBuf {
    let safe = sanitize_filename(session_id, "default");
    vayu_core::config::state_dir()
        .join("sessions")
        .join(safe)
        .join("scratch")
}

pub fn session_attachments_dir(session_id: &str) -> PathBuf {
    let safe = sanitize_filename(session_id, "default");
    vayu_core::config::state_dir()
        .join("sessions")
        .join(safe)
        .join("attachments")
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| VayuError::Runtime(format!("create dir {}: {e}", parent.display())))?;
    }
    std::fs::write(path, bytes)
        .map_err(|e| VayuError::Runtime(format!("write {}: {e}", path.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Capture clipboard PNG via `wl-paste` (Wayland) or `xclip` (X11) into `$TMPDIR/vayu-paste-<ts>.png`.
pub fn stage_clipboard_image() -> Result<AttachmentRef> {
    let png_bytes = read_clipboard_png()?;
    if png_bytes.is_empty() {
        return Err(VayuError::NotFound("no image found in clipboard".into()));
    }
    if png_bytes.len() > MAX_UPLOAD_BYTES {
        return Err(VayuError::InvalidArgs("clipboard image exceeds 16 MiB limit".into()));
    }
    let name = format!("vayu-paste-{}.png", stamp_ms());
    let path = std::env::temp_dir().join(&name);
    write_private_file(&path, &png_bytes)?;
    Ok(AttachmentRef {
        name,
        path: path.to_string_lossy().into_owned(),
        mime: "image/png".into(),
        bytes: png_bytes.len() as u64,
    })
}

#[cfg(target_os = "linux")]
fn read_clipboard_png() -> Result<Vec<u8>> {
    if let Ok(out) = Command::new("wl-paste")
        .args(["--type", "image/png", "--no-newline"])
        .output()
        && out.status.success()
        && !out.stdout.is_empty()
    {
        return Ok(out.stdout);
    }
    if let Ok(out) = Command::new("xclip")
        .args(["-selection", "clipboard", "-t", "image/png", "-o"])
        .output()
        && out.status.success()
        && !out.stdout.is_empty()
    {
        return Ok(out.stdout);
    }
    Err(VayuError::NotFound(
        "clipboard has no PNG image (requires wl-paste or xclip)".into(),
    ))
}

#[cfg(not(target_os = "linux"))]
fn read_clipboard_png() -> Result<Vec<u8>> {
    Err(VayuError::Unsupported("clipboard image staging is currently Linux-only".into()))
}

/// Captures a quick screenshot into a private temp PNG (`0600`) for desktop composer attachments.
pub fn stage_screen_capture() -> Result<AttachmentRef> {
    #[cfg(target_os = "linux")]
    {
        let out = Command::new("grim")
            .arg("-")
            .output()
            .map_err(|e| VayuError::Unsupported(format!("grim unavailable: {e}")))?;
        if !out.status.success() || out.stdout.is_empty() {
            return Err(VayuError::Unsupported("screen capture returned empty output".into()));
        }
        let path = std::env::temp_dir().join(format!("vayu-capture-{}.png", stamp_ms()));
        write_private_file(&path, &out.stdout)?;
        return Ok(AttachmentRef {
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "capture.png".into()),
            path: path.to_string_lossy().into_owned(),
            mime: "image/png".into(),
            bytes: out.stdout.len() as u64,
        });
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(VayuError::Unsupported("screen capture attachment is only supported on Linux desktop".into()))
    }
}

/// Materialize large pasted text into the session scratch directory so giant pastes stay out of draft strings.
pub fn stage_large_text(session_id: &str, text: &str, name_hint: Option<&str>) -> Result<AttachmentRef> {
    if text.is_empty() {
        return Err(VayuError::InvalidArgs("pasted text is empty".into()));
    }
    let bytes = text.as_bytes();
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(VayuError::InvalidArgs("pasted text exceeds 16 MiB limit".into()));
    }
    let default_name = format!("paste-{}.txt", stamp_ms());
    let name = name_hint
        .map(|s| sanitize_filename(s, &default_name))
        .unwrap_or(default_name);
    let path = session_scratch_dir(session_id).join(&name);
    write_private_file(&path, bytes)?;
    Ok(AttachmentRef {
        name,
        path: path.to_string_lossy().into_owned(),
        mime: "text/plain".into(),
        bytes: bytes.len() as u64,
    })
}

/// Materialize a base64-encoded upload into the session attachment store (rejects path traversal).
pub fn stage_upload_bytes(session_id: &str, raw_name: &str, mime: &str, data_b64: &str) -> Result<AttachmentRef> {
    let bytes = decode_base64(data_b64.trim())
        .map_err(|e| VayuError::InvalidArgs(format!("invalid base64 attachment: {e}")))?;
    if bytes.is_empty() {
        return Err(VayuError::InvalidArgs("attachment payload is empty".into()));
    }
    if bytes.len() > MAX_UPLOAD_BYTES {
        return Err(VayuError::InvalidArgs("attachment exceeds 16 MiB limit".into()));
    }
    let name = sanitize_filename(raw_name, &format!("upload-{}.bin", stamp_ms()));
    let path = session_attachments_dir(session_id).join(&name);
    write_private_file(&path, &bytes)?;
    Ok(AttachmentRef {
        name,
        path: path.to_string_lossy().into_owned(),
        mime: if mime.trim().is_empty() { "application/octet-stream".into() } else { mime.trim().to_string() },
        bytes: bytes.len() as u64,
    })
}

/// Minimal zero-dep RFC 4648 base64 decoder.
pub(crate) fn decode_base64(input: &str) -> std::result::Result<Vec<u8>, &'static str> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return Err("length must be multiple of 4");
    }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for chunk in clean.chunks_exact(4) {
        let a = val(chunk[0]).ok_or("bad byte")?;
        let b = val(chunk[1]).ok_or("bad byte")?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] != b'=' {
            let c = val(chunk[2]).ok_or("bad byte")?;
            out.push((b << 4) | (c >> 2));
            if chunk[3] != b'=' {
                let d = val(chunk[3]).ok_or("bad byte")?;
                out.push((c << 6) | d);
            }
        }
    }
    Ok(out)
}

fn should_skip_dir(name: &str) -> bool {
    matches!(name, ".git" | "target" | "node_modules" | ".next" | "build" | "dist" | "__pycache__")
}

fn walk_files(root: &Path, dir: &Path, depth: usize, needle: &str, out: &mut Vec<String>) {
    if depth > MAX_LIST_DEPTH || out.len() >= MAX_LIST_FILES {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return; };
    for entry in rd.flatten() {
        if out.len() >= MAX_LIST_FILES {
            break;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() && should_skip_dir(&name) {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else { continue; };
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if needle.is_empty() || rel_str.to_ascii_lowercase().contains(needle) {
            out.push(if path.is_dir() { format!("{rel_str}/") } else { rel_str.clone() });
        }
        if path.is_dir() && !name.starts_with('.') {
            walk_files(root, &path, depth + 1, needle, out);
        }
    }
}

/// Bounded file/folder listing for `@path` mention autocomplete inside the composer.
pub fn list_workspace_files(cwd: Option<&Path>, query: &str) -> Value {
    let root = cwd
        .filter(|p| p.is_dir() && !p.components().any(|c| matches!(c, Component::ParentDir)))
        .map(Path::to_path_buf)
        .unwrap_or_else(|| {
            std::env::var_os("HOME")
                .or_else(|| std::env::var_os("USERPROFILE"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
        });
    let needle = query.trim().trim_start_matches('@').to_ascii_lowercase();
    let mut files = Vec::new();
    walk_files(&root, &root, 0, &needle, &mut files);
    files.sort();
    json!({
        "root": root.display().to_string(),
        "files": files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_and_base64_and_list_files_work() {
        assert_eq!(sanitize_filename("../../evil name!.png", "x.png"), "evilname.png");
        assert_eq!(decode_base64("aGVsbG8=").unwrap(), b"hello");

        let tmp = std::env::temp_dir().join(format!("vayu-att-test-{}", stamp_ms()));
        std::fs::create_dir_all(tmp.join("src")).unwrap();
        std::fs::write(tmp.join("src/main.rs"), "fn main() {}").unwrap();
        std::fs::create_dir_all(tmp.join("target")).unwrap();
        std::fs::write(tmp.join("target/ignored.rs"), "").unwrap();

        let res = list_workspace_files(Some(&tmp), "main");
        let arr = res["files"].as_array().unwrap();
        assert!(arr.iter().any(|v| v.as_str() == Some("src/main.rs")));
        assert!(!arr.iter().any(|v| v.as_str().unwrap_or("").contains("target")));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
