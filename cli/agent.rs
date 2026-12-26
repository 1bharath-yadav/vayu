//! Headless agent turn runner for `vayu ask` and daemon `"prompt"` RPC.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use vayu_core::config::Config;
use vayu_core::{Result, VayuError};

pub const MAX_REPLY_CHARS: usize = 2500;
pub const SUPPORTED_AGENTS: &[&str] = &["codex", "omp", "claude", "opencode"];

/// Resolve target agent from explicit override or `cfg.voice.default_backend`.
pub fn resolve_agent(cfg: &Config, explicit: Option<&str>) -> Result<String> {
    let raw = explicit
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| cfg.voice.default_backend.trim());
    let name = if raw.is_empty() {
        "omp"
    } else {
        raw
    }
    .to_ascii_lowercase();
    if !SUPPORTED_AGENTS.contains(&name.as_str()) {
        return Err(VayuError::InvalidArgs(format!(
            "unsupported agent '{name}' (use: {})",
            SUPPORTED_AGENTS.join(", ")
        )));
    }
    Ok(name)
}

/// Build CLI arguments for a single non-interactive turn of `agent`.
pub fn build_agent_args(cfg: &Config, agent: &str, prompt: &str) -> Result<Vec<String>> {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return Err(VayuError::InvalidArgs("prompt cannot be empty".into()));
    }
    let mut args = Vec::new();
    match agent {
        "codex" => {
            args.push("exec".into());
            args.push("--skip-git-repo-check".into());
            if cfg.agents.codex.ephemeral {
                args.push("--ephemeral".into());
            }
            if !cfg.agents.codex.model.trim().is_empty() {
                args.push("--model".into());
                args.push(cfg.agents.codex.model.trim().into());
            }
            if !cfg.agents.codex.sandbox.trim().is_empty() {
                args.push("--sandbox".into());
                args.push(cfg.agents.codex.sandbox.trim().into());
            }
            for extra in &cfg.agents.codex.extra_args {
                args.push(extra.clone());
            }
            args.push(trimmed.into());
        }
        "omp" => {
            args.push("-p".into());
            if !cfg.agents.omp.model.trim().is_empty() {
                args.push(format!("--model={}", cfg.agents.omp.model.trim()));
            }
            args.push(trimmed.into());
        }
        "claude" => {
            args.push("-p".into());
            if !cfg.agents.claude.model.trim().is_empty() {
                args.push("--model".into());
                args.push(cfg.agents.claude.model.trim().into());
            }
            args.push(trimmed.into());
        }
        "opencode" => {
            args.push("run".into());
            if !cfg.agents.opencode.model.trim().is_empty() {
                args.push("--model".into());
                args.push(cfg.agents.opencode.model.trim().into());
            }
            for extra in &cfg.agents.opencode.extra_args {
                args.push(extra.clone());
            }
            args.push(trimmed.into());
        }
        other => {
            return Err(VayuError::InvalidArgs(format!(
                "unsupported agent '{other}' (use: {})",
                SUPPORTED_AGENTS.join(", ")
            )));
        }
    }
    Ok(args)
}

pub use vayu_core::env::find_binary;

/// Strip ANSI CSI and OSC escape sequences from terminal output.
pub fn strip_ansi(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += 1;
            if i < bytes.len() && bytes[i] == b'[' {
                i += 1;
                while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            } else if i < bytes.len() && bytes[i] == b']' {
                i += 1;
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
            }
            continue;
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Clean and cap an agent reply for CLI/mobile display.
pub fn clean_reply(raw: &str, max_chars: usize) -> String {
    let cleaned = strip_ansi(raw).replace('\r', "");
    let trimmed = cleaned.trim();
    let count = trimmed.chars().count();
    if count <= max_chars {
        return trimmed.to_string();
    }
    let head: String = trimmed.chars().take(max_chars).collect();
    format!("{head}\n... (truncated, {count} chars total)")
}

/// Run a single bounded headless agent turn and return `(resolved_agent, cleaned_reply)`.
pub fn run_agent_prompt(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
) -> Result<(String, String)> {
    run_agent_prompt_cancellable(cfg, agent_override, prompt, timeout_sec, None)
}

/// Run a bounded headless agent turn that can be killed promptly via `cancel`.
pub fn run_agent_prompt_cancellable(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
) -> Result<(String, String)> {
    let agent = resolve_agent(cfg, agent_override)?;
    let bin = find_binary(&agent).ok_or_else(|| {
        VayuError::NotFound(format!(
            "agent CLI '{agent}' not found on PATH (install it first or pick another agent)"
        ))
    })?;
    let args = build_agent_args(cfg, &agent, prompt)?;
    let timeout = Duration::from_secs(timeout_sec.clamp(5, 300));

    let mut child = Command::new(&bin)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| VayuError::Runtime(format!("failed to start {agent}: {e}")))?;
    wait_child_cancellable(&mut child, &agent, timeout, cancel)
}

