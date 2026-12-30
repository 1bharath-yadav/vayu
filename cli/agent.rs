//! Headless agent turn runner for `vayu ask` and daemon `"prompt"` RPC.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use vayu_core::config::Config;
use vayu_core::{Result, VayuError};

pub const MAX_REPLY_CHARS: usize = 2500;
pub const SUPPORTED_AGENTS: &[&str] = &["codex", "omp", "claude", "opencode", "agy"];

/// Compact skill + device context injected into headless agent turns so the agent
/// knows its OS, `vayu` CLI primitives, and platform app-launch commands.
#[cfg(test)]
pub fn platform_agent_preamble(platform: &str) -> String {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .unwrap_or_default();
    let skill_name = match platform {
        "android" => "vayu-android",
        "windows" => "vayu-windows",
        _ => "vayu-linux",
    };
    let skill_path = [
        format!("{home}/.agents/{skill_name}/SKILL.md"),
        format!("{home}/.agents/skills/{skill_name}/SKILL.md"),
    ]
    .into_iter()
    .find(|p| !home.is_empty() && std::path::Path::new(p).is_file())
    .unwrap_or_default();
    let skill_note = if skill_path.is_empty() {
        String::new()
    } else {
        format!("\nFull platform skill: {skill_path}")
    };
    match platform {
        "android" => format!(
            "Runtime context: you are running on Android/Termux via `vayu`. You have shell access to control this phone directly.\n\
             - Open apps: `adb -s 127.0.0.1:5555 shell monkey -p <pkg> -c android.intent.category.LAUNCHER 1` (e.g. com.whatsapp, com.android.chrome, com.google.android.youtube, com.android.settings, org.telegram.messenger, com.instagram.android, com.spotify.music) or `am start` via `rish`/`su`.\n\
             - Inspect screen: `vayu observe` (bearer-authenticated Fast AX `127.0.0.1:7880` + Tesseract OCR). Tap/type/keys: `vayu act click <x> <y>`, `vayu act type \"...\"`, `vayu act press home|back|recents|enter`.\n\
             - Always attempt the command before claiming you cannot control the device; reply concisely.{skill_note}"
        ),
        "windows" => format!(
            "Runtime context: you are running on Windows via `vayu`. Use `vayu windows`, `vayu observe`, and `vayu act` to inspect and control apps directly; reply concisely.{skill_note}"
        ),
        _ => format!(
            "Runtime context: you are running on Linux via `vayu`. Use `vayu windows`, `vayu observe`, `vayu act`, and native shell/app commands to control the desktop directly; reply concisely.{skill_note}"
        ),
    }
}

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

fn push_flag(args: &mut Vec<String>, flag: &str, val: &str) {
    let v = val.trim();
    if !v.is_empty() {
        args.push(flag.into());
        args.push(v.into());
    }
}

fn push_eq_flag(args: &mut Vec<String>, flag: &str, val: &str) {
    let v = val.trim();
    if !v.is_empty() {
        args.push(format!("{flag}={v}"));
    }
}

