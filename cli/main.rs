//! Vayu unified CLI entrypoint (`vayu`).

mod commands;
mod daemon;

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use serde_json::json;
use vayu_core::config::{Config, runtime_socket_path};
use vayu_core::{CaptureTarget, MouseButton, Result, SafetyPolicy, VayuError, emit_error};
use vayu_perception::{encode_png, render_ascii_map};
use vayu_platform::default_backend;
use vayu_swarm::SwarmManager;
use vayu_voice::{probe_providers, strip_markdown_for_tts};

#[derive(Parser)]
#[command(name = "vayu", version, about = "Cross-platform desktop & mobile automation CLI")]
struct Cli {
    /// Output machine-readable JSON instead of compact TOON
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List open windows on the active platform backend
    Windows,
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
    /// Capture screen/window and optionally render ASCII layout or save PNG
    Observe {
        #[arg(long, default_value = "screen")]
        target: String,
        #[arg(long)]
        save: Option<PathBuf>,
        #[arg(long)]
        ascii: bool,
    },
    /// Perform safety-gated desktop input actions
    Act {
        #[command(subcommand)]
        action: ActCmd,
    },
    /// Manage multi-agent swarm workers (herdr / tmux + git worktrees)
    Swarm {
        #[command(subcommand)]
        action: SwarmCmd,
    },
    /// Inspect voice providers and TTS hygiene
    Voice {
        #[command(subcommand)]
        action: VoiceCmd,
    },
    /// Inspect or evaluate safety gate rules
    Safety {
        #[command(subcommand)]
        action: SafetyCmd,
    },
    /// Control the floating HUD / Android bubble via the running daemon
    Hud {
        #[command(subcommand)]
        action: HudCmd,
    },
    /// Start or inspect the unified Vayu RPC daemon
    Daemon {
        #[command(subcommand)]
        action: DaemonCmd,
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
}

#[derive(Subcommand)]
enum SwarmCmd {
    Ls,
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
    },
    Send {
        id: String,
        text: String,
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

fn run(cli: Cli) -> Result<serde_json::Value> {
    let cfg = Config::load();
    match cli.command {
        Commands::Windows => {
            let backend = default_backend();
            commands::windows_payload(backend.as_ref())
        }
        Commands::Workspace { action } => {
            let backend = default_backend();
            match action {
                WorkspaceCmd::Active => Ok(json!({
                    "workspace": backend.active_workspace()?.unwrap_or_default(),
                    "platform": backend.name(),
                })),
                WorkspaceCmd::Switch { target } => {
                    backend.switch_workspace(&target)?;
                    Ok(json!({ "ok": true, "workspace": target }))
                }
            }
        }
        Commands::Window { action } => {
            let backend = default_backend();
            match action {
                WindowCmd::Focus { id } => {
                    backend.focus_window(&id)?;
                    Ok(json!({ "ok": true, "focused": id }))
                }
                WindowCmd::Close { id } => {
                    backend.close_window(&id)?;
                    Ok(json!({ "ok": true, "closed": id }))
                }
                WindowCmd::Move { id, workspace } => {
                    backend.move_window_to_workspace(&id, &workspace)?;
                    Ok(json!({ "ok": true, "id": id, "workspace": workspace }))
                }
            }
        }
        Commands::Observe { target, save, ascii } => {
            let backend = default_backend();
            let cap = if target == "screen" {
                CaptureTarget::Screen
            } else if let Some(id) = target.strip_prefix("window:") {
                CaptureTarget::Window(id.into())
            } else {
                return Err(VayuError::InvalidArgs(
                    "target must be 'screen' or 'window:<id>'".into(),
                ));
            };
            let frame = backend.capture_frame(cap)?;
            let mut out = json!({
                "width": frame.width,
                "height": frame.height,
                "bytes": frame.pixels.len(),
                "platform": backend.name(),
            });
            if let Some(path) = save {
                let png_bytes = encode_png(&frame)?;
                std::fs::write(&path, &png_bytes)?;
                out["saved"] = json!(path.display().to_string());
                out["png_bytes"] = json!(png_bytes.len());
            }
            if ascii {
                let map = render_ascii_map(&[], frame.width, frame.height, 48, 16);
                out["ascii"] = json!(map);
            }
            Ok(out)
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
                    Ok(json!({ "ok": true, "x": x, "y": y, "button": button, "clicks": clicks }))
                }
                ActCmd::Drag { x1, y1, x2, y2, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "drag", "")?;
                    }
                    backend.drag(x1, y1, x2, y2)?;
                    Ok(json!({ "ok": true, "from": [x1, y1], "to": [x2, y2] }))
                }
                ActCmd::Scroll { x, y, dx, dy } => {
                    backend.scroll(x, y, dx, dy)?;
                    Ok(json!({ "ok": true, "x": x, "y": y, "dx": dx, "dy": dy }))
                }
                ActCmd::Type { text, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "type", &text)?;
                    }
                    backend.type_text(&text)?;
                    Ok(json!({ "ok": true, "chars": text.chars().count() }))
                }
                ActCmd::Press { key, yes } => {
                    if !yes {
                        commands::check_action_gate(&cfg, backend.as_ref(), "press", &key)?;
                    }
                    backend.press_key(&key)?;
                    Ok(json!({ "ok": true, "key": key }))
                }
            }
        }
        Commands::Swarm { action } => {
            let mut mgr = SwarmManager::new(cfg.swarm.clone())?;
            match action {
                SwarmCmd::Ls => {
                    let workers = mgr.list();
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
                    Ok(json!({ "count": rows.len(), "workers": rows }))
                }
                SwarmCmd::Spawn { id, task, agent, repo } => {
                    let rec = mgr.spawn(&id, &repo, &task, agent.as_deref(), None)?;
                    Ok(json!({
                        "id": rec.id,
                        "agent": rec.agent,
                        "backend": rec.backend,
                        "worktree": rec.worktree,
                        "branch": rec.branch,
                        "status": rec.status,
                    }))
                }
                SwarmCmd::Peek { id, lines } => {
                    let text = mgr.peek(&id, lines)?;
                    Ok(json!({ "id": id, "output": text }))
                }
                SwarmCmd::Send { id, text } => {
                    mgr.send(&id, &text)?;
                    Ok(json!({ "ok": true, "id": id }))
                }
                SwarmCmd::Stop { id, force } => {
                    mgr.stop(&id, true, force)?;
                    Ok(json!({ "ok": true, "stopped": id }))
                }
                SwarmCmd::Server => Ok(serde_json::to_value(mgr.server_status()).unwrap_or(json!({}))),
                SwarmCmd::Link { from, to } => {
                    let tok = (!cfg.daemon.auth_token.is_empty())
                        .then_some(cfg.daemon.auth_token.as_str());
                    let resp = daemon::call_daemon(
                        "swarm_link",
                        json!({ "from": from, "to": to }),
                        tok,
                    )?;
                    Ok(resp.result.unwrap_or(json!({ "ok": resp.ok })))
                }
            }
        }
        Commands::Voice { action } => match action {
            VoiceCmd::Status => {
                let status = probe_providers(&cfg);
                Ok(serde_json::to_value(status).unwrap_or(json!({})))
            }
            VoiceCmd::Filter { text } => {
                let cleaned = strip_markdown_for_tts(&text);
                Ok(json!({ "speakable": !cleaned.is_empty(), "text": cleaned }))
            }
        },
        Commands::Safety { action } => match action {
            SafetyCmd::Rules => Ok(serde_json::to_value(&cfg.gate).unwrap_or(json!({}))),
            SafetyCmd::Check { app, title, cmd, text } => {
                let d = SafetyPolicy::new(cfg.gate.clone()).evaluate(&app, &title, &cmd, &text);
                Ok(serde_json::to_value(d).unwrap_or(json!({})))
            }
        },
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
                Ok(resp.result.unwrap_or(json!({ "ok": true })))
            } else {
                let msg = resp
                    .error
                    .map(|e| e.message)
                    .unwrap_or_else(|| "daemon error".into());
                Err(VayuError::Runtime(msg))
            }
        }
        Commands::Daemon { action } => match action {
            DaemonCmd::Start { tcp } => {
                let rt = tokio::runtime::Runtime::new()
                    .map_err(|e| VayuError::Runtime(e.to_string()))?;
                rt.block_on(daemon::run_daemon(cfg, tcp))?;
                Ok(json!({ "ok": true, "stopped": true }))
            }
            DaemonCmd::Stop => {
                let stopped = daemon::stop_daemon()?;
                Ok(json!({ "ok": true, "stopped": stopped }))
            }
            DaemonCmd::Status => {
                let sock = runtime_socket_path();
                let tok = (!cfg.daemon.auth_token.is_empty())
                    .then_some(cfg.daemon.auth_token.as_str());
                match daemon::call_daemon("ping", json!({}), tok) {
                    Ok(resp) if resp.ok => Ok(json!({
                        "running": true,
                        "socket": sock.display().to_string(),
                        "info": resp.result.unwrap_or(json!({})),
                    })),
                    _ => Ok(json!({
                        "running": false,
                        "socket": sock.display().to_string(),
                    })),
                }
            }
            DaemonCmd::Call { method, params } => {
                let parsed: serde_json::Value = serde_json::from_str(&params)?;
                let tok = (!cfg.daemon.auth_token.is_empty())
                    .then_some(cfg.daemon.auth_token.as_str());
                let resp = daemon::call_daemon(&method, parsed, tok)?;
                if resp.ok {
                    Ok(resp.result.unwrap_or(json!({ "ok": true })))
                } else {
                    Err(VayuError::Runtime(
                        resp.error
                            .map(|e| e.message)
                            .unwrap_or_else(|| "rpc failed".into()),
                    ))
                }
            }
        },
    }
}

fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_target(false)
        .init();

    let cli = Cli::parse();
    let as_json = cli.json;
    match run(cli) {
        Ok(val) => commands::print_output(&val, as_json),
        Err(err) => {
            emit_error(err.code(), &err.to_string(), None, as_json);
            let code = match err {
                VayuError::InvalidArgs(_) => 2,
                _ => 1,
            };
            std::process::exit(code);
        }
    }
}
