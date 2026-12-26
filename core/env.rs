//! Shared binary, model directory, and `uv` venv discovery helpers across Vayu crates.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Locate an executable on `PATH`, `$HOME/.local/bin`, `$HOME/.bun/bin`, or Termux `$PREFIX/bin`.
pub fn find_binary(name: &str) -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            if let Some(found) = check_bin_in_dir(&dir, name) {
                return Some(found);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        for rel in [".local/bin", ".bun/bin"] {
            if let Some(found) = check_bin_in_dir(&h.join(rel), name) {
                return Some(found);
            }
        }
    }
    if let Some(prefix) = std::env::var_os("PREFIX")
        && let Some(found) = check_bin_in_dir(&PathBuf::from(prefix).join("bin"), name)
    {
        return Some(found);
    }
    None
}

pub fn has_binary(name: &str) -> bool {
    find_binary(name).is_some()
}

fn check_bin_in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let cand = dir.join(name);
    if cand.is_file() {
        return Some(cand);
    }
    #[cfg(windows)]
    {
        for ext in ["exe", "cmd", "bat"] {
            let with_ext = dir.join(format!("{name}.{ext}"));
            if with_ext.is_file() {
                return Some(with_ext);
            }
        }
    }
    None
}

/// Candidate local model directories across XDG, `~/.local/share/vayu/models`, `llama.cpp`, and legacy OA.
pub fn model_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if !roots.contains(&p) {
            roots.push(p);
        }
    };
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        let b = PathBuf::from(xdg);
        push_unique(b.join("vayu/models"));
        push_unique(b.join("omarchy-automation/models"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        push_unique(h.join(".local/share/vayu/models"));
        push_unique(h.join("models"));
        push_unique(h.join(".local/share/llama.cpp/models"));
        push_unique(h.join(".local/share/omarchy-automation/models"));
    }
    roots
}

/// Return the Python interpreter inside `~/.local/share/vayu/venv` if present.
pub fn vayu_venv_python() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let unix = home.join(".local/share/vayu/venv/bin/python");
    if unix.is_file() {
        return Some(unix);
    }
    let win = home.join(".local/share/vayu/venv/Scripts/python.exe");
    if win.is_file() {
        return Some(win);
    }
    None
}

/// Check whether `module` is importable in `~/.local/share/vayu/venv`.
pub fn venv_has_module(module: &str) -> bool {
    let Some(py) = vayu_venv_python() else {
        return false;
    };
    Command::new(py)
        .args(["-c", &format!("import {module}")])
        .output()
        .is_ok_and(|o| o.status.success())
}
