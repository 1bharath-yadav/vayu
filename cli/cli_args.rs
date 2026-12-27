//! Clap CLI definitions for `vayu`.

use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "vayu",
    version,
    disable_version_flag = true,
    about = "Cross-platform desktop & mobile automation CLI (AXI/TOON)"
)]
pub struct Cli {
    /// Output machine-readable JSON instead of compact TOON
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Compact live status dashboard (also printed with no arguments)
    Status,
    /// Generate a single-use 6-digit pairing code on the running daemon
    Pair {
        /// Include TCP endpoint and pairing link for remote/mobile pairing
        #[arg(long)]
        remote: bool,
    },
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
    /// Manage persistent Dots (mandatory `firstmate` + specialist Dots) and `memory.jsonl`
    Dot {
        #[command(subcommand)]
        action: DotCmd,
    },
    /// Initialize or inspect the Tailscale-private server control plane
    Server {
        #[command(subcommand)]
        action: ServerCmd,
    },
    /// Inspect or configure deterministic Mic/STT vs Speech/Live routing
    Route {
        #[command(subcommand)]
        action: RouteCmd,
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
pub enum ConfigCmd {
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
pub enum WorkspaceCmd {
    /// Print active workspace
    Active,
    /// Switch to target workspace
    Switch { target: String },
}

#[derive(Subcommand)]
pub enum WindowCmd {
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
pub enum ActCmd {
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
pub enum SwarmCmd {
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
pub enum VoiceCmd {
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
pub enum SafetyCmd {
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
pub enum AuditCmd {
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
pub enum HudCmd {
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
pub enum LiveCmd {
    /// Start the speech-gated live WebSocket session (requires `--features live-ws` + GEMINI_API_KEY)
    Start,
    /// Stop the active live WebSocket session
    Stop,
    /// Inspect live session status and configured model
    Status,
}

#[derive(Subcommand)]
pub enum DaemonCmd {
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
pub enum ProjectCmd {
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
pub enum SkillsCmd {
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
pub enum SetupCmd {
    /// Install/repair Claude Code, Codex, and OpenCode session hooks
    Hooks,
}

#[derive(Subcommand)]
pub enum DotCmd {
    /// List Dots (`firstmate` + specialists)
    Ls {
        #[arg(long)]
        fields: Option<String>,
    },
    /// Create a specialist Dot (idempotent)
    Create {
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        role: Option<String>,
        #[arg(long)]
        agent: Option<String>,
        #[arg(long)]
        project: Vec<String>,
        #[arg(long)]
        skill: Vec<String>,
    },
    /// Show full Dot profile and active memory count
    Show { id: String },
    /// Delete a specialist Dot (`firstmate` is protected)
    Delete { id: String },
    /// Link a Dot to a ProjectRecord (many-to-many, idempotent)
    Bind { id: String, project: String },
    /// Unlink a Dot from a ProjectRecord (idempotent)
    Unbind { id: String, project: String },
    /// Manage append-only `memory.jsonl` for a Dot
    Mem {
        #[command(subcommand)]
        action: DotMemCmd,
    },
}

#[derive(Subcommand)]
pub enum DotMemCmd {
    /// List or search active Dot memory records
    Ls {
        id: String,
        #[arg(long)]
        query: Option<String>,
        #[arg(long)]
        pinned: bool,
        #[arg(long, default_value_t = 20)]
        limit: usize,
        #[arg(long)]
        full: bool,
    },
    /// Append a scrubbed memory entry to `memory.jsonl`
    Add {
        id: String,
        #[arg(long)]
        text: String,
        #[arg(long, default_value = "fact")]
        kind: String,
        #[arg(long, default_value = "manual")]
        source: String,
        #[arg(long)]
        pin: bool,
    },
    /// Append a deletion tombstone for a memory record (idempotent)
    Forget { id: String, mem_id: String },
    /// Rebuild materialized `summary.md` from `memory.jsonl`
    Rebuild { id: String },
}

#[derive(Subcommand)]
pub enum ServerCmd {
    /// Generate paired bearer token (`0600`) and ensure `firstmate` Dot exists
    Init,
    /// Show server bind address, token readiness, event seq, and connected Edge Nodes
    Status,
    /// List connected Edge Nodes advertising local actuators
    Nodes,
    /// Print copy-ready private `tailscale serve` setup commands
    ServeHint,
}

#[derive(Subcommand)]
pub enum RouteCmd {
    /// Show active Mic/STT vs Speech/Live routing configuration
    Status,
    /// Update Mic/STT direct-dispatch defaults in config.toml
    Set {
        #[arg(long)]
        mic_target: Option<String>,
        #[arg(long)]
        grace_ms: Option<u64>,
        #[arg(long)]
        speak_reply: Option<bool>,
    },
}

