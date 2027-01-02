//! Extended `vayu` command handlers (`act`, `swarm`, `voice`, `live`, `hud`, `draw`, `ask`, `project`, `skills`, `daemon`, `config`, `setup`).

use serde_json::{Value, json};
use std::path::PathBuf;
use vayu_core::config::{Config, runtime_socket_path};
use vayu_core::{Result, SafetyPolicy, VayuError};
use vayu_platform::default_backend;
use vayu_swarm::SwarmManager;
use vayu_voice::{
    openai_speech_pcm, probe_providers, probe_voice_adapters, stt_transcribe_file,
    strip_markdown_for_tts, synthesize_with_sherpa_onnx, transcribe_with_sherpa_onnx,
    transcribe_with_whisper_cli, tts_synthesize,
};

use crate::cli_args::*;
use crate::{
    agent, audit, axi, capture, commands, config_cmd, daemon, extras, parse_button, reflex,
    sessions, skills,
};

/// Resolve active chat session for `vayu swarm spawn` so workers spawned from pooled
/// warm agents (`acp`/`app-server`) or direct CLI inherit the current daemon session.
fn resolve_active_session_for_spawn(cfg: &Config) -> Option<String> {
    if let Ok(sid) = std::env::var("VAYU_SESSION_ID") {
        let t = sid.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    let tok = (!cfg.daemon.auth_token.is_empty()).then_some(cfg.daemon.auth_token.as_str());
    if let Ok(resp) = daemon::call_daemon("state", json!({}), tok)
        && resp.ok
        && let Some(sid) = resp
            .result
            .as_ref()
            .and_then(|v| v.get("session"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    {
        return Some(sid.to_string());
    }
    let raw = std::fs::read_to_string(daemon::session_file_path()).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    val.get("session")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

pub fn run_extended(command: Commands, cfg: Config) -> Result<(Value, Vec<String>)> {
    match command {
        Commands::Act { action } => {
            let backend = default_backend();
            match action {
                ActCmd::Click { x, y, button, clicks, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "click", "", yes)?;
                    let btn = parse_button(&button)?;
                    backend.click(x, y, btn, clicks)?;
                    audit::record_audit_with_args("click", "", "ok", Some(json!({"op":"click","x":x,"y":y,"button":button,"clicks":clicks})));
                    Ok((json!({ "ok": true, "x": x, "y": y, "button": button, "clicks": clicks }), vec![]))
                }
                ActCmd::Drag { x1, y1, x2, y2, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "drag", "", yes)?;
                    let speed = vayu_core::cursor_geom::CursorSpeed::parse(&cfg.execution.action_speed);
                    let pts: Vec<(i32, i32, u64)> = vayu_core::cursor_geom::sample_minimum_jerk(
                        &[(x1 as f64, y1 as f64), (x2 as f64, y2 as f64)],
                        speed,
                        2.0,
                    ).into_iter().map(|p| (p.x, p.y, p.dt_ms)).collect();
                    backend.stroke_points(&pts)?;
                    audit::record_audit_with_args("drag", "", "ok", Some(json!({"op":"drag","x1":x1,"y1":y1,"x2":x2,"y2":y2,"points":pts.len()})));
                    Ok((json!({ "ok": true, "from": [x1, y1], "to": [x2, y2], "points": pts.len() }), vec![]))
                }
                ActCmd::Scroll { x, y, dx, dy } => {
                    backend.scroll(x, y, dx, dy)?;
                    audit::record_audit_with_args("scroll", "", "ok", Some(json!({"op":"scroll","x":x,"y":y,"dx":dx,"dy":dy})));
                    Ok((json!({ "ok": true, "x": x, "y": y, "dx": dx, "dy": dy }), vec![]))
                }
                ActCmd::Type { text, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "type", &text, yes)?;
                    backend.type_text(&text)?;
                    audit::record_audit_with_args("type", "", "ok", Some(json!({"op":"type","text":text})));
                    Ok((json!({ "ok": true, "chars": text.chars().count() }), vec![]))
                }
                ActCmd::Press { key, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "press", &key, yes)?;
                    backend.press_key(&key)?;
                    audit::record_audit_with_args("press", "", "ok", Some(json!({"op":"press","key":key})));
                    Ok((json!({ "ok": true, "key": key }), vec![]))
                }
                ActCmd::Dblclick { x, y, button, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "dblclick", "", yes)?;
                    let btn = parse_button(&button)?;
                    backend.click(x, y, btn, 2)?;
                    audit::record_audit_with_args("dblclick", "", "ok", Some(json!({"op":"dblclick","x":x,"y":y,"button":button})));
                    Ok((json!({ "ok": true, "x": x, "y": y, "button": button, "clicks": 2 }), vec![]))
                }
                ActCmd::Paste { text, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "paste", &text, yes)?;
                    let res = extras::clipboard_paste(backend.as_ref(), &text)?;
                    audit::record_audit_with_args("paste", "", "ok", Some(json!({"op":"paste","text":text})));
                    Ok((res, vec![]))
                }
                ActCmd::Combo { chord, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "combo", &chord, yes)?;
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
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "click", &text, yes)?;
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
                ActCmd::Draw { shape, x, y, w, h, x2, y2, sides, start_deg, end_deg, points, svg, speed, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "drag", &shape, yes)?;
                    let subpaths = if let Some(d) = svg.as_deref() {
                        let mut sp = vayu_core::cursor_geom::parse_svg_path_subpaths(d)?;
                        vayu_core::cursor_geom::fit_subpaths_to_bounds(&mut sp, (x, y, x + w, y + h));
                        sp
                    } else {
                        let parsed_pts: Vec<(f64, f64)> = match points.as_deref() {
                            Some(raw) => serde_json::from_str::<Vec<[f64; 2]>>(raw)
                                .map_err(|e| VayuError::InvalidArgs(format!("invalid --points JSON: {e}")))?
                                .into_iter().map(|p| (p[0], p[1])).collect(),
                            None => Vec::new(),
                        };
                        vayu_core::cursor_geom::build_shape_subpaths(
                            &shape, x, y, w, h, x2, y2, sides, start_deg, end_deg, &parsed_pts,
                        )?
                    };
                    let spd = vayu_core::cursor_geom::CursorSpeed::parse(&speed);
                    let mut total_pts = 0usize;
                    for sp in &subpaths {
                        let timed: Vec<(i32, i32, u64)> = vayu_core::cursor_geom::sample_minimum_jerk(sp, spd, 2.0)
                            .into_iter().map(|p| (p.x, p.y, p.dt_ms)).collect();
                        total_pts += timed.len();
                        backend.stroke_points(&timed)?;
                    }
                    audit::record_audit_with_args("act_draw", &shape, "ok", Some(json!({"shape": shape, "strokes": subpaths.len(), "points": total_pts})));
                    Ok((json!({ "ok": true, "shape": shape, "strokes": subpaths.len(), "points": total_pts }), vec![]))
                }
                ActCmd::Handwrite { text, x, y, w, h, style, align, speed, seed, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "drag", "handwrite", yes)?;
                    let subpaths = vayu_core::stroke_font::layout_handwriting(&text, (x, y, w, h), &style, &align, seed)?;
                    let spd = vayu_core::cursor_geom::CursorSpeed::parse(&speed);
                    let mut total_pts = 0usize;
                    for sp in &subpaths {
                        let timed: Vec<(i32, i32, u64)> = vayu_core::cursor_geom::sample_minimum_jerk(sp, spd, 2.0)
                            .into_iter().map(|p| (p.x, p.y, p.dt_ms)).collect();
                        total_pts += timed.len();
                        backend.stroke_points(&timed)?;
                    }
                    audit::record_audit_with_args("act_handwrite", &style, "ok", Some(json!({"chars": text.chars().count(), "strokes": subpaths.len(), "points": total_pts})));
                    Ok((json!({ "ok": true, "style": style, "strokes": subpaths.len(), "points": total_pts }), vec![]))
                }
                ActCmd::Math { latex, x, y, w, h, style, align, speed, yes } => {
                    commands::check_action_gate_opt(&cfg, backend.as_ref(), "drag", "math", yes)?;
                    let subpaths = vayu_core::math_strokes::layout_math(&latex, (x, y, w, h), &style, &align)?;
                    let spd = vayu_core::cursor_geom::CursorSpeed::parse(&speed);
                    let mut total_pts = 0usize;
                    for sp in &subpaths {
                        let timed: Vec<(i32, i32, u64)> = vayu_core::cursor_geom::sample_minimum_jerk(sp, spd, 2.0)
                            .into_iter().map(|p| (p.x, p.y, p.dt_ms)).collect();
                        total_pts += timed.len();
                        backend.stroke_points(&timed)?;
                    }
                    audit::record_audit_with_args("act_math", &style, "ok", Some(json!({"chars": latex.chars().count(), "strokes": subpaths.len(), "points": total_pts})));
                    Ok((json!({ "ok": true, "style": style, "strokes": subpaths.len(), "points": total_pts }), vec![]))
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
                    let active_sid = resolve_active_session_for_spawn(&cfg);
                    let rec = mgr.spawn_in_session(&id, &repo, &task, agent.as_deref(), None, active_sid.as_deref())?;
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
                } else if tts_p == "neutts" {
                    ("neutts", vayu_voice::neutts_speak_wav(&cleaned, &out, Some(&cfg.tts.voice))?)
                } else if tts_p == "sherpa-onnx" {
                    ("sherpa-onnx", synthesize_with_sherpa_onnx(&cleaned, &out)?)
                } else {
                    ("openai-http", openai_speech_pcm(&cleaned, &cfg.tts, std::time::Duration::from_secs(15))?)
                };
                if used != "sherpa-onnx" && used != "neutts" {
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
                let run = rt.block_on(daemon::run_daemon(cfg, tcp, allow_prompt));
                // Plain drop waits for every blocking task (agent turns, STT, audio).
                rt.shutdown_timeout(std::time::Duration::from_millis(500));
                run?;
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
        Commands::Dot { action } => crate::dot_cmd::handle_dot(action, &cfg),
        Commands::Server { action } => crate::dot_cmd::handle_server(action, &cfg),
        Commands::Route { action } => crate::dot_cmd::handle_route(action, cfg),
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
        Commands::Update => {
            let mise = vayu_core::env::find_binary("mise").ok_or_else(|| {
                VayuError::NotFound(
                    "mise not found on PATH — install from https://mise.jdx.dev or use ops/install.sh".into(),
                )
            })?;
            let mut cmd = mise_update_command(&mise);
            let out = cmd.output()?;
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if !out.status.success() {
                let detail = if !stderr.is_empty() { stderr } else { stdout };
                return Err(VayuError::Runtime(format!("mise upgrade failed: {detail}")));
            }
            Ok((
                json!({
                    "ok": true,
                    "method": "mise",
                    "target": MISE_VAYU_TOOL,
                    "output": stdout,
                }),
                vec!["Restart the daemon (`vayu daemon stop && vayu daemon start`) if running".into()],
            ))
        }
        Commands::Mcp => {
            crate::mcp::run_stdio(&cfg)?;
            std::process::exit(0);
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
        _ => unreachable!(),
    }
}

const MISE_VAYU_TOOL: &str = "github:1bharath-yadav/vayu";

fn mise_update_command(mise_bin: &std::path::Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(mise_bin);
    cmd.args(["upgrade", MISE_VAYU_TOOL])
        .env("MISE_USE_VERSIONS_HOST", "0")
        .env("MISE_MINIMUM_RELEASE_AGE", "0s");
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mise_update_command_sets_zero_release_age_and_target() {
        let cmd = mise_update_command(std::path::Path::new("mise"));
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, ["upgrade", "github:1bharath-yadav/vayu"]);
        let envs: Vec<_> = cmd
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?, v?.to_str()?)))
            .collect();
        assert!(envs.contains(&("MISE_USE_VERSIONS_HOST", "0")));
        assert!(envs.contains(&("MISE_MINIMUM_RELEASE_AGE", "0s")));
    }
}
