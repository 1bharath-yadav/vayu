//! Core contracts for Vayu: config, TOON/JSON output, safety gates, voice FSM, and RPC protocol.

pub mod config;
pub mod config_env;
pub mod cursor_geom;
pub mod env;
pub mod fsm;
pub mod math_strokes;
pub mod protocol;
pub mod stroke_font;
pub mod safety;
pub mod scrub;
pub mod toon;

pub use config::{Config, WarmMode};
pub use fsm::{VoiceFsm, VoicePhase, VoiceState};
pub use protocol::{
    CaptureTarget, CapturedFrame, DEFAULT_OVERLAY_TTL_MS, EventEnvelope, HudEvent, MouseButton,
    NodeCall, NodeRegistration, NodeResult, OverlayKind, OverlayShape, PixelFormat, RpcError,
    RpcRequest, RpcResponse, TaskState, WindowInfo,
};
pub use safety::{GateDecision, SafetyPolicy};
pub use toon::{emit_error, format_toon};

/// Shared error type across Vayu crates.
#[derive(Debug, thiserror::Error)]
pub enum VayuError {
    #[error("invalid argument: {0}")]
    InvalidArgs(String),
    #[error("unsupported on this platform: {0}")]
    Unsupported(String),
    #[error("denied by safety policy: {0}")]
    Denied(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("runtime error: {0}")]
    Runtime(String),
}

impl VayuError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidArgs(_) => "invalid_args",
            Self::Unsupported(_) => "unsupported",
            Self::Denied(_) => "denied_privacy_zone",
            Self::NotFound(_) => "not_found",
            Self::Io(_) => "io_error",
            Self::Json(_) => "invalid_json",
            Self::Runtime(_) => "internal_error",
        }
    }
}

pub type Result<T> = std::result::Result<T, VayuError>;