fn push_extra(args: &mut Vec<String>, extra: &[String]) {
    for raw in extra {
        let t = raw.trim();
        if !t.is_empty() {
            args.push(t.into());
        }
    }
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
            let c = &cfg.agents.codex;
            args.push("exec".into());
            args.push("--skip-git-repo-check".into());
            if c.ephemeral { args.push("--ephemeral".into()); }
            push_flag(&mut args, "--model", &c.model);
            // gpt-6-luna rejects `--effort minimal` with HTTP 400; map it to `low`.
            let codex_effort = if c.effort.trim().eq_ignore_ascii_case("minimal") {
                "low"
            } else {
                c.effort.as_str()
            };
            push_flag(&mut args, "--effort", codex_effort);
            push_flag(&mut args, "--service-tier", &c.service_tier);
            push_flag(&mut args, "--sandbox", &c.sandbox);
            push_flag(&mut args, "--web-search", &c.web_search);
            push_flag(&mut args, "--reasoning-summary", &c.reasoning_summary);
            push_flag(&mut args, "--verbosity", &c.verbosity);
            push_flag(&mut args, "--profile", &c.profile);
            if c.bypass_approvals_and_sandbox {
                args.push("--dangerously-bypass-approvals-and-sandbox".into());
            } else if c.approve_for_me {
                args.push("--approve-for-me".into());
            }
            if c.no_read_memories { args.push("--no-read-memories".into()); }
            if c.no_subagents { args.push("--no-subagents".into()); }
            if c.oss { args.push("--oss".into()); }
            push_flag(&mut args, "--local-provider", &c.local_provider);
            push_extra(&mut args, &c.extra_args);
            args.push(trimmed.into());
        }
        "omp" => {
            let c = &cfg.agents.omp;
            args.push("-p".into());
            push_eq_flag(&mut args, "--model", &c.model);
            push_eq_flag(&mut args, "--thinking", &c.thinking);
            push_eq_flag(&mut args, "--profile", &c.profile);
            push_eq_flag(&mut args, "--service-tier", &c.service_tier);
            push_eq_flag(&mut args, "--tools", &c.tools);
            push_eq_flag(&mut args, "--approval-mode", &c.approval_mode);
            if c.auto_approve { args.push("--auto-approve".into()); }
            if c.no_context_files { args.push("--no-context-files".into()); }
            if c.no_rules { args.push("--no-rules".into()); }
            if c.no_skills { args.push("--no-skills".into()); }
            if c.no_judge { args.push("--no-judge".into()); }
            if c.no_spotlight { args.push("--no-spotlight".into()); }
            if c.print_thoughts { args.push("--print-thoughts".into()); }
            if c.no_session { args.push("--no-session".into()); }
            push_eq_flag(&mut args, "--max-time", &c.max_time);
            push_eq_flag(&mut args, "--max-cost", &c.max_cost);
            push_eq_flag(&mut args, "--session-dir", &c.session_dir);
            for dir in &c.add_dirs {
                push_eq_flag(&mut args, "--add-dir", dir);
            }
            push_extra(&mut args, &c.extra_args);
            args.push(trimmed.into());
        }
        "claude" => {
            let c = &cfg.agents.claude;
            args.push("-p".into());
            push_flag(&mut args, "--model", &c.model);
            push_flag(&mut args, "--fallback-model", &c.fallback_model);
            push_flag(&mut args, "--effort", &c.effort);
            push_flag(&mut args, "--permission-mode", &c.permission_mode);
            if c.dangerously_skip_permissions { args.push("--dangerously-skip-permissions".into()); }
            if c.bare { args.push("--bare".into()); }
            if c.disable_slash_commands { args.push("--disable-slash-commands".into()); }
            if c.no_session_persistence { args.push("--no-session-persistence".into()); }
            push_flag(&mut args, "--max-budget-usd", &c.max_budget_usd);
            push_flag(&mut args, "--append-system-prompt", &c.append_system_prompt);
            push_eq_flag(&mut args, "--tools", &c.tools);
            if !c.allowed_tools.is_empty() {
                let joined = c.allowed_tools.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(",");
                push_eq_flag(&mut args, "--allowedTools", &joined);
            }
            if !c.disallowed_tools.is_empty() {
                let joined = c.disallowed_tools.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(",");
                push_eq_flag(&mut args, "--disallowedTools", &joined);
            }
            for dir in &c.add_dirs {
                push_flag(&mut args, "--add-dir", dir);
            }
            push_extra(&mut args, &c.extra_args);
            args.push(trimmed.into());
        }
        "opencode" => {
            let c = &cfg.agents.opencode;
            args.push("run".into());
            push_flag(&mut args, "--model", &c.model);
            let chosen_agent = if !c.agent.trim().is_empty() { &c.agent } else { &c.mode };
            push_flag(&mut args, "--agent", chosen_agent);
            push_flag(&mut args, "--format", &c.format);
            push_flag(&mut args, "--log-level", &c.log_level);
            if c.auto_approve { args.push("--auto".into()); }
            if c.thinking { args.push("--thinking".into()); }
            if c.archived { args.push("--archived".into()); }
            if c.standalone { args.push("--standalone".into()); }
            if c.worktree { args.push("--worktree".into()); }
            push_extra(&mut args, &c.extra_args);
            args.push(trimmed.into());
        }
        "agy" => {
            let c = &cfg.agents.agy;
            push_flag(&mut args, "--model", &c.model);
            push_flag(&mut args, "--effort", &c.effort);
            push_flag(&mut args, "--mode", &c.mode);
            if c.dangerously_skip_permissions { args.push("--dangerously-skip-permissions".into()); }
            if c.sandbox { args.push("--sandbox".into()); }
            push_flag(&mut args, "--output-format", &c.output_format);
            push_flag(&mut args, "--print-timeout", &c.print_timeout);
            if c.disable_slash_commands { args.push("--disable-slash-commands".into()); }
            if c.no_server { args.push("--no-server".into()); }
            push_flag(&mut args, "--project", &c.project);
            push_flag(&mut args, "--agent", &c.agent);
            for dir in &c.add_dirs {
                push_flag(&mut args, "--add-dir", dir);
            }
            push_extra(&mut args, &c.extra_args);
            args.push("-p".into());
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
    cwd: Option<&std::path::Path>,
) -> Result<(String, String)> {
    run_agent_prompt_cancellable(cfg, agent_override, prompt, timeout_sec, None, cwd)
}

