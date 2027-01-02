//! Cross-platform automation backend trait, factory, mock, and platform adapters.

use std::sync::Mutex;
use vayu_core::{CaptureTarget, CapturedFrame, MouseButton, Result, VayuError, WindowInfo};

pub mod adb_socket;
pub mod android;
pub mod hyprland;
#[cfg(target_os = "linux")]
pub mod linux;
pub mod windows;

pub use android::{AndroidBackend, BUBBLE_ALLOWLIST_METHODS, is_bubble_method_allowed};
pub use hyprland::{
    HyprMonitorInfo, dispatch as hyprland_dispatch, is_available as hyprland_available,
    parse_active_workspace_json, parse_clients_json, parse_focused_monitor_info,
    request as hyprland_request, socket_path as hyprland_socket_path,
};
#[cfg(target_os = "linux")]
pub use linux::LinuxBackend;
pub use windows::WindowsBackend;

/// Thin, synchronous platform contract implemented by each OS adapter.
pub trait PlatformBackend: Send + Sync {
    fn name(&self) -> &'static str;
    /// Active screenshot format/method used by this platform backend (reported by `vayu observe`).
    fn capture_method(&self) -> &'static str {
        "native"
    }
    /// Optional privilege/IPC transport (e.g. Android `self-adb`, `shizuku-rish`, `root-su`).
    fn capture_transport(&self) -> Option<&'static str> {
        None
    }
    fn list_windows(&self) -> Result<Vec<WindowInfo>>;
    fn active_workspace(&self) -> Result<Option<String>>;
    fn focus_window(&self, id: &str) -> Result<()>;
    fn close_window(&self, id: &str) -> Result<()>;
    fn move_window_to_workspace(&self, id: &str, ws: &str) -> Result<()>;
    fn switch_workspace(&self, target: &str) -> Result<()>;
    fn capture_frame(&self, target: CaptureTarget) -> Result<CapturedFrame>;
    fn click(&self, x: i32, y: i32, button: MouseButton, clicks: u8) -> Result<()>;
    fn drag(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> Result<()>;
    /// Trace a single mouse-down stroke through timed `(x, y, dt_ms)` waypoints.
    fn stroke_points(&self, pts: &[(i32, i32, u64)]) -> Result<()> {
        if pts.len() < 2 {
            return Ok(());
        }
        let (x1, y1, _) = pts[0];
        let (x2, y2, _) = pts[pts.len() - 1];
        self.drag(x1, y1, x2, y2)
    }
    fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()>;
    fn type_text(&self, text: &str) -> Result<()>;
    fn press_key(&self, key: &str) -> Result<()>;
    fn key_combo(&self, mods: &[&str], key: &str) -> Result<()>;
    fn display_size(&self) -> Result<(u32, u32)>;
    /// Optional OS accessibility tree dump `(format, payload)` for hybrid grounding.
    /// Android returns `("android-xml", xml)`, Windows returns `("windows-uia-json", json)`.
    /// Intentionally returns `Ok(None)` on Linux (never invokes AT-SPI).
    fn dump_accessibility_raw(&self) -> Result<Option<(String, String)>> {
        Ok(None)
    }
}

/// Select the default backend for the current target OS.
pub fn default_backend() -> Box<dyn PlatformBackend> {
    #[cfg(target_os = "linux")]
    {
        Box::new(LinuxBackend::new())
    }
    #[cfg(target_os = "windows")]
    {
        Box::new(WindowsBackend::new())
    }
    #[cfg(target_os = "android")]
    {
        Box::new(AndroidBackend::new())
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "android")))]
    {
        Box::new(UnsupportedBackend)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "android")))]
struct UnsupportedBackend;

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "android")))]
impl PlatformBackend for UnsupportedBackend {
    fn name(&self) -> &'static str {
        "unsupported"
    }
    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn active_workspace(&self) -> Result<Option<String>> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn focus_window(&self, _id: &str) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn close_window(&self, _id: &str) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn move_window_to_workspace(&self, _id: &str, _ws: &str) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn switch_workspace(&self, _target: &str) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn capture_frame(&self, _target: CaptureTarget) -> Result<CapturedFrame> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn click(&self, _x: i32, _y: i32, _button: MouseButton, _clicks: u8) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn drag(&self, _x1: i32, _y1: i32, _x2: i32, _y2: i32) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn scroll(&self, _x: i32, _y: i32, _dx: i32, _dy: i32) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn type_text(&self, _text: &str) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn press_key(&self, _key: &str) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn key_combo(&self, _mods: &[&str], _key: &str) -> Result<()> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
    fn display_size(&self) -> Result<(u32, u32)> {
        Err(VayuError::Unsupported("no backend for this OS".into()))
    }
}

