//! Bounded in-memory subprocess job runner for Vayu Artifacts.
//! Spawns binaries directly via `argv[]` (never `/bin/sh -c`), streams stdout/stderr
//! into a ring buffer with reusable progress parsers (`ffmpeg`, `yt-dlp`, `lines`),
//! and supports instant cancellation by killing the child PID.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use vayu_core::config::{state_dir, writable_temp_dir};
use vayu_core::{Result, VayuError};

const MAX_JOBS: usize = 20;
const MAX_LOG_LINES: usize = 60;
const MAX_JOB_LINE_BYTES: usize = 256 * 1024;

/// Visit subprocess output lines while bounding memory even if a child writes
/// one very large line. Excess bytes are drained through the next newline.
fn for_each_bounded_line<R, F>(mut reader: R, mut visit: F) -> io::Result<()>
where
    R: BufRead,
    F: FnMut(&str),
{
    let mut bytes = Vec::with_capacity(8192);
    loop {
        bytes.clear();
        let mut truncated = false;
        let mut saw_bytes = false;
        loop {
            let available = reader.fill_buf()?;
            if available.is_empty() {
                if !saw_bytes {
                    return Ok(());
                }
                break;
            }
            saw_bytes = true;
            let newline_end = available.iter().position(|b| *b == b'\n').map_or(available.len(), |i| i + 1);
            let room = MAX_JOB_LINE_BYTES.saturating_sub(bytes.len());
            let keep = room.min(newline_end);
            bytes.extend_from_slice(&available[..keep]);
            truncated |= keep < newline_end;
            let ended = available.get(newline_end - 1) == Some(&b'\n');
            reader.consume(newline_end);
            if ended {
                break;
            }
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
            if bytes.last() == Some(&b'\r') {
                bytes.pop();
            }
        }
        let mut line = String::from_utf8_lossy(&bytes).into_owned();
        if truncated {
            line.push_str(" [output line truncated]");
        }
        visit(&line);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobSnapshot {
    pub id: String,
    pub artifact_id: String,
    pub action_id: String,
    pub label: String,
    pub status: String, // "running" | "done" | "failed" | "cancelled"
    pub progress_pct: Option<f32>,
    pub status_line: String,
    pub output_path: String,
    pub outputs: Vec<String>,
    pub exit_code: Option<i32>,
    pub started_at: u64,
    pub logs: Vec<String>,
    #[serde(default)]
    pub stderr_logs: Vec<String>,
    #[serde(default)]
    pub task_state: vayu_core::TaskState,
    #[serde(default)]
    pub dot_id: String,
    #[serde(default)]
    pub grace_until_ms: Option<u64>,
}

struct JobHandle {
    snapshot: JobSnapshot,
    child: Option<Arc<Mutex<Child>>>,
}

#[derive(Default)]
pub struct JobStore {
    seq: u64,
    jobs: HashMap<String, Arc<Mutex<JobHandle>>>,
    order: Vec<String>,
}

fn jobs_history_path() -> PathBuf {
    state_dir().join("artifacts").join("jobs.json")
}

fn persist_snapshots(snaps: &[JobSnapshot]) {
    let p = jobs_history_path();
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let trimmed: Vec<&JobSnapshot> = snaps.iter().take(MAX_JOBS).collect();
    if let Ok(bytes) = serde_json::to_vec(&trimmed) {
        let tmp = p.with_extension("json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &p);
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn job_staging_output(job_id: &str, ext: &str) -> String {
    let dir = writable_temp_dir().join("vayu-jobs").join(job_id);
    let _ = std::fs::create_dir_all(&dir);
    let clean_ext = ext.trim().trim_start_matches('.');
    if clean_ext.is_empty() {
        dir.to_string_lossy().into_owned()
    } else {
        dir.join(format!("output.{clean_ext}"))
            .to_string_lossy()
            .into_owned()
    }
}

pub fn parse_ffmpeg_line(line: &str) -> Option<(Option<f32>, String)> {
    let t = line.trim();
    if let Some(val) = t.strip_prefix("out_time=") {
        return Some((None, format!("time {val}")));
    }
    if let Some(val) = t.strip_prefix("speed=") {
        return Some((None, format!("speed {val}")));
    }
    if t == "progress=end" {
        return Some((Some(100.0), "done".into()));
    }
    None
}

pub fn parse_ytdlp_line(line: &str) -> Option<(Option<f32>, String)> {
    let t = line.trim();
    if let Some(rest) = t.strip_prefix("[download]") {
        let rest = rest.trim();
        let pct = rest
            .split_whitespace()
            .next()
            .and_then(|tok| tok.strip_suffix('%'))
            .and_then(|n| n.parse::<f32>().ok())
            .map(|p| p.clamp(0.0, 100.0));
        return Some((pct, rest.chars().take(80).collect()));
    }
    None
}

/// Extract the final downloaded/merged output path printed by `yt-dlp`.
pub fn parse_ytdlp_output_path(line: &str) -> Option<String> {
    let t = line.trim();
    let raw = if let Some(rest) = t.strip_prefix("[Merger] Merging formats into ") {
        rest.trim().trim_matches('"')
    } else if let Some(rest) = t.strip_prefix("[ExtractAudio] Destination:") {
        rest.trim()
    } else if let Some(rest) = t.strip_prefix("[download] Destination:") {
        rest.trim()
    } else if let Some(rest) = t.strip_prefix("[download] ") {
        rest.strip_suffix(" has already been downloaded")?.trim()
    } else {
        return None;
    };
    if raw.is_empty() || raw.contains("%(") {
        return None;
    }
    Some(raw.to_string())
}

fn push_log(snap: &mut JobSnapshot, line: &str, kind: &str, is_stderr: bool) {
    let limit = if kind == "json" && !is_stderr { 256 * 1024 } else { 240 };
    let clean: String = line.trim_end().chars().take(limit).collect();
    if clean.is_empty() {
        return;
    }
    if is_stderr && kind == "json" {
        snap.stderr_logs.push(clean);
        if snap.stderr_logs.len() > MAX_LOG_LINES {
            let drop_n = snap.stderr_logs.len() - MAX_LOG_LINES;
            snap.stderr_logs.drain(..drop_n);
        }
        return;
    }
    match kind {
        "ffmpeg" => {
            if let Some((pct, status)) = parse_ffmpeg_line(&clean) {
                if let Some(p) = pct {
                    snap.progress_pct = Some(p);
                }
                snap.status_line = status;
                return;
            }
        }
        "yt-dlp" => {
            if let Some(real_path) = parse_ytdlp_output_path(&clean) {
                snap.output_path = real_path.clone();
                snap.outputs = vec![real_path];
            }
            if let Some((pct, status)) = parse_ytdlp_line(&clean) {
                if let Some(p) = pct {
                    snap.progress_pct = Some(p);
                }
                snap.status_line = status;
            }
        }
        _ => {}
    }
    snap.logs.push(clean);
    if snap.logs.len() > MAX_LOG_LINES {
        let drop_n = snap.logs.len() - MAX_LOG_LINES;
        snap.logs.drain(..drop_n);
    }
}

impl JobStore {
    pub fn next_id(&mut self) -> String {
        self.seq += 1;
        format!("j-{}-{}", now_ms() % 1_000_000, self.seq)
    }

    pub fn start(
        &mut self,
        job_id: String,
        artifact_id: String,
        action_id: String,
        label: String,
        bin: String,
        argv: Vec<String>,
        progress_kind: String,
        output_path: String,
        cwd: Option<PathBuf>,
    ) -> Result<JobSnapshot> {
        let mut cmd = Command::new(&bin);
        cmd.args(&argv)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = cwd.filter(|d| d.is_dir()) {
            cmd.current_dir(dir);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| VayuError::Runtime(format!("failed to spawn '{bin}': {e}")))?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let child_arc = Arc::new(Mutex::new(child));
        let snap = JobSnapshot {
            id: job_id.clone(),
            artifact_id,
            action_id,
            label,
            status: "running".into(),
            progress_pct: None,
            status_line: "starting...".into(),
            outputs: if output_path.is_empty() { Vec::new() } else { vec![output_path.clone()] },
            output_path,
            exit_code: None,
            started_at: now_ms(),
            logs: Vec::new(),
            stderr_logs: Vec::new(),
            task_state: vayu_core::TaskState::Working,
            dot_id: String::new(),
            grace_until_ms: None,
        };
        let handle = Arc::new(Mutex::new(JobHandle {
            snapshot: snap.clone(),
            child: Some(Arc::clone(&child_arc)),
        }));

        self.jobs.insert(job_id.clone(), Arc::clone(&handle));
        self.order.push(job_id);
        while self.order.len() > MAX_JOBS {
            let old = self.order.remove(0);
            self.jobs.remove(&old);
        }

        // Background stdout reader
        if let Some(out) = stdout {
            let h = Arc::clone(&handle);
            let k = progress_kind.clone();
            std::thread::spawn(move || {
                let _ = for_each_bounded_line(BufReader::new(out), |line| {
                    if let Ok(mut g) = h.lock() {
                        push_log(&mut g.snapshot, line, &k, false);
                    }
                });
            });
        }
        // Background stderr reader
        if let Some(err) = stderr {
            let h = Arc::clone(&handle);
            let k = progress_kind.clone();
            std::thread::spawn(move || {
                let _ = for_each_bounded_line(BufReader::new(err), |line| {
                    if let Ok(mut g) = h.lock() {
                        push_log(&mut g.snapshot, line, &k, true);
                    }
                });
            });
        }
        // Background waiter updating final status
        let h_wait = Arc::clone(&handle);
        std::thread::spawn(move || {
            loop {
                let done = {
                    let Ok(mut c) = child_arc.lock() else { break };
                    c.try_wait().ok().flatten()
                };
                if let Some(status) = done {
                    if let Ok(mut g) = h_wait.lock() {
                        g.child = None;
                        if g.snapshot.status == "running" {
                            g.snapshot.exit_code = status.code();
                            if status.success() {
                                g.snapshot.status = "done".into();
                                g.snapshot.progress_pct = Some(100.0);
                                g.snapshot.status_line = "completed".into();
                            } else {
                                g.snapshot.status = "failed".into();
                                g.snapshot.status_line = format!("exit {}", status.code().unwrap_or(-1));
                            }
                        }
                    }
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
        });

        Ok(snap)
    }

    /// Run multiple `(bin, argv, output_path)` steps sequentially in one tracked job.
    pub fn start_batch(
        &mut self,
        job_id: String,
        artifact_id: String,
        action_id: String,
        label: String,
        steps: Vec<(String, Vec<String>, String)>,
        progress_kind: String,
        cwd: Option<PathBuf>,
    ) -> Result<JobSnapshot> {
        if steps.is_empty() {
            return Err(VayuError::InvalidArgs("batch has no steps".into()));
        }
        let total = steps.len();
        let snap = JobSnapshot {
            id: job_id.clone(),
            artifact_id,
            action_id,
            label,
            status: "running".into(),
            progress_pct: Some(0.0),
            status_line: format!("1/{total}"),
            output_path: steps[0].2.clone(),
            outputs: Vec::new(),
            exit_code: None,
            started_at: now_ms(),
            logs: Vec::new(),
            stderr_logs: Vec::new(),
            task_state: vayu_core::TaskState::Working,
            dot_id: String::new(),
            grace_until_ms: None,
        };
        let handle = Arc::new(Mutex::new(JobHandle {
            snapshot: snap.clone(),
            child: None,
        }));
        self.jobs.insert(job_id.clone(), Arc::clone(&handle));
        self.order.push(job_id);
        while self.order.len() > MAX_JOBS {
            let old = self.order.remove(0);
            self.jobs.remove(&old);
        }

        let h_worker = Arc::clone(&handle);
        std::thread::spawn(move || {
            let mut last_code: Option<i32> = Some(0);
            let mut failed = false;
            for (idx, (bin, argv, out_path)) in steps.into_iter().enumerate() {
                if let Ok(g) = h_worker.lock()
                    && g.snapshot.status == "cancelled"
                {
                    return;
                }
                let base_name = std::path::Path::new(&out_path)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("output")
                    .to_string();
                if let Ok(mut g) = h_worker.lock() {
                    g.snapshot.status_line = format!("{}/{total} · {base_name}", idx + 1);
                    g.snapshot.progress_pct = Some((idx as f32 / total as f32) * 100.0);
                    g.snapshot.output_path = out_path.clone();
                }
                let mut cmd = Command::new(&bin);
                cmd.args(&argv)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped());
                if let Some(dir) = cwd.as_ref().filter(|d| d.is_dir()) {
                    cmd.current_dir(dir);
                }
                let mut child = match cmd.spawn() {
                    Ok(c) => c,
                    Err(e) => {
                        if let Ok(mut g) = h_worker.lock() {
                            push_log(&mut g.snapshot, &format!("spawn failed: {e}"), "lines", true);
                            g.snapshot.status = "failed".into();
                            g.snapshot.status_line = format!("failed at {}/{total}", idx + 1);
                        }
                        return;
                    }
                };
                let stdout = child.stdout.take();
                let stderr = child.stderr.take();
                let child_arc = Arc::new(Mutex::new(child));
                if let Ok(mut g) = h_worker.lock() {
                    if g.snapshot.status == "cancelled" {
                        if let Ok(mut c) = child_arc.lock() {
                            let _ = c.kill();
                        }
                        return;
                    }
                    g.child = Some(Arc::clone(&child_arc));
                }
                if let Some(out) = stdout {
                    let h = Arc::clone(&h_worker);
                    let k = progress_kind.clone();
                    std::thread::spawn(move || {
                        let _ = for_each_bounded_line(BufReader::new(out), |line| {
                            if let Ok(mut g) = h.lock() {
                                push_log(&mut g.snapshot, line, &k, false);
                            }
                        });
                    });
                }
                if let Some(err) = stderr {
                    let h = Arc::clone(&h_worker);
                    let k = progress_kind.clone();
                    std::thread::spawn(move || {
                        let _ = for_each_bounded_line(BufReader::new(err), |line| {
                            if let Ok(mut g) = h.lock() {
                                push_log(&mut g.snapshot, line, &k, true);
                            }
                        });
                    });
                }
                let status = loop {
                    let done = {
                        let Ok(mut c) = child_arc.lock() else { break None };
                        c.try_wait().ok().flatten()
                    };
                    if let Some(s) = done {
                        break Some(s);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(80));
                };
                if let Ok(mut g) = h_worker.lock() {
                    g.child = None;
                    if g.snapshot.status == "cancelled" {
                        return;
                    }
                    match status {
                        Some(s) if s.success() => {
                            last_code = s.code();
                            if !out_path.is_empty() {
                                g.snapshot.outputs.push(out_path);
                            }
                            g.snapshot.progress_pct = Some(((idx + 1) as f32 / total as f32) * 100.0);
                        }
                        Some(s) => {
                            last_code = s.code();
                            failed = true;
                            push_log(&mut g.snapshot, &format!("item {}/{total} exited {}", idx + 1, s.code().unwrap_or(-1)), "lines", true);
                        }
                        None => {
                            failed = true;
                        }
                    }
                }
                if failed {
                    break;
                }
            }
            if let Ok(mut g) = h_worker.lock()
                && g.snapshot.status == "running"
            {
                g.snapshot.exit_code = last_code;
                if failed {
                    g.snapshot.status = "failed".into();
                    g.snapshot.status_line = format!("exit {}", last_code.unwrap_or(-1));
                } else {
                    g.snapshot.status = "done".into();
                    g.snapshot.progress_pct = Some(100.0);
                    g.snapshot.status_line = if total == 1 {
                        "completed".into()
                    } else {
                        format!("completed {total}/{total}")
                    };
                }
            }
        });
        Ok(snap)
    }

    pub fn load_persisted(&mut self) {
        let Ok(raw) = std::fs::read_to_string(jobs_history_path()) else {
            return;
        };
        let Ok(mut list) = serde_json::from_str::<Vec<JobSnapshot>>(&raw) else {
            return;
        };
        list.reverse();
        for mut snap in list.into_iter().take(MAX_JOBS) {
            if snap.status == "running" {
                snap.status = "failed".into();
                snap.status_line = "interrupted by restart".into();
            }
            let id = snap.id.clone();
            if self.jobs.contains_key(&id) {
                continue;
            }
            self.jobs.insert(
                id.clone(),
                Arc::new(Mutex::new(JobHandle {
                    snapshot: snap,
                    child: None,
                })),
            );
            self.order.push(id);
        }
    }

    pub fn persist(&self) {
        persist_snapshots(&self.list());
    }

    pub fn list(&self) -> Vec<JobSnapshot> {
        self.order
            .iter()
            .rev()
            .filter_map(|id| self.jobs.get(id))
            .filter_map(|h| h.lock().ok().map(|g| g.snapshot.clone()))
            .collect()
    }

    pub fn get(&self, id: &str) -> Option<JobSnapshot> {
        self.jobs
            .get(id)
            .and_then(|h| h.lock().ok().map(|g| g.snapshot.clone()))
    }

    pub fn cancel(&self, id: &str) -> Result<JobSnapshot> {
        let h = self
            .jobs
            .get(id)
            .ok_or_else(|| VayuError::NotFound(format!("job '{id}' not found")))?;
        let mut g = h
            .lock()
            .map_err(|_| VayuError::Runtime("job lock poisoned".into()))?;
        g.snapshot.status = "cancelled".into();
        g.snapshot.status_line = "cancelled by user".into();
        if let Some(c_arc) = g.child.take()
            && let Ok(mut c) = c_arc.lock()
        {
            let _ = c.kill();
        }
        Ok(g.snapshot.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_reader_truncates_and_drains_oversized_line() {
        let mut input = vec![b'x'; MAX_JOB_LINE_BYTES + 1_000_000];
        input.extend_from_slice(b"\nsmall\n");
        let mut lines = Vec::new();
        for_each_bounded_line(BufReader::new(input.as_slice()), |line| lines.push(line.to_string())).unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].len() <= MAX_JOB_LINE_BYTES + 32);
        assert!(lines[0].ends_with("[output line truncated]"));
        assert_eq!(lines[1], "small");
    }

    #[test]
    fn parses_ffmpeg_and_ytdlp_progress() {
        assert_eq!(parse_ffmpeg_line("out_time=00:00:12.40"), Some((None, "time 00:00:12.40".into())));
        assert_eq!(parse_ffmpeg_line("progress=end"), Some((Some(100.0), "done".into())));
        let yt = parse_ytdlp_line("[download]  42.5% of 10.0MiB at 1.2MiB/s ETA 00:05").unwrap();
        assert_eq!(yt.0, Some(42.5));
        assert!(yt.1.contains("42.5%"));
        assert_eq!(
            parse_ytdlp_output_path("[Merger] Merging formats into \"/sdcard/Download/Vayu/Demo.mp4\""),
            Some("/sdcard/Download/Vayu/Demo.mp4".into())
        );
        assert_eq!(
            parse_ytdlp_output_path("[ExtractAudio] Destination: /sdcard/Download/Vayu/Demo.m4a"),
            Some("/sdcard/Download/Vayu/Demo.m4a".into())
        );
        assert_eq!(
            parse_ytdlp_output_path("[download] /sdcard/Download/Vayu/Demo.mp4 has already been downloaded"),
            Some("/sdcard/Download/Vayu/Demo.mp4".into())
        );
    }

    #[cfg(unix)]
    #[test]
    fn runs_job_captures_output_and_cancels() {
        let mut store = JobStore::default();
        let id = store.next_id();
        let snap = store
            .start(
                id.clone(),
                "demo".into(),
                "say".into(),
                "echo".into(),
                "echo".into(),
                vec!["hello-vayu".into()],
                "lines".into(),
                String::new(),
                None,
            )
            .unwrap();
        assert_eq!(snap.status, "running");
        std::thread::sleep(std::time::Duration::from_millis(220));
        let done = store.get(&id).unwrap();
        assert_eq!(done.status, "done");
        assert!(done.logs.iter().any(|l| l.contains("hello-vayu")));

        let cid = store.next_id();
        store
            .start(
                cid.clone(),
                "demo".into(),
                "sleep".into(),
                "sleep".into(),
                "sleep".into(),
                vec!["10".into()],
                "lines".into(),
                String::new(),
                None,
            )
            .unwrap();
        let cancelled = store.cancel(&cid).unwrap();
        assert_eq!(cancelled.status, "cancelled");
    }
}
