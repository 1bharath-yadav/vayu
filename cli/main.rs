//! Vayu unified AXI CLI entrypoint (`vayu`).

mod audit;
mod axi;
mod commands;
mod config_cmd;
mod daemon;

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use serde_json::json;
use vayu_core::config::{Config, runtime_socket_path};
use vayu_core::{CaptureTarget, MouseButton, Result, SafetyPolicy, VayuError, emit_error};
use vayu_perception::{
    cell_to_bounds, compute_dhash, encode_png, enrich_elements, render_ascii_map,
    run_tesseract_ocr,
};
use vayu_platform::default_backend;
use vayu_swarm::SwarmManager;
use vayu_voice::{probe_providers, strip_markdown_for_tts};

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
        /// Use full OpenVINO/OmniParser icon+OCR pipeline via `oa` when installed
        #[arg(long)]
        deep: bool,
        /// Skip OCR grounding and return raw capture metadata only
        #[arg(long)]
        raw: bool,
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
    /// Inspect recent gated action audit log entries
    Audit {
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
    /// Control the floating HUD / Android bubble via the running daemon
    Hud {
        #[command(subcommand)]
        action: HudCmd,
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
    /// Inspect `[stream]` live keyframe ring-buffer config
    Stream,
    /// Install or repair agent session hooks (Claude Code, Codex, OpenCode)
    Setup {
        #[command(subcommand)]
        action: SetupCmd,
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
    Path,
    Show,
    Init {
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand)]
enum WorkspaceCmd {
    Active,
    Switch { target: String },
}

#[derive(Subcommand)]
enum WindowCmd {
    Focus { id: String },
    Close { id: String },
    Move { id: String, workspace: String },
}

#[derive(Subcommand)]
enum ActCmd {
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
    Drag {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        #[arg(long)]
        yes: bool,
    },
    Scroll {
        x: i32,
        y: i32,
        #[arg(long, default_value_t = 0)]
        dx: i32,
        #[arg(long, default_value_t = -3)]
        dy: i32,
    },
    Type {
        text: String,
        #[arg(long)]
        yes: bool,
    },
    Press {
        key: String,
        #[arg(long)]
        yes: bool,
    },
    Combo {
        /// Key chord like `ctrl+l` or `super+shift+h`
        chord: String,
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
enum SwarmCmd {
    Ls {
        #[arg(long)]
        fields: Option<String>,
    },
    Spawn {
        id: String,
        #[arg(long)]
        task: String,
        #[arg(long)]
        agent: Option<String>,
        #[arg(long, default_value = ".")]
        repo: PathBuf,
    },
    Peek {
        id: String,
        #[arg(long, default_value_t = 40)]
        lines: usize,
        #[arg(long)]
        full: bool,
    },
    Send {
        id: String,
        text: String,
    },
    Keys {
        id: String,
        keys: String,
    },
    Wait {
        id: String,
        #[arg(long, default_value_t = 60)]
        timeout: u64,
    },
    View {
        id: String,
        name: String,
        title: String,
        body: String,
    },
    Stop {
        id: String,
        #[arg(long)]
        force: bool,
    },
    Server,
    Link {
        from: String,
        to: String,
    },
}

#[derive(Subcommand)]
enum VoiceCmd {
    Status,
    Filter { text: String },
}

#[derive(Subcommand)]
enum SafetyCmd {
    Rules,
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
enum HudCmd {
    Status,
    Show,
    Hide,
    Toggle,
    Listen,
    Stop,
}

#[derive(Subcommand)]
enum DaemonCmd {
    Start {
        #[arg(long)]
        tcp: Option<String>,
    },
    Stop,
    Status,
    Call {
        method: String,
        #[arg(long, default_value = "{}")]
        params: String,
    },
}

#[derive(Subcommand)]
enum SetupCmd {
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
        Commands::Windows { fields } => {
            let backend = default_backend();
            let val = commands::windows_payload(backend.as_ref(), fields.as_deref())?;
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
                WindowCmd::Move { id, workspace } => {
                    backend.move_window_to_workspace(&id, &workspace)?;
                    Ok((json!({ "ok": true, "id": id, "workspace": workspace }), vec![]))
                }
            }
        }
        Commands::Observe { target, cell, dhash, save, ascii, deep, raw } => {
            let t0 = std::time::Instant::now();
            if deep && target == "screen" && cell.is_none() {
                let oa_out = std::process::Command::new("oa")
                    .args(["observe", "--no-daemon", "--json"])
                    .args(if ascii { vec!["--ascii"] } else { vec![] })
                    .output();
                if let Ok(res) = oa_out
                    && res.status.success()
                    && let Ok(parsed) = serde_json::from_slice::<serde_json::Value>(&res.stdout)
                {
                    return Ok((parsed, vec!["Run `vayu act click <x> <y>` using grounded targets".into()]));
                }
            }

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
            let frame = backend.capture_frame(cap)?;
            let mut out = json!({
                "width": frame.width,
                "height": frame.height,
                "bytes": frame.pixels.len(),
                "platform": backend.name(),
            });
            if let Some(c) = cell {
                out["cell"] = json!(c.to_ascii_uppercase());
            }
            if dhash {
                out["dhash"] = json!(format!("{:016x}", compute_dhash(&frame)));
            }

            let png_bytes = encode_png(&frame)?;
            let temp_png = if save.is_none() && !raw {
                let p = std::env::temp_dir().join(format!("vayu-obs-{}.png", std::process::id()));
                let _ = std::fs::write(&p, &png_bytes);
                Some(p)
            } else {
                None
            };
            let ocr_path = if let Some(path) = save.as_ref() {
                std::fs::write(path, &png_bytes)?;
                out["saved"] = json!(path.display().to_string());
                out["png_bytes"] = json!(png_bytes.len());
                Some(path.as_path())
            } else {
                temp_png.as_deref()
            };

            let mut elements = Vec::new();
            let mut ocr_note = None;
            if !raw
                && let Some(p) = ocr_path
            {
                match run_tesseract_ocr(p, frame.width, frame.height) {
                    Ok(found) => elements = found,
                    Err(e) => ocr_note = Some(e.to_string()),
                }
            }
            if let Some(p) = temp_png {
                let _ = std::fs::remove_file(p);
            }

            let enriched = enrich_elements(&elements, frame.width, frame.height);
            out["count"] = json!(enriched.len());
            out["provider"] = json!(if raw { "raw" } else { "tesseract-tsv" });
            if let Some(note) = ocr_note {
                out["warning"] = json!(note);
            }
            if !enriched.is_empty() {
                let compact: Vec<_> = enriched
                    .iter()
                    .take(60)
                    .map(|g| {
                        json!({
                            "id": g.id,
                            "kind": g.kind,
                            "label": g.label,
                            "cell": g.cell,
                            "neighbor": g.neighbor,
                        })
                    })
                    .collect();
                out["elements"] = json!(compact);
            } else if !raw {
                out["elements"] = json!("0 text elements detected");
            }
            if ascii {
                out["ascii"] = json!(render_ascii_map(&elements, frame.width, frame.height, 88, 26));
            }
            out["latency_ms"] = json!(((t0.elapsed().as_secs_f64() * 10.0).round()) / 10.0);
            let helps = if enriched.is_empty() {
                vec!["Try `vayu observe --deep --ascii` for icon+OCR grounding via OpenVINO".into()]
            } else {
                vec!["Run `vayu observe --deep --ascii` for full icon+OCR grounding or `vayu observe --cell A1` to zoom".into()]
            };
            Ok((out, helps))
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
                    Ok((json!({ "ok": true, "x": x, "y": y, "button": button, "clicks": clicks }), vec![]))
                }
                ActCmd::Drag { x1, y1, x2, y2, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "drag", "")?;
                    }
                    backend.drag(x1, y1, x2, y2)?;
                    Ok((json!({ "ok": true, "from": [x1, y1], "to": [x2, y2] }), vec![]))
                }
                ActCmd::Scroll { x, y, dx, dy } => {
                    backend.scroll(x, y, dx, dy)?;
                    Ok((json!({ "ok": true, "x": x, "y": y, "dx": dx, "dy": dy }), vec![]))
                }
                ActCmd::Type { text, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "type", &text)?;
                    }
                    backend.type_text(&text)?;
                    Ok((json!({ "ok": true, "chars": text.chars().count() }), vec![]))
                }
                ActCmd::Press { key, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "press", &key)?;
                    }
                    backend.press_key(&key)?;
                    Ok((json!({ "ok": true, "key": key }), vec![]))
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
                    Ok((json!({ "ok": true, "chord": chord }), vec![]))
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
                    mgr.send(&id, &keys)?;
                    Ok((json!({ "ok": true, "id": id, "keys": keys }), vec![]))
                }
                SwarmCmd::Wait { id, timeout } => {
                    let rec = mgr.wait(&id, timeout, 500)?;
                    Ok((
                        json!({ "id": rec.id, "status": rec.status, "stalled": rec.stalled }),
                        vec![],
                    ))
                }
                SwarmCmd::View { id, name, title, body } => {
                    mgr.view(&id, &name, &title, &body)?;
                    Ok((json!({ "ok": true, "id": id, "view": name }), vec![]))
                }
                SwarmCmd::Stop { id, force } => {
                    mgr.stop(&id, true, force)?;
                    audit::record_audit("swarm_stop", &id, "ok");
                    Ok((json!({ "ok": true, "stopped": id }), vec![]))
                }
                SwarmCmd::Server => Ok((
                    serde_json::to_value(mgr.server_status()).unwrap_or(json!({})),
                    vec![],
                )),
                SwarmCmd::Link { from, to } => {
                    let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
                    let resp = daemon::call_daemon("swarm_link", json!({ "from": from, "to": to }), tok)?;
                    Ok((resp.result.unwrap_or(json!({ "ok": resp.ok })), vec![]))
                }
            }
        }
        Commands::Voice { action } => match action {
            VoiceCmd::Status => {
                let status = probe_providers(&cfg);
                Ok((serde_json::to_value(status).unwrap_or(json!({})), vec![]))
            }
            VoiceCmd::Filter { text } => {
                let cleaned = strip_markdown_for_tts(&text);
                Ok((json!({ "speakable": !cleaned.is_empty(), "text": cleaned }), vec![]))
            }
        },
        Commands::Safety { action } => match action {
            SafetyCmd::Rules => Ok((serde_json::to_value(&cfg.gate).unwrap_or(json!({})), vec![])),
            SafetyCmd::Check { app, title, cmd, text } => {
                let d = SafetyPolicy::new(cfg.gate.clone()).evaluate(&app, &title, &cmd, &text);
                Ok((serde_json::to_value(d).unwrap_or(json!({})), vec![]))
            }
        },
        Commands::Audit { limit } => {
            let entries = audit::read_tail(limit)?;
            if entries.is_empty() {
                return Ok((json!({ "count": 0, "entries": "0 audit entries recorded" }), vec![]));
            }
            let count = entries.len();
            Ok((json!({ "count": count, "entries": entries }), vec![]))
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
        Commands::Daemon { action } => match action {
            DaemonCmd::Start { tcp } => {
                let rt = tokio::runtime::Runtime::new()
                    .map_err(|e| VayuError::Runtime(e.to_string()))?;
                rt.block_on(daemon::run_daemon(cfg, tcp))?;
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
                        vec!["Run `vayu daemon start --tcp 127.0.0.1:7878` to start daemon".into()],
                    )),
                }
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
        Commands::Setup { action } => match action {
            SetupCmd::Hooks => {
                let res = axi::install_all_hooks()?;
                Ok((res, vec![]))
            }
        },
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
                "daemon" => "valid subcommands: start, stop, status, call",
                "config" => "valid subcommands: path, show, init",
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
