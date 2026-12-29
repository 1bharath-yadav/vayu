//! Disposable git worktree helper (auto-detects `treehouse` when `treehouse.toml` exists).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use vayu_core::{Result, VayuError};

use crate::registry::validate_worker_id;

/// Backend tool used to manage disposable worker worktrees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeTool {
    Treehouse,
    Git,
}

impl WorktreeTool {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Treehouse => "treehouse",
            Self::Git => "git",
        }
    }
}

/// Pure tool-selection helper (deterministic for testing).
pub fn choose_tool(has_treehouse_toml: bool, has_treehouse_bin: bool, requested: &str) -> WorktreeTool {
    match requested.trim().to_ascii_lowercase().as_str() {
        "treehouse" if has_treehouse_bin => WorktreeTool::Treehouse,
        "git" => WorktreeTool::Git,
        _ if has_treehouse_toml && has_treehouse_bin => WorktreeTool::Treehouse,
        _ => WorktreeTool::Git,
    }
}

/// Detects the worktree tool for `repo` given the configured preference (`auto`/`treehouse`/`git`).
pub fn detect_tool(repo: &Path, requested: &str) -> WorktreeTool {
    let has_toml = repo.join("treehouse.toml").is_file();
    let has_bin = has_binary("treehouse");
    choose_tool(has_toml, has_bin, requested)
}

/// Canonical branch name for a swarm worker.
pub fn branch_name(id: &str) -> String {
    format!("vayu/{id}")
}

/// Default sibling worktree path for a repo and worker ID.
pub fn default_worktree_path(repo: &Path, id: &str) -> PathBuf {
    let repo_name = repo
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("repo");
    let parent = repo.parent().unwrap_or(repo);
    parent
        .join(".vayu-worktrees")
        .join(format!("{repo_name}-{id}"))
}

use vayu_core::env::has_binary;

fn run_cmd(program: &str, args: &[String], cwd: Option<&Path>) -> Result<String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let output = cmd
        .output()
        .map_err(|e| VayuError::Runtime(format!("failed to run {program}: {e}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = stderr.trim();
        return Err(VayuError::Runtime(if msg.is_empty() {
            format!("{program} exited with {}", output.status)
        } else {
            format!("{program} error: {msg}")
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Creates a disposable worktree for worker `id` and returns `(worktree_path, branch_name)`.
pub fn create_worktree(repo: &Path, id: &str, tool: &str) -> Result<(PathBuf, String)> {
    let (path, branch, _) = create_worktree_with_tool(repo, id, tool)?;
    Ok((path, branch))
}

/// Creates a worktree and returns the exact tool used so callers can persist
/// the backend decision for later cleanup.
pub fn create_worktree_with_tool(
    repo: &Path,
    id: &str,
    tool: &str,
) -> Result<(PathBuf, String, WorktreeTool)> {
    validate_worker_id(id)?;
    let branch = branch_name(id);
    let selected_tool = detect_tool(repo, tool);
    match selected_tool {
        WorktreeTool::Treehouse => {
            let args = vec![
                "get".into(),
                "--lease".into(),
                "-b".into(),
                branch.clone(),
                "--lease-holder".into(),
                format!("vayu-{id}"),
            ];
            let stdout = run_cmd("treehouse", &args, Some(repo))?;
            let path = stdout
                .lines()
                .last()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .ok_or_else(|| {
                    VayuError::Runtime("treehouse get --lease returned empty path".into())
                })?;
            Ok((path, branch, selected_tool))
        }
        WorktreeTool::Git => {
            let path = default_worktree_path(repo, id);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let args = vec![
                "-C".into(),
                repo.to_string_lossy().into_owned(),
                "worktree".into(),
                "add".into(),
                "-b".into(),
                branch.clone(),
                path.to_string_lossy().into_owned(),
            ];
            let _ = run_cmd("git", &args, None)?;
            Ok((path, branch, selected_tool))
        }
    }
}

/// Removes a worktree and deletes its branch when non-empty.
pub fn remove_worktree(repo: &Path, path: &Path, branch: &str, force: bool) -> Result<()> {
    let tool = if repo.join("treehouse.toml").is_file() && has_binary("treehouse") {
        WorktreeTool::Treehouse
    } else {
        WorktreeTool::Git
    };
    remove_worktree_with_tool(repo, path, branch, force, tool)
}

/// Removes a worktree using the backend that created it.
pub fn remove_worktree_with_tool(
    repo: &Path,
    path: &Path,
    branch: &str,
    force: bool,
    tool: WorktreeTool,
) -> Result<()> {
    if tool == WorktreeTool::Treehouse {
        if !has_binary("treehouse") {
            return Err(VayuError::NotFound(
                "treehouse is required to return this leased worktree".into(),
            ));
        }
        let mut args = vec!["return".into(), path.to_string_lossy().into_owned()];
        if force {
            args.push("--force".into());
        }
        run_cmd("treehouse", &args, Some(repo))?;
        if !branch.trim().is_empty() {
            let flag = if force { "-D" } else { "-d" };
        run_cmd(
            "git",
            &[
                "-C".into(),
                repo.to_string_lossy().into_owned(),
                "branch".into(),
                flag.into(),
                branch.into(),
            ],
            None,
        )?;
        }
        return Ok(());
    }

    let mut args = vec![
        "-C".into(),
        repo.to_string_lossy().into_owned(),
        "worktree".into(),
        "remove".into(),
    ];
    if force {
        args.push("--force".into());
    }
    args.push(path.to_string_lossy().into_owned());
    let _ = run_cmd("git", &args, None)?;

    if !branch.trim().is_empty() {
        let flag = if force { "-D" } else { "-d" };
    run_cmd(
            "git",
            &[
                "-C".into(),
                repo.to_string_lossy().into_owned(),
                "branch".into(),
                flag.into(),
                branch.into(),
            ],
            None,
    )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_and_path_naming() {
        assert_eq!(branch_name("worker-1"), "vayu/worker-1");
        assert_eq!(
            default_worktree_path(Path::new("/home/dev/app"), "worker-1"),
            PathBuf::from("/home/dev/.vayu-worktrees/app-worker-1")
        );
    }

    #[test]
    fn tool_selection_rules() {
        assert_eq!(choose_tool(true, true, "auto"), WorktreeTool::Treehouse);
        assert_eq!(choose_tool(false, true, "auto"), WorktreeTool::Git);
        assert_eq!(choose_tool(true, false, "auto"), WorktreeTool::Git);
        assert_eq!(choose_tool(true, true, "git"), WorktreeTool::Git);
        assert_eq!(choose_tool(false, true, "treehouse"), WorktreeTool::Treehouse);
        assert_eq!(choose_tool(false, false, "treehouse"), WorktreeTool::Git);
    }
}