/// Run a bounded headless agent turn that can be killed promptly via `cancel` and optional `cwd`.
pub fn run_agent_prompt_cancellable(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    cwd: Option<&std::path::Path>,
) -> Result<(String, String)> {
    run_agent_prompt_with_env(cfg, agent_override, prompt, timeout_sec, cancel, cwd, None)
}

/// Run a bounded headless agent turn with optional `cwd`, `VAYU_CHAT_SCRATCH_DIR`, and `extra_env`.
#[allow(clippy::too_many_arguments)]
pub fn run_agent_prompt_with_env(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    cwd: Option<&std::path::Path>,
    scratch_dir: Option<&std::path::Path>,
) -> Result<(String, String)> {
    run_agent_prompt_with_dot_env(cfg, agent_override, prompt, timeout_sec, cancel, cwd, scratch_dir, None, None)
}

/// Run a bounded headless agent turn exporting `VAYU_DOT_ID` and `VAYU_DOT_WORKSPACE` when set.
#[allow(clippy::too_many_arguments)]
pub fn run_agent_prompt_with_dot_env(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    cwd: Option<&std::path::Path>,
    scratch_dir: Option<&std::path::Path>,
    dot_id: Option<&str>,
    dot_workspace: Option<&std::path::Path>,
) -> Result<(String, String)> {
    run_agent_prompt_with_dot_env_stream(
        cfg, agent_override, prompt, timeout_sec, cancel, cwd, scratch_dir, dot_id, dot_workspace, None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_agent_prompt_with_dot_env_stream(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    cwd: Option<&std::path::Path>,
    scratch_dir: Option<&std::path::Path>,
    dot_id: Option<&str>,
    dot_workspace: Option<&std::path::Path>,
    on_chunk: Option<std::sync::Arc<dyn Fn(&str) + Send + Sync>>,
) -> Result<(String, String)> {
    let on_event = on_chunk.map(|cb| {
        std::sync::Arc::new(move |ev: crate::agent_stream::AgentEvent| {
            if let crate::agent_stream::AgentEvent::Chunk(txt) = ev {
                cb(&txt);
            }
        }) as crate::agent_stream::EventSink
    });
    run_agent_prompt_with_dot_env_events(
        cfg, agent_override, prompt, timeout_sec, cancel, cwd, scratch_dir, dot_id, dot_workspace, on_event,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_agent_prompt_with_dot_env_events(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    cwd: Option<&std::path::Path>,
    scratch_dir: Option<&std::path::Path>,
    dot_id: Option<&str>,
    dot_workspace: Option<&std::path::Path>,
    on_event: Option<crate::agent_stream::EventSink>,
) -> Result<(String, String)> {
    run_agent_prompt_with_bridge(
        cfg,
        agent_override,
        prompt,
        timeout_sec,
        cancel,
        cwd,
        scratch_dir,
        dot_id,
        dot_workspace,
        None,
        on_event,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_agent_prompt_with_bridge(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    cwd: Option<&std::path::Path>,
    scratch_dir: Option<&std::path::Path>,
    dot_id: Option<&str>,
    dot_workspace: Option<&std::path::Path>,
    session_id: Option<&str>,
    on_event: Option<crate::agent_stream::EventSink>,
    on_approval: Option<crate::agent_permissions::ApprovalHandler>,
) -> Result<(String, String)> {
    run_agent_prompt_inner(
        cfg,
        agent_override,
        prompt,
        timeout_sec,
        cancel,
        cwd,
        scratch_dir,
        dot_id,
        dot_workspace,
        session_id,
        on_event,
        on_approval,
        false,
    )
}

/// Run a cold headless agent turn bypassing the warm pool so per-live-session overrides
/// (`model`, `effort`/`thinking`, `fast`, `extra_args`) always take effect without leaking into chat.
pub fn run_agent_prompt_cold_events(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    on_event: Option<crate::agent_stream::EventSink>,
) -> Result<(String, String)> {
    run_agent_prompt_inner(cfg, agent_override, prompt, timeout_sec, cancel, None, None, None, None, None, on_event, None, true)
}

#[allow(clippy::too_many_arguments)]
fn run_agent_prompt_inner(
    cfg: &Config,
    agent_override: Option<&str>,
    prompt: &str,
    timeout_sec: u64,
    cancel: Option<&AtomicBool>,
    cwd: Option<&std::path::Path>,
    scratch_dir: Option<&std::path::Path>,
    dot_id: Option<&str>,
    dot_workspace: Option<&std::path::Path>,
    session_id: Option<&str>,
    on_event: Option<crate::agent_stream::EventSink>,
    on_approval: Option<crate::agent_permissions::ApprovalHandler>,
    bypass_pool: bool,
) -> Result<(String, String)> {
    let agent = resolve_agent(cfg, agent_override)?;
    if !bypass_pool
        && let Some(warm_res) = crate::agent_pool::try_run_warm_turn(
            cfg,
            &agent,
            prompt,
            timeout_sec,
            cancel,
            cwd,
            on_event.as_ref(),
            on_approval.as_ref(),
        )
    {
        return warm_res;
    }
    let on_chunk = on_event.map(|sink| {
        std::sync::Arc::new(move |txt: &str| {
            sink(crate::agent_stream::AgentEvent::Chunk(txt.to_string()));
        }) as std::sync::Arc<dyn Fn(&str) + Send + Sync>
    });
    let bin = find_binary(&agent).ok_or_else(|| {
        VayuError::NotFound(format!(
            "agent CLI '{agent}' not found on PATH (install it first or pick another agent)"
        ))
    })?;
    let args = build_agent_args(cfg, &agent, prompt)?;
    let timeout = Duration::from_secs(timeout_sec.clamp(5, 300));

    let mut cmd = Command::new(&bin);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::agent_stream::configure_process_group(&mut cmd);
    if let Some(dir) = cwd.filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    }
    if let Some(sd) = scratch_dir {
        let _ = std::fs::create_dir_all(sd);
        cmd.env("VAYU_CHAT_SCRATCH_DIR", sd);
    }
    if let Some(id) = dot_id.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.env("VAYU_DOT_ID", id);
    }
    if let Some(ws) = dot_workspace {
        let _ = std::fs::create_dir_all(ws);
        cmd.env("VAYU_DOT_WORKSPACE", ws);
    }
    if let Some(sid) = session_id.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.env("VAYU_SESSION_ID", sid);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| VayuError::Runtime(format!("failed to start {agent}: {e}")))?;
    wait_child_cancellable_stream(&mut child, &agent, timeout, cancel, on_chunk)
}

#[cfg(test)]
pub(crate) fn wait_child_cancellable(
    child: &mut std::process::Child,
    agent: &str,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
) -> Result<(String, String)> {
    wait_child_cancellable_stream(child, agent, timeout, cancel, None)
}

#[allow(dead_code)]
pub(crate) fn wait_child_cancellable_stream(
    child: &mut std::process::Child,
    agent: &str,
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    on_chunk: Option<std::sync::Arc<dyn Fn(&str) + Send + Sync>>,
) -> Result<(String, String)> {
    let stdout_handle = child.stdout.take().map(|mut s| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 1024];
            while let Ok(n) = s.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(cb) = &on_chunk {
                    let txt = String::from_utf8_lossy(&chunk[..n]);
                    cb(&txt);
                }
            }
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
                    crate::agent_stream::kill_child_group(child);
                    return Err(VayuError::Runtime(format!("agent '{agent}' aborted by user")));
                }
                if start.elapsed() >= timeout {
                    crate::agent_stream::kill_child_group(child);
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
        assert_eq!(resolve_agent(&cfg, Some("AGY")).unwrap(), "agy");
        assert!(resolve_agent(&cfg, Some("unknown-bot")).is_err());
    }

    #[test]
    fn builds_expected_args_for_each_agent() {
        let mut cfg = Config::default();
        cfg.agents.codex.model = "o4-mini".into();
        cfg.agents.codex.effort = "high".into();
        cfg.agents.codex.ephemeral = true;
        cfg.agents.codex.web_search = "live".into();
        cfg.agents.codex.approve_for_me = true;
        cfg.agents.codex.no_subagents = true;
        assert_eq!(
            build_agent_args(&cfg, "codex", "hi").unwrap(),
            vec![
                "exec", "--skip-git-repo-check", "--ephemeral",
                "--model", "o4-mini", "--effort", "high",
                "--web-search", "live", "--approve-for-me", "--no-subagents", "hi",
            ]
        );

        cfg.agents.omp.model = "sonnet".into();
        cfg.agents.omp.thinking = "medium".into();
        cfg.agents.omp.approval_mode = "write".into();
        cfg.agents.omp.no_skills = true;
        cfg.agents.omp.max_cost = "1.50".into();
        assert_eq!(
            build_agent_args(&cfg, "omp", "ping").unwrap(),
            vec![
                "-p", "--model=sonnet", "--thinking=medium",
                "--approval-mode=write", "--no-skills", "--max-cost=1.50", "ping",
            ]
        );

        cfg.agents.claude.effort = "low".into();
        cfg.agents.claude.permission_mode = "acceptEdits".into();
        cfg.agents.claude.no_session_persistence = true;
        cfg.agents.claude.tools = "Bash,Read".into();
        cfg.agents.claude.allowed_tools = vec!["Bash".into(), "Read".into()];
        assert_eq!(
            build_agent_args(&cfg, "claude", "yo").unwrap(),
            vec![
                "-p", "--effort", "low", "--permission-mode", "acceptEdits",
                "--no-session-persistence", "--tools=Bash,Read", "--allowedTools=Bash,Read", "yo",
            ]
        );

        cfg.agents.opencode.agent = "build".into();
        cfg.agents.opencode.thinking = true;
        cfg.agents.opencode.auto_approve = true;
        cfg.agents.opencode.format = "json".into();
        assert_eq!(
            build_agent_args(&cfg, "opencode", "hey").unwrap(),
            vec!["run", "--agent", "build", "--format", "json", "--auto", "--thinking", "hey"]
        );

        cfg.agents.agy.model = "Gemini Helium (High)".into();
        cfg.agents.agy.effort = "high".into();
        cfg.agents.agy.mode = "accept-edits".into();
        cfg.agents.agy.sandbox = true;
        cfg.agents.agy.output_format = "text".into();
        cfg.agents.agy.print_timeout = "120s".into();
        cfg.agents.agy.no_server = true;
        assert_eq!(
            build_agent_args(&cfg, "agy", "hello").unwrap(),
            vec![
                "--model", "Gemini Helium (High)", "--effort", "high", "--mode", "accept-edits",
                "--sandbox", "--output-format", "text", "--print-timeout", "120s",
                "--no-server", "-p", "hello",
            ]
        );

        assert!(build_agent_args(&cfg, "codex", "   ").is_err());

        // Codex gpt-6-luna rejects `--effort minimal` (HTTP 400); verify it maps to `low`.
        let mut min_cfg = Config::default();
        min_cfg.agents.codex.effort = "minimal".into();
        let min_args = build_agent_args(&min_cfg, "codex", "hi").unwrap();
        assert!(!min_args.iter().any(|a| a == "minimal"));
        assert!(min_args.windows(2).any(|w| w == ["--effort", "low"]));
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

    #[test]
    fn platform_preamble_includes_os_controls() {
        let android = platform_agent_preamble("android");
        assert!(android.contains("com.whatsapp"));
        assert!(android.contains("vayu observe"));
        let linux = platform_agent_preamble("linux");
        assert!(linux.contains("Linux"));
        let win = platform_agent_preamble("windows");
        assert!(win.contains("Windows"));
    }
}
