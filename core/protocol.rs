//! Unified NDJSON RPC & HUD/swarm event contracts shared by CLI, daemon, Rune UI, and Android bubble.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowInfo {
    pub id: String,
    pub app: String,
    pub title: String,
    pub workspace: String,
    pub focused: bool,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    #[serde(default = "default_scale")]
    pub scale: f32,
}

fn default_scale() -> f32 {
    1.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureTarget {
    Screen,
    Window(String),
    Region { x: i32, y: i32, w: u32, h: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PixelFormat {
    Rgb8,
    Rgba8,
}

impl PixelFormat {
    #[inline]
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Rgb8 => 3,
            Self::Rgba8 => 4,
        }
    }
}

/// Self-describing raw screen capture shared by platform adapters, perception, and Live Reflex.
#[derive(Debug, Clone, PartialEq)]
pub struct CapturedFrame {
    pub format: PixelFormat,
    pub pixels: Vec<u8>,
    pub physical_size: (u32, u32),
    pub logical_size: (u32, u32),
    pub origin: (i32, i32),
    pub scale_factor: f32,
}

impl CapturedFrame {
    #[inline]
    pub const fn width(&self) -> u32 {
        self.physical_size.0
    }

    #[inline]
    pub const fn height(&self) -> u32 {
        self.physical_size.1
    }

    pub fn expected_len(&self) -> Option<usize> {
        (self.physical_size.0 as usize)
            .checked_mul(self.physical_size.1 as usize)
            .and_then(|n| n.checked_mul(self.format.bytes_per_pixel()))
    }

    /// Wrap an `Rgba8` buffer with 1:1 logical dimensions at origin `(0, 0)`.
    pub fn rgba_identity(width: u32, height: u32, pixels: Vec<u8>) -> Self {
        Self {
            format: PixelFormat::Rgba8,
            pixels,
            physical_size: (width, height),
            logical_size: (width, height),
            origin: (0, 0),
            scale_factor: 1.0,
        }
    }

    /// Wrap an `Rgb8` buffer with explicit logical dimensions, origin, and DPI scale.
    pub fn rgb(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        logical_size: (u32, u32),
        origin: (i32, i32),
        scale_factor: f32,
    ) -> Self {
        Self {
            format: PixelFormat::Rgb8,
            pixels,
            physical_size: (width, height),
            logical_size,
            origin,
            scale_factor: scale_factor.max(0.1),
        }
    }

    /// Crop a physical-pixel sub-rectangle `[x, y, w, h]`, clamping to buffer bounds
    /// and updating `origin` and `logical_size` proportionally via `scale_factor`.
    pub fn crop_region(&self, x: i32, y: i32, w: u32, h: u32) -> crate::Result<Self> {
        let bpp = self.format.bytes_per_pixel();
        let expected = self
            .expected_len()
            .ok_or_else(|| crate::VayuError::InvalidArgs("frame dimensions overflow".into()))?;
        if self.pixels.len() < expected {
            return Err(crate::VayuError::InvalidArgs(format!(
                "frame buffer length {} smaller than expected {expected}",
                self.pixels.len()
            )));
        }
        let x0 = x.max(0) as u32;
        let y0 = y.max(0) as u32;
        let cw = w.min(self.physical_size.0.saturating_sub(x0));
        let ch = h.min(self.physical_size.1.saturating_sub(y0));
        if cw == 0 || ch == 0 {
            return Err(crate::VayuError::InvalidArgs("crop region is empty or out of bounds".into()));
        }
        let stride = self.physical_size.0 as usize * bpp;
        let row_bytes = cw as usize * bpp;
        let mut out = Vec::with_capacity(row_bytes * ch as usize);
        for row in y0..(y0 + ch) {
            let start = row as usize * stride + x0 as usize * bpp;
            out.extend_from_slice(&self.pixels[start..start + row_bytes]);
        }
        let scale = self.scale_factor.max(0.1);
        Ok(Self {
            format: self.format,
            pixels: out,
            physical_size: (cw, ch),
            logical_size: (((cw as f32 / scale).round() as u32).max(1), ((ch as f32 / scale).round() as u32).max(1)),
            origin: (
                self.origin.0 + (x0 as f32 / scale).round() as i32,
                self.origin.1 + (y0 as f32 / scale).round() as i32,
            ),
            scale_factor: scale,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcRequest {
    pub id: String,
    pub method: String,
    #[serde(default)]
    pub params: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcError {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcResponse {
    pub id: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    pub fn ok(id: impl Into<String>, result: serde_json::Value) -> Self {
        Self {
            id: id.into(),
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(
        id: impl Into<String>,
        code: impl Into<String>,
        message: impl Into<String>,
        help: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            ok: false,
            result: None,
            error: Some(RpcError {
                code: code.into(),
                message: message.into(),
                help,
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwarmNode {
    pub id: String,
    pub agent: String,
    pub status: String,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub parent_id: String,
    #[serde(default)]
    pub task: String,
    #[serde(default)]
    pub stalled: bool,
}

/// A2A v1.0-aligned task lifecycle states reused by daemon jobs, Dots, and Swarm runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    #[default]
    Submitted,
    Working,
    InputRequired,
    AuthRequired,
    Completed,
    Failed,
    Canceled,
}

impl TaskState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Submitted => "submitted",
            Self::Working => "working",
            Self::InputRequired => "input_required",
            Self::AuthRequired => "auth_required",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Canceled)
    }
}

/// Monotonic sequence-numbered wrapper for WebSocket/reconnect event replay.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventEnvelope {
    pub seq: u64,
    pub ts_ms: u64,
    pub event: HudEvent,
}

/// Outbound Edge Node registration advertising local device actuators over Tailscale WS.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeRegistration {
    pub node_id: String,
    pub platform: String,
    #[serde(default)]
    pub actuators: Vec<String>,
}

/// Server-to-Edge reverse-RPC tool call executed under local `SafetyPolicy` on the edge node.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeCall {
    pub call_id: String,
    pub tool: String,
    #[serde(default)]
    pub args: serde_json::Value,
    #[serde(default)]
    pub deadline_ms: u64,
}

/// Edge-to-Server response for a routed `NodeCall`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeResult {
    pub call_id: String,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Default annotation lifetime in milliseconds (`0` means persistent until cleared).
pub const DEFAULT_OVERLAY_TTL_MS: u64 = 5000;

fn default_overlay_ttl_ms() -> u64 {
    DEFAULT_OVERLAY_TTL_MS
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OverlayKind {
    #[default]
    Box,
    Circle,
    Arrow,
    Underline,
    Text,
    Badge,
    Pointer,
}

impl OverlayKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "box" | "rect" => Some(Self::Box),
            "circle" | "ellipse" | "ring" => Some(Self::Circle),
            "arrow" => Some(Self::Arrow),
            "underline" | "line" => Some(Self::Underline),
            "text" | "label" => Some(Self::Text),
            "badge" | "som" => Some(Self::Badge),
            "pointer" | "dot" | "point" => Some(Self::Pointer),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Circle => "circle",
            Self::Arrow => "arrow",
            Self::Underline => "underline",
            Self::Text => "text",
            Self::Badge => "badge",
            Self::Pointer => "pointer",
        }
    }
}

/// Normalized `[0.0, 1000.0]` annotation shape shared by CLI `vayu draw`, daemon RPC,
/// `vayu-ui` overlay, and Gemini Live `point_at` / `draw_annotation` tools.
/// `ttl_ms == 0` persists until cleared via `ClearOverlay`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayShape {
    pub id: String,
    #[serde(default)]
    pub kind: OverlayKind,
    pub x: f32,
    pub y: f32,
    #[serde(default)]
    pub w: f32,
    #[serde(default)]
    pub h: f32,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub color: String,
    #[serde(default = "default_overlay_ttl_ms")]
    pub ttl_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum HudEvent {
    State {
        session: String,
        voice: String,
        phase: String,
        ducked: bool,
        turn_id: u64,
        #[serde(default)]
        text: String,
        #[serde(default)]
        user_text: String,
        #[serde(default)]
        hub_seq: u64,
    },
    LiveTranscript {
        session: String,
        turn_id: u64,
        role: String,
        text: String,
        is_final: bool,
    },
    Swarm {
        workers: Vec<SwarmNode>,
    },
    SwarmLink {
        from: String,
        to: String,
    },
    HudHidden {
        hide: bool,
    },
    Level {
        value: f32,
    },
    Audit {
        op: String,
        ctx: String,
    },
    DrawOverlay(OverlayShape),
    ClearOverlay {
        #[serde(default)]
        id: Option<String>,
    },
    SuspendOverlay {
        ack_id: u64,
    },
    ResumeOverlay,
    ConfirmRequest {
        req_id: String,
        summary: String,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confirm_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_at_ms: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        options: Option<Vec<String>>,
    },
    ConfirmResolved {
        req_id: String,
        approved: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        confirm_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resolved_by_device: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decision: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draw_overlay_serializes_flat_and_defaults_ttl() {
        let ev = HudEvent::DrawOverlay(OverlayShape {
            id: "a1".into(),
            kind: OverlayKind::Arrow,
            x: 100.0,
            y: 200.0,
            w: 150.0,
            h: 80.0,
            label: "Click".into(),
            color: "#D97757".into(),
            ttl_ms: 0,
        });
        let v = serde_json::to_value(&ev).unwrap();
        assert_eq!(v["t"], "draw_overlay");
        assert_eq!(v["kind"], "arrow");
        assert_eq!(v["ttl_ms"], 0);
        let round: HudEvent = serde_json::from_value(v).unwrap();
        assert!(matches!(round, HudEvent::DrawOverlay(s) if s.id == "a1" && s.ttl_ms == 0));

        let omitted: OverlayShape = serde_json::from_str(r#"{"id":"b1","x":10,"y":20}"#).unwrap();
        assert_eq!(omitted.kind, OverlayKind::Box);
        assert_eq!(omitted.ttl_ms, DEFAULT_OVERLAY_TTL_MS);
    }

    #[test]
    fn overlay_lifecycle_events_roundtrip() {
        for (ev, tag) in [
            (HudEvent::ClearOverlay { id: None }, "clear_overlay"),
            (HudEvent::ClearOverlay { id: Some("x".into()) }, "clear_overlay"),
            (HudEvent::SuspendOverlay { ack_id: 7 }, "suspend_overlay"),
            (HudEvent::ResumeOverlay, "resume_overlay"),
            (
                HudEvent::ConfirmRequest {
                    req_id: "r1".into(),
                    summary: "Click Delete".into(),
                    reason: "matched risk pattern".into(),
                    confirm_id: Some("c-1".into()),
                    expires_at_ms: Some(123456),
                    tool: Some("bash".into()),
                    target: Some("rm foo".into()),
                    kind: Some("permission".into()),
                    options: None,
                },
                "confirm_request",
            ),
            (
                HudEvent::ConfirmResolved {
                    req_id: "r1".into(),
                    approved: true,
                    confirm_id: Some("c-1".into()),
                    resolved_by_device: Some("desktop".into()),
                    decision: Some("allow_always".into()),
                },
                "confirm_resolved",
            ),
            (
                HudEvent::LiveTranscript {
                    session: "s1".into(),
                    turn_id: 42,
                    role: "model".into(),
                    text: "Checking screen".into(),
                    is_final: false,
                },
                "live_transcript",
            ),
        ] {
            let s = serde_json::to_string(&ev).unwrap();
            assert!(s.contains(&format!("\"t\":\"{tag}\"")));
            let _: HudEvent = serde_json::from_str(&s).unwrap();
        }
    }

    #[test]
    fn captured_frame_crop_updates_origin_and_logical_size() {
        let mut px = Vec::with_capacity(4 * 4 * 3);
        for y in 0..4u8 {
            for x in 0..4u8 {
                px.extend_from_slice(&[x, y, 99]);
            }
        }
        let f = CapturedFrame::rgb(4, 4, px, (2, 2), (10, 20), 2.0);
        assert_eq!(f.expected_len(), Some(48));
        let c = f.crop_region(2, 2, 2, 2).unwrap();
        assert_eq!(c.format, PixelFormat::Rgb8);
        assert_eq!(c.physical_size, (2, 2));
        assert_eq!(c.logical_size, (1, 1));
        assert_eq!(c.origin, (11, 21));
        assert_eq!(&c.pixels[0..3], &[2, 2, 99]);
        assert!(f.crop_region(10, 10, 2, 2).is_err());
    }
}
