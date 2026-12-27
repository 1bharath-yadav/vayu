//! Vayu unified AXI CLI entrypoint (`vayu`).

mod agent;
mod artifact_builtins;
mod artifact_http;
mod artifact_inferences;
mod artifacts;
mod attachments;
mod audit;
mod axi;
mod capture;
mod catalog;
mod commands;
mod config_cmd;
mod daemon;
mod extras;
mod jobs;
mod live_audio;
mod live_runner;
mod reflex;
mod sessions;
mod skills;
mod sys_rpc;
mod voice_io;

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use serde_json::json;
use vayu_core::config::{Config, runtime_socket_path};
use vayu_core::{CaptureTarget, MouseButton, Result, SafetyPolicy, VayuError, emit_error};
use vayu_perception::{
    cell_to_bounds, compute_dhash, encode_png, enrich_elements, is_ax_sparse, merge_ax_and_vision,
    observe_next_hint, parse_accessibility_payload, render_ascii_map, run_llama_mtmd_vlm,
    run_rapidocr_uv, run_tesseract_ocr,
};
use vayu_platform::default_backend;
use vayu_swarm::SwarmManager;
use vayu_voice::{
    openai_speech_pcm, probe_providers, probe_voice_adapters, stt_transcribe_file,
    strip_markdown_for_tts, synthesize_with_sherpa_onnx, transcribe_with_sherpa_onnx,
    transcribe_with_whisper_cli, tts_synthesize,
};

