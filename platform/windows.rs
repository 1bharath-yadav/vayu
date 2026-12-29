//! Windows backend using `windows-sys` (compile-only stub on non-Windows targets).

use crate::PlatformBackend;
use vayu_core::{CaptureTarget, CapturedFrame, MouseButton, Result, VayuError, WindowInfo};

#[cfg(any(test, target_os = "windows"))]
fn bounded_wheel_data(delta: i32) -> u32 {
    delta.saturating_mul(120) as u32
}

#[cfg(test)]
mod tests {
    use super::bounded_wheel_data;

    #[test]
    fn wheel_conversion_does_not_overflow() {
        assert_eq!(bounded_wheel_data(1), 120);
        assert_eq!(bounded_wheel_data(-1), (-120i32) as u32);
        assert_eq!(bounded_wheel_data(i32::MAX), i32::MAX as u32);
        assert_eq!(bounded_wheel_data(i32::MIN), i32::MIN as u32);
    }
}

#[derive(Debug, Default)]
pub struct WindowsBackend;

impl WindowsBackend {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(not(target_os = "windows"))]
impl PlatformBackend for WindowsBackend {
    fn name(&self) -> &'static str { "windows-stub" }
    fn capture_method(&self) -> &'static str { "none" }
    fn list_windows(&self) -> Result<Vec<WindowInfo>> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn active_workspace(&self) -> Result<Option<String>> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn focus_window(&self, _id: &str) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn close_window(&self, _id: &str) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn move_window_to_workspace(&self, _id: &str, _ws: &str) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn switch_workspace(&self, _target: &str) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn capture_frame(&self, _target: CaptureTarget) -> Result<CapturedFrame> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn click(&self, _x: i32, _y: i32, _button: MouseButton, _clicks: u8) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn drag(&self, _x1: i32, _y1: i32, _x2: i32, _y2: i32) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn scroll(&self, _x: i32, _y: i32, _dx: i32, _dy: i32) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn type_text(&self, _text: &str) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn press_key(&self, _key: &str) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn key_combo(&self, _mods: &[&str], _key: &str) -> Result<()> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
    fn display_size(&self) -> Result<(u32, u32)> { Err(VayuError::Unsupported("windows backend unavailable".into())) }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use std::sync::Once;
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
        DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, HBITMAP, HDC,
        HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ReleaseDC, SRCCOPY,
        SelectObject,
    };
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
    };

    static DPI_INIT: Once = Once::new();

    fn ensure_per_monitor_dpi() {
        DPI_INIT.call_once(|| unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        });
    }

    fn monitor_bounds_for(hwnd: HWND) -> Option<((i32, i32), (u32, u32), f32)> {
        ensure_per_monitor_dpi();
        let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
        if hmon.is_null() {
            return None;
        }
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(hmon, &mut info) } == 0 {
            return None;
        }
        let w = (info.rcMonitor.right - info.rcMonitor.left).max(0) as u32;
        let h = (info.rcMonitor.bottom - info.rcMonitor.top).max(0) as u32;
        if w == 0 || h == 0 {
            return None;
        }
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        let scale = if dpi > 0 { (dpi as f32 / 96.0).max(0.1) } else { 1.0 };
        Some(((info.rcMonitor.left, info.rcMonitor.top), (w, h), scale))
    }

    fn active_monitor_bounds() -> Option<((i32, i32), (u32, u32), f32)> {
        monitor_bounds_for(unsafe { GetForegroundWindow() })
    }
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE,
        MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
        MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
        MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VK_BACK, VK_CONTROL,
        VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_LWIN, VK_MENU, VK_NEXT,
        VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetForegroundWindow, GetSystemMetrics, GetWindowRect,
        GetWindowTextW, IsWindowVisible, PostMessageW, SM_CXSCREEN, SM_CXVIRTUALSCREEN,
        SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SetForegroundWindow,
        WHEEL_DELTA, WM_CLOSE,
    };

    const MOVE_ABS: MOUSE_EVENT_FLAGS = MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK;

    struct EnumState { focused: usize, windows: Vec<WindowInfo> }
    struct ScreenDc(HDC);
    struct MemDc(HDC);
    struct BitmapGuard(HBITMAP);
    impl Drop for ScreenDc { fn drop(&mut self) { if !self.0.is_null() { unsafe { ReleaseDC(null_mut(), self.0) }; } } }
    impl Drop for MemDc { fn drop(&mut self) { if !self.0.is_null() { unsafe { DeleteDC(self.0) }; } } }
    impl Drop for BitmapGuard { fn drop(&mut self) { if !self.0.is_null() { unsafe { DeleteObject(self.0 as HGDIOBJ) }; } } }

    fn parse_hwnd(id: &str) -> Result<HWND> {
        let t = id.trim();
        let val = match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
            Some(hex) => usize::from_str_radix(hex, 16),
            None => t.parse::<usize>(),
        }.map_err(|_| VayuError::InvalidArgs(format!("invalid HWND `{id}`")))?;
        if val == 0 { return Err(VayuError::InvalidArgs("null HWND".into())); }
        Ok(val as HWND)
    }

    fn wide_to_string(buf: &[u16], len: i32) -> String {
        if len <= 0 { String::new() } else { String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]) }
    }

    unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
        unsafe {
            if IsWindowVisible(hwnd) == 0 { return 1; }
            let mut title_buf = [0u16; 512];
            let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), 512);
            let title = wide_to_string(&title_buf, title_len);
            if title.is_empty() { return 1; }
            let mut class_buf = [0u16; 256];
            let class_len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), 256);
            let app = wide_to_string(&class_buf, class_len);
            let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if GetWindowRect(hwnd, &mut rect) == 0 { return 1; }
            let state = &mut *(lparam as *mut EnumState);
            let addr = hwnd as usize;
            state.windows.push(WindowInfo {
                id: format!("0x{addr:x}"), app, title, workspace: "0".into(),
                focused: addr == state.focused, x: rect.left, y: rect.top,
                w: (rect.right - rect.left).max(0) as u32,
                h: (rect.bottom - rect.top).max(0) as u32,
                scale: 1.0,
            });
            1
        }
    }

    fn send_inputs(inputs: &[INPUT]) -> Result<()> {
        if inputs.is_empty() { return Ok(()); }
        let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
        if sent != inputs.len() as u32 {
            return Err(VayuError::Runtime(format!("SendInput sent {sent}/{} events", inputs.len())));
        }
        Ok(())
    }

    fn mouse_ev(dx: i32, dy: i32, data: u32, flags: MOUSE_EVENT_FLAGS) -> INPUT {
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: data, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
    }

    fn key_ev(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } } }
    }

    fn norm_xy(x: i32, y: i32) -> Result<(i32, i32)> {
        ensure_per_monitor_dpi();
        let (vx, vy, vw, vh) = unsafe {
            (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN),
             GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN))
        };
        if vw <= 1 || vh <= 1 { return Err(VayuError::Runtime("invalid virtual screen metrics".into())); }
        let nx = (((x - vx) as f64) * 65535.0 / ((vw - 1) as f64)).round().clamp(0.0, 65535.0) as i32;
        let ny = (((y - vy) as f64) * 65535.0 / ((vh - 1) as f64)).round().clamp(0.0, 65535.0) as i32;
        Ok((nx, ny))
    }

    fn vk_from_name(name: &str) -> Result<u16> {
        let low = name.trim().to_ascii_lowercase();
        let err = || VayuError::InvalidArgs(format!("unsupported key `{name}`"));
        Ok(match low.as_str() {
            "enter" | "return" => VK_RETURN, "tab" => VK_TAB, "space" => VK_SPACE,
            "backspace" => VK_BACK, "esc" | "escape" => VK_ESCAPE, "delete" | "del" => VK_DELETE,
            "home" => VK_HOME, "end" => VK_END, "pageup" | "pgup" => VK_PRIOR,
            "pagedown" | "pgdn" => VK_NEXT, "left" => VK_LEFT, "up" => VK_UP,
            "right" => VK_RIGHT, "down" => VK_DOWN, "ctrl" | "control" => VK_CONTROL,
            "shift" => VK_SHIFT, "alt" | "menu" => VK_MENU,
            "super" | "meta" | "win" | "lwin" => VK_LWIN,
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0].to_ascii_uppercase() as u16,
            s if s.starts_with('f') => match s[1..].parse::<u16>() {
                Ok(n @ 1..=12) => 0x6F + n,
                _ => return Err(err()),
            },
            _ => return Err(err()),
        })
    }

    fn capture_rect(x: i32, y: i32, w: u32, h: u32, scale_factor: f32) -> Result<CapturedFrame> {
        ensure_per_monitor_dpi();
        if w == 0 || h == 0 { return Err(VayuError::InvalidArgs("capture dimensions must be non-zero".into())); }
        let screen = ScreenDc(unsafe { GetDC(null_mut()) });
        if screen.0.is_null() { return Err(VayuError::Runtime("GetDC failed".into())); }
        let mem = MemDc(unsafe { CreateCompatibleDC(screen.0) });
        if mem.0.is_null() { return Err(VayuError::Runtime("CreateCompatibleDC failed".into())); }
        let bmp = BitmapGuard(unsafe { CreateCompatibleBitmap(screen.0, w as i32, h as i32) });
        if bmp.0.is_null() { return Err(VayuError::Runtime("CreateCompatibleBitmap failed".into())); }
        let prev = unsafe { SelectObject(mem.0, bmp.0 as HGDIOBJ) };
        let ok = unsafe { BitBlt(mem.0, 0, 0, w as i32, h as i32, screen.0, x, y, SRCCOPY) };
        if ok == 0 {
            unsafe { SelectObject(mem.0, prev) };
            return Err(VayuError::Runtime("BitBlt failed".into()));
        }
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32,
            biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB,
            ..Default::default()
        };
        let len = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4))
            .ok_or_else(|| VayuError::Runtime("capture buffer overflow".into()))?;
        let mut pixels = vec![0u8; len];
        let lines = unsafe { GetDIBits(mem.0, bmp.0, 0, h, pixels.as_mut_ptr() as *mut c_void, &mut bi, DIB_RGB_COLORS) };
        unsafe { SelectObject(mem.0, prev) };
        if lines == 0 { return Err(VayuError::Runtime("GetDIBits failed".into())); }
        for px in pixels.chunks_exact_mut(4) { px.swap(0, 2); px[3] = 255; }
        let s = scale_factor.max(0.1);
        // Under PER_MONITOR_AWARE_V2, GetMonitorInfoW, BitBlt, and SendInput(VIRTUALDESK)
        // all operate in physical virtual-desktop pixels, so keep logical_size 1:1 with (w, h)
        // to avoid double-dividing coordinates on 125%/150%/200% DPI displays.
        Ok(CapturedFrame {
            format: vayu_core::PixelFormat::Rgba8,
            pixels,
            physical_size: (w, h),
            logical_size: (w, h),
            origin: (x, y),
            scale_factor: s,
        })
    }

    impl PlatformBackend for WindowsBackend {
        fn name(&self) -> &'static str { "windows" }
        fn capture_method(&self) -> &'static str { "gdi" }

        fn list_windows(&self) -> Result<Vec<WindowInfo>> {
            let mut state = EnumState { focused: unsafe { GetForegroundWindow() } as usize, windows: Vec::new() };
            unsafe { EnumWindows(Some(enum_windows_proc), (&mut state as *mut EnumState) as LPARAM) };
            Ok(state.windows)
        }

        fn active_workspace(&self) -> Result<Option<String>> { Ok(Some("0".into())) }

        fn focus_window(&self, id: &str) -> Result<()> {
            if unsafe { SetForegroundWindow(parse_hwnd(id)?) } == 0 {
                return Err(VayuError::Runtime(format!("SetForegroundWindow failed for {id}")));
            }
            Ok(())
        }

        fn close_window(&self, id: &str) -> Result<()> {
            if unsafe { PostMessageW(parse_hwnd(id)?, WM_CLOSE, 0, 0) } == 0 {
                return Err(VayuError::Runtime(format!("PostMessageW(WM_CLOSE) failed for {id}")));
            }
            Ok(())
        }

        fn move_window_to_workspace(&self, _id: &str, _ws: &str) -> Result<()> {
            Err(VayuError::Unsupported("Windows virtual desktop move is not implemented".into()))
        }

        fn switch_workspace(&self, _target: &str) -> Result<()> {
            Err(VayuError::Unsupported("Windows virtual desktop switch is not implemented".into()))
        }

        fn capture_frame(&self, target: CaptureTarget) -> Result<CapturedFrame> {
            ensure_per_monitor_dpi();
            let scale = active_monitor_bounds().map_or(1.0, |(_, _, s)| s);
            match target {
                CaptureTarget::Screen => {
                    if let Some(((ox, oy), (w, h), s)) = active_monitor_bounds() {
                        capture_rect(ox, oy, w, h, s)
                    } else {
                        let (w, h) = self.display_size()?;
                        capture_rect(0, 0, w, h, 1.0)
                    }
                }
                CaptureTarget::Window(id) => {
                    let hwnd = parse_hwnd(&id)?;
                    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                    if unsafe { GetWindowRect(hwnd, &mut r) } == 0 {
                        return Err(VayuError::NotFound(format!("window {id}")));
                    }
                    let target_scale = monitor_bounds_for(hwnd).map_or(1.0, |(_, _, s)| s);
                    capture_rect(r.left, r.top, (r.right - r.left).max(0) as u32, (r.bottom - r.top).max(0) as u32, target_scale)
                }
                CaptureTarget::Region { x, y, w, h } => capture_rect(x, y, w, h, scale),
            }
        }

        fn click(&self, x: i32, y: i32, button: MouseButton, clicks: u8) -> Result<()> {
            let (nx, ny) = norm_xy(x, y)?;
            let (down, up) = match button {
                MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
                MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
                MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
            };
            let mut events = vec![mouse_ev(nx, ny, 0, MOVE_ABS)];
            for _ in 0..clicks.max(1) { events.extend([mouse_ev(0, 0, 0, down), mouse_ev(0, 0, 0, up)]); }
            send_inputs(&events)
        }

        fn drag(&self, x1: i32, y1: i32, x2: i32, y2: i32) -> Result<()> {
            let ((nx1, ny1), (nx2, ny2)) = (norm_xy(x1, y1)?, norm_xy(x2, y2)?);
            let res = send_inputs(&[
                mouse_ev(nx1, ny1, 0, MOVE_ABS), mouse_ev(0, 0, 0, MOUSEEVENTF_LEFTDOWN),
                mouse_ev(nx2, ny2, 0, MOVE_ABS), mouse_ev(0, 0, 0, MOUSEEVENTF_LEFTUP),
            ]);
            if res.is_err() {
                let _ = send_inputs(&[mouse_ev(0, 0, 0, MOUSEEVENTF_LEFTUP)]);
            }
            res
        }

        fn scroll(&self, x: i32, y: i32, dx: i32, dy: i32) -> Result<()> {
            let (nx, ny) = norm_xy(x, y)?;
            let mut events = vec![mouse_ev(nx, ny, 0, MOVE_ABS)];
            if dy != 0 { events.push(mouse_ev(0, 0, bounded_wheel_data(dy), MOUSEEVENTF_WHEEL)); }
            if dx != 0 { events.push(mouse_ev(0, 0, bounded_wheel_data(dx), MOUSEEVENTF_HWHEEL)); }
            send_inputs(&events)
        }

        fn type_text(&self, text: &str) -> Result<()> {
            let mut events = Vec::with_capacity(text.len() * 2);
            for u in text.encode_utf16() {
                events.extend([key_ev(0, u, KEYEVENTF_UNICODE), key_ev(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]);
            }
            send_inputs(&events)
        }

        fn press_key(&self, key: &str) -> Result<()> {
            let vk = vk_from_name(key)?;
            send_inputs(&[key_ev(vk, 0, 0), key_ev(vk, 0, KEYEVENTF_KEYUP)])
        }

        fn key_combo(&self, mods: &[&str], key: &str) -> Result<()> {
            let vks: Vec<u16> = mods.iter().map(|m| vk_from_name(m)).collect::<Result<_>>()?;
            let main_vk = vk_from_name(key)?;
            let mut events = Vec::with_capacity((vks.len() + 1) * 2);
            for &vk in &vks { events.push(key_ev(vk, 0, 0)); }
            events.extend([key_ev(main_vk, 0, 0), key_ev(main_vk, 0, KEYEVENTF_KEYUP)]);
            for &vk in vks.iter().rev() { events.push(key_ev(vk, 0, KEYEVENTF_KEYUP)); }
            send_inputs(&events)
        }

        fn display_size(&self) -> Result<(u32, u32)> {
            if let Some((_, (w, h), _)) = active_monitor_bounds() {
                return Ok((w, h));
            }
            let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
            if w <= 0 || h <= 0 { return Err(VayuError::Runtime("GetSystemMetrics returned invalid dimensions".into())); }
            Ok((w as u32, h as u32))
        }

        fn dump_accessibility_raw(&self) -> Result<Option<(String, String)>> {
            let ps = r#"
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
$hwnd = (Add-Type -MemberDefinition '[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();' -Name Win32Fg -Namespace Vayu -PassThru)::GetForegroundWindow()
if ($hwnd -ne [IntPtr]::Zero) {
  $root = [System.Windows.Automation.AutomationElement]::FromHandle($hwnd)
} else {
  $root = [System.Windows.Automation.AutomationElement]::RootElement
}
$cache = New-Object System.Windows.Automation.CacheRequest
$cache.Add([System.Windows.Automation.AutomationElement]::NameProperty)
$cache.Add([System.Windows.Automation.AutomationElement]::ControlTypeProperty)
$cache.Add([System.Windows.Automation.AutomationElement]::BoundingRectangleProperty)
$cache.Add([System.Windows.Automation.AutomationElement]::IsOffscreenProperty)
$cache.Add([System.Windows.Automation.AutomationElement]::IsKeyboardFocusableProperty)
$cache.Push() | Out-Null
try {
  $cond = [System.Windows.Automation.Condition]::TrueCondition
  $els = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, $cond)
  $out = foreach ($e in $els) {
    $c = $e.Cached
    if ($c.IsOffscreen) { continue }
    $r = $c.BoundingRectangle
    if ($r.Width -le 0 -or $r.Height -le 0) { continue }
    [PSCustomObject]@{
      name = $c.Name
      x = [int]$r.X; y = [int]$r.Y; w = [int]$r.Width; h = [int]$r.Height
      interactive = [bool]$c.IsKeyboardFocusable
    }
  }
  $out | ConvertTo-Json -Compress
} finally {
  $cache.Pop()
}
"#;
            let out = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", ps])
                .output();
            match out {
                Ok(o) if o.status.success() => {
                    let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                    if text.starts_with('[') || text.starts_with('{') {
                        let json = if text.starts_with('{') { format!("[{text}]") } else { text };
                        Ok(Some(("windows-uia-json".into(), json)))
                    } else {
                        Ok(None)
                    }
                }
                _ => Ok(None),
            }
        }
    }
}
