//! One-shot camera frame capture (V4L2/ffmpeg on Linux, `termux-camera-photo` on Android)
//! and direct Live-session file/image encoder (zero temp clutter, secret-scrubbed text).

use std::path::Path;
use std::process::{Command, Stdio};

use vayu_core::scrub::scrub_memory_text;
use vayu_core::{Result, VayuError};

const MAX_IMAGE_BYTES: u64 = 12 * 1024 * 1024;
const MAX_PASSTHROUGH_JPEG_BYTES: usize = 900 * 1024;
const MAX_TEXT_SNIPPET_CHARS: usize = 4000;
const SECRET_PATH_NEEDLES: &[&str] = &[
    ".ssh", ".aws", ".gnupg", ".env", "id_rsa", "id_ed25519",
    ".netrc", ".git-credentials", "/etc/shadow", "/etc/gshadow", "vayu/env",
];

#[derive(Debug)]
pub enum LiveFilePayload {
    Image { name: String, jpeg: Vec<u8> },
    Text { name: String, content: String, truncated: bool },
}

pub fn is_image_path(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
}

pub fn is_secret_path(path: &Path) -> bool {
    let low = path.to_string_lossy().to_ascii_lowercase();
    SECRET_PATH_NEEDLES.iter().any(|n| low.contains(n))
}

/// Auto-detect preferred webcam V4L2 device node on Linux (prefers `v4l2loopback` webcam
/// alias like `IPU6 Webcam` or `/dev/video0`, skipping dummy/metadata nodes).
#[cfg(all(target_os = "linux", any(feature = "live-ws", test)))]
pub fn pick_camera_device(override_dev: Option<&str>) -> Result<String> {
    if let Some(d) = override_dev.map(str::trim).filter(|s| !s.is_empty()) {
        if d.starts_with("/dev/video") && Path::new(d).exists() {
            return Ok(d.to_string());
        }
        return Err(VayuError::InvalidArgs(format!("invalid camera device '{d}'")));
    }
    if let Ok(out) = Command::new("v4l2-ctl")
        .arg("--list-devices")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        && out.status.success()
    {
        let txt = String::from_utf8_lossy(&out.stdout);
        if let Some(dev) = parse_preferred_v4l2_device(&txt)
            && Path::new(&dev).exists()
        {
            return Ok(dev);
        }
    }
    for cand in ["/dev/video0", "/dev/video33", "/dev/video2"] {
        if Path::new(cand).exists() {
            return Ok(cand.to_string());
        }
    }
    Err(VayuError::NotFound("no camera device found under /dev/video*".into()))
}

#[cfg(any(all(target_os = "linux", feature = "live-ws"), test))]
pub fn parse_preferred_v4l2_device(listing: &str) -> Option<String> {
    let mut header = String::new();
    let mut preferred: Option<String> = None;
    let mut fallback: Option<String> = None;
    for line in listing.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !line.starts_with('\t') && !line.starts_with("  ") {
            header = trimmed.to_ascii_lowercase();
            continue;
        }
        if !trimmed.starts_with("/dev/video") {
            continue;
        }
        if header.contains("webcam") || header.contains("camera") || header.contains("uvc") {
            if preferred.is_none() {
                preferred = Some(trimmed.to_string());
            }
        } else if !header.contains("dummy") && !header.contains("ipu6 (") && fallback.is_none() {
            fallback = Some(trimmed.to_string());
        }
    }
    preferred.or(fallback)
}

