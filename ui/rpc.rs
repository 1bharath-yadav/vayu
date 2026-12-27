//! Non-blocking JSON-line RPC worker for Linux (Unix socket + TCP) and Windows (TCP),
//! plus tiny OS helpers (open file/URL, native file/folder picker).

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::{Value, json};

use crate::models::{
    ArtifactItem, AttachmentRef, CatalogData, JobItem, ProjectItem, SessionItem, SkillItem,
    parse_artifacts, parse_catalog, parse_job, parse_projects, parse_sessions, parse_skills,
    parse_workers,
};
use crate::swarm_view::WorkerNode;

#[derive(Debug, Clone)]
pub enum RpcCmd {
    Ping,
    SyncAll,
    SendPrompt { text: String, agent: String, project_id: String, attachments: Vec<AttachmentRef> },
    NewSession { project_id: String },
    SwitchSession(String),
    DeleteSession(String),
    RenameSession { id: String, title: String },
    PinSession { id: String, pinned: bool },
    UpdateSessionMemory { id: String, summary: Option<String>, add_note: Option<String>, remove_note_idx: Option<usize> },
    SearchSessions(String),
    ExportSession(String),
    AbortRun,
    CreateProject { name: String, cwd: String, instructions: String, agent: String },
    UpdateProject { id: String, name: String, cwd: String, instructions: String, agent: String },
    DeleteProject(String),
    ToggleSkill { id: String, enabled: bool },
    DeleteSkill(String),
    InstallSkill { id: String, name: String, description: String, content: String },
    SaveAgentConfig { default_backend: String, agents: Value },
    SaveSwarmConfig(Value),
    GetLiveConfig,
    SaveLiveConfig(Value),
    SetApiKey { name: String, value: String },
    LiveStart,
    LiveStop,
    GetCatalog,
    InstallCatalogItem(String),
    ToggleHud,
    GetSystemInfo,
    CheckReadiness { refresh: bool },
    GetAppConfig,
    SaveAppConfig(Value),
    SetAutostart(bool),
    ExportDiagnostics,
    GetArtifactStorage,
    CleanArtifactStorage,
    ListJobs,
    ConfirmReply { req_id: String, approved: bool },
    VoiceListen { target: String, stt_provider: String, stt_model: String, lang: String, sarvam_key: String, seconds: u32 },
    VoiceSpeak { text: String, tts_provider: String, tts_model: String, tts_voice: String, lang: String, sarvam_key: String },
    GetArtifact(String),
    InstallArtifact { manifest_json: String, html: Option<String> },
    DeleteArtifact(String),
    InstallArtifactDep { artifact_id: String, bin: Option<String> },
    SaveArtifactPreset { artifact_id: String, concept_id: String, label: String, description: String, action: String, values: Value },
    DeleteArtifactPreset { artifact_id: String, concept_id: String, preset_id: String },
    PreviewArtifact { artifact_id: String, action_id: String, concept_id: String, params: Value, output_dir: String, rename_template: String, preset_id: String },
    RunArtifact { artifact_id: String, action_id: String, concept_id: String, params: Value, output_dir: String, rename_template: String, preset_id: String },
    FetchFormats { artifact_id: String, url: String },
    PollJob(String),
    CancelJob(String),
    PickFolder { target: String },
    PickFile { target: String },
    StageClipboardImage,
    StageScreenCapture,
    StageLargeText { text: String, name: Option<String> },
    ListFiles { query: String, project_id: String },
}

#[derive(Debug, Clone)]
pub enum UiEvent {
    Status { online: bool, voice: String, workers: Vec<WorkerNode>, note: String, hud_hidden: Option<bool> },
    HudHidden(bool),
    Sessions(Vec<SessionItem>),
    Projects(Vec<ProjectItem>),
    Skills(Vec<SkillItem>),
    Artifacts(Vec<ArtifactItem>),
    Catalog(CatalogData),
    ArtifactHttpUrl { id: String, url: String },
    AgentConfig { default_backend: String, agents: Value },
    SwarmConfig(Value),
    LiveConfig { live: Value, keys: Value, running: bool, feature_live_ws: bool },
    LiveTranscript { turn_id: u64, role: String, text: String, is_final: bool },
    ConfirmRequest { req_id: String, summary: String, reason: String },
    ConfirmResolved { req_id: String },
    SystemInfo(Value),
    Readiness(Value),
    AppConfig(Value),
    Autostart(Value),
    DiagnosticsExported(String),
    ArtifactStorage(Value),
    JobsList(Vec<JobItem>),
    PromptReply { ok: bool, agent: String, text: String, err: String },
    SessionHistory { session_id: String, title: String, pinned: bool, summary: String, notes: Vec<String>, turns: Vec<(String, String)> },
    SessionExported { markdown: String },
    PreviewCmd { ok: bool, cmd: String, err: String },
    JobUpdate(JobItem),
    FormatsLoaded { ok: bool, data: Value, err: String },
    VoiceTranscript { target: String, ok: bool, text: String, err: String },
    VoiceSpeakDone { ok: bool, text: String, err: String },
    Toast(String),
    PickedPath { target: String, path: String },
    AttachmentStaged(AttachmentRef),
    MentionFiles(Vec<String>),
}

