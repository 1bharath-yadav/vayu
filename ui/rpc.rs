//! Non-blocking JSON-line RPC worker for Linux (Unix socket + TCP) and Windows (TCP),
//! plus tiny OS helpers (open file/URL, native file/folder picker).

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(all(unix, not(target_os = "android")))]
use std::path::PathBuf;
#[cfg(not(target_os = "android"))]
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::{Value, json};

use crate::models::{
    ArtifactItem, AttachmentRef, CatalogData, JobItem, ProjectItem, SessionItem, SkillItem,
};
use crate::rpc_handlers::handle_cmd;
use crate::swarm_view::WorkerNode;

#[derive(Debug, Clone)]
pub enum RpcCmd {
    Ping,
    SyncAll,
    SendPrompt { text: String, agent: String, project_id: String, attachments: Vec<AttachmentRef>, dot_id: String, grace_ms: u64, job_id: String, ui_plugin: Option<String> },
    CancelGrace { job_id: String },
    ListDots,
    GetDot(String),
    CreateDot { id: String, name: String, role: String, agent: String },
    UpdateDot(Value),
    DeleteDot(String),
    BindDotProject { dot_id: String, project_id: String },
    UnbindDotProject { dot_id: String, project_id: String },
    DotMemLs { id: String, query: String },
    DotMemAdd { id: String, text: String, kind: String, pinned: bool },
    DotMemForget { id: String, mem_id: String },
    DotMemRebuild(String),
    GetRouteConfig,
    SaveRouteConfig { mic_target: String, mic_grace_ms: u64, mic_speak_reply: bool, live_strict_fail_loud: bool },
    GetServerStatus,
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
    ListAgentModels(String),
    SaveAgentConfig { default_backend: String, agents: Value },
    SaveSwarmConfig(Value),
    OpenSwarmWorker { id: String },
    GetLiveConfig,
    SaveLiveConfig(Value),
    SetApiKey { name: String, value: String },
    LiveStart,
    LiveStop,
    LiveCamera { enabled: bool },
    LivePushFrame { jpeg_b64: String },
    LiveSendFile { path: String },
    GetCatalog,
    InstallCatalogItem(String),
    AgentLogin(String),
    ToggleHud,
    GetSystemInfo,
    CheckReadiness { refresh: bool },
    GetAppConfig,
    SaveAppConfig(Value),
    SetAutostart(bool),
    SelfUpdate,
    ExportDiagnostics,
    GetArtifactStorage,
    CleanArtifactStorage,
    ListJobs,
    ListPermissionRules,
    DeletePermissionRule(usize),
    ConfirmReply { req_id: String, confirm_id: Option<String>, approved: bool, decision: String, answer: Option<String> },
    VoiceListen { target: String, stt_provider: String, stt_model: String, lang: String, sarvam_key: String, seconds: u32 },
    VoiceSpeak { text: String, tts_provider: String, tts_model: String, tts_voice: String, lang: String, sarvam_key: String },
    GetArtifact(String),
    DiscoverArtifacts,
    InstallDiscoveredArtifact(String),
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
    PairExchange { code: String },
    VerifyManualServer,
    RequestPairCode,
    SetDaemonAuth { token: String, rotate: bool },
}

#[derive(Debug, Clone)]
pub enum UiEvent {
    Status { online: bool, voice: String, workers: Vec<WorkerNode>, links: Vec<(String, String, u64)>, note: String, hud_hidden: Option<bool>, live_running: Option<bool> },
    SwarmWorkerSession { worker: WorkerNode, messages: Vec<crate::models::ChatMessage>, turns: Vec<(String, String)>, output: String },
    HudHidden(bool),
    Sessions(Vec<SessionItem>),
    Projects(Vec<ProjectItem>),
    Skills(Vec<SkillItem>),
    Artifacts(Vec<ArtifactItem>),
    DiscoverArtifacts(Vec<Value>),
    Catalog(CatalogData),
    ArtifactHttpUrl { id: String, url: String },
    AgentModels { agent: String, models: Vec<(String, String)> },
    AgentConfig { default_backend: String, installed_agents: Vec<String>, agents: Value },
    SwarmConfig(Value),
    LiveConfig { live: Value, keys: Value, base_urls: Value, running: bool, camera_on: bool, feature_live_ws: bool },
    LiveTranscript { turn_id: u64, role: String, text: String, is_final: bool },
    Dots(Vec<Value>),
    DotDetail(Value),
    DotMemList(Vec<Value>),
    RouteConfig(Value),
    ServerStatus(Value),
    ConfirmRequest {
        req_id: String,
        summary: String,
        reason: String,
        confirm_id: Option<String>,
        tool: Option<String>,
        target: Option<String>,
        kind: Option<String>,
        options: Vec<String>,
    },
    ConfirmResolved { req_id: String },
    SystemInfo(Value),
    Readiness(Value),
    AppConfig(Value),
    Autostart(Value),
    DiagnosticsExported(String),
    ArtifactStorage(Value),
    JobsList(Vec<JobItem>),
    PermissionRules(Vec<(String, String, bool)>),
    PromptChunk { text: String },
    PromptThought { text: String },
    PromptToolCall { id: String, title: String, status: String },
    PromptUsage { total_tokens: u64 },
    PromptReply { ok: bool, canceled: bool, agent: String, text: String, err: String },
    PairResult { ok: bool, token: String, err: String },
    ManualVerifyResult { ok: bool, err: String },
    PairCodeIssued { code: String, expires_in_sec: u64 },
    DaemonAuthUpdated { ok: bool, auth_mode: String, token: Option<String>, err: String },
    SessionHistory { session_id: String, title: String, pinned: bool, summary: String, notes: Vec<String>, turns: Vec<(String, String)>, turn_meta: Vec<String> },
    SessionExported { markdown: String },
    PreviewCmd { ok: bool, cmd: String, err: String },
    JobUpdate(JobItem),
    FormatsLoaded { ok: bool, data: Value, err: String },
    VoiceTranscript { target: String, ok: bool, text: String, err: String, keep_listening: bool },
    VoiceSpeakDone { ok: bool, text: String, err: String },
    Toast(String),
    PickedPath { target: String, path: String },
    AttachmentStaged(AttachmentRef),
    MentionFiles(Vec<String>),
}

