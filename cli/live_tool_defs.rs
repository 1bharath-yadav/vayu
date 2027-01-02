//! Gemini Live tool declarations sent in `BidiGenerateContentSetup`.

use serde_json::{Value, json};

/// Filter Gemini Live tool declarations to match the running platform so the model
/// never attempts unsupported RPCs (e.g. `focus_window`/`switch_workspace` on Android,
/// `switch_workspace` on Windows).
pub fn live_tools_for_platform(platform: &str) -> Vec<(String, String, Value)> {
    let plat = crate::live_context_store::normalize_platform(platform);
    let mut tools = vec![
        (
            "point_at".into(),
            "Highlight a normalized [0..1000] screen coordinate with a pulsing pointer.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "x": { "type": "NUMBER" },
                    "y": { "type": "NUMBER" },
                    "label": { "type": "STRING" },
                    "ttl_ms": { "type": "INTEGER" }
                },
                "required": ["x", "y"]
            }),
        ),
        (
            "draw_annotation".into(),
            "Draw box, circle, arrow, underline, text, or badge in normalized [0..1000] coords.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "kind": { "type": "STRING" },
                    "x": { "type": "NUMBER" },
                    "y": { "type": "NUMBER" },
                    "w": { "type": "NUMBER" },
                    "h": { "type": "NUMBER" },
                    "label": { "type": "STRING" },
                    "color": { "type": "STRING" },
                    "id": { "type": "STRING" },
                    "ttl_ms": { "type": "INTEGER" }
                },
                "required": ["kind", "x", "y"]
            }),
        ),
        (
            "clear_overlay".into(),
            "Clear one annotation by id, or all annotations when id is omitted.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "id": { "type": "STRING" } }
            }),
        ),
        (
            "inspect_screen".into(),
            "Capture and send a fresh full-display screenshot immediately.".into(),
            json!({ "type": "OBJECT", "properties": {} }),
        ),
        (
            "inspect_camera".into(),
            "Capture and send a fresh camera/webcam frame (Linux V4L2/libcamera, Windows dshow, Android front/back). Pass optional device ('front'/'back'/'/dev/videoN') or enable:true/false.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "device": { "type": "STRING" },
                    "enable": { "type": "BOOLEAN" }
                }
            }),
        ),
        (
            "zoom_region".into(),
            "Crop a native-resolution patch of a y-first [ymin, xmin, ymax, xmax] [0..1000] region with full-screen [0..1000] coordinate rulers burned onto the borders. Read click coordinates directly from the labels.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "ymin": { "type": "NUMBER" },
                    "xmin": { "type": "NUMBER" },
                    "ymax": { "type": "NUMBER" },
                    "xmax": { "type": "NUMBER" }
                },
                "required": ["ymin", "xmin", "ymax", "xmax"]
            }),
        ),
        (
            "delegate_task".into(),
            "Offload a multi-step coding/build/file task asynchronously to an agent CLI.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "prompt": { "type": "STRING" },
                    "agent": { "type": "STRING" }
                },
                "required": ["prompt"]
            }),
        ),
        (
            "click".into(),
            "Click a target using y-first [0..1000] full-screen coordinates (prefer ymin/xmin/ymax/xmax box center for small icons, or y/x). Verifies screen freshness before clicking; if stale_frame:true is returned, inspect the attached fresh frame and retry.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "y": { "type": "NUMBER" },
                    "x": { "type": "NUMBER" },
                    "ymin": { "type": "NUMBER" },
                    "xmin": { "type": "NUMBER" },
                    "ymax": { "type": "NUMBER" },
                    "xmax": { "type": "NUMBER" },
                    "button": { "type": "STRING" }
                }
            }),
        ),
        (
            "drag".into(),
            "Drag or swipe from (y1, x1) to (y2, x2) in [0..1000] full-screen coordinates (for app drawers, sliders, rearranging icons, notification shade, or canvas drags; safety-gated).".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "y1": { "type": "NUMBER" },
                    "x1": { "type": "NUMBER" },
                    "y2": { "type": "NUMBER" },
                    "x2": { "type": "NUMBER" }
                },
                "required": ["y1", "x1", "y2", "x2"]
            }),
        ),
        (
            "draw_canvas".into(),
            "Draw vector shapes (rect, circle, ellipse, arc, poly, line, arrow, polyline, pen, bezier), handwritten text (kind='handwrite'), or LaTeX math (kind='math') on the active canvas using real pointer/touch strokes in [0..1000] full-screen coordinates (safety-gated). Use this instead of draw_annotation when asked to actually draw on an app canvas.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "kind": { "type": "STRING" },
                    "x": { "type": "NUMBER" },
                    "y": { "type": "NUMBER" },
                    "w": { "type": "NUMBER" },
                    "h": { "type": "NUMBER" },
                    "x2": { "type": "NUMBER" },
                    "y2": { "type": "NUMBER" },
                    "sides": { "type": "INTEGER" },
                    "text": { "type": "STRING" },
                    "style": { "type": "STRING" },
                    "align": { "type": "STRING" },
                    "speed": { "type": "STRING" }
                },
                "required": ["kind"]
            }),
        ),
        (
            "type_text".into(),
            "Insert any UTF-8 text (including Telugu, Hindi, emoji, and mixed-script text) into the focused field. Automatically uses authorized OS clipboard paste when non-ASCII so every script inserts cleanly. Never refuse non-ASCII text; pass the exact UTF-8 string here.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "text": { "type": "STRING" } },
                "required": ["text"]
            }),
        ),
        // Populated below only on platforms with a clipboard CLI backend (Linux/Android).
        (
            "press_key".into(),
            "Press a single key or shortcut chord (e.g. home, back, recents, Enter, ctrl+l; safety-gated).".into(),
            json!({
                "type": "OBJECT",
                "properties": { "key": { "type": "STRING" } },
                "required": ["key"]
            }),
        ),
        (
            "scroll".into(),
            "Scroll at y-first [0..1000] full-screen coordinates (safety-gated).".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "y": { "type": "NUMBER" },
                    "x": { "type": "NUMBER" },
                    "dx": { "type": "INTEGER" },
                    "dy": { "type": "INTEGER" }
                },
                "required": ["dy"]
            }),
        ),
        (
            "open_app".into(),
            "Launch an app by name/package, focus a running desktop window, or open a safe URL/URI (http/https/mailto/ms-settings/whatsapp/tel).".into(),
            json!({
                "type": "OBJECT",
                "properties": { "target": { "type": "STRING" } },
                "required": ["target"]
            }),
        ),
    ];
    if plat != "windows" {
        tools.push((
            "clipboard_set".into(),
            "Copy any UTF-8 text (including Telugu/Unicode) into the OS clipboard and keep it there for manual or subsequent Ctrl+V paste. Use this whenever the user asks to copy text.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "text": { "type": "STRING" } },
                "required": ["text"]
            }),
        ));
    }
    if plat == "android" || plat == "windows" {
        tools.push((
            "click_text".into(),
            "Click a visible button, tab, menu, toggle, or label via the native accessibility tree (AX). If ambiguous:true is returned with candidates, re-call with near_y/near_x in [0..1000].".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "label": { "type": "STRING" },
                    "near_y": { "type": "NUMBER" },
                    "near_x": { "type": "NUMBER" },
                    "button": { "type": "STRING" }
                },
                "required": ["label"]
            }),
        ));
    }
    if plat != "android" {
        tools.push((
            "focus_window".into(),
            "List open windows when target is omitted/'list', or fuzzy-focus a matching window and return updated window list.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "target": { "type": "STRING" } }
            }),
        ));
    }
    if plat == "linux" {
        tools.push((
            "switch_workspace".into(),
            "Switch to a workspace/desktop by number or name and return updated open windows.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "target": { "type": "STRING" } },
                "required": ["target"]
            }),
        ));
    }
    tools.push((
        "run_command".into(),
        "Run a bash/PowerShell/Termux command. Simple read-only argv commands execute immediately (secret-scrubbed, 2000-char cap, 15s timeout); mutating or chained commands ask user confirmation.".into(),
        json!({
            "type": "OBJECT",
            "properties": {
                "cmd": { "type": "STRING" },
                "cwd": { "type": "STRING" },
                "timeout_sec": { "type": "INTEGER" }
            },
            "required": ["cmd"]
        }),
    ));
    tools
}