pub(crate) fn wait_child_cancellable(
    child: &mut std::process::Child,
    agent: &str,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<(String, String)> {
    let stdout_handle = child.stdout.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf);
            buf
        })
    });
    let stderr_handle = child.stderr.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = s.read_to_end(&mut buf);
            buf
        })
    });

    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if cancel.is_some_and(|f| f.load(Ordering::Relaxed)) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(VayuError::Runtime(format!("agent '{agent}' aborted by user")));
                }
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(VayuError::Runtime(format!(
                        "agent '{agent}' timed out after {}s",
                        timeout.as_secs()
                    )));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(VayuError::Runtime(format!("wait failed for {agent}: {e}")));
            }
        }
    };

    let stdout_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    let stdout_text = clean_reply(&String::from_utf8_lossy(&stdout_bytes), MAX_REPLY_CHARS);
    let stderr_text = clean_reply(&String::from_utf8_lossy(&stderr_bytes), 600);

    if !status.success() && stdout_text.is_empty() {
        let msg = if stderr_text.is_empty() {
            format!("agent '{agent}' exited with status {status}")
        } else {
            format!("agent '{agent}' failed: {stderr_text}")
        };
        return Err(VayuError::Runtime(msg));
    }

    let reply = if !stdout_text.is_empty() {
        stdout_text
    } else if !stderr_text.is_empty() {
        stderr_text
    } else {
        "(empty response)".into()
    };
    Ok((agent.to_string(), reply))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_default_and_override_agent() {
        let mut cfg = Config::default();
        cfg.voice.default_backend = "codex".into();
        assert_eq!(resolve_agent(&cfg, None).unwrap(), "codex");
        assert_eq!(resolve_agent(&cfg, Some("OMP")).unwrap(), "omp");
        assert!(resolve_agent(&cfg, Some("unknown-bot")).is_err());
    }

    #[test]
    fn builds_expected_args_for_each_agent() {
        let mut cfg = Config::default();
        cfg.agents.codex.model = "o4-mini".into();
        cfg.agents.codex.ephemeral = true;
        assert_eq!(
            build_agent_args(&cfg, "codex", "hi").unwrap(),
            vec!["exec", "--skip-git-repo-check", "--ephemeral", "--model", "o4-mini", "hi"]
        );

        cfg.agents.omp.model = "sonnet".into();
        assert_eq!(
            build_agent_args(&cfg, "omp", "ping").unwrap(),
            vec!["-p", "--model=sonnet", "ping"]
        );

        assert_eq!(build_agent_args(&cfg, "claude", "yo").unwrap(), vec!["-p", "yo"]);
        assert_eq!(build_agent_args(&cfg, "opencode", "hey").unwrap(), vec!["run", "hey"]);
        assert!(build_agent_args(&cfg, "codex", "   ").is_err());
    }

    #[test]
    fn strips_ansi_and_truncates_replies() {
        let colored = "\x1b[32mOK\x1b[0m\r\n\x1b]0;title\x07done";
        assert_eq!(strip_ansi(colored).replace('\r', ""), "OK\ndone");
        let long = "a".repeat(50);
        let out = clean_reply(&long, 10);
        assert!(out.starts_with("aaaaaaaaaa\n"));
        assert!(out.contains("50 chars total"));
    }

    #[cfg(unix)]
    #[test]
    fn abort_flag_kills_running_child_promptly() {
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let trigger = std::sync::Arc::clone(&cancel);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            trigger.store(true, Ordering::Relaxed);
        });
        let mut child = Command::new("sleep")
            .arg("10")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let t0 = Instant::now();
        let err = wait_child_cancellable(&mut child, "sleep", Duration::from_secs(10), Some(&cancel)).unwrap_err();
        assert!(err.to_string().contains("aborted"));
        assert!(t0.elapsed() < Duration::from_secs(2));
    }
}