#[derive(Clone)]
pub struct RpcClient {
    tx: Sender<(String, String, RpcCmd)>,
    live_tx: Sender<(String, String, RpcCmd)>,
}

impl RpcClient {
    pub fn send(&self, endpoint: &str, token: &str, cmd: RpcCmd) {
        // Route Live start/stop and ConfirmReply off the main lane so in-flight SendPrompt never deadlocks approvals.
        let target = if matches!(cmd, RpcCmd::LiveStart | RpcCmd::LiveStop | RpcCmd::ConfirmReply { .. }) { &self.live_tx } else { &self.tx };
        let _ = target.send((endpoint.to_string(), token.to_string(), cmd));
    }
}

#[cfg(all(unix, not(target_os = "android")))]
fn unix_socket_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("vayu.sock")
}

pub(super) fn rpc_call(endpoint: &str, token: &str, method: &str, params: Value) -> Result<Value, String> {
    let payload = json!({
        "id": "ui",
        "method": method,
        "params": params,
        "token": if token.trim().is_empty() { Value::Null } else { Value::String(token.trim().into()) }
    });
    let line = format!("{payload}\n");

    #[cfg(all(unix, not(target_os = "android")))]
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

pub(super) fn rpc_call_stream(
    endpoint: &str,
    token: &str,
    method: &str,
    params: Value,
    mut on_event: impl FnMut(&str, &Value),
) -> Result<Value, String> {
    let payload = json!({
        "id": "ui",
        "method": method,
        "params": params,
        "token": if token.trim().is_empty() { Value::Null } else { Value::String(token.trim().into()) }
    });
    let line = format!("{payload}\n");

    let mut read_stream = |reader: &mut dyn BufRead| -> Result<Value, String> {
        loop {
            let mut resp = String::new();
            let n = reader.read_line(&mut resp).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("empty response".into());
            }
            let trimmed = resp.trim();
            if trimmed.is_empty() {
                continue;
            }
            let v: Value = serde_json::from_str(trimmed).map_err(|e| e.to_string())?;
            if let Some(kind) = v.get("event").and_then(Value::as_str) {
                on_event(kind, &v);
                continue;
            }
            return if v.get("ok").and_then(Value::as_bool).unwrap_or(false) {
                Ok(v.get("result").cloned().unwrap_or(Value::Null))
            } else {
                let msg = v.pointer("/error/message").and_then(Value::as_str).unwrap_or("RPC error");
                Err(msg.to_string())
            };
        }
    };

    #[cfg(all(unix, not(target_os = "android")))]
    if (endpoint.starts_with("127.0.0.1:") || endpoint == "local") && unix_socket_path().exists()
        && let Ok(mut s) = std::os::unix::net::UnixStream::connect(unix_socket_path())
    {
        let _ = s.set_read_timeout(Some(Duration::from_secs(180)));
        if s.write_all(line.as_bytes()).is_ok() {
            let _ = s.flush();
            let mut br = BufReader::new(s);
            return read_stream(&mut br);
        }
    }

    let addr: SocketAddr = endpoint.trim().parse().map_err(|e| format!("bad endpoint: {e}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))
        .map_err(|e| format!("offline: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(180)));
    stream.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
    let _ = stream.flush();
    let mut br = BufReader::new(stream);
    read_stream(&mut br)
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
    let (live_tx, live_rx) = mpsc::channel::<(String, String, RpcCmd)>();
    let (ev_tx, ev_rx) = mpsc::channel::<UiEvent>();
    let ev_tx_live = ev_tx.clone();
    std::thread::spawn(move || {
        while let Ok((ep, tok, cmd)) = live_rx.recv() {
            handle_cmd(&ep, &tok, cmd, &ev_tx_live);
        }
    });
    let ev_tx_bg = ev_tx.clone();
    std::thread::spawn(move || {
        while let Ok((ep, tok, cmd)) = cmd_rx.recv() {
            handle_cmd(&ep, &tok, cmd, &ev_tx_bg);
        }
    });
    (RpcClient { tx: cmd_tx, live_tx }, ev_tx, ev_rx)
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
    #[cfg(target_os = "android")]
    {
        let payload = json!({ "url": target }).to_string();
        let _ = crate::android_jni::dispatch_android_cmd("open_external", &payload);
    }
}

/// Opens an HTML artifact inside Android's in-app `WebViewActivity` (never external browser),
/// and uses app-mode browser/system handler on desktop.
pub fn open_html_artifact(artifact_id: &str, url: &str, title: &str) {
    #[cfg(target_os = "android")]
    {
        let payload = json!({
            "artifact_id": artifact_id,
            "http_url": url,
            "title": title,
        })
        .to_string();
        if crate::android_jni::dispatch_android_cmd("open_html_artifact", &payload) {
            return;
        }
        open_external(url);
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (artifact_id, title);
        open_external(url);
    }
}

pub(super) fn pick_native_path(folder: bool) -> Option<String> {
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
    #[cfg(target_os = "android")]
    {
        let cmd = if folder { "pick_folder" } else { "pick_file" };
        let _ = crate::android_jni::dispatch_android_cmd(cmd, "{}");
        None
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "android")))]
    { let _ = folder; None }
}