/// Recorded state and deterministic stub backend for unit/integration tests.
#[derive(Debug)]
pub struct MockBackend {
    pub windows: Mutex<Vec<WindowInfo>>,
    pub workspace: Mutex<Option<String>>,
    pub calls: Mutex<Vec<String>>,
    pub size: (u32, u32),
}

impl Default for MockBackend {
    fn default() -> Self {
        Self {
            windows: Mutex::new(Vec::new()),
            workspace: Mutex::new(Some("1".into())),
            calls: Mutex::new(Vec::new()),
            size: (1920, 1080),
        }
    }
}

impl MockBackend {
    pub fn with_windows(windows: Vec<WindowInfo>) -> Self {
        Self {
            windows: Mutex::new(windows),
            ..Self::default()
        }
    }

    pub fn take_calls(&self) -> Vec<String> {
        let mut guard = self.calls.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *guard)
    }

    fn record(&self, entry: String) {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(entry);
    }
}

impl PlatformBackend for MockBackend {
    fn name(&self) -> &'static str {
        "mock"
    }

    fn list_windows(&self) -> Result<Vec<WindowInfo>> {
        self.record("list_windows".into());
        Ok(self
            .windows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn active_workspace(&self) -> Result<Option<String>> {
        self.record("active_workspace".into());
        Ok(self
            .workspace
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone())
    }

    fn focus_window(&self, id: &str) -> Result<()> {
        self.record(format!("focus_window:{id}"));
        let mut wins = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        if !wins.iter().any(|w| w.id == id) {
            return Err(VayuError::NotFound(format!("window {id}")));
        }
        for w in wins.iter_mut() {
            w.focused = w.id == id;
        }
        Ok(())
    }

    fn close_window(&self, id: &str) -> Result<()> {
        self.record(format!("close_window:{id}"));
        let mut wins = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        let before = wins.len();
        wins.retain(|w| w.id != id);
        if wins.len() == before {
            return Err(VayuError::NotFound(format!("window {id}")));
        }
        Ok(())
    }

    fn move_window_to_workspace(&self, id: &str, ws: &str) -> Result<()> {
        self.record(format!("move_window:{id}->{ws}"));
        let mut wins = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        let win = wins
            .iter_mut()
            .find(|w| w.id == id)
            .ok_or_else(|| VayuError::NotFound(format!("window {id}")))?;
        win.workspace = ws.to_string();
        Ok(())
    }

    fn switch_workspace(&self, target: &str) -> Result<()> {
        self.record(format!("switch_workspace:{target}"));
        *self.workspace.lock().unwrap_or_else(|e| e.into_inner()) = Some(target.to_string());
        Ok(())
    }

    fn capture_frame(&self, _target: CaptureTarget) -> Result<CapturedFrame> {
        self.record("capture_frame".into());
        Ok(CapturedFrame::rgba_identity(
            2,
            2,
            vec![0, 0, 0, 255, 255, 255, 255, 255, 0, 255, 0, 255, 0, 0, 255, 255],
        ))
    }

    fn click(&self, x: i32, y: i32, button: MouseButton, clicks: u8) -> Result<()> {
        self.record(format!("click:{x},{y},{button:?},{clicks}"));
        Ok(())
    }

    fn drag(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> Result<()> {
        self.record(format!("drag:{x1},{y1}->{x2},{y2}"));
        Ok(())
    }

    fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
        self.record(format!("scroll:{x},{y},{dx},{dy}"));
        Ok(())
    }

    fn type_text(&self, text: &str) -> Result<()> {
        self.record(format!("type_text:{text}"));
        Ok(())
    }

    fn press_key(&self, key: &str) -> Result<()> {
        self.record(format!("press_key:{key}"));
        Ok(())
    }

    fn key_combo(&self, mods: &[&str], key: &str) -> Result<()> {
        self.record(format!("key_combo:{}+{}", mods.join("+"), key));
        Ok(())
    }

    fn display_size(&self) -> Result<(u32, u32)> {
        self.record("display_size".into());
        Ok(self.size)
    }
}
