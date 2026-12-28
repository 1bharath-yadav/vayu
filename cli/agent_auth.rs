//! Unified native browser OAuth helper for agent CLIs (`codex`, `claude`, `agy`).
//!
//! Verified CLI flags:
//! - `codex`:  login = `codex login`,         status = `codex login status`
//! - `claude`: login = `claude auth login`,   status = `claude auth status`
//! - `agy`:    login = `agy login`,           status = `agy login --status`

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const STATUS_TIMEOUT: Duration = Duration::from_secs(4);

pub fn supports_login(id: &str) -> bool {
    matches!(id, "codex" | "claude" | "agy")
}

pub fn login_command(id: &str) -> Option<(&'static str, &'static [&'static str])> {
    match id {
        "codex" => Some(("codex", &["login"])),
        "claude" => Some(("claude", &["auth", "login"])),
        "agy" => Some(("agy", &["login"])),
        _ => None,
    }
}

pub fn status_command(id: &str) -> Option<(&'static str, &'static [&'static str])> {
    match id {
        "codex" => Some(("codex", &["login", "status"])),
        "claude" => Some(("claude", &["auth", "status"])),
        "agy" => Some(("agy", &["login", "--status"])),
        _ => None,
    }
}

/// Checks whether the CLI reports an active cached session within `STATUS_TIMEOUT`.
pub fn is_logged_in(id: &str) -> bool {
    let Some((bin, args)) = status_command(id) else {
        return false;
    };
    let mut child = match Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    let deadline = Instant::now() + STATUS_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(40));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_only_codex_claude_and_agy() {
        for id in ["codex", "claude", "agy"] {
            assert!(supports_login(id), "{id} must support login");
            assert!(login_command(id).is_some());
            assert!(status_command(id).is_some());
        }
        for id in ["omp", "opencode", "sherpa-onnx", "ollama", ""] {
            assert!(!supports_login(id), "{id} must not expose login");
            assert!(login_command(id).is_none());
            assert!(status_command(id).is_none());
        }
    }

    #[test]
    fn uses_verified_cli_flags() {
        assert_eq!(login_command("codex"), Some(("codex", &["login"][..])));
        assert_eq!(status_command("codex"), Some(("codex", &["login", "status"][..])));
        assert_eq!(login_command("claude"), Some(("claude", &["auth", "login"][..])));
        assert_eq!(status_command("claude"), Some(("claude", &["auth", "status"][..])));
        assert_eq!(login_command("agy"), Some(("agy", &["login"][..])));
        assert_eq!(status_command("agy"), Some(("agy", &["login", "--status"][..])));
    }
}