#[derive(Parser)]
#[command(
    name = "vayu",
    version,
    disable_version_flag = true,
    about = "Cross-platform desktop & mobile automation CLI (AXI/TOON)"
)]
struct Cli {
    /// Output machine-readable JSON instead of compact TOON
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Compact live status dashboard (also printed with no arguments)
    Status,
    /// List open windows on the active platform backend
    Windows {
        /// Comma-separated fields to include (e.g. id,app,title,ws,focused)
        #[arg(long)]
        fields: Option<String>,
        /// Maximum number of rows to return
        #[arg(long, default_value_t = 100)]
        limit: usize,
    },
    /// Manage workspaces
    Workspace {
        #[command(subcommand)]
        action: WorkspaceCmd,
    },
    /// Focus, close, or move a window
    Window {
        #[command(subcommand)]
        action: WindowCmd,
    },
    /// Capture screen/window with grounded OCR, A1..H8 cell, dHash, ASCII map, or PNG save
    Observe {
        #[arg(long, default_value = "screen")]
        target: String,
        #[arg(long)]
        cell: Option<String>,
        #[arg(long)]
        dhash: bool,
        #[arg(long)]
        save: Option<PathBuf>,
        #[arg(long)]
        ascii: bool,
        /// Run local VLM grounding (`llama-mtmd-cli` + `mmproj*.gguf`) when installed
        #[arg(long)]
        deep: bool,
        /// Filter elements by label/neighbor substring (case-insensitive)
        #[arg(long)]
        find: Option<String>,
        /// Filter elements to cell `A1` or range `A1:C4`
        #[arg(long)]
        region: Option<String>,
        /// Comma-separated element fields (e.g. id,label,cell,neighbor)
        #[arg(long)]
        fields: Option<String>,
        /// Maximum elements to return
        #[arg(long, default_value_t = 60)]
        limit: usize,
        /// Wait until text substring appears in OCR (bounded polling)
        #[arg(long)]
        wait_text: Option<String>,
        /// Timeout in milliseconds for `--wait-text`
        #[arg(long, default_value_t = 5000)]
        timeout_ms: u64,
        /// Skip OCR grounding and return raw capture metadata only
        #[arg(long)]
        raw: bool,
        /// Skip Android/Windows accessibility tree fast path (force vision/OCR only)
        #[arg(long)]
        no_ax: bool,
    },
    /// Perform safety-gated desktop input actions
    Act {
        #[command(subcommand)]
        action: ActCmd,
    },
    /// Manage multi-agent swarm workers (auto: herdr or tmux + git worktrees)
    Swarm {
        #[command(subcommand)]
        action: SwarmCmd,
    },
    /// Inspect voice providers and Indic/Unicode-safe TTS hygiene
    Voice {
        #[command(subcommand)]
        action: VoiceCmd,
    },
    /// Inspect or evaluate safety gate rules
    Safety {
        #[command(subcommand)]
        action: SafetyCmd,
    },
    /// Inspect recent gated action audit log entries or compile a replay macro
    Audit {
        #[command(subcommand)]
        action: Option<AuditCmd>,
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Control the floating HUD / Android bubble via the running daemon
    Hud {
        #[command(subcommand)]
        action: HudCmd,
    },
    /// Control the bidirectional Live Reflex voice/vision session (`--features live-ws`)
    Live {
        #[command(subcommand)]
        action: LiveCmd,
    },
    /// Draw or clear normalized [0..1000] annotations on the click-through overlay
    Draw {
        /// Shape kind: box, circle, arrow, underline, text, badge, pointer
        #[arg(default_value = "box")]
        kind: String,
        #[arg(long, default_value_t = 100.0)]
        x: f32,
        #[arg(long, default_value_t = 100.0)]
        y: f32,
        #[arg(long, default_value_t = 200.0)]
        w: f32,
        #[arg(long, default_value_t = 80.0)]
        h: f32,
        #[arg(long, default_value = "")]
        label: String,
        #[arg(long, default_value = "#D97757")]
        color: String,
        #[arg(long)]
        id: Option<String>,
        /// Lifetime in ms (defaults to `[live].default_ttl_ms` = 5000; 0 = persistent until `--clear`)
        #[arg(long)]
        ttl_ms: Option<u64>,
        /// Clear one annotation by `--id`, or all annotations when `--id` is omitted
        #[arg(long)]
        clear: bool,
    },
    /// Send a prompt directly to an agent CLI (`codex`, `omp`, `claude`, `opencode`)
    Ask {
        prompt: String,
        #[arg(long)]
        agent: Option<String>,
        /// Run inside a saved project (applies cwd, instructions, and default_agent)
        #[arg(long)]
        project: Option<String>,
        #[arg(long, default_value_t = 120)]
        timeout: u64,
    },
    /// Manage saved projects (cwd, instructions, default agent, linked chats)
    Project {
        #[command(subcommand)]
        action: ProjectCmd,
    },
    /// Manage plugins & skills (built-in primary + on-demand skills.sh/local)
    Skills {
        #[command(subcommand)]
        action: SkillsCmd,
    },
    /// Start, stop, or inspect the unified Vayu RPC daemon
    Daemon {
        #[command(subcommand)]
        action: DaemonCmd,
    },
    /// Inspect or initialize `~/.config/vayu/config.toml`
    Config {
        #[command(subcommand)]
        action: ConfigCmd,
    },
    /// Inspect `[warm]` pool policies and live provider readiness
    Warm,
    /// Inspect `[stream]` ring-buffer settings (standalone)
    Stream,
    /// Install hooks, systemd unit, Hyprland snippet, inspect models, or check SKILL.md
    Setup {
        #[command(subcommand)]
        action: Option<SetupCmd>,
        #[arg(long)]
        claude: bool,
        #[arg(long)]
        codex: bool,
        #[arg(long)]
        opencode: bool,
        #[arg(long)]
        systemd: bool,
        #[arg(long)]
        hypr: bool,
        #[arg(long)]
        models: bool,
        #[arg(long)]
        check: bool,
    },
    /// Print or verify the single-source-of-truth SKILL.md
    Skill {
        /// Verify an existing SKILL.md matches CLI output (CI check)
        #[arg(long)]
        check: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum ConfigCmd {
    /// Print path and existence of `~/.config/vayu/config.toml`
    Path,
    /// Print effective config (redacting secrets)
    Show,
    /// Create default `~/.config/vayu/config.toml`
    Init {
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum WorkspaceCmd {
    /// Print active workspace
    Active,
    /// Switch to target workspace
    Switch { target: String },
}

#[derive(Subcommand)]
enum WindowCmd {
    /// Focus a window by ID
    Focus { id: String },
    /// Close a window by ID
    Close { id: String },
    /// Move a window to another workspace
    Move {
        id: String,
        workspace: String,
        #[arg(long)]
        follow: bool,
    },
}

#[derive(Subcommand)]
enum ActCmd {
    /// Click at screen coordinates
    Click {
        x: i32,
        y: i32,
        #[arg(long, default_value = "left")]
        button: String,
        #[arg(long, default_value_t = 1)]
        clicks: u8,
        #[arg(long)]
        yes: bool,
    },
    /// Drag from (x1, y1) to (x2, y2)
    Drag {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        #[arg(long)]
        yes: bool,
    },
    /// Scroll wheel at (x, y)
    Scroll {
        x: i32,
        y: i32,
        #[arg(long, default_value_t = 0)]
        dx: i32,
        #[arg(long, default_value_t = -3)]
        dy: i32,
    },
    /// Type literal text
    Type {
        text: String,
        #[arg(long)]
        yes: bool,
    },
    /// Press a single key
    Press {
        key: String,
        #[arg(long)]
        yes: bool,
    },
    /// Double-click at screen coordinates
    Dblclick {
        x: i32,
        y: i32,
        #[arg(long, default_value = "left")]
        button: String,
        #[arg(long)]
        yes: bool,
    },
    /// Atomic clipboard paste with save/restore (Wayland/X11/Termux:API)
    Paste {
        text: String,
        #[arg(long)]
        yes: bool,
    },
    /// Press a key chord (e.g. `ctrl+l` or `super+shift+h`)
    Combo {
        chord: String,
        #[arg(long)]
        yes: bool,
    },
    /// Find a visible element by label (Fast AX / OCR) and click its center in one turn
    ClickText {
        text: String,
        #[arg(long, default_value = "left")]
        button: String,
        #[arg(long)]
        yes: bool,
    },
    /// Run a normalized JSON batch macro (`--file` or `--stdin`)
    Run {
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        stdin: bool,
    },
}

#[derive(Subcommand)]
enum SwarmCmd {
    /// List registered workers and live stall flags
    Ls {
        #[arg(long)]
        fields: Option<String>,
    },
    /// Create worktree and launch a worker pane
    Spawn {
        id: String,
        #[arg(long)]
        task: String,
        #[arg(long)]
        agent: Option<String>,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    /// Read recent output from a worker pane
    Peek {
        id: String,
        #[arg(long, default_value_t = 40)]
        lines: usize,
        #[arg(long)]
        full: bool,
    },
    /// Send text prompt to a worker pane
    Send {
        id: String,
        text: String,
    },
    /// Send raw key names (e.g. Enter, Escape, C-c)
    Keys {
        id: String,
        keys: String,
    },
    /// Wait until worker finishes or stalls
    Wait {
        id: String,
        #[arg(long, default_value_t = 60)]
        timeout: u64,
    },
    /// Set or clear a Herdr agent view grouping
    View {
        id: String,
        name: String,
        #[arg(default_value = "")]
        title: String,
        #[arg(default_value = "")]
        body: String,
        #[arg(long)]
        clear: bool,
    },
    /// Stop a worker pane and remove its worktree
    Stop {
        id: String,
        #[arg(long)]
        force: bool,
    },
    /// Inspect or ensure persistent Herdr/tmux backend
    Server {
        #[arg(long)]
        ensure: bool,
    },
    /// Emit a HUD lightning pulse between two swarm nodes
    Link {
        from: String,
        to: String,
    },
}

#[derive(Subcommand)]
enum VoiceCmd {
    /// Probe sherpa-onnx, whisper-cli, OpenAI-HTTP, Sarvam AI, and model readiness
    Status,
    /// Strip markdown/URLs while preserving Indic/Unicode scripts
    Filter { text: String },
    /// Transcribe audio via sherpa-onnx, Sarvam AI, or whisper.cpp (`--provider whisper`)
    Stt {
        #[arg(default_value = "")]
        file: String,
        #[arg(long, default_value = "auto")]
        provider: String,
    },
    /// Synthesize speech via OpenAI-HTTP (Speaches/Phonon/Ollama), Sarvam AI, or sherpa-onnx
    Tts {
        text: String,
        #[arg(long)]
        out: PathBuf,
    },
}

#[derive(Subcommand)]
enum SafetyCmd {
    /// Show live gate mode, abort flag, and steering queue count
    Status,
    /// Dump active `[gate]` rules from config
    Rules,
    /// Evaluate a candidate action against privacy/risk gates
    Check {
        #[arg(long, default_value = "")]
        app: String,
        #[arg(long, default_value = "")]
        title: String,
        #[arg(long, default_value = "")]
        cmd: String,
        #[arg(long, default_value = "")]
        text: String,
    },
}

#[derive(Subcommand)]
enum AuditCmd {
    /// Show recent audit log entries
    Tail {
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Compile replayable allowed actions into `vayu act run` JSON
    Compile {
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
}

#[derive(Subcommand)]
enum HudCmd {
    /// Show current HUD/voice state snapshot
    Status,
    /// Show floating HUD overlay
    Show,
    /// Hide floating HUD overlay
    Hide,
    /// Toggle floating HUD visibility
    Toggle,
    /// Switch voice FSM to LISTENING
    Listen,
    /// Reset voice FSM to IDLE
    Stop,
}

#[derive(Subcommand)]
enum LiveCmd {
    /// Start the speech-gated live WebSocket session (requires `--features live-ws` + GEMINI_API_KEY)
    Start,
    /// Stop the active live WebSocket session
    Stop,
    /// Inspect live session status and configured model
    Status,
}

#[derive(Subcommand)]
enum DaemonCmd {
    /// Start unified Unix socket daemon (+ optional allowlisted TCP)
    Start {
        #[arg(long)]
        tcp: Option<String>,
        /// Allow `"prompt"` agent turns over TCP (also auto-enabled when auth_token is set)
        #[arg(long)]
        allow_prompt: bool,
    },
    /// Stop running daemon cleanly (idempotent)
    Stop,
    /// Check daemon liveness
    Status,
    /// Abort active run and notify HUD
    Abort,
    /// Interrupt current turn and resume listening
    Interrupt,
    /// Queue a steering note for active/next turn
    Steer {
        note: String,
    },
    /// Send a raw RPC method to the running daemon
    Call {
        method: String,
        #[arg(long, default_value = "{}")]
        params: String,
    },
}

#[derive(Subcommand)]
enum ProjectCmd {
    /// List projects sorted by recent activity
    List,
    /// Show a project and its linked sessions
    Get { id: String },
    /// Create a new project
    Create {
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "")]
        cwd: String,
        #[arg(long, default_value = "")]
        instructions: String,
        #[arg(long, default_value = "")]
        agent: String,
    },
    /// Update fields on an existing project
    Update {
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        cwd: Option<String>,
        #[arg(long)]
        instructions: Option<String>,
        #[arg(long)]
        agent: Option<String>,
    },
    /// Delete a project (keeps linked chat history, clears project_id)
    Delete { id: String },
}

#[derive(Subcommand)]
enum SkillsCmd {
    /// List primary built-in and on-demand skills
    List,
    /// Enable a skill by id
    Enable { id: String },
    /// Disable a skill by id
    Disable { id: String },
    /// Install a local SKILL.md file
    Add {
        #[arg(long)]
        name: String,
        #[arg(long)]
        file: PathBuf,
        #[arg(long, default_value = "")]
        description: String,
    },
    /// Remove an installed/uploaded on-demand skill
    Remove { id: String },
}

#[derive(Subcommand)]
enum SetupCmd {
    /// Install/repair Claude Code, Codex, and OpenCode session hooks
    Hooks,
}

fn parse_button(raw: &str) -> Result<MouseButton> {
    match raw.to_ascii_lowercase().as_str() {
        "left" => Ok(MouseButton::Left),
        "right" => Ok(MouseButton::Right),
        "middle" => Ok(MouseButton::Middle),
        other => Err(VayuError::InvalidArgs(format!(
            "unknown mouse button '{other}' (use left, right, or middle)"
        ))),
    }
}

fn run(cli: Cli) -> Result<(serde_json::Value, Vec<String>)> {
    let cfg = Config::load();
    let Some(command) = cli.command else {
        let backend = default_backend();
        let val = commands::home_status_payload(&cfg, backend.as_ref());
        let helps = vec![
            "Run `vayu windows` to list open windows".into(),
            "Run `vayu swarm ls` to inspect active workers".into(),
            "Run `vayu daemon start --tcp 127.0.0.1:7878` for HUD & mobile bubble".into(),
        ];
        return Ok((val, helps));
    };

    match command {
        Commands::Status => {
            let backend = default_backend();
            let val = commands::home_status_payload(&cfg, backend.as_ref());
            Ok((val, vec![]))
        }
        Commands::Windows { fields, limit } => {
            let backend = default_backend();
            let mut val = commands::windows_payload(backend.as_ref(), fields.as_deref())?;
            if let Some(arr) = val.get_mut("windows").and_then(serde_json::Value::as_array_mut) {
                arr.truncate(limit);
            }
            let helps = vec!["Run `vayu window focus <id>` to focus a window".into()];
            Ok((val, helps))
        }
        Commands::Workspace { action } => {
            let backend = default_backend();
            match action {
                WorkspaceCmd::Active => Ok((
                    json!({
                        "workspace": backend.active_workspace()?.unwrap_or_default(),
                        "platform": backend.name(),
                    }),
                    vec![],
                )),
                WorkspaceCmd::Switch { target } => {
                    backend.switch_workspace(&target)?;
                    Ok((json!({ "ok": true, "workspace": target }), vec![]))
                }
            }
        }
        Commands::Window { action } => {
            let backend = default_backend();
            match action {
                WindowCmd::Focus { id } => {
                    backend.focus_window(&id)?;
                    Ok((json!({ "ok": true, "focused": id }), vec![]))
                }
                WindowCmd::Close { id } => {
                    backend.close_window(&id)?;
                    Ok((json!({ "ok": true, "closed": id }), vec![]))
                }
                WindowCmd::Move { id, workspace, follow } => {
                    backend.move_window_to_workspace(&id, &workspace)?;
                    if follow {
                        let _ = backend.switch_workspace(&workspace);
                    }
                    Ok((json!({ "ok": true, "id": id, "workspace": workspace, "follow": follow }), vec![]))
                }
            }
        }
        Commands::Observe { target, cell, dhash, save, ascii, deep, find, region, fields, limit, wait_text, timeout_ms, raw, no_ax } => {
            let t0 = std::time::Instant::now();
            let backend = default_backend();
            let cap = if let Some(c) = cell.as_deref() {
                let (sw, sh) = backend.display_size()?;
                let (x, y, w, h) = cell_to_bounds(c, sw, sh)?;
                CaptureTarget::Region { x, y, w, h }
            } else if target == "screen" {
                CaptureTarget::Screen
            } else if let Some(id) = target.strip_prefix("window:") {
                CaptureTarget::Window(id.into())
            } else {
                return Err(VayuError::InvalidArgs(
                    "target must be 'screen' or 'window:<id>' (or pass --cell A1..H8)".into(),
                ));
            };

            let deadline = t0 + std::time::Duration::from_millis(timeout_ms);
            let auth_tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
            let (obs_w, obs_h, obs_lw, obs_lh, obs_origin, obs_scale, obs_bytes, obs_dhash, png_bytes, elements, ocr_note, provider) = loop {
                // Stage 1: OS accessibility fast path (Android Fast AX :7880 / uiautomator / Windows UIA; never Linux AT-SPI).
                let (ax_elements, ax_label, ax_root_dims) = if !raw && !no_ax {
                    match backend.dump_accessibility_raw() {
                        Ok(Some((fmt, payload))) => {
                            let parsed = parse_accessibility_payload(&fmt, &payload);
                            let root_dims = if fmt == "android-xml" {
                                payload
                                    .find("bounds=\"[")
                                    .and_then(|i| {
                                        let r = &payload[i + 8..];
                                        let end = r.find('"')?;
                                        vayu_perception::parse_android_bounds(&r[..end])
                                    })
                                    .map(|(_, _, w, h)| (w, h))
                                    .unwrap_or((0, 0))
                            } else {
                                (0, 0)
                            };
                            let src = match fmt.as_str() {
                                "android-xml" => "ax-android",
                                "windows-uia-json" => "ax-win-uia",
                                _ => "ax",
                            };
                            (parsed, Some(src), root_dims)
                        }
                        _ => (Vec::new(), None, (0, 0)),
                    }
                } else {
                    (Vec::new(), None, (0, 0))
                };

                // Skip screenshot + OCR completely when AX is dense and caller didn't request pixels/deep.
                if !raw && !deep && cell.is_none() && save.is_none() && !dhash && !ax_elements.is_empty() {
                    let (sw, sh) = if ax_root_dims.0 > 0 && ax_root_dims.1 > 0 {
                        ax_root_dims
                    } else {
                        backend.display_size().unwrap_or_else(|_| {
                            let mw = ax_elements.iter().map(|e| (e.x.max(0) as u32) + e.w).max().unwrap_or(1080);
                            let mh = ax_elements.iter().map(|e| (e.y.max(0) as u32) + e.h).max().unwrap_or(2400);
                            (mw, mh)
                        })
                    };
                    if !is_ax_sparse(&ax_elements, sw, sh) {
                        let prov = ax_label.unwrap_or("ax").to_string();
                        if let Some(needle) = wait_text.as_deref() {
                            let needle_l = needle.to_lowercase();
                            if ax_elements.iter().any(|e| e.label.to_lowercase().contains(&needle_l)) {
                                break (sw, sh, sw, sh, (0, 0), 1.0f32, 0usize, None, Vec::new(), ax_elements, None, prov);
                            }
                            if std::time::Instant::now() >= deadline {
                                return Err(VayuError::Runtime(format!("timed out waiting for text '{needle}'")));
                            }
                            std::thread::sleep(std::time::Duration::from_millis(250));
                            continue;
                        }
                        break (sw, sh, sw, sh, (0, 0), 1.0f32, 0usize, None, Vec::new(), ax_elements, None, prov);
                    }
                }

                // Stage 2: Capture frame via shared CaptureCoordinator (suspends vayu-annotate on Linux).
                let frame = capture::capture_from_cli(backend.as_ref(), cap.clone(), auth_tok)?;
                let hash_val = dhash.then(|| format!("{:016x}", compute_dhash(&frame)));
                let need_vision = !raw && (
                    deep
                    || ax_elements.is_empty()
                    || is_ax_sparse(&ax_elements, frame.width(), frame.height())
                    || ax_elements.iter().any(|e| e.label.trim().is_empty())
                );
                let png_bytes = if save.is_some() || need_vision {
                    encode_png(&frame)?
                } else {
                    Vec::new()
                };
                let temp_png = if save.is_none() && need_vision {
                    let p = vayu_core::config::writable_temp_dir().join(format!("vayu-obs-{}.png", std::process::id()));
                    let _ = std::fs::write(&p, &png_bytes);
                    Some(p)
                } else {
                    None
                };
                let ocr_path = if let Some(path) = save.as_ref() {
                    std::fs::write(path, &png_bytes)?;
                    Some(path.as_path())
                } else {
                    temp_png.as_deref()
                };
                let mut vision_elements = Vec::new();
                let mut ocr_note = None;
                let mut vision_provider = if raw { "raw" } else { "none" };
                if need_vision
                    && let Some(p) = ocr_path
                {
                    if deep {
                        match run_llama_mtmd_vlm(p, frame.width(), frame.height()) {
                            Ok(found) => {
                                vision_elements = found;
                                vision_provider = "llama-mtmd-vlm";
                            }
                            Err(vlm_err) => {
                                ocr_note = Some(vlm_err.to_string());
                            }
                        }
                    }
                    if vision_elements.is_empty() {
                        match run_tesseract_ocr(p, frame.width(), frame.height()) {
                            Ok(found) => {
                                vision_elements = found;
                                vision_provider = "tesseract-tsv";
                                ocr_note = None;
                            }
                            Err(e) => match run_rapidocr_uv(p) {
                                Ok(found) => {
                                    vision_elements = found;
                                    vision_provider = "rapidocr-uv";
                                    ocr_note = None;
                                }
                                Err(_) => {
                                    if ocr_note.is_none() {
                                        ocr_note = Some(e.to_string());
                                    }
                                }
                            },
                        }
                    }
                }
                if let Some(p) = temp_png {
                    let _ = std::fs::remove_file(p);
                }

                // Stage 3: Asymmetric containment + IoU merge (deterministic AX bounds + vision recovery).
                let (elements, provider) = match (ax_elements.is_empty(), vision_elements.is_empty(), ax_label) {
                    (false, false, Some(ax_p)) => (
                        merge_ax_and_vision(ax_elements, vision_elements),
                        format!("hybrid({ax_p}+{vision_provider})"),
                    ),
                    (false, true, Some(ax_p)) => (ax_elements, ax_p.to_string()),
                    _ => (vision_elements, vision_provider.to_string()),
                };

                if let Some(needle) = wait_text.as_deref() {
                    let needle_l = needle.to_lowercase();
                    if elements.iter().any(|e| e.label.to_lowercase().contains(&needle_l)) {
                        break (
                            frame.width(),
                            frame.height(),
                            frame.logical_size.0,
                            frame.logical_size.1,
                            frame.origin,
                            frame.scale_factor,
                            frame.pixels.len(),
                            hash_val,
                            png_bytes,
                            elements,
                            ocr_note,
                            provider,
                        );
                    }
                    if std::time::Instant::now() >= deadline {
                        return Err(VayuError::Runtime(format!("timed out waiting for text '{needle}'")));
                    }
                    std::thread::sleep(std::time::Duration::from_millis(300));
                } else {
                    break (
                        frame.width(),
                        frame.height(),
                        frame.logical_size.0,
                        frame.logical_size.1,
                        frame.origin,
                        frame.scale_factor,
                        frame.pixels.len(),
                        hash_val,
                        png_bytes,
                        elements,
                        ocr_note,
                        provider,
                    );
                }
            };

            let mut out = json!({
                "width": obs_w,
                "height": obs_h,
                "logical_width": obs_lw,
                "logical_height": obs_lh,
                "origin": [obs_origin.0, obs_origin.1],
                "scale_factor": obs_scale,
                "bytes": obs_bytes,
                "platform": backend.name(),
                "capture_method": backend.capture_method(),
            });
            if let Some(transport) = backend.capture_transport() {
                out["capture_transport"] = json!(transport);
            }
            if let Some(c) = cell {
                out["cell"] = json!(c.to_ascii_uppercase());
            }
            if let Some(h) = obs_dhash {
                out["dhash"] = json!(h);
            }
            if let Some(path) = save.as_ref() {
                out["saved"] = json!(path.display().to_string());
                out["png_bytes"] = json!(png_bytes.len());
            }

            let mut enriched = enrich_elements(&elements, obs_w, obs_h);
            if let Some(needle) = find.as_deref() {
                let nl = needle.to_lowercase();
                enriched.retain(|g| {
                    g.label.to_lowercase().contains(&nl) || g.neighbor.to_lowercase().contains(&nl)
                });
            }
            if let Some(reg) = region.as_deref() {
                enriched.retain(|g| extras::cell_in_region(&g.cell, reg));
            }
            let total = enriched.len();
            let filtered_elems: Vec<_> = elements
                .iter()
                .filter(|e| enriched.iter().any(|g| g.id == e.id))
                .cloned()
                .collect();

            out["count"] = json!(total);
            out["provider"] = json!(provider);
            if let Some(note) = ocr_note {
                out["warning"] = json!(note);
            }
            if total > 0 {
                let rows: Vec<_> = enriched
                    .into_iter()
                    .take(limit)
                    .map(|g| {
                        json!({
                            "id": g.id,
                            "kind": g.kind,
                            "label": g.label,
                            "cell": g.cell,
                            "x": g.x,
                            "y": g.y,
                            "w": g.w,
                            "h": g.h,
                            "neighbor": g.neighbor,
                        })
                    })
                    .collect();
                let default_fields = fields.as_deref().unwrap_or("id,kind,label,cell,neighbor");
                out["elements"] = json!(axi::project_fields(rows, Some(default_fields)));
            } else if !raw {
                out["elements"] = json!("0 matching text elements detected");
            }
            if ascii {
                out["ascii"] = json!(render_ascii_map(&filtered_elems, obs_w, obs_h, 88, 26));
            }
            out["latency_ms"] = json!(((t0.elapsed().as_secs_f64() * 10000.0).round()) / 10.0);
            Ok((out, vec![observe_next_hint()]))
        }
        Commands::Act { action } => {
            let backend = default_backend();
            match action {
                ActCmd::Click { x, y, button, clicks, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "click", "")?;
                    }
                    let btn = parse_button(&button)?;
                    backend.click(x, y, btn, clicks)?;
                    audit::record_audit_with_args("click", "", "ok", Some(json!({"op":"click","x":x,"y":y,"button":button,"clicks":clicks})));
                    Ok((json!({ "ok": true, "x": x, "y": y, "button": button, "clicks": clicks }), vec![]))
                }
                ActCmd::Drag { x1, y1, x2, y2, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "drag", "")?;
                    }
                    backend.drag(x1, y1, x2, y2)?;
                    audit::record_audit_with_args("drag", "", "ok", Some(json!({"op":"drag","x1":x1,"y1":y1,"x2":x2,"y2":y2})));
                    Ok((json!({ "ok": true, "from": [x1, y1], "to": [x2, y2] }), vec![]))
                }
                ActCmd::Scroll { x, y, dx, dy } => {
                    backend.scroll(x, y, dx, dy)?;
                    audit::record_audit_with_args("scroll", "", "ok", Some(json!({"op":"scroll","x":x,"y":y,"dx":dx,"dy":dy})));
                    Ok((json!({ "ok": true, "x": x, "y": y, "dx": dx, "dy": dy }), vec![]))
                }
                ActCmd::Type { text, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "type", &text)?;
                    }
                    backend.type_text(&text)?;
                    audit::record_audit_with_args("type", "", "ok", Some(json!({"op":"type","text":text})));
                    Ok((json!({ "ok": true, "chars": text.chars().count() }), vec![]))
                }
                ActCmd::Press { key, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "press", &key)?;
                    }
                    backend.press_key(&key)?;
                    audit::record_audit_with_args("press", "", "ok", Some(json!({"op":"press","key":key})));
                    Ok((json!({ "ok": true, "key": key }), vec![]))
                }
                ActCmd::Dblclick { x, y, button, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "dblclick", "")?;
                    }
                    let btn = parse_button(&button)?;
                    backend.click(x, y, btn, 2)?;
                    audit::record_audit_with_args("dblclick", "", "ok", Some(json!({"op":"dblclick","x":x,"y":y,"button":button})));
                    Ok((json!({ "ok": true, "x": x, "y": y, "button": button, "clicks": 2 }), vec![]))
                }
                ActCmd::Paste { text, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "paste", &text)?;
                    }
                    let res = extras::clipboard_paste(backend.as_ref(), &text)?;
                    audit::record_audit_with_args("paste", "", "ok", Some(json!({"op":"paste","text":text})));
                    Ok((res, vec![]))
                }
                ActCmd::Combo { chord, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "combo", &chord)?;
                    }
                    let parts: Vec<&str> = chord.split('+').map(str::trim).filter(|s| !s.is_empty()).collect();
                    if parts.len() < 2 {
                        return Err(VayuError::InvalidArgs(
                            "combo chord must contain at least one modifier and key (e.g. ctrl+l)".into(),
                        ));
                    }
                    let (key, mods) = parts.split_last().unwrap();
                    backend.key_combo(mods, key)?;
                    audit::record_audit_with_args("combo", "", "ok", Some(json!({"op":"combo","chord":chord})));
                    Ok((json!({ "ok": true, "chord": chord }), vec![]))
                }
                ActCmd::ClickText { text, button, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "click", &text)?;
                    }
                    let btn = parse_button(&button)?;
                    let (used_provider, matched, cx, cy) = capture::locate_text_element(backend.as_ref(), &text)?;
                    backend.click(cx, cy, btn, 1)?;
                    audit::record_audit_with_args("click_text", "", "ok", Some(json!({"text":text,"x":cx,"y":cy})));
                    Ok((
                        json!({
                            "ok": true,
                            "matched": matched,
                            "x": cx,
                            "y": cy,
                            "button": button,
                            "provider": used_provider,
                        }),
                        vec![],
                    ))
                }
                ActCmd::Run { file, stdin } => {
                    let raw = if stdin {
                        use std::io::Read;
                        let mut buf = String::new();
                        std::io::stdin().read_to_string(&mut buf)?;
                        buf
                    } else if let Some(path) = file {
                        std::fs::read_to_string(path)?
                    } else {
                        return Err(VayuError::InvalidArgs("pass --file <macro.json> or --stdin".into()));
                    };
                    Ok((extras::run_batch_actions(&cfg, backend.as_ref(), &raw)?, vec![]))
                }
            }
        }
        Commands::Swarm { action } => {
            let mut mgr = SwarmManager::new(cfg.swarm.clone())?;
            match action {
                SwarmCmd::Ls { fields } => {
                    let workers = mgr.list();
                    if workers.is_empty() {
                        return Ok((
                            json!({ "count": 0, "workers": "0 workers found in swarm registry" }),
                            vec!["Run `vayu swarm spawn <id> --task \"<desc>\"` to start a worker".into()],
                        ));
                    }
                    let rows: Vec<_> = workers
                        .iter()
                        .map(|w| {
                            json!({
                                "id": w.id,
                                "agent": w.agent,
                                "backend": w.backend,
                                "status": w.status,
                                "stalled": w.stalled,
                            })
                        })
                        .collect();
                    let total = rows.len();
                    let projected = axi::project_fields(rows, fields.as_deref());
                    Ok((
                        json!({ "count": total, "workers": projected }),
                        vec!["Run `vayu swarm peek <id>` to inspect worker output".into()],
                    ))
                }
                SwarmCmd::Spawn { id, task, agent, repo } => {
                    let rec = mgr.spawn(&id, &repo, &task, agent.as_deref(), None)?;
                    audit::record_audit("swarm_spawn", &id, "ok");
                    Ok((
                        json!({
                            "id": rec.id,
                            "agent": rec.agent,
                            "backend": rec.backend,
                            "worktree": rec.worktree,
                            "branch": rec.branch,
                            "status": rec.status,
                        }),
                        vec![format!("Run `vayu swarm peek {id}` to inspect output")],
                    ))
                }
                SwarmCmd::Peek { id, lines, full } => {
                    let raw = mgr.peek(&id, lines)?;
                    let (output, truncated) = axi::truncate_text(&raw, 1200, full);
                    let helps = if truncated.is_some() {
                        vec![format!("Run `vayu swarm peek {id} --lines {lines} --full` for full output")]
                    } else {
                        vec![]
                    };
                    Ok((json!({ "id": id, "output": output }), helps))
                }
                SwarmCmd::Send { id, text } => {
                    mgr.send(&id, &text)?;
                    Ok((json!({ "ok": true, "id": id }), vec![]))
                }
                SwarmCmd::Keys { id, keys } => {
                    mgr.send_keys(&id, &keys)?;
                    Ok((json!({ "ok": true, "id": id, "keys": keys }), vec![]))
                }
                SwarmCmd::Wait { id, timeout } => {
                    let rec = mgr.wait(&id, timeout, 500)?;
                    Ok((
                        json!({ "id": rec.id, "status": rec.status, "stalled": rec.stalled }),
                        vec![],
                    ))
                }
                SwarmCmd::View { id, name, title, body, clear } => {
                    if clear {
                        mgr.clear_view(&id, &name)?;
                    } else {
                        mgr.view(&id, &name, &title, &body)?;
                    }
                    Ok((json!({ "ok": true, "id": id, "view": name, "cleared": clear }), vec![]))
                }
                SwarmCmd::Stop { id, force } => {
                    mgr.stop(&id, true, force)?;
                    audit::record_audit("swarm_stop", &id, "ok");
                    Ok((json!({ "ok": true, "stopped": id }), vec![]))
                }
                SwarmCmd::Server { ensure } => {
                    let st = if ensure { mgr.ensure_herdr()? } else { mgr.server_status() };
                    Ok((serde_json::to_value(st).unwrap_or(json!({})), vec![]))
                }
                SwarmCmd::Link { from, to } => {
                    let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
                    let resp = daemon::call_daemon("swarm_link", json!({ "from": from, "to": to }), tok)?;
                    Ok((resp.result.unwrap_or(json!({ "ok": resp.ok })), vec![]))
                }
            }
        }
        Commands::Voice { action } => match action {
            VoiceCmd::Status => {
                let mut val = serde_json::to_value(probe_providers(&cfg)).unwrap_or(json!({}));
                if let Some(obj) = val.as_object_mut() {
                    obj.insert("adapters".into(), serde_json::to_value(probe_voice_adapters()).unwrap_or(json!([])));
                }
                Ok((val, vec![]))
            }
            VoiceCmd::Filter { text } => {
                let cleaned = strip_markdown_for_tts(&text);
                Ok((json!({ "speakable": !cleaned.is_empty(), "text": cleaned }), vec![]))
            }
            VoiceCmd::Stt { file, provider } => {
                let p = provider.trim().to_ascii_lowercase();
                if p == "whisper" || p == "whisper-cli" {
                    if file.trim().is_empty() {
                        return Err(VayuError::InvalidArgs("audio WAV path required for --provider whisper".into()));
                    }
                    let transcript = transcribe_with_whisper_cli(std::path::Path::new(&file), None)?;
                    Ok((json!({ "provider": "whisper-cli", "transcript": transcript }), vec![]))
                } else if p == "sherpa-onnx" || p == "sherpa" || (p.is_empty() && cfg.voice.stt_provider.eq_ignore_ascii_case("sherpa-onnx")) {
                    if file.trim().is_empty() {
                        return Err(VayuError::InvalidArgs("16 kHz mono WAV path required for sherpa-onnx".into()));
                    }
                    let transcript = transcribe_with_sherpa_onnx(std::path::Path::new(&file))?;
                    Ok((json!({ "provider": "sherpa-onnx", "transcript": transcript }), vec![]))
                } else {
                    if file.trim().is_empty() {
                        return Err(VayuError::InvalidArgs("audio file path required".into()));
                    }
                    let transcript = stt_transcribe_file(std::path::Path::new(&file), &cfg.voice)?;
                    Ok((json!({ "provider": "sarvam", "transcript": transcript }), vec![]))
                }
            }
            VoiceCmd::Tts { text, out } => {
                let cleaned = strip_markdown_for_tts(&text);
                let tts_p = cfg.tts.provider.to_ascii_lowercase();
                let (used, bytes) = if tts_p == "sarvam" {
                    ("sarvam", tts_synthesize(&cleaned, &cfg.tts)?)
                } else if tts_p == "ollama" {
                    ("ollama", vayu_voice::ollama_speak_wav(&cleaned, None, Some("default"), vayu_voice::DEFAULT_OLLAMA_URL)?)
                } else if tts_p == "sherpa-onnx" {
                    ("sherpa-onnx", synthesize_with_sherpa_onnx(&cleaned, &out)?)
                } else {
                    ("openai-http", openai_speech_pcm(&cleaned, &cfg.tts, std::time::Duration::from_secs(15))?)
                };
                if used != "sherpa-onnx" {
                    std::fs::write(&out, &bytes)?;
                }
                Ok((json!({ "provider": used, "bytes": bytes.len(), "saved": out.display().to_string() }), vec![]))
            }
        },
        Commands::Safety { action } => match action {
            SafetyCmd::Status => {
                let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
                match daemon::call_daemon("safety_status", json!({}), tok) {
                    Ok(resp) if resp.ok => Ok((resp.result.unwrap_or(json!({})), vec![])),
                    _ => Ok((
                        json!({
                            "mode": cfg.gate.mode,
                            "daemon": "stopped",
                            "deny_apps": cfg.gate.deny_apps.len(),
                            "patterns": cfg.gate.patterns.len(),
                        }),
                        vec![],
                    )),
                }
            }
            SafetyCmd::Rules => Ok((serde_json::to_value(&cfg.gate).unwrap_or(json!({})), vec![])),
            SafetyCmd::Check { app, title, cmd, text } => {
                let d = SafetyPolicy::new(cfg.gate.clone()).evaluate(&app, &title, &cmd, &text);
                Ok((serde_json::to_value(d).unwrap_or(json!({})), vec![]))
            }
        },
        Commands::Audit { action, limit } => match action {
            Some(AuditCmd::Compile { limit: l }) => Ok((extras::compile_audit_macro(l)?, vec![])),
            Some(AuditCmd::Tail { limit: l }) => {
                let entries = audit::read_tail(l)?;
                if entries.is_empty() {
                    Ok((json!({ "count": 0, "entries": "0 audit entries recorded" }), vec![]))
                } else {
                    Ok((json!({ "count": entries.len(), "entries": entries }), vec![]))
                }
            }
            None => {
                let entries = audit::read_tail(limit)?;
                if entries.is_empty() {
                    Ok((json!({ "count": 0, "entries": "0 audit entries recorded" }), vec![]))
                } else {
                    Ok((json!({ "count": entries.len(), "entries": entries }), vec![]))
                }
            }
        },
        Commands::Live { action } => {
            let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
            let method = match action {
                LiveCmd::Start => "live_start",
                LiveCmd::Stop => "live_stop",
                LiveCmd::Status => "live_status",
            };
            let resp = daemon::call_daemon(method, json!({}), tok)?;
            if resp.ok {
                Ok((resp.result.unwrap_or(json!({ "ok": true })), vec![]))
            } else {
                let msg = resp.error.map(|e| e.message).unwrap_or_else(|| "daemon error".into());
                Err(VayuError::Runtime(msg))
            }
        }
        Commands::Hud { action } => {
            let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
            let method = match action {
                HudCmd::Status => "state",
                HudCmd::Show => "show",
                HudCmd::Hide => "hide",
                HudCmd::Toggle => "toggle_hud",
                HudCmd::Listen => "listen",
                HudCmd::Stop => "stop",
            };
            let resp = daemon::call_daemon(method, json!({}), tok)?;
            if resp.ok {
                Ok((resp.result.unwrap_or(json!({ "ok": true })), vec![]))
            } else {
                let msg = resp.error.map(|e| e.message).unwrap_or_else(|| "daemon error".into());
                Err(VayuError::Runtime(msg))
            }
        }
        Commands::Draw { kind, x, y, w, h, label, color, id, ttl_ms, clear } => {
            let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
            let (method, params) = if clear {
                ("clear_overlay", json!({ "id": id }))
            } else {
                let resolved_ttl = reflex::resolve_overlay_ttl_ms(&cfg, ttl_ms);
                ("draw", json!({
                    "kind": kind,
                    "x": x,
                    "y": y,
                    "w": w,
                    "h": h,
                    "label": label,
                    "color": color,
                    "id": id,
                    "ttl_ms": resolved_ttl,
                }))
            };
            let resp = daemon::call_daemon(method, params, tok)?;
            if resp.ok {
                Ok((resp.result.unwrap_or(json!({ "ok": true })), vec![]))
            } else {
                let msg = resp.error.map(|e| e.message).unwrap_or_else(|| "daemon error".into());
                Err(VayuError::Runtime(msg))
            }
        }
        Commands::Ask { prompt, agent, project, timeout } => {
            let t0 = std::time::Instant::now();
            let backend = default_backend();
            let preamble = skills::build_skills_context(backend.name(), &prompt);
            let (full_prompt, effective_agent, proj_cwd) = if let Some(pid) = project.as_deref() {
                let p = sessions::get_project(pid)
                    .ok_or_else(|| VayuError::NotFound(format!("project '{pid}' not found")))?;
                let eff = daemon::resolve_effective_agent(agent.as_deref(), &p.default_agent, &cfg.voice.default_backend);
                let cwd = (!p.cwd.is_empty()).then(|| PathBuf::from(&p.cwd));
                let inst = if p.instructions.trim().is_empty() {
                    preamble
                } else {
                    format!("{preamble}\n\n{}", p.instructions)
                };
                (daemon::format_prompt_with_context(&inst, &[], &prompt), Some(eff), cwd)
            } else {
                (daemon::format_prompt_with_context(&preamble, &[], &prompt), agent, None)
            };
            let (resolved_agent, reply) =
                agent::run_agent_prompt(&cfg, effective_agent.as_deref(), &full_prompt, timeout, proj_cwd.as_deref())?;
            Ok((
                json!({
                    "agent": resolved_agent,
                    "reply": reply,
                    "latency_ms": t0.elapsed().as_millis() as u64,
                }),
                vec![],
            ))
        }
        Commands::Project { action } => match action {
            ProjectCmd::List => {
                let rows = sessions::list_project_summaries();
                Ok((json!({ "projects": rows, "count": rows.len() }), vec![]))
            }
            ProjectCmd::Get { id } => {
                let (project, linked) = sessions::get_project_detail(&id)
                    .ok_or_else(|| VayuError::NotFound(format!("project '{id}' not found")))?;
                Ok((json!({ "project": project, "sessions": linked }), vec![]))
            }
            ProjectCmd::Create { name, cwd, instructions, agent } => {
                let proj = sessions::create_project(&name, &cwd, &instructions, &agent)?;
                Ok((json!({ "project": proj }), vec![]))
            }
            ProjectCmd::Update { id, name, cwd, instructions, agent } => {
                let proj = sessions::update_project(
                    &id,
                    sessions::ProjectPatch {
                        name,
                        cwd,
                        instructions,
                        default_agent: agent,
                    },
                )?;
                Ok((json!({ "project": proj }), vec![]))
            }
            ProjectCmd::Delete { id } => {
                let res = sessions::delete_project(&id)?;
                Ok((json!(res), vec![]))
            }
        },
        Commands::Skills { action } => {
            let platform = default_backend().name().to_string();
            match action {
                SkillsCmd::List => {
                    let rows = skills::list_skills(&platform);
                    Ok((json!({ "skills": rows, "count": rows.len() }), vec![]))
                }
                SkillsCmd::Enable { id } => {
                    let s = skills::set_skill_enabled(&platform, &id, true)?;
                    Ok((json!({ "skill": s }), vec![]))
                }
                SkillsCmd::Disable { id } => {
                    let s = skills::set_skill_enabled(&platform, &id, false)?;
                    Ok((json!({ "skill": s }), vec![]))
                }
                SkillsCmd::Add { name, file, description } => {
                    let content = std::fs::read_to_string(&file)?;
                    let s = skills::install_skill(
                        &name,
                        &name,
                        &description,
                        "local",
                        &file.display().to_string(),
                        &content,
                    )?;
                    Ok((json!({ "skill": s }), vec![]))
                }
                SkillsCmd::Remove { id } => {
                    let deleted = skills::delete_skill(&platform, &id)?;
                    Ok((json!({ "deleted": deleted, "id": id }), vec![]))
                }
            }
        }
        Commands::Daemon { action } => match action {
            DaemonCmd::Start { tcp, allow_prompt } => {
                let rt = tokio::runtime::Runtime::new()
                    .map_err(|e| VayuError::Runtime(e.to_string()))?;
                rt.block_on(daemon::run_daemon(cfg, tcp, allow_prompt))?;
                Ok((json!({ "ok": true, "stopped": true }), vec![]))
            }
            DaemonCmd::Stop => {
                let stopped = daemon::stop_daemon()?;
                if stopped {
                    Ok((json!({ "ok": true, "stopped": true }), vec![]))
                } else {
                    Ok((json!({ "ok": true, "status": "already stopped (no-op)" }), vec![]))
                }
            }
            DaemonCmd::Status => {
                let sock = runtime_socket_path();
                let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
                match daemon::call_daemon("ping", json!({}), tok) {
                    Ok(resp) if resp.ok => Ok((
                        json!({
                            "running": true,
                            "socket": sock.display().to_string(),
                            "info": resp.result.unwrap_or(json!({})),
                        }),
                        vec![],
                    )),
                    _ => Ok((
                        json!({
                            "running": false,
                            "socket": sock.display().to_string(),
                        }),
                        vec!["Run `vayu daemon start --tcp 127.0.0.1:7878 --allow-prompt` to start daemon".into()],
                    )),
                }
            }
            DaemonCmd::Abort => {
                let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
                let resp = daemon::call_daemon("abort", json!({}), tok)?;
                Ok((resp.result.unwrap_or(json!({ "ok": resp.ok })), vec![]))
            }
            DaemonCmd::Interrupt => {
                let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
                let resp = daemon::call_daemon("interrupt", json!({}), tok)?;
                Ok((resp.result.unwrap_or(json!({ "ok": resp.ok })), vec![]))
            }
            DaemonCmd::Steer { note } => {
                let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
                let resp = daemon::call_daemon("steer", json!({ "note": note }), tok)?;
                Ok((resp.result.unwrap_or(json!({ "ok": resp.ok })), vec![]))
            }
            DaemonCmd::Call { method, params } => {
                let parsed: serde_json::Value = serde_json::from_str(&params)?;
                let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
                let resp = daemon::call_daemon(&method, parsed, tok)?;
                if resp.ok {
                    Ok((resp.result.unwrap_or(json!({ "ok": true })), vec![]))
                } else {
                    Err(VayuError::Runtime(
                        resp.error.map(|e| e.message).unwrap_or_else(|| "rpc failed".into()),
                    ))
                }
            }
        },
        Commands::Config { action } => match action {
            ConfigCmd::Path => Ok((config_cmd::handle_config_path(), vec![])),
            ConfigCmd::Show => Ok((config_cmd::handle_config_show(&cfg), vec![])),
            ConfigCmd::Init { force } => Ok((config_cmd::handle_config_init(force)?, vec![])),
        },
        Commands::Warm => Ok((config_cmd::handle_warm_status(&cfg), vec![])),
        Commands::Stream => Ok((config_cmd::handle_stream_status(&cfg), vec![])),
        Commands::Setup { action, claude, codex, opencode, systemd, hypr, models, check } => {
            if matches!(action, Some(SetupCmd::Hooks)) {
                return Ok((axi::install_all_hooks()?, vec![]));
            }
            let any_flag = claude || codex || opencode || systemd || hypr || models || check;
            if !any_flag {
                return Ok((axi::install_all_hooks()?, vec![]));
            }
            let cmd = axi::portable_bin_command();
            let mut out = json!({});
            if claude {
                out["claude_code"] = json!(axi::install_claude_hook(&cmd)?);
            }
            if codex {
                out["codex"] = json!(axi::install_codex_hook(&cmd)?);
            }
            if opencode {
                out["opencode"] = json!(axi::install_opencode_plugin(&cmd)?);
            }
            if systemd {
                out["systemd"] = extras::install_systemd_unit()?;
            }
            if hypr {
                out["hypr"] = extras::install_hypr_snippet()?;
            }
            if models {
                out["models"] = extras::probe_models();
            }
            if check {
                let skill = std::path::Path::new("SKILL.md");
                out["skill_in_sync"] = json!(axi::check_skill_file(skill)?);
            }
            Ok((out, vec![]))
        }
        Commands::Skill { check } => {
            if let Some(path) = check {
                let ok = axi::check_skill_file(&path)?;
                if ok {
                    Ok((json!({ "ok": true, "in_sync": true, "path": path.display().to_string() }), vec![]))
                } else {
                    Err(VayuError::Runtime(format!(
                        "SKILL.md out of sync at {} (run `vayu skill > {}`)",
                        path.display(),
                        path.display()
                    )))
                }
            } else {
                print!("{}", axi::render_skill_md());
                std::process::exit(0);
            }
        }
    }
}

