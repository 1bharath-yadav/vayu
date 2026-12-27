//! Extended Clap subcommand enums split out of `cli/cli_args.rs` to keep modules modular.

use clap::Subcommand;
use std::path::PathBuf;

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