#[derive(Clone)]
pub struct RpcClient {
    tx: Sender<(String, String, RpcCmd)>,
}

impl RpcClient {
    pub fn send(&self, endpoint: &str, token: &str, cmd: RpcCmd) {
        let _ = self.tx.send((endpoint.to_string(), token.to_string(), cmd));
    }
}

#[cfg(unix)]
fn unix_socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("vayu.sock")
}

fn rpc_call(endpoint: &str, token: &str, method: &str, params: Value) -> Result<Value, String> {
    let payload = json!({
        "id": "ui",
        "method": method,
        "params": params,
        "token": if token.trim().is_empty() { Value::Null } else { Value::String(token.trim().into()) }
    });
    let line = format!("{payload}\n");

    #[cfg(unix)]
    if (endpoint.starts_with("127.0.0.1:") || endpoint == "local") && unix_socket_path().exists()
        && let Ok(mut s) = std::os::unix::net::UnixStream::connect(unix_socket_path())
    {
        let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
        if s.write_all(line.as_bytes()).is_ok() {
            let _ = s.flush();
            let mut resp = String::new();
            if BufReader::new(s).read_line(&mut resp).is_ok() && !resp.is_empty() {
                return parse_rpc_envelope(&resp);
            }
        }
    }

    let addr: SocketAddr = endpoint.trim().parse().map_err(|e| format!("bad endpoint: {e}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("offline: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    stream.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    let _ = stream.flush();
    let mut resp = String::new();
    BufReader::new(stream).read_line(&mut resp).map_err(|e| e.to_string())?;
    if resp.is_empty() {
        return Err("empty response".into());
    }
    parse_rpc_envelope(&resp)
}

fn parse_rpc_envelope(raw: &str) -> Result<Value, String> {
    let v: Value = serde_json::from_str(raw.trim()).map_err(|e| e.to_string())?;
    if v.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        Ok(v.get("result").cloned().unwrap_or(Value::Null))
    } else {
        let msg = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("RPC error");
        Err(msg.to_string())
    }
}

pub fn spawn_rpc() -> (RpcClient, Sender<UiEvent>, Receiver<UiEvent>) {
    let (cmd_tx, cmd_rx) = mpsc::channel::<(String, String, RpcCmd)>();
    let (ev_tx, ev_rx) = mpsc::channel::<UiEvent>();
    let ev_tx_bg = ev_tx.clone();
    std::thread::spawn(move || {
        while let Ok((ep, tok, cmd)) = cmd_rx.recv() {
            handle_cmd(&ep, &tok, cmd, &ev_tx_bg);
        }
    });
    (RpcClient { tx: cmd_tx }, ev_tx, ev_rx)
}

fn handle_cmd(ep: &str, tok: &str, cmd: RpcCmd, ev_tx: &Sender<UiEvent>) {
    match cmd {
        RpcCmd::Ping => match rpc_call(ep, tok, "state", json!({})) {
            Ok(res) => {
                let voice = res.get("voice").and_then(Value::as_str).unwrap_or("IDLE").to_string();
                let workers = parse_workers(&res);
                let hud_hidden = res.get("hud_hidden").and_then(Value::as_bool);
                let _ = ev_tx.send(UiEvent::Status { online: true, voice, workers, note: "Connected".into(), hud_hidden });
            }
            Err(e) => {
                let _ = ev_tx.send(UiEvent::Status { online: false, voice: "OFFLINE".into(), workers: Vec::new(), note: e, hud_hidden: None });
            }
        },
        RpcCmd::SyncAll => {
            handle_cmd(ep, tok, RpcCmd::Ping, ev_tx);
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "list_projects", json!({})) { let _ = ev_tx.send(UiEvent::Projects(parse_projects(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "list_skills", json!({})) { let _ = ev_tx.send(UiEvent::Skills(parse_skills(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
            if let Ok(r) = rpc_call(ep, tok, "get_agent_config", json!({})) {
                let db = r.get("default_backend").and_then(Value::as_str).unwrap_or("codex").to_string();
                let ag = r.get("agents").cloned().unwrap_or(json!({}));
                let _ = ev_tx.send(UiEvent::AgentConfig { default_backend: db, agents: ag });
            }
            if let Ok(r) = rpc_call(ep, tok, "get_swarm_config", json!({})) {
                let _ = ev_tx.send(UiEvent::SwarmConfig(r.get("swarm").cloned().unwrap_or(json!({}))));
            }
            if let Ok(r) = rpc_call(ep, tok, "get_live_config", json!({})) {
                let _ = ev_tx.send(UiEvent::LiveConfig {
                    live: r.get("live").cloned().unwrap_or(json!({})),
                    keys: r.get("keys").cloned().unwrap_or(json!({})),
                    running: r.get("running").and_then(Value::as_bool).unwrap_or(false),
                    feature_live_ws: r.get("feature_live_ws").and_then(Value::as_bool).unwrap_or(false),
                });
            }
            if let Ok(r) = rpc_call(ep, tok, "get_catalog", json!({})) {
                let _ = ev_tx.send(UiEvent::Catalog(parse_catalog(&r)));
            }
            if let Ok(r) = rpc_call(ep, tok, "get_app_config", json!({})) {
                let _ = ev_tx.send(UiEvent::AppConfig(r));
            }
            if let Ok(r) = rpc_call(ep, tok, "get_system_info", json!({})) {
                let _ = ev_tx.send(UiEvent::SystemInfo(r));
            }
            if let Ok(r) = rpc_call(ep, tok, "artifact_storage", json!({})) {
                let _ = ev_tx.send(UiEvent::ArtifactStorage(r));
            }
            if let Ok(r) = rpc_call(ep, tok, "list_jobs", json!({})) {
                let jobs = r.get("jobs").and_then(Value::as_array)
                    .map(|a| a.iter().map(parse_job).collect()).unwrap_or_default();
                let _ = ev_tx.send(UiEvent::JobsList(jobs));
            }
        }
        RpcCmd::SendPrompt { text, agent, project_id, attachments } => {
            let mut p = json!({ "prompt": text });
            if !agent.is_empty() { p["agent"] = json!(agent); }
            if !project_id.is_empty() { p["project_id"] = json!(project_id); }
            if !attachments.is_empty() { p["attachments"] = json!(attachments); }
            match rpc_call(ep, tok, "prompt", p) {
                Ok(r) => {
                    let reply = r.get("reply").and_then(Value::as_str).unwrap_or("").to_string();
                    let ag = r.get("agent").and_then(Value::as_str).unwrap_or(&agent).to_string();
                    let _ = ev_tx.send(UiEvent::PromptReply { ok: true, agent: ag, text: reply, err: String::new() });
                }
                Err(e) => {
                    let _ = ev_tx.send(UiEvent::PromptReply { ok: false, agent, text: String::new(), err: e });
                }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::NewSession { project_id } => {
            let mut p = json!({});
            if !project_id.is_empty() { p["project_id"] = json!(project_id); }
            let _ = rpc_call(ep, tok, "reset_session", p);
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::SwitchSession(id) => {
            if let Ok(r) = rpc_call(ep, tok, "switch_session", json!({ "session_id": id })) {
                let turns = r.get("history").and_then(Value::as_array).map(|a| {
                    a.iter().filter_map(|p| {
                        let arr = p.as_array()?;
                        Some((arr.first()?.as_str()?.to_string(), arr.get(1)?.as_str().unwrap_or("").to_string()))
                    }).collect()
                }).unwrap_or_default();
                let title = r.get("title").and_then(Value::as_str).unwrap_or("").to_string();
                let pinned = r.get("pinned").and_then(Value::as_bool).unwrap_or(false);
                let summary = r.get("summary").and_then(Value::as_str).unwrap_or("").to_string();
                let notes = r.get("notes").and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default();
                let _ = ev_tx.send(UiEvent::SessionHistory { session_id: id, title, pinned, summary, notes, turns });
            }
        }
        RpcCmd::DeleteSession(id) => {
            let _ = rpc_call(ep, tok, "delete_session", json!({ "session_id": id }));
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::RenameSession { id, title } => {
            match rpc_call(ep, tok, "rename_session", json!({ "session_id": id, "title": title })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Session renamed".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Rename failed: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::PinSession { id, pinned } => {
            match rpc_call(ep, tok, "pin_session", json!({ "session_id": id, "pinned": pinned })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast(if pinned { "Pinned session" } else { "Unpinned session" }.into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Pin failed: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::UpdateSessionMemory { id, summary, add_note, remove_note_idx } => {
            let mut p = json!({ "session_id": id });
            if let Some(s) = summary { p["summary"] = json!(s); }
            if let Some(n) = add_note { p["add_note"] = json!(n); }
            if let Some(idx) = remove_note_idx { p["remove_note_idx"] = json!(idx); }
            match rpc_call(ep, tok, "update_session_memory", p) {
                Ok(r) => {
                    if let Some(rec) = r.get("session") {
                        let sid = rec.get("id").and_then(Value::as_str).unwrap_or(&id).to_string();
                        let title = rec.get("title").and_then(Value::as_str).unwrap_or("").to_string();
                        let pinned = rec.get("pinned").and_then(Value::as_bool).unwrap_or(false);
                        let sum = rec.get("summary").and_then(Value::as_str).unwrap_or("").to_string();
                        let notes = rec.get("notes").and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect())
                            .unwrap_or_default();
                        let turns = rec.get("history").and_then(Value::as_array).map(|a| {
                            a.iter().filter_map(|p| {
                                let arr = p.as_array()?;
                                Some((arr.first()?.as_str()?.to_string(), arr.get(1)?.as_str().unwrap_or("").to_string()))
                            }).collect()
                        }).unwrap_or_default();
                        let _ = ev_tx.send(UiEvent::SessionHistory { session_id: sid, title, pinned, summary: sum, notes, turns });
                    }
                    let _ = ev_tx.send(UiEvent::Toast("Memory updated".into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Memory error: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_sessions", json!({})) { let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r))); }
        }
        RpcCmd::ExportSession(id) => {
            match rpc_call(ep, tok, "export_session", json!({ "session_id": id })) {
                Ok(r) => {
                    let md = r.get("markdown").and_then(Value::as_str).unwrap_or("").to_string();
                    let _ = ev_tx.send(UiEvent::SessionExported { markdown: md });
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Export failed: {e}"))); }
            }
        }
        RpcCmd::GetLiveConfig => {
            match rpc_call(ep, tok, "get_live_config", json!({})) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::LiveConfig {
                        live: r.get("live").cloned().unwrap_or(json!({})),
                        keys: r.get("keys").cloned().unwrap_or(json!({})),
                        running: r.get("running").and_then(Value::as_bool).unwrap_or(false),
                        feature_live_ws: r.get("feature_live_ws").and_then(Value::as_bool).unwrap_or(false),
                    });
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Live config error: {e}"))); }
            }
        }
        RpcCmd::SaveLiveConfig(live) => {
            match rpc_call(ep, tok, "set_live_config", json!({ "live": live })) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::LiveConfig {
                        live: r.get("live").cloned().unwrap_or(json!({})),
                        keys: r.get("keys").cloned().unwrap_or(json!({})),
                        running: r.get("running").and_then(Value::as_bool).unwrap_or(false),
                        feature_live_ws: r.get("feature_live_ws").and_then(Value::as_bool).unwrap_or(false),
                    });
                    let _ = ev_tx.send(UiEvent::Toast("Saved live provider config".into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Save live failed: {e}"))); }
            }
        }
        RpcCmd::SetApiKey { name, value } => {
            let clear = value.trim().is_empty();
            let params = if clear {
                json!({ "name": name, "clear": true })
            } else {
                json!({ "name": name, "value": value })
            };
            match rpc_call(ep, tok, "set_api_key", params) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::LiveConfig {
                        live: r.get("live").cloned().unwrap_or(json!({})),
                        keys: r.get("keys").cloned().unwrap_or(json!({})),
                        running: r.get("running").and_then(Value::as_bool).unwrap_or(false),
                        feature_live_ws: r.get("feature_live_ws").and_then(Value::as_bool).unwrap_or(false),
                    });
                    let _ = ev_tx.send(UiEvent::Toast(if clear {
                        format!("Cleared {name}")
                    } else {
                        format!("Saved {name} to ~/.config/vayu/env (0600)")
                    }));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("API key error: {e}"))); }
            }
        }
        RpcCmd::LiveStart => {
            match rpc_call(ep, tok, "live_start", json!({})) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Live session started".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Live start: {e}"))); }
            }
            handle_cmd(ep, tok, RpcCmd::GetLiveConfig, ev_tx);
        }
        RpcCmd::LiveStop => {
            match rpc_call(ep, tok, "live_stop", json!({})) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Live session stopped".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Live stop: {e}"))); }
            }
            handle_cmd(ep, tok, RpcCmd::GetLiveConfig, ev_tx);
        }
        RpcCmd::GetCatalog => {
            match rpc_call(ep, tok, "get_catalog", json!({})) {
                Ok(r) => { let _ = ev_tx.send(UiEvent::Catalog(parse_catalog(&r))); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Catalog error: {e}"))); }
            }
        }
        RpcCmd::InstallCatalogItem(id) => {
            match rpc_call(ep, tok, "install_catalog_item", json!({ "id": id })) {
                Ok(r) => {
                    if let Some(j) = r.get("job") { let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j))); }
                    let _ = ev_tx.send(UiEvent::Toast(format!("Installing {id}…")));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Install error: {e}"))); }
            }
        }
        RpcCmd::ToggleHud => {
            match rpc_call(ep, tok, "toggle_hud", json!({})) {
                Ok(r) => {
                    let hidden = r.get("hud_hidden").and_then(Value::as_bool).unwrap_or(false);
                    let _ = ev_tx.send(UiEvent::HudHidden(hidden));
                    let _ = ev_tx.send(UiEvent::Toast(if hidden { "HUD overlay hidden" } else { "HUD overlay shown" }.into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("HUD error: {e}"))); }
            }
        }
        RpcCmd::VoiceListen { target, stt_provider, stt_model, lang, sarvam_key, seconds } => {
            let mut p = json!({ "record": true, "seconds": seconds, "stt_provider": stt_provider, "lang": lang });
            if !stt_model.trim().is_empty() { p["stt_model"] = json!(stt_model.trim()); }
            if !sarvam_key.trim().is_empty() { p["sarvam_key"] = json!(sarvam_key.trim()); }
            match rpc_call(ep, tok, "listen", p) {
                Ok(r) => {
                    let txt = r.get("transcript").or_else(|| r.get("text")).and_then(Value::as_str).unwrap_or("").trim().to_string();
                    let _ = ev_tx.send(UiEvent::VoiceTranscript { target, ok: true, text: txt, err: String::new() });
                }
                Err(e) => {
                    let _ = ev_tx.send(UiEvent::VoiceTranscript { target, ok: false, text: String::new(), err: e });
                }
            }
        }
        RpcCmd::VoiceSpeak { text, tts_provider, tts_model, tts_voice, lang, sarvam_key } => {
            let mut p = json!({ "text": text, "tts_provider": tts_provider, "lang": lang });
            if !tts_model.trim().is_empty() { p["tts_model"] = json!(tts_model.trim()); }
            if !tts_voice.trim().is_empty() { p["tts_voice"] = json!(tts_voice.trim()); }
            if !sarvam_key.trim().is_empty() { p["sarvam_key"] = json!(sarvam_key.trim()); }
            match rpc_call(ep, tok, "speak", p) {
                Ok(_) => {
                    let _ = ev_tx.send(UiEvent::VoiceSpeakDone { ok: true, text, err: String::new() });
                }
                Err(e) => {
                    let _ = ev_tx.send(UiEvent::VoiceSpeakDone { ok: false, text: String::new(), err: e });
                }
            }
        }
        RpcCmd::CreateProject { name, cwd, instructions, agent } => {
            let _ = rpc_call(ep, tok, "create_project", json!({ "name": name, "cwd": cwd, "instructions": instructions, "default_agent": agent }));
            if let Ok(r) = rpc_call(ep, tok, "list_projects", json!({})) { let _ = ev_tx.send(UiEvent::Projects(parse_projects(&r))); }
            let _ = ev_tx.send(UiEvent::Toast("Project created".into()));
        }
        RpcCmd::DeleteProject(id) => {
            let _ = rpc_call(ep, tok, "delete_project", json!({ "project_id": id }));
            if let Ok(r) = rpc_call(ep, tok, "list_projects", json!({})) { let _ = ev_tx.send(UiEvent::Projects(parse_projects(&r))); }
        }
        RpcCmd::ToggleSkill { id, enabled } => {
            let _ = rpc_call(ep, tok, "toggle_skill", json!({ "id": id, "enabled": enabled }));
            if let Ok(r) = rpc_call(ep, tok, "list_skills", json!({})) { let _ = ev_tx.send(UiEvent::Skills(parse_skills(&r))); }
        }
        RpcCmd::DeleteSkill(id) => {
            let _ = rpc_call(ep, tok, "delete_skill", json!({ "id": id }));
            if let Ok(r) = rpc_call(ep, tok, "list_skills", json!({})) { let _ = ev_tx.send(UiEvent::Skills(parse_skills(&r))); }
        }
        RpcCmd::InstallSkill { id, name, description, content } => {
            match rpc_call(ep, tok, "install_skill", json!({ "id": id, "name": name, "description": description, "content": content, "source": "local" })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Skill installed".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Skill error: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_skills", json!({})) { let _ = ev_tx.send(UiEvent::Skills(parse_skills(&r))); }
        }
        RpcCmd::SaveAgentConfig { default_backend, agents } => {
            match rpc_call(ep, tok, "set_agent_config", json!({ "default_backend": default_backend, "agents": agents })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Agent config saved".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Save failed: {e}"))); }
            }
        }
        RpcCmd::SaveSwarmConfig(cfg) => {
            match rpc_call(ep, tok, "set_swarm_config", json!({ "swarm": cfg })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Swarm config saved".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Save failed: {e}"))); }
            }
        }
        RpcCmd::GetArtifact(id) => {
            if let Ok(r) = rpc_call(ep, tok, "get_artifact", json!({ "id": id }))
                && let Some(u) = r.get("http_url").and_then(Value::as_str)
            {
                let _ = ev_tx.send(UiEvent::ArtifactHttpUrl { id, url: u.to_string() });
            }
        }
        RpcCmd::InstallArtifact { manifest_json, html } => {
            match rpc_call(ep, tok, "install_artifact", json!({ "manifest": manifest_json, "html": html })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Artifact imported".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Import error: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
        }
        RpcCmd::DeleteArtifact(id) => {
            let _ = rpc_call(ep, tok, "delete_artifact", json!({ "id": id }));
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
        }
        RpcCmd::InstallArtifactDep { artifact_id, bin } => {
            let mut p = json!({ "artifact_id": artifact_id });
            if let Some(b) = bin { p["bin"] = json!(b); }
            match rpc_call(ep, tok, "install_artifact_dep", p) {
                Ok(r) => if let Some(j) = r.get("job") { let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j))); },
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Install error: {e}"))); }
            }
        }
        RpcCmd::SaveArtifactPreset { artifact_id, concept_id, label, description, action, values } => {
            match rpc_call(ep, tok, "save_artifact_preset", json!({
                "artifact_id": artifact_id, "concept_id": concept_id, "label": label,
                "description": description, "action": action, "values": values
            })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast(format!("Saved preset '{label}'"))); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Preset error: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
        }
        RpcCmd::DeleteArtifactPreset { artifact_id, concept_id, preset_id } => {
            let _ = rpc_call(ep, tok, "delete_artifact_preset", json!({ "artifact_id": artifact_id, "concept_id": concept_id, "preset_id": preset_id }));
            if let Ok(r) = rpc_call(ep, tok, "list_artifacts", json!({})) { let _ = ev_tx.send(UiEvent::Artifacts(parse_artifacts(&r))); }
        }
        RpcCmd::PreviewArtifact { artifact_id, action_id, concept_id, params, output_dir, rename_template, preset_id } => {
            match rpc_call(ep, tok, "preview_artifact_job", json!({
                "artifact_id": artifact_id, "action_id": action_id, "concept_id": concept_id,
                "params": params, "output_dir": output_dir, "rename_template": rename_template, "preset_id": preset_id
            })) {
                Ok(r) => { let _ = ev_tx.send(UiEvent::PreviewCmd { ok: true, cmd: r.get("preview").and_then(Value::as_str).unwrap_or("").into(), err: String::new() }); }
                Err(e) => { let _ = ev_tx.send(UiEvent::PreviewCmd { ok: false, cmd: String::new(), err: e }); }
            }
        }
        RpcCmd::RunArtifact { artifact_id, action_id, concept_id, params, output_dir, rename_template, preset_id } => {
            match rpc_call(ep, tok, "run_artifact_job", json!({
                "artifact_id": artifact_id, "action_id": action_id, "concept_id": concept_id,
                "params": params, "output_dir": output_dir, "rename_template": rename_template, "preset_id": preset_id
            })) {
                Ok(r) => if let Some(j) = r.get("job") { let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j))); },
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Run error: {e}"))); }
            }
        }
        RpcCmd::FetchFormats { artifact_id, url } => {
            let started = rpc_call(ep, tok, "run_artifact_job", json!({
                "artifact_id": artifact_id, "action_id": "list-formats", "params": { "url": url }
            }));
            let jid = match started.ok().and_then(|r| r.pointer("/job/id").and_then(Value::as_str).map(String::from)) {
                Some(id) => id,
                None => { let _ = ev_tx.send(UiEvent::FormatsLoaded { ok: false, data: Value::Null, err: "Could not start format probe".into() }); return; }
            };
            for _ in 0..90 {
                std::thread::sleep(Duration::from_millis(250));
                if let Ok(r) = rpc_call(ep, tok, "get_job", json!({ "id": jid }))
                    && let Some(jv) = r.get("job")
                {
                    let job = parse_job(jv);
                    if job.status != "running" {
                        if job.status == "done" {
                            let raw = job.logs.join("\n");
                            if let Ok(d) = serde_json::from_str::<Value>(&raw) {
                                let _ = ev_tx.send(UiEvent::FormatsLoaded { ok: true, data: d, err: String::new() });
                                return;
                            }
                        }
                        let _ = ev_tx.send(UiEvent::FormatsLoaded { ok: false, data: Value::Null, err: job.logs.last().cloned().unwrap_or(job.status_line) });
                        return;
                    }
                }
            }
            let _ = ev_tx.send(UiEvent::FormatsLoaded { ok: false, data: Value::Null, err: "Format probe timed out".into() });
        }
        RpcCmd::PollJob(id) => {
            if let Ok(r) = rpc_call(ep, tok, "get_job", json!({ "id": id }))
                && let Some(j) = r.get("job")
            {
                let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j)));
            }
        }
        RpcCmd::CancelJob(id) => {
            if let Ok(r) = rpc_call(ep, tok, "cancel_job", json!({ "id": id }))
                && let Some(j) = r.get("job")
            {
                let _ = ev_tx.send(UiEvent::JobUpdate(parse_job(j)));
            }
        }
        RpcCmd::PickFolder { target } => {
            if let Some(p) = pick_native_path(true) {
                let _ = ev_tx.send(UiEvent::PickedPath { target, path: p });
            }
        }
        RpcCmd::SearchSessions(query) => {
            if let Ok(r) = rpc_call(ep, tok, "search_sessions", json!({ "query": query })) {
                let _ = ev_tx.send(UiEvent::Sessions(parse_sessions(&r)));
            }
        }
        RpcCmd::AbortRun => {
            match rpc_call(ep, tok, "abort", json!({})) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Aborted active run".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Abort failed: {e}"))); }
            }
        }
        RpcCmd::UpdateProject { id, name, cwd, instructions, agent } => {
            match rpc_call(ep, tok, "update_project", json!({
                "id": id, "name": name, "cwd": cwd, "instructions": instructions, "default_agent": agent
            })) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Project updated".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Update failed: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "list_projects", json!({})) { let _ = ev_tx.send(UiEvent::Projects(parse_projects(&r))); }
        }
        RpcCmd::GetSystemInfo => {
            if let Ok(r) = rpc_call(ep, tok, "get_system_info", json!({})) {
                let _ = ev_tx.send(UiEvent::SystemInfo(r));
            }
        }
        RpcCmd::CheckReadiness { refresh } => {
            match rpc_call(ep, tok, "check_readiness", json!({ "refresh": refresh })) {
                Ok(r) => { let _ = ev_tx.send(UiEvent::Readiness(r)); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Readiness check failed: {e}"))); }
            }
        }
        RpcCmd::GetAppConfig => {
            if let Ok(r) = rpc_call(ep, tok, "get_app_config", json!({})) {
                let _ = ev_tx.send(UiEvent::AppConfig(r));
            }
        }
        RpcCmd::SaveAppConfig(patch) => {
            match rpc_call(ep, tok, "set_app_config", patch) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::AppConfig(r));
                    let _ = ev_tx.send(UiEvent::Toast("Saved safety & runtime settings".into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Save failed: {e}"))); }
            }
        }
        RpcCmd::SetAutostart(enabled) => {
            match rpc_call(ep, tok, "set_autostart", json!({ "enabled": enabled })) {
                Ok(r) => {
                    let _ = ev_tx.send(UiEvent::Autostart(r));
                    let _ = ev_tx.send(UiEvent::Toast(if enabled { "Autostart enabled" } else { "Autostart disabled" }.into()));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Autostart error: {e}"))); }
            }
        }
        RpcCmd::ExportDiagnostics => {
            match rpc_call(ep, tok, "export_config", json!({})) {
                Ok(r) => {
                    let pretty = serde_json::to_string_pretty(&r).unwrap_or_default();
                    let _ = ev_tx.send(UiEvent::DiagnosticsExported(pretty));
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Export failed: {e}"))); }
            }
        }
        RpcCmd::GetArtifactStorage => {
            if let Ok(r) = rpc_call(ep, tok, "artifact_storage", json!({})) {
                let _ = ev_tx.send(UiEvent::ArtifactStorage(r));
            }
        }
        RpcCmd::CleanArtifactStorage => {
            match rpc_call(ep, tok, "clean_artifact_storage", json!({})) {
                Ok(_) => { let _ = ev_tx.send(UiEvent::Toast("Cleaned temporary artifact cache".into())); }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Cleanup failed: {e}"))); }
            }
            if let Ok(r) = rpc_call(ep, tok, "artifact_storage", json!({})) {
                let _ = ev_tx.send(UiEvent::ArtifactStorage(r));
            }
        }
        RpcCmd::ListJobs => {
            if let Ok(r) = rpc_call(ep, tok, "list_jobs", json!({})) {
                let jobs = r.get("jobs").and_then(Value::as_array)
                    .map(|a| a.iter().map(parse_job).collect()).unwrap_or_default();
                let _ = ev_tx.send(UiEvent::JobsList(jobs));
            }
        }
        RpcCmd::ConfirmReply { req_id, approved } => {
            let _ = rpc_call(ep, tok, "confirm_reply", json!({ "req_id": req_id, "approved": approved }));
            let _ = ev_tx.send(UiEvent::ConfirmResolved { req_id });
        }
        RpcCmd::PickFile { target } => {
            if let Some(p) = pick_native_path(false) {
                let _ = ev_tx.send(UiEvent::PickedPath { target, path: p });
            }
        }
        RpcCmd::StageClipboardImage => {
            match rpc_call(ep, tok, "stage_attachment", json!({ "kind": "clipboard_image" })) {
                Ok(r) => {
                    if let Some(a) = r.get("attachment").and_then(|v| serde_json::from_value::<AttachmentRef>(v.clone()).ok()) {
                        let _ = ev_tx.send(UiEvent::AttachmentStaged(a));
                    } else {
                        let _ = ev_tx.send(UiEvent::Toast("Clipboard image unavailable".into()));
                    }
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Image paste: {e}"))); }
            }
        }
        RpcCmd::StageScreenCapture => {
            match rpc_call(ep, tok, "stage_attachment", json!({ "kind": "screen_capture" })) {
                Ok(r) => {
                    if let Some(a) = r.get("attachment").and_then(|v| serde_json::from_value::<AttachmentRef>(v.clone()).ok()) {
                        let _ = ev_tx.send(UiEvent::AttachmentStaged(a));
                    } else {
                        let _ = ev_tx.send(UiEvent::Toast("Screen capture failed".into()));
                    }
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Capture: {e}"))); }
            }
        }
        RpcCmd::StageLargeText { text, name } => {
            let mut params = json!({ "kind": "large_text", "text": text });
            if let Some(n) = name {
                params["name"] = Value::String(n);
            }
            match rpc_call(ep, tok, "stage_attachment", params) {
                Ok(r) => {
                    if let Some(a) = r.get("attachment").and_then(|v| serde_json::from_value::<AttachmentRef>(v.clone()).ok()) {
                        let _ = ev_tx.send(UiEvent::AttachmentStaged(a));
                    }
                }
                Err(e) => { let _ = ev_tx.send(UiEvent::Toast(format!("Stage text failed: {e}"))); }
            }
        }
        RpcCmd::ListFiles { query, project_id } => {
            if let Ok(r) = rpc_call(ep, tok, "list_files", json!({ "query": query, "project_id": project_id })) {
                let files = r
                    .get("files")
                    .and_then(Value::as_array)
                    .map(|arr| arr.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default();
                let _ = ev_tx.send(UiEvent::MentionFiles(files));
            }
        }
    }
}

pub fn open_external(target: &str) {
    #[cfg(target_os = "linux")]
    {
        if target.starts_with("http://127.0.0.1:") {
            for b in ["chromium", "google-chrome", "brave"] {
                if Command::new(b).arg(format!("--app={target}")).spawn().is_ok() { return; }
            }
        }
        let _ = Command::new("xdg-open").arg(target).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("cmd").args(["/C", "start", "", target]).spawn();
    }
}

fn pick_native_path(folder: bool) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let mut z = Command::new("zenity");
        z.arg("--file-selection");
        if folder { z.arg("--directory"); }
        if let Ok(o) = z.output()
            && o.status.success()
        {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !s.is_empty() { return Some(s); }
        }
        let mut k = Command::new("kdialog");
        k.arg(if folder { "--getexistingdirectory" } else { "--getopenfilename" });
        if let Ok(o) = k.output()
            && o.status.success()
        {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !s.is_empty() { return Some(s); }
        }
        None
    }
    #[cfg(target_os = "windows")]
    {
        let script = if folder {
            "Add-Type -AssemblyName System.Windows.Forms; $d=New-Object System.Windows.Forms.FolderBrowserDialog; if($d.ShowDialog() -eq 'OK'){Write-Output $d.SelectedPath}"
        } else {
            "Add-Type -AssemblyName System.Windows.Forms; $d=New-Object System.Windows.Forms.OpenFileDialog; if($d.ShowDialog() -eq 'OK'){Write-Output $d.FileName}"
        };
        let o = Command::new("powershell").args(["-NoProfile", "-Command", script]).output().ok()?;
        let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    { let _ = folder; None }
}