fn main() {
    let raw_args: Vec<String> = std::env::args().collect();
    if axi::try_version_fast_path(&raw_args) {
        return;
    }

    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_target(false)
        .init();

    let as_json_flag = raw_args.iter().any(|a| a == "--json");
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            if matches!(e.kind(), clap::error::ErrorKind::DisplayHelp) {
                print!("{e}");
                std::process::exit(0);
            }
            let first = e.to_string().lines().next().unwrap_or("invalid arguments").replace("error: ", "");
            let sub = raw_args.get(1).map(String::as_str).unwrap_or("");
            let hint = match sub {
                "observe" => "valid flags for observe: --target, --cell, --dhash, --save, --ascii, --deep, --raw, --json",
                "windows" => "valid flags for windows: --fields, --json",
                "swarm" => "valid subcommands: ls, spawn, peek, send, keys, wait, view, stop, server, link",
                "daemon" => "valid subcommands: start (--tcp, --allow-prompt), stop, status, abort, interrupt, steer, call",
                "ask" => "usage: vayu ask \"<prompt>\" [--agent codex|omp|claude|opencode] [--project <id>] [--timeout 120]",
                "project" => "valid subcommands: list, get, create, update, delete",
                "skills" => "valid subcommands: list, enable, disable, add, remove",
                "config" => "valid subcommands: path, show, init",
                "act" => "valid subcommands: click, dblclick, drag, scroll, type, paste, press, combo, run",
                "voice" => "valid subcommands: status, filter, stt, tts",
                "audit" => "valid subcommands: tail, compile",
                "safety" => "valid subcommands: status, rules, check",
                "hud" => "valid subcommands: status, show, hide, toggle, listen, stop",
                "live" => "valid subcommands: start, stop, status (rebuild with `--features live-ws` to connect)",
                "draw" => "usage: vayu draw [box|circle|arrow|underline|text|badge|pointer] --x 100 --y 100 [--w 200 --h 80 --label \"...\"] [--ttl-ms 5000|0] | vayu draw --clear [--id <id>]",
                "setup" => "valid flags: --claude, --codex, --opencode, --systemd, --hypr, --models, --check (or `hooks`)",
                _ => "Run `vayu <subcommand> --help` for valid flags and usage.",
            };
            emit_error(&first, "invalid_args", Some(hint), as_json_flag);
            std::process::exit(2);
        }
    };

    let as_json = cli.json;
    match run(cli) {
        Ok((val, helps)) => {
            let refs: Vec<&str> = helps.iter().map(String::as_str).collect();
            commands::print_output_with_help(&val, &refs, as_json);
        }
        Err(err) => {
            emit_error(&err.to_string(), err.code(), None, as_json);
            let code = match err {
                VayuError::InvalidArgs(_) => 2,
                _ => 1,
            };
            std::process::exit(code);
        }
    }
}