/// Capture one JPEG via GStreamer `libcamerasrc` (required for Intel IPU6 / `ov02c10` laptops
/// when no UVC or `v4l2loopback` device is loaded). Uses 12 frames so `IPASoft` auto-exposure settles.
#[cfg(all(target_os = "linux", any(feature = "live-ws", test)))]
fn capture_via_libcamera() -> Result<Vec<u8>> {
    if !vayu_core::env::has_binary("gst-launch-1.0") {
        return Err(VayuError::NotFound("gst-launch-1.0 not found (install gstreamer + gst-plugin-libcamera)".into()));
    }
    let tmp = vayu_core::config::writable_temp_dir().join(format!(
        "vayu-libcam-{}-{}.jpg",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let out = Command::new("timeout")
        .args([
            "6",
            "gst-launch-1.0",
            "-q",
            "libcamerasrc",
            "!", "identity", "eos-after=12",
            "!", "videoconvert",
            "!", "videoscale",
            "!", "video/x-raw,width=640,height=360",
            "!", "jpegenc", "quality=78",
            "!", "multifilesink",
        ])
        .arg(format!("location={}", tmp.display()))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .output()
        .map_err(|e| VayuError::Runtime(format!("libcamera gst-launch failed: {e}")))?;
    let bytes = std::fs::read(&tmp);
    let _ = std::fs::remove_file(&tmp);
    match bytes {
        Ok(b) if b.len() >= 128 => Ok(b),
        _ => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(VayuError::Runtime(if err.is_empty() {
                "libcamera returned no frame".into()
            } else {
                format!("libcamera capture failed: {err}")
            }))
        }
    }
}

/// Parse Windows `ffmpeg -f dshow -list_devices true -i dummy` stderr lines and pick the
/// first real webcam (`(video)`), preferring non-virtual cameras over OBS/virtual stubs.
#[cfg(any(all(target_os = "windows", feature = "live-ws"), test))]
pub fn parse_preferred_dshow_device(stderr: &str) -> Option<String> {
    let mut preferred: Option<String> = None;
    let mut fallback: Option<String> = None;
    for line in stderr.lines() {
        let trimmed = line.trim();
        if !trimmed.contains("(video)") || trimmed.starts_with("Alternative name") {
            continue;
        }
        let Some((_, after_q)) = trimmed.split_once('"') else { continue };
        let Some((name, _)) = after_q.split_once('"') else { continue };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let low = name.to_ascii_lowercase();
        let is_virtual = low.contains("virtual") || low.contains("obs") || low.contains("dummy");
        if !is_virtual {
            if preferred.is_none() {
                preferred = Some(name.to_string());
            }
        } else if fallback.is_none() {
            fallback = Some(name.to_string());
        }
    }
    preferred.or(fallback)
}

/// Map optional camera hints (`"front"`, `"back"`, `"0"`, `"1"`) to Android camera IDs.
#[cfg(any(all(target_os = "android", feature = "live-ws"), test))]
pub fn parse_android_camera_id(override_dev: Option<&str>) -> String {
    match override_dev.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "front" | "selfie" | "user" | "1" => "1".into(),
        "back" | "rear" | "environment" | "0" => "0".into(),
        other if !other.is_empty() && other.bytes().all(|b| b.is_ascii_digit()) => other.into(),
        _ => "0".into(),
    }
}

