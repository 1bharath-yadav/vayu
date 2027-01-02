//! Secret `0600` env-file helpers, runtime/state directory resolution, and config tests.

use std::path::{Path, PathBuf};

use crate::config::Config;

/// Path to Vayu's `0600` secrets env file (`~/.config/vayu/env`), separate from `config.toml`.
pub fn env_file_path() -> PathBuf {
    Config::default_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("env")
}

fn strip_env_quotes(raw: &str) -> &str {
    let t = raw.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

pub fn read_env_file_key_at(path: &Path, name: &str) -> Option<String> {
    let raw = std::fs::read_to_string(path).ok()?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        let Some((k, v)) = body.split_once('=') else {
            continue;
        };
        if k.trim() == name {
            let val = strip_env_quotes(v);
            if !val.is_empty() {
                return Some(val.to_string());
            }
        }
    }
    None
}

pub fn set_env_file_key_at(path: &Path, name: &str, value: Option<&str>) -> std::io::Result<()> {
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid env var name"));
    }
    let clean_val = match value.map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) if v.contains('\n') || v.contains('\r') => {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "env value cannot contain newlines"));
        }
        Some(v) => Some(v),
        None => None,
    };
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    let mut replaced = false;
    for line in existing.lines() {
        let trimmed = line.trim();
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed);
        if let Some((k, _)) = body.split_once('=')
            && k.trim() == name
        {
            if let Some(v) = clean_val
                && !replaced
            {
                lines.push(format!("{name}={v}"));
                replaced = true;
            }
            continue;
        }
        lines.push(line.to_string());
    }
    if let Some(v) = clean_val
        && !replaced
    {
        lines.push(format!("{name}={v}"));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = if lines.is_empty() {
        String::new()
    } else {
        format!("{}\n", lines.join("\n"))
    };
    let tmp = path.with_extension("env.tmp");
    std::fs::write(&tmp, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Resolve an API key from process env first, then `~/.config/vayu/env` (`0600`).
pub fn resolve_api_key(names: &[&str]) -> Option<(String, &'static str)> {
    for &name in names {
        if let Ok(v) = std::env::var(name) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some((trimmed.to_string(), "env"));
            }
        }
    }
    let path = env_file_path();
    for &name in names {
        if let Some(v) = read_env_file_key_at(&path, name) {
            return Some((v, "env_file"));
        }
    }
    None
}

/// Return `"env"`, `"env_file"`, or `"unset"` without ever exposing the key value.
pub fn api_key_status(name: &str) -> &'static str {
    if std::env::var(name).is_ok_and(|v| !v.trim().is_empty()) {
        "env"
    } else if read_env_file_key_at(&env_file_path(), name).is_some() {
        "env_file"
    } else {
        "unset"
    }
}

/// Resolve any env value from process env first, then `~/.config/vayu/env` (`0600`).
pub fn resolve_env_value(names: &[&str]) -> Option<String> {
    resolve_api_key(names).map(|(v, _)| v)
}

/// Resolve the live WebSocket API key from process env or `0600` `~/.config/vayu/env` (never `config.toml` or logs).
pub fn resolve_live_api_key() -> Option<String> {
    resolve_env_value(&["VAYU_LIVE_API_KEY", "GEMINI_API_KEY"])
}

/// Resolve optional custom Gemini Live WebSocket base URL.
pub fn resolve_live_base_url() -> Option<String> {
    resolve_env_value(&["GEMINI_BASE_URL"])
}

/// Resolve OpenAI Realtime API key from process env or `0600` `~/.config/vayu/env`.
pub fn resolve_openai_api_key() -> Option<String> {
    resolve_env_value(&["OPENAI_API_KEY"])
}

/// Resolve optional custom OpenAI Realtime WebSocket base URL.
pub fn resolve_openai_base_url() -> Option<String> {
    resolve_env_value(&["OPENAI_BASE_URL"])
}

/// Resolve optional Ollama host/base URL from process env or `0600` `~/.config/vayu/env`.
pub fn resolve_ollama_base_url() -> Option<String> {
    resolve_env_value(&["OLLAMA_HOST"])
}

/// Resolve optional Sarvam AI API base URL from process env or `0600` `~/.config/vayu/env`.
pub fn resolve_sarvam_base_url() -> Option<String> {
    resolve_env_value(&["SARVAM_BASE_URL"])
}


pub fn state_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("vayu")
}