fn classify_platform(raw: &str) -> &'static str {
    let low = raw.trim().to_ascii_lowercase();
    if low.starts_with("android") || low.contains("android") {
        "android"
    } else if low.starts_with("windows") || low.starts_with("win") {
        "windows"
    } else if low.starts_with("linux")
        || low.contains("hyprland")
        || low.contains("wayland")
        || low.contains("x11")
    {
        "linux"
    } else {
        "unknown"
    }
}

/// Compact platform-filtered tool declarations for local Ollama VLMs (reduces prompt prefill tokens
/// while keeping the same parameter names and strict OS gating as `live_tools_for_platform`).
pub fn live_tools_compact_for_platform(platform: &str) -> Vec<(String, String, Value)> {
    let plat = classify_platform(platform);
    let mut tools = vec![
        (
            "point_at".into(),
            "Point at [0..1000] screen coords.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "x": { "type": "NUMBER" },
                    "y": { "type": "NUMBER" },
                    "label": { "type": "STRING" }
                },
                "required": ["x", "y"]
            }),
        ),
        (
            "click".into(),
            "Click [0..1000] screen coords.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "x": { "type": "NUMBER" },
                    "y": { "type": "NUMBER" },
                    "button": { "type": "STRING" }
                },
                "required": ["x", "y"]
            }),
        ),
        (
            "inspect_screen".into(),
            "Capture a fresh screenshot.".into(),
            json!({ "type": "OBJECT", "properties": {} }),
        ),
        (
            "clear_overlay".into(),
            "Clear screen annotations.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "id": { "type": "STRING" } }
            }),
        ),
        (
            "type_text".into(),
            "Insert any UTF-8 text (including Telugu/Unicode via OS clipboard paste) into focused input.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "text": { "type": "STRING" } },
                "required": ["text"]
            }),
        ),
        (
            "press_key".into(),
            "Press a key or chord, e.g. Return, ctrl+l, super+w.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "key": { "type": "STRING" } },
                "required": ["key"]
            }),
        ),
        (
            "open_app".into(),
            "Open an app or URL.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "target": { "type": "STRING" } },
                "required": ["target"]
            }),
        ),
        (
            "delegate_task".into(),
            "Run a multi-step coding task asynchronously.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "prompt": { "type": "STRING" } },
                "required": ["prompt"]
            }),
        ),
    ];
    if plat == "android" || plat == "windows" {
        tools.push((
            "click_text".into(),
            "Click visible text label via native AX.".into(),
            json!({
                "type": "OBJECT",
                "properties": {
                    "label": { "type": "STRING" },
                    "button": { "type": "STRING" }
                },
                "required": ["label"]
            }),
        ));
    }
    if plat == "linux" || plat == "windows" {
        tools.push((
            "focus_window".into(),
            "List or focus a desktop window.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "target": { "type": "STRING" } }
            }),
        ));
    }
    if plat == "linux" {
        tools.push((
            "switch_workspace".into(),
            "Switch to a workspace.".into(),
            json!({
                "type": "OBJECT",
                "properties": { "target": { "type": "STRING" } },
                "required": ["target"]
            }),
        ));
    }
    tools
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(plat: &str) -> Vec<String> {
        live_tools_for_platform(plat).into_iter().map(|(n, _, _)| n).collect()
    }

    fn compact_names(plat: &str) -> Vec<String> {
        live_tools_compact_for_platform(plat).into_iter().map(|(n, _, _)| n).collect()
    }

    #[test]
    fn filters_window_and_workspace_tools_by_platform() {
        let android = names("android");
        assert!(!android.iter().any(|n| n == "focus_window"));
        assert!(!android.iter().any(|n| n == "switch_workspace"));
        assert!(android.iter().any(|n| n == "open_app" || n == "drag"));

        let win = names("windows");
        assert!(win.iter().any(|n| n == "focus_window"));
        assert!(!win.iter().any(|n| n == "switch_workspace"));

        let lin = names("linux-hyprland");
        assert!(lin.iter().any(|n| n == "focus_window"));
        assert!(lin.iter().any(|n| n == "switch_workspace"));
    }

    #[test]
    fn compact_tools_strictly_gate_by_platform() {
        let lin = compact_names("linux-hyprland");
        assert_eq!(lin.len(), 10);
        assert!(lin.iter().any(|n| n == "focus_window"));
        assert!(lin.iter().any(|n| n == "switch_workspace"));
        assert!(lin.iter().any(|n| n == "press_key"));
        assert!(!lin.iter().any(|n| n == "click_text"));

        let win = compact_names("windows");
        assert_eq!(win.len(), 10);
        assert!(win.iter().any(|n| n == "focus_window"));
        assert!(win.iter().any(|n| n == "click_text"));
        assert!(!win.iter().any(|n| n == "switch_workspace"));

        let android = compact_names("android");
        assert_eq!(android.len(), 9);
        assert!(android.iter().any(|n| n == "click_text"));
        assert!(!android.iter().any(|n| n == "focus_window"));
        assert!(!android.iter().any(|n| n == "switch_workspace"));

        let unknown = compact_names("macos");
        assert_eq!(unknown.len(), 8);
        assert!(!unknown.iter().any(|n| n == "click_text"));
        assert!(!unknown.iter().any(|n| n == "focus_window"));
        assert!(!unknown.iter().any(|n| n == "switch_workspace"));
    }
}
