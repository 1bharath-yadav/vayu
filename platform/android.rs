//! Android backend stub and bubble RPC method allowlist.

use crate::PlatformBackend;
use vayu_core::{CaptureTarget, FrameRgba, MouseButton, Result, VayuError, WindowInfo};

/// RPC methods permitted from the Android floating bubble surface.
pub const BUBBLE_ALLOWLIST_METHODS: &[&str] = &[
    "state", "swarm", "listen", "stop", "hide", "show", "ping",
];

/// Return true if `method` is allowed over the Android bubble channel.
pub fn is_bubble_method_allowed(method: &str) -> bool {
    BUBBLE_ALLOWLIST_METHODS.contains(&method)
}

/// Stub backend for Android targets until native accessibility/media adapters land.
#[derive(Debug, Default)]
pub struct AndroidBackend;

impl AndroidBackend {
    pub fn new() -> Self {
        Self
    }

    fn unsupported<T>(op: &str) -> Result<T> {
        Err(VayuError::Unsupported(format!(
            "android backend does not yet support `{op}`"
        )))
    }
}

impl PlatformBackend for AndroidBackend {
    fn name(&self) -> &'static str {
        "android"
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        Self::unsupported("list_windows")
    }

    fn active_workspace(&self) -> Result<Option<String>> {
        Self::unsupported("active_workspace")
    }

    fn focus_window(&self, _id: &str) -> Result<()> {
        Self::unsupported("focus_window")
    }

    fn close_window(&self, _id: &str) -> Result<()> {
        Self::unsupported("close_window")
    }

    fn move_window_to_workspace(&self, _id: &str, _ws: &str) -> Result<()> {
        Self::unsupported("move_window_to_workspace")
    }

    fn switch_workspace(&self, _target: &str) -> Result<()> {
        Self::unsupported("switch_workspace")
    }

    fn capture_frame(&self, _target: CaptureTarget) -> Result<FrameRgba> {
        Self::unsupported("capture_frame")
    }

    fn click(&self, _x: i32, _y: i32, _button: MouseButton, _clicks: u8) -> Result<()> {
        Self::unsupported("click")
    }

    fn drag(&self, _x1: i32, _y1: i32, _x2: i32, _y2: i32) -> Result<()> {
        Self::unsupported("drag")
    }

    fn scroll(&self, _x: i32, _y: i32, _dx: i32, _dy: i32) -> Result<()> {
        Self::unsupported("scroll")
    }

    fn type_text(&self, _text: &str) -> Result<()> {
        Self::unsupported("type_text")
    }

    fn press_key(&self, _key: &str) -> Result<()> {
        Self::unsupported("press_key")
    }

    fn key_combo(&self, _mods: &[&str], _key: &str) -> Result<()> {
        Self::unsupported("key_combo")
    }

    fn display_size(&self) -> Result<(u32, u32)> {
        Self::unsupported("display_size")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bubble_allowlist_accepts_only_expected_methods() {
        for m in ["state", "swarm", "listen", "stop", "hide", "show", "ping"] {
            assert!(is_bubble_method_allowed(m), "expected `{m}` allowed");
        }
        for m in ["", "exec", "click", "type_text", "State", " listen", "shutdown"] {
            assert!(!is_bubble_method_allowed(m), "expected `{m}` denied");
        }
    }

    #[test]
    fn android_backend_reports_unsupported() {
        let backend = AndroidBackend::new();
        assert_eq!(backend.name(), "android");
        assert!(matches!(backend.list_windows(), Err(VayuError::Unsupported(_))));
        assert!(matches!(backend.display_size(), Err(VayuError::Unsupported(_))));
    }
}