/// Capture one compact JPEG frame from the active camera on Linux, Windows, or Android:
/// - Linux: V4L2 UVC/loopback (`ffmpeg -f v4l2`) -> `libcamerasrc` (Intel IPU6 / `ov02c10`).
/// - Windows: DirectShow (`ffmpeg -f dshow`).
/// - Android (Termux): `termux-camera-photo` (`0` rear / `1` front fallback).
#[cfg(any(feature = "live-ws", test))]
pub fn capture_camera_jpeg(override_dev: Option<&str>) -> Result<Vec<u8>> {
    #[cfg(target_os = "linux")]
    {
        if override_dev.is_some_and(|d| d.trim().eq_ignore_ascii_case("libcamera")) {
            return capture_via_libcamera();
        }
        if override_dev.is_none()
            && let Ok(out) = Command::new("v4l2-ctl")
                .arg("--list-devices")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
            && out.status.success()
            && parse_preferred_v4l2_device(&String::from_utf8_lossy(&out.stdout)).is_none()
        {
            return capture_via_libcamera();
        }
        let v4l2_err = match pick_camera_device(override_dev) {
            Ok(dev) => {
                let out = Command::new("ffmpeg")
                    .args([
                        "-nostdin",
                        "-loglevel", "error",
                        "-f", "v4l2",
                        "-i", &dev,
                        "-frames:v", "1",
                        "-vf", "scale='min(960,iw)':-2",
                        "-q:v", "5",
                        "-f", "image2pipe",
                        "-vcodec", "mjpeg",
                        "pipe:1",
                    ])
                    .stdin(Stdio::null())
                    .output()
                    .map_err(|e| VayuError::Runtime(format!("camera ffmpeg failed: {e}")))?;
                if out.status.success() && out.stdout.len() >= 128 {
                    return Ok(out.stdout);
                }
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if err.is_empty() {
                    format!("camera capture from {dev} returned no frame")
                } else {
                    format!("camera capture failed ({dev}): {err}")
                }
            }
            Err(e) => e.to_string(),
        };
        if override_dev.is_none()
            && let Ok(b) = capture_via_libcamera()
        {
            return Ok(b);
        }
        return Err(VayuError::Runtime(v4l2_err));
    }
    #[cfg(target_os = "windows")]
    {
        if !vayu_core::env::has_binary("ffmpeg") {
            return Err(VayuError::NotFound("ffmpeg not found (install ffmpeg for Windows webcam capture)".into()));
        }
        let dev = if let Some(d) = override_dev.map(str::trim).filter(|s| !s.is_empty()) {
            if d.contains('"') || d.contains('\n') || d.contains('\r') {
                return Err(VayuError::InvalidArgs("invalid Windows camera device name".into()));
            }
            d.to_string()
        } else {
            let list = Command::new("ffmpeg")
                .args(["-nostdin", "-hide_banner", "-f", "dshow", "-list_devices", "true", "-i", "dummy"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .output()
                .map_err(|e| VayuError::Runtime(format!("dshow list_devices failed: {e}")))?;
            parse_preferred_dshow_device(&String::from_utf8_lossy(&list.stderr))
                .ok_or_else(|| VayuError::NotFound("no DirectShow webcam found".into()))?
        };
        let out = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel", "error",
                "-f", "dshow",
                "-i", &format!("video={dev}"),
                "-frames:v", "1",
                "-vf", "scale='min(960,iw)':-2",
                "-q:v", "5",
                "-f", "image2pipe",
                "-vcodec", "mjpeg",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| VayuError::Runtime(format!("camera ffmpeg failed: {e}")))?;
        if out.status.success() && out.stdout.len() >= 128 {
            return Ok(out.stdout);
        }
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(VayuError::Runtime(if err.is_empty() {
            format!("camera capture from '{dev}' returned no frame")
        } else {
            format!("camera capture failed ('{dev}'): {err}")
        }));
    }
    #[cfg(target_os = "android")]
    {
        if !vayu_core::env::has_binary("termux-camera-photo") {
            return Err(VayuError::NotFound("termux-camera-photo not found (run `pkg install termux-api` and grant Camera permission)".into()));
        }
        let primary = parse_android_camera_id(override_dev);
        let fallback = if primary == "0" { "1" } else { "0" };
        let cands: Vec<&str> = if override_dev.is_some() { vec![primary.as_str()] } else { vec![primary.as_str(), fallback] };
        let mut last_err = String::from("termux-camera-photo returned error");
        for cid in cands {
            let tmp = vayu_core::config::writable_temp_dir().join(format!(
                "vayu-cam-{}-{}.jpg",
                cid,
                std::process::id()
            ));
            let res = if vayu_core::env::has_binary("timeout") {
                Command::new("timeout")
                    .args(["8", "termux-camera-photo", "-c", cid])
                    .arg(&tmp)
                    .stdin(Stdio::null())
                    .output()
            } else {
                Command::new("termux-camera-photo")
                    .args(["-c", cid])
                    .arg(&tmp)
                    .stdin(Stdio::null())
                    .output()
            };
            let bytes = std::fs::read(&tmp);
            let _ = std::fs::remove_file(&tmp);
            match (res, bytes) {
                (Ok(out), Ok(b)) if out.status.success() && b.len() >= 128 => return Ok(b),
                (Ok(out), _) => {
                    let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    last_err = if e.is_empty() { format!("camera {cid} returned no frame") } else { e };
                }
                (Err(e), _) => last_err = format!("termux-camera-photo failed: {e}"),
            }
        }
        return Err(VayuError::Runtime(last_err));
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "android")))]
    {
        let _ = override_dev;
        Err(VayuError::Unsupported("camera capture is not supported on this platform".into()))
    }
}

