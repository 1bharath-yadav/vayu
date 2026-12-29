//! Vayu unified AXI CLI entrypoint (`vayu`).

mod agent;
mod agent_acp;
mod agent_auth;
mod agent_codex;
mod agent_models;
mod agent_permissions;
mod agent_pool;
mod agent_stream;
mod artifact_builtins;
mod artifact_discover;
mod artifact_exec;
mod artifact_presets;
mod artifact_media;
mod artifact_http;
mod artifact_inferences;
mod artifact_ollama;
mod artifacts;
mod attachments;
mod audit;
mod axi;
mod capture;
mod catalog;
mod commands;
mod config_cmd;
mod context_snapshot;
mod daemon;
mod daemon_auth;
mod daemon_broker;
mod daemon_config;
mod daemon_rpc_artifacts;
mod daemon_rpc_core;
mod daemon_rpc_sys;
mod daemon_runtime;
mod daemon_server;
mod dot_cmd;
mod dot_memory;
mod dots;
#[cfg(test)]
mod dot_tests;
mod extras;
mod jobs;
mod live_audio;
mod live_camera;
#[cfg(any(feature = "live-ws", test))]
mod live_context;
mod live_context_store;
#[cfg(any(feature = "live-ws", test))]
mod live_harness;
#[cfg(any(feature = "live-ws", test))]
mod live_ollama_audio;
mod live_runner;
mod mcp;
mod reflex;
mod sessions;
mod skills;
mod swarm_transcript;
mod sys_rpc;
mod voice_io;


use clap::Parser;
use serde_json::json;
use vayu_core::config::Config;
use vayu_core::{CaptureTarget, MouseButton, Result, VayuError, emit_error};
use vayu_perception::{
    cell_to_bounds, compute_dhash, encode_png, enrich_elements, is_ax_sparse, merge_ax_and_vision,
    observe_next_hint, parse_accessibility_payload, render_ascii_map, run_llama_mtmd_vlm,
    run_rapidocr_uv, run_tesseract_ocr,
};
use vayu_platform::default_backend;


mod cli_args;
mod cli_args_ext;
mod cli_cmd_ops;
#[cfg(any(feature = "live-ws", test))]
mod live_tool_defs;
#[cfg(any(feature = "live-ws", test))]
mod live_tools;
use cli_args::*;

pub(crate) fn parse_button(raw: &str) -> Result<MouseButton> {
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
        Commands::Pair { remote } => {
            let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
            let resp = daemon::call_daemon("pair_code", json!({}), tok)?;
            if resp.ok {
                let mut res = resp.result.unwrap_or(json!({}));
                let code = res.get("code").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
                let ep = if remote {
                    daemon_auth::detect_pair_endpoint(&cfg)
                } else {
                    let b = cfg.daemon.tcp_bind.trim();
                    if b.is_empty() { "127.0.0.1:7878".to_string() } else { b.to_string() }
                };
                let link = format!("vayu://pair?ep={ep}&code={code}");
                res["endpoint"] = json!(ep);
                res["link"] = json!(link);
                let mut helps = vec!["Scan the QR code in Vayu Mobile → Scan Code, or enter the 6-digit code.".into()];
                if !daemon_auth::is_tcp_port_open(&ep) {
                    let port = ep.rsplit(':').next().unwrap_or("7878");
                    helps.push(format!("Note: TCP port {port} is not listening yet. Start with `vayu daemon start --tcp 0.0.0.0:{port} --allow-prompt`."));
                }
                Ok((res, helps))
            } else {
                let msg = resp.error.map(|e| e.message).unwrap_or_else(|| "daemon refused pair_code".into());
                Err(vayu_core::VayuError::Runtime(msg))
            }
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
        other => cli_cmd_ops::run_extended(other, cfg),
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
                "dot" => "valid subcommands: ls, create, show, delete, bind, unbind, mem (ls, add, forget, rebuild)",
                "server" => "valid subcommands: init, status, nodes, serve-hint",
                "route" => "valid subcommands: status, set (--mic-target, --grace-ms, --speak-reply)",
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
    let is_pair = matches!(cli.command, Some(Commands::Pair { .. }));
    match run(cli) {
        Ok((val, helps)) => {
            let refs: Vec<&str> = helps.iter().map(String::as_str).collect();
            commands::print_output_with_help(&val, &refs, as_json);
            if is_pair
                && !as_json
                && let Some(link) = val.get("link").and_then(serde_json::Value::as_str)
                && let Some(qr) = daemon_auth::render_qr_terminal(link)
            {
                println!("\n{qr}\n  {link}\n");
            }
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
