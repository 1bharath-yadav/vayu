//! Zero-dependency tmux fallback backend for Vayu swarm workers.

use std::path::Path;
use std::process::Command;

use vayu_core::{Result, VayuError};

/// Default tmux session name holding Vayu swarm worker windows.
pub const DEFAULT_SESSION: &str = "vayu-swarm";

/// Builds args for `tmux new-session -d -s <session> [-c <cwd>]`.
pub fn new_session_args(session: &str, cwd: Option<&Path>) -> Vec<String> {
    let mut args = vec!["new-session".into(), "-d".into(), "-s".into(), session.into()];
    if let Some(dir) = cwd {
        args.push("-c".into());
        args.push(dir.to_string_lossy().into_owned());
    }
    args
}

/// Builds args for `tmux new-window -d -P -F "#{pane_id}" -t <session> -n <name> -c <cwd> [cmd]`.
pub fn spawn_args(session: &str, name: &str, cwd: &Path, cmd: &str) -> Vec<String> {
    let mut args = vec![
        "new-window".into(),
        "-d".into(),
        "-P".into(),
        "-F".into(),
        "#{pane_id}".into(),
        "-t".into(),
        session.into(),
        "-n".into(),
        name.into(),
        "-c".into(),
        cwd.to_string_lossy().into_owned(),
    ];
    if !cmd.trim().is_empty() {
        args.push(cmd.to_string());
    }
    args
}

/// Builds args for `tmux capture-pane -p -t <target> -S -<lines>`.
pub fn peek_args(target: &str, lines: usize) -> Vec<String> {
    vec![
        "capture-pane".into(),
        "-p".into(),
        "-t".into(),
        target.into(),
        "-S".into(),
        format!("-{lines}"),
    ]
}

/// Builds args for `tmux send-keys -t <target> -l -- <text>`.
pub fn send_text_args(target: &str, text: &str) -> Vec<String> {
    vec![
        "send-keys".into(),
        "-t".into(),
        target.into(),
        "-l".into(),
        "--".into(),
        text.into(),
    ]
}

/// Builds args for `tmux send-keys -t <target> <keys...>`.
pub fn send_keys_args(target: &str, keys: &[&str]) -> Vec<String> {
    let mut args = vec!["send-keys".into(), "-t".into(), target.into()];
    args.extend(keys.iter().map(|k| (*k).to_string()));
    args
}

/// Builds args for `tmux kill-window -t <target>`.
pub fn stop_args(target: &str) -> Vec<String> {
    vec!["kill-window".into(), "-t".into(), target.into()]
}

/// Builds args for `tmux list-windows -t <session> -F "#{window_index}:#{window_name}:#{pane_id}"`.
pub fn list_windows_args(session: &str) -> Vec<String> {
    vec![
        "list-windows".into(),
        "-t".into(),
        session.into(),
        "-F".into(),
        "#{window_index}:#{window_name}:#{pane_id}".into(),
    ]
}

fn run_tmux(args: &[String]) -> Result<String> {
    let output = Command::new("tmux")
        .args(args)
        .output()
        .map_err(|e| VayuError::Runtime(format!("failed to run tmux: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.trim();
        return Err(VayuError::Runtime(if msg.is_empty() {
            format!("tmux {:?} exited with {}", args.first(), output.status)
        } else {
            format!("tmux error: {msg}")
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim_end().to_string())
}

/// Returns true if the `tmux` executable is available on `PATH`.
pub fn is_available() -> bool {
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    let bin = if cfg!(windows) { "tmux.exe" } else { "tmux" };
    std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file())
}

/// Ensures the named detached tmux session exists.
pub fn ensure_session(session: &str, cwd: Option<&Path>) -> Result<()> {
    let has = Command::new("tmux")
        .args(["has-session", "-t", session])
        .output();
    if let Ok(out) = has
        && out.status.success()
    {
        return Ok(());
    }
    let _ = run_tmux(&new_session_args(session, cwd))?;
    Ok(())
}

/// Spawns a detached tmux window in `session` and returns the created pane ID.
pub fn spawn(session: &str, name: &str, cwd: &Path, cmd: &str) -> Result<String> {
    if name.trim().is_empty() {
        return Err(VayuError::InvalidArgs("tmux window name must not be empty".into()));
    }
    ensure_session(session, Some(cwd))?;
    let pane_id = run_tmux(&spawn_args(session, name, cwd, cmd))?;
    if pane_id.is_empty() {
        Ok(format!("{session}:{name}"))
    } else {
        Ok(pane_id)
    }
}

/// Captures the last `lines` lines from a tmux pane or window target.
pub fn peek(target: &str, lines: usize) -> Result<String> {
    run_tmux(&peek_args(target, lines))
}

/// Sends literal text to a tmux target.
pub fn send_text(target: &str, text: &str) -> Result<()> {
    let _ = run_tmux(&send_text_args(target, text))?;
    Ok(())
}

/// Sends key names (e.g. `["Enter"]`, `["C-c"]`) to a tmux target.
pub fn send_keys(target: &str, keys: &[&str]) -> Result<()> {
    let _ = run_tmux(&send_keys_args(target, keys))?;
    Ok(())
}

/// Stops/kills a tmux window or pane target.
pub fn stop(target: &str) -> Result<()> {
    let _ = run_tmux(&stop_args(target))?;
    Ok(())
}

/// Lists windows inside `session` formatted as `<index>:<name>:<pane_id>`.
pub fn list_windows(session: &str) -> Result<Vec<String>> {
    let out = run_tmux(&list_windows_args(session))?;
    if out.is_empty() {
        return Ok(Vec::new());
    }
    Ok(out.lines().map(ToOwned::to_owned).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_arg_builders_match_expected_flags() {
        assert_eq!(
            new_session_args("vayu-swarm", Some(Path::new("/tmp/repo"))),
            vec!["new-session", "-d", "-s", "vayu-swarm", "-c", "/tmp/repo"]
        );
        assert_eq!(
            spawn_args("vayu-swarm", "w1", Path::new("/tmp/wt"), "omp"),
            vec![
                "new-window",
                "-d",
                "-P",
                "-F",
                "#{pane_id}",
                "-t",
                "vayu-swarm",
                "-n",
                "w1",
                "-c",
                "/tmp/wt",
                "omp",
            ]
        );
        assert_eq!(
            spawn_args("vayu-swarm", "w1", Path::new("/tmp/wt"), ""),
            vec![
                "new-window",
                "-d",
                "-P",
                "-F",
                "#{pane_id}",
                "-t",
                "vayu-swarm",
                "-n",
                "w1",
                "-c",
                "/tmp/wt",
            ]
        );
        assert_eq!(
            peek_args("%3", 80),
            vec!["capture-pane", "-p", "-t", "%3", "-S", "-80"]
        );
        assert_eq!(
            send_text_args("%3", "hello"),
            vec!["send-keys", "-t", "%3", "-l", "--", "hello"]
        );
        assert_eq!(
            send_keys_args("%3", &["C-c", "Enter"]),
            vec!["send-keys", "-t", "%3", "C-c", "Enter"]
        );
        assert_eq!(stop_args("%3"), vec!["kill-window", "-t", "%3"]);
        assert_eq!(
            list_windows_args("vayu-swarm"),
            vec![
                "list-windows",
                "-t",
                "vayu-swarm",
                "-F",
                "#{window_index}:#{window_name}:#{pane_id}",
            ]
        );
    }
}