pub fn runtime_dir_from(
    xdg_runtime: Option<std::ffi::OsString>,
    tmpdir: Option<std::ffi::OsString>,
    prefix: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> PathBuf {
    for val in [xdg_runtime, tmpdir].into_iter().flatten() {
        let p = PathBuf::from(val);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    if let Some(pref) = prefix {
        let p = PathBuf::from(pref).join("tmp");
        if !p.as_os_str().is_empty() && p.is_dir() {
            return p;
        }
    }
    if let Some(h) = home {
        let p = PathBuf::from(h).join(".local/state/vayu");
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    std::env::temp_dir()
}

pub fn runtime_dir() -> PathBuf {
    runtime_dir_from(
        std::env::var_os("XDG_RUNTIME_DIR"),
        std::env::var_os("TMPDIR"),
        std::env::var_os("PREFIX"),
        std::env::var_os("HOME"),
    )
}

pub fn writable_temp_dir() -> PathBuf {
    let dir = runtime_dir();
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn runtime_socket_path() -> PathBuf {
    runtime_dir().join("vayu.sock")
}

pub fn dots_dir() -> PathBuf {
    state_dir().join("dots")
}

pub fn scratch_dir() -> PathBuf {
    state_dir().join("scratch")
}

pub fn user_core_path() -> PathBuf {
    state_dir().join("user_core.md")
}

/// Path to the paired 32-byte server bearer token (`~/.config/vayu/server.token`, mode `0600`).
pub fn server_token_path() -> PathBuf {
    Config::default_path()
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("server.token")
}

/// Load or create a 32-byte random hex token at `path` with `0600` permissions on Unix.
pub fn ensure_server_token_at(path: &Path) -> std::io::Result<String> {
    if let Ok(meta) = std::fs::symlink_metadata(path)
        && !meta.file_type().is_file()
    {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "server token path must be a regular file"));
    }
    if path == server_token_path()
        && let Some(parent) = path.parent()
    {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    if let Ok(existing) = std::fs::read_to_string(path) {
        let t = existing.trim();
        if t.len() >= 32 {
            set_private_file_permissions(path)?;
            return Ok(t.to_string());
        }
    }
    let mut bytes = [0u8; 32];
    fill_os_random(&mut bytes)?;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        if path == server_token_path() {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let mut nonce = [0u8; 8];
    fill_os_random(&mut nonce)?;
    let nonce: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
    let tmp = path.with_extension(format!("token.{nonce}.tmp"));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    use std::io::Write;
    let mut file = opts.open(&tmp)?;
    if let Err(e) = set_private_file_permissions(&tmp) {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = file.write_all(format!("{hex}\n").as_bytes()).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    drop(file);
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    set_private_file_permissions(path)?;
    Ok(hex)
}

pub(crate) fn fill_os_random(buf: &mut [u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Read;
        return std::fs::File::open("/dev/urandom")?.read_exact(buf);
    }
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        unsafe extern "system" {
            fn BCryptGenRandom(alg: *mut core::ffi::c_void, buf: *mut u8, len: u32, flags: u32) -> i32;
        }
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        let len = u32::try_from(buf.len()).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "random request too large"))?;
        let status = unsafe { BCryptGenRandom(core::ptr::null_mut(), buf.as_mut_ptr(), len, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if status == 0 { Ok(()) } else { Err(std::io::Error::other(format!("BCryptGenRandom failed: {status:#x}"))) }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = buf;
        Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "OS CSPRNG unavailable"))
    }
}

pub(crate) fn set_private_file_permissions(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(windows)]
    {
        let who = std::process::Command::new("whoami").output()?;
        if !who.status.success() {
            return Err(std::io::Error::other("could not determine current Windows account for secret ACL"));
        }
        let account = String::from_utf8_lossy(&who.stdout).trim().to_string();
        if account.is_empty() {
            return Err(std::io::Error::other("current Windows account is empty"));
        }
        let status = std::process::Command::new("icacls")
            .arg(path)
            .arg("/inheritance:r")
            .arg("/grant:r")
            .arg(format!("{account}:(F)"))
            .status()?;
        if !status.success() {
            return Err(std::io::Error::other(format!("icacls failed to protect secret file: {status}")));
        }
    }
    Ok(())
}

pub fn ensure_server_token() -> std::io::Result<String> {
    ensure_server_token_at(&server_token_path())
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WarmMode;

    #[test]
    fn parses_full_oa_compatible_config() {
        let raw = r#"
[voice]
default_backend = "omp"
duplex = true
vad = "auto"
stt_provider = "sherpa-onnx"
stt_language = "auto"

[tts]
provider = "sarvam"
sarvam_model = "bulbul:v4-flash"
sarvam_language_code = "te-IN"

[warm]
omp = "warm"
codex = "lazy"

[agents.claude]
effort = "low"
bare = true

[lease]
ttl_sec = 900
min_mem_mb = 2048

[hud]
emblem_size = 56

[stream]
enabled = true
fps = 2.0
max_keyframes = 60
"#;
        let cfg: Config = toml::from_str(raw).unwrap();
        assert_eq!(cfg.voice.duplex, true);
        assert_eq!(cfg.tts.provider, "sarvam");
        assert_eq!(cfg.warm.omp, WarmMode::Warm);
        assert_eq!(cfg.agents.claude.effort, "low");
        assert_eq!(cfg.lease.min_mem_mb, 2048);
        assert_eq!(cfg.hud.emblem_size, 56);
        assert_eq!(cfg.stream.fps, 2.0);
    }

    #[test]
    fn roundtrips_default_config_toml() {
        let cfg = Config::default();
        let text = cfg.to_toml_string();
        let parsed: Config = toml::from_str(&text).unwrap();
        assert_eq!(parsed.swarm.backend, "auto");
        assert_eq!(parsed.voice.stt_provider, "sherpa-onnx");
        assert_eq!(parsed.voice.transcript_wait_sec, 3.0);
        assert!(!parsed.live.enabled);
        assert_eq!(parsed.live.provider, "gemini");
        assert_eq!(parsed.live.model, "gemini-4-live");
        assert_eq!(parsed.live.thinking_level, "minimal");
        assert_eq!(parsed.live.max_frame_edge, 1024);
        assert_eq!(parsed.live.jpeg_quality, 75);
        assert_eq!(parsed.live.default_ttl_ms, 5000);
        assert_eq!(parsed.live.post_action_delay_ms, 200);
        assert!(!parsed.live.proactive_video);
        assert_eq!(parsed.live.duplex_mode, "half_duplex");
    }

    #[test]
    fn runtime_dir_avoids_android_data_local_tmp() {
        let p1 = runtime_dir_from(
            Some("/run/user/1000".into()),
            Some("/data/data/com.termux/files/usr/tmp".into()),
            None,
            Some("/data/data/com.termux/files/home".into()),
        );
        assert_eq!(p1, PathBuf::from("/run/user/1000"));

        let p2 = runtime_dir_from(
            None,
            Some("/data/data/com.termux/files/usr/tmp".into()),
            None,
            Some("/data/data/com.termux/files/home".into()),
        );
        assert_eq!(p2, PathBuf::from("/data/data/com.termux/files/usr/tmp"));

        let p3 = runtime_dir_from(
            None,
            None,
            None,
            Some("/data/data/com.termux/files/home".into()),
        );
        assert_eq!(p3, PathBuf::from("/data/data/com.termux/files/home/.local/state/vayu"));
    }

    #[test]
    fn env_file_key_roundtrip_update_and_clear() {
        let dir = std::env::temp_dir().join(format!("vayu-env-test-{}", std::process::id()));
        let path = dir.join("env");
        let _ = std::fs::remove_dir_all(&dir);

        assert!(set_env_file_key_at(&path, "bad-name", Some("x")).is_err());
        assert!(set_env_file_key_at(&path, "GEMINI_API_KEY", Some("a\nb")).is_err());

        set_env_file_key_at(&path, "GEMINI_API_KEY", Some("secret-one")).unwrap();
        set_env_file_key_at(&path, "SARVAM_API_KEY", Some("sarv-two")).unwrap();
        assert_eq!(read_env_file_key_at(&path, "GEMINI_API_KEY").as_deref(), Some("secret-one"));
        assert_eq!(read_env_file_key_at(&path, "SARVAM_API_KEY").as_deref(), Some("sarv-two"));

        // Update replaces existing entry in place without duplicating.
        set_env_file_key_at(&path, "GEMINI_API_KEY", Some("secret-updated")).unwrap();
        assert_eq!(read_env_file_key_at(&path, "GEMINI_API_KEY").as_deref(), Some("secret-updated"));
        let raw = std::fs::read_to_string(&path).unwrap();
        assert_eq!(raw.matches("GEMINI_API_KEY=").count(), 1);

        // Clear removes entry cleanly.
        set_env_file_key_at(&path, "GEMINI_API_KEY", None).unwrap();
        assert_eq!(read_env_file_key_at(&path, "GEMINI_API_KEY"), None);
        assert_eq!(read_env_file_key_at(&path, "SARVAM_API_KEY").as_deref(), Some("sarv-two"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn server_token_is_random_and_existing_permissions_are_repaired() {
        let dir = std::env::temp_dir().join(format!("vayu-server-token-test-{}", std::process::id()));
        let path = dir.join("server.token");
        let _ = std::fs::remove_dir_all(&dir);
        let first = ensure_server_token_at(&path).unwrap();
        assert_eq!(first.len(), 64);
        let second = ensure_server_token_at(&path).unwrap();
        assert_eq!(first, second);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert_eq!(ensure_server_token_at(&path).unwrap(), first);
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