/// Convert a local image file to compact JPEG bytes (`<= 1024px`) for Gemini Live video frames.
fn encode_image_jpeg(path: &Path) -> Result<Vec<u8>> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > MAX_IMAGE_BYTES {
        return Err(VayuError::InvalidArgs("image exceeds 12 MB limit".into()));
    }
    let ext = path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    if (ext == "jpg" || ext == "jpeg") && meta.len() as usize <= MAX_PASSTHROUGH_JPEG_BYTES {
        return std::fs::read(path).map_err(Into::into);
    }
    if vayu_core::env::has_binary("ffmpeg") {
        let out = Command::new("ffmpeg")
            .args([
                "-nostdin", "-loglevel", "error",
                "-i", path.to_string_lossy().as_ref(),
                "-frames:v", "1",
                "-vf", "scale='min(1024,iw)':-2",
                "-q:v", "4",
                "-f", "image2pipe",
                "-vcodec", "mjpeg",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .output()
            .map_err(|e| VayuError::Runtime(format!("image convert failed: {e}")))?;
        if out.status.success() && out.stdout.len() > 64 {
            return Ok(out.stdout);
        }
    }
    if ext == "jpg" || ext == "jpeg" {
        return std::fs::read(path).map_err(Into::into);
    }
    Err(VayuError::Runtime("cannot encode image to JPEG (install ffmpeg)".into()))
}

/// Prepare a user-selected file or image for direct injection into an active Live session.
pub fn prepare_live_file_payload(path: &Path) -> Result<LiveFilePayload> {
    if !path.is_file() {
        return Err(VayuError::NotFound(format!("file not found: {}", path.display())));
    }
    if is_secret_path(path) {
        return Err(VayuError::Denied("refusing to send sensitive credential file to Live".into()));
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    if is_image_path(path) {
        let jpeg = encode_image_jpeg(path)?;
        return Ok(LiveFilePayload::Image { name, jpeg });
    }
    let raw = std::fs::read(path)?;
    let lossy = String::from_utf8_lossy(&raw);
    let scrubbed = scrub_memory_text(&lossy).text;
    let total = scrubbed.chars().count();
    let truncated = total > MAX_TEXT_SNIPPET_CHARS;
    let content: String = if truncated {
        scrubbed.chars().take(MAX_TEXT_SNIPPET_CHARS).collect()
    } else {
        scrubbed
    };
    Ok(LiveFilePayload::Text { name, content, truncated })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_webcam_over_dummy_and_raw_ipu6_nodes() {
        let sample = "\
ipu6 (PCI:0000:00:05.0):
\t/dev/video1
\t/dev/video2

Dummy video device (0x0000) (platform:v4l2loopback-000):
\t/dev/video0

IPU6 Webcam (platform:v4l2loopback-033):
\t/dev/video33
";
        assert_eq!(parse_preferred_v4l2_device(sample).as_deref(), Some("/dev/video33"));
    }

    #[test]
    fn parses_dshow_and_android_camera_selectors() {
        let dshow = r#"
[dshow @ 000001] "OBS Virtual Camera" (video)
[dshow @ 000001]   Alternative name "@device_sw_foo"
[dshow @ 000001] "Integrated Webcam" (video)
[dshow @ 000001] "Microphone Array" (audio)
"#;
        assert_eq!(parse_preferred_dshow_device(dshow).as_deref(), Some("Integrated Webcam"));
        assert_eq!(parse_android_camera_id(Some("front")), "1");
        assert_eq!(parse_android_camera_id(Some("back")), "0");
        assert_eq!(parse_android_camera_id(None), "0");
        assert_eq!(parse_android_camera_id(Some("2")), "2");
    }

    #[test]
    fn blocks_secret_paths_and_reads_text_payload() {
        assert!(is_secret_path(Path::new("/home/user/.ssh/id_rsa")));
        assert!(is_secret_path(Path::new("/app/.env.local")));
        assert!(is_image_path(Path::new("/tmp/photo.WEBP")));
        let tmp = std::env::temp_dir().join(format!("vayu-live-file-{}.txt", std::process::id()));
        std::fs::write(&tmp, "hello live agent").unwrap();
        let pay = prepare_live_file_payload(&tmp).unwrap();
        let _ = std::fs::remove_file(&tmp);
        match pay {
            LiveFilePayload::Text { content, truncated, .. } => {
                assert_eq!(content, "hello live agent");
                assert!(!truncated);
            }
            _ => panic!("expected text payload"),
        }
    }
}
