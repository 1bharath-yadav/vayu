//! Unified 24×24 monochrome SVG icon set for Vayu desktop (`anomalyco/rune`),
//! aligned 1:1 with Android `mobile/src/dev/vayu/bubble/NavIcons.kt`.

use rune::Icon;

macro_rules! vayu_icon {
    ($name:ident, $id:expr, $body:expr) => {
        pub const $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: $body,
        };
    };
}

// Navigation & core chrome
vayu_icon!(IC_MENU, "vayu-menu", r#"<path d="M4 7h16M4 12h16M4 17h12" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#);
vayu_icon!(IC_SEARCH, "vayu-search", r#"<circle cx="11" cy="11" r="6.5" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M16 16l4 4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
vayu_icon!(IC_NEW, "vayu-new", r#"<path d="M12 5H6a2 2 0 0 0-2 2v11a2 2 0 0 0 2 2h11a2 2 0 0 0 2-2v-6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><path d="M18.5 3.5a2.1 2.1 0 0 1 3 3L12 16l-4 1 1-4z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#);
vayu_icon!(IC_CHAT, "vayu-chat", r#"<path d="M21 14a3 3 0 0 1-3 3H8l-5 4V6a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#);
vayu_icon!(IC_FOLDER, "vayu-folder", r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#);
vayu_icon!(IC_FOLDER_OPEN, "vayu-folder-open", r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v2H5L3 18V7z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><path d="M5 11h16l-1.8 7.5A2 2 0 0 1 17.3 20H5a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#);
// Fixed to plug outline matching Android NavIcons.kt "plugins"
vayu_icon!(IC_PLUGINS, "vayu-plugins", r#"<rect x="6.5" y="8.2" width="11" height="7" rx="3" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M9.5 4.2v4M14.5 4.2v4M12 15.2v4.6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
vayu_icon!(IC_ARTIFACTS, "vayu-artifacts", r#"<rect x="3" y="3" width="8" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="13" y="3" width="8" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="3" y="13" width="8" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="13" y="13" width="8" height="8" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/>"#);
vayu_icon!(IC_SETTINGS, "vayu-settings", r#"<circle cx="12" cy="12" r="3" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01A1.65 1.65 0 0 0 10 3.09V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linejoin="round"/>"#);
vayu_icon!(IC_PANEL, "vayu-panel", r#"<rect x="3" y="4" width="18" height="16" rx="3" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M9 4v16" stroke="currentColor" stroke-width="1.8"/>"#);
vayu_icon!(IC_BACK, "vayu-back", r#"<path d="M15 6l-6 6 6 6" fill="none" stroke="currentColor" stroke-width="2.0" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_CHEVRON, "vayu-chevron", r#"<path d="M9 6l6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_CHEVRON_DOWN, "vayu-chevron-down", r#"<path d="M6 9l6 6 6-6" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_CLOSE, "vayu-close", r#"<path d="M6 6l12 12M18 6L6 18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#);
vayu_icon!(IC_CHECK, "vayu-check", r#"<path d="M5 12l5 5 9-10" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_PLUS, "vayu-plus", r#"<path d="M12 5v14M5 12h14" fill="none" stroke="currentColor" stroke-width="2.0" stroke-linecap="round"/>"#);

// Composer & voice
vayu_icon!(IC_MIC, "vayu-mic", r#"<rect x="9" y="3" width="6" height="11" rx="3" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M5 11a7 7 0 0 0 14 0M12 18v3" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
vayu_icon!(IC_WAVEFORM, "vayu-waveform", r#"<path d="M5 10v4M9 6v12M13 4v16M17 7v10M21 10v4" fill="none" stroke="currentColor" stroke-width="2.0" stroke-linecap="round"/>"#);
vayu_icon!(IC_STOP, "vayu-stop", r#"<rect x="7" y="7" width="10" height="10" rx="2" fill="currentColor"/>"#);
vayu_icon!(IC_SEND, "vayu-send", r#"<path d="M12 19V5M6 11l6-6 6 6" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_PIN, "vayu-pin", r#"<path d="M12 17v5M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16h14v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round"/>"#);

// Settings categories (matches Android NavIcons.kt)
vayu_icon!(IC_VOICE, "vayu-voice", r#"<path d="M4 10v4M8 7v10M12 4v16M16 7v10M20 10v4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
vayu_icon!(IC_LIVE, "vayu-live", r#"<circle cx="12" cy="12" r="2.2" fill="currentColor"/><path d="M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.5 5.5a9.2 9.2 0 0 0 0 13M18.5 5.5a9.2 9.2 0 0 1 0 13" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round"/>"#);
vayu_icon!(IC_AGENTS, "vayu-agents", r#"<rect x="6" y="7" width="12" height="10" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M12 3v4M9 11h.01M15 11h.01M9.5 14h5M3 11v2M21 11v2" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
vayu_icon!(IC_SWARM, "vayu-swarm", r#"<circle cx="12" cy="12" r="2.4" fill="currentColor"/><circle cx="12" cy="12" r="7.5" fill="none" stroke="currentColor" stroke-width="1.7"/><circle cx="18.5" cy="8.2" r="1.7" fill="currentColor"/><circle cx="5.5" cy="15.8" r="1.6" fill="currentColor"/>"#);
vayu_icon!(IC_DEVICE, "vayu-device", r#"<rect x="3" y="4" width="18" height="13" rx="2.2" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M8 21h8M12 17v4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
vayu_icon!(IC_SETUP, "vayu-setup", r#"<path d="M12 3l9 4.5L12 12 3 7.5 12 3z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><path d="M3 12l9 4.5 9-4.5M3 16.5L12 21l9-4.5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_THEME, "vayu-theme", r#"<path d="M12 3a9 9 0 1 0 9 9c0-1.2-1-2-2.2-2h-1.8a1.5 1.5 0 0 1-1.5-1.5V6.2C15.5 4.4 13.9 3 12 3z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><circle cx="8" cy="11" r="1" fill="currentColor"/><circle cx="10.5" cy="7.5" r="1" fill="currentColor"/><circle cx="8.5" cy="15" r="1" fill="currentColor"/>"#);
vayu_icon!(IC_HUD, "vayu-hud", r#"<circle cx="12" cy="12" r="8" fill="none" stroke="currentColor" stroke-width="1.8"/><circle cx="12" cy="12" r="3" fill="none" stroke="currentColor" stroke-width="1.8"/>"#);
vayu_icon!(IC_INFO, "vayu-info", r#"<circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M12 11v5" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/><circle cx="12" cy="8" r="1" fill="currentColor"/>"#);
vayu_icon!(IC_KEY, "vayu-key", r#"<circle cx="8.2" cy="15.2" r="4.2" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M11.3 12.1L20 3.5M17 6.5l2.5 2.5M14.5 9l2 2" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
vayu_icon!(IC_SHIELD, "vayu-shield", r#"<path d="M12 3l7.5 3v5.5c0 4.6-3.2 8.4-7.5 9.5-4.3-1.1-7.5-4.9-7.5-9.5V6L12 3z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><path d="M9 12l2 2 4-4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_KEYBOARD, "vayu-keyboard", r#"<rect x="2.5" y="6" width="19" height="12" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M6.5 10h.01M10 10h.01M13.5 10h.01M17 10h.01M7.5 14h9" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#);
vayu_icon!(IC_POWER, "vayu-power", r#"<path d="M12 3.5v8M7.1 6.6a7.5 7.5 0 1 0 9.8 0" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);

// Actions & utilities
vayu_icon!(IC_COPY, "vayu-copy", r#"<rect x="9" y="9" width="11" height="11" rx="2" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M5 15H4.5A1.5 1.5 0 0 1 3 13.5v-9A1.5 1.5 0 0 1 4.5 3h9A1.5 1.5 0 0 1 15 4.5V5" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
vayu_icon!(IC_EXTERNAL, "vayu-external", r#"<path d="M7 17L17 7M9 7h8v8" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_EDIT, "vayu-edit", r#"<path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L8 18l-4 1 1-4z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#);
vayu_icon!(IC_GRID, "vayu-grid", r#"<rect x="4" y="4" width="6.5" height="6.5" rx="1.4" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.4" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.4" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.4" fill="none" stroke="currentColor" stroke-width="1.8"/>"#);
vayu_icon!(IC_LIST, "vayu-list", r#"<path d="M8 6.5h12M8 12h12M8 17.5h12M4 6.5h.01M4 12h.01M4 17.5h.01" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#);
vayu_icon!(IC_COMMAND, "vayu-command", r#"<path d="M18 3a3 3 0 0 0-3 3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 0 0 0-6z" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linejoin="round"/>"#);
vayu_icon!(IC_CHECK_CIRCLE, "vayu-check-circle", r#"<circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M8.5 12.2l2.4 2.4 4.8-5" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_ALERT, "vayu-alert", r#"<path d="M12 3.8L21 19.5a1 1 0 0 1-.87 1.5H3.87a1 1 0 0 1-.87-1.5L12 3.8z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><path d="M12 10v4.2" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/><circle cx="12" cy="17.2" r="1" fill="currentColor"/>"#);
vayu_icon!(IC_QUOTE, "vayu-quote", r#"<path d="M7 7h4v4l-2 4H6l2-4H7V7zm8 0h4v4l-2 4h-3l2-4h-1V7z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/>"#);
vayu_icon!(IC_IMAGE, "vayu-image", r#"<rect x="3.5" y="4.5" width="17" height="15" rx="2.2" fill="none" stroke="currentColor" stroke-width="1.8"/><circle cx="9" cy="9.5" r="1.5" fill="currentColor"/><path d="M4.5 17l4.5-4.5 3.5 3.5 2.5-2.5 4.5 4.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_FILE, "vayu-file", r#"<path d="M6 3.5h8l4 4V19a1.5 1.5 0 0 1-1.5 1.5h-10A1.5 1.5 0 0 1 5 19V5A1.5 1.5 0 0 1 6.5 3.5z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><path d="M14 3.5V8h4" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/>"#);
vayu_icon!(IC_TERMINAL, "vayu-terminal", r#"<path d="M5 7l5 5-5 5M12 17h7" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_CAMERA, "vayu-camera", r#"<path d="M4 8.5A2 2 0 0 1 6 6.5h2.2l1.4-2h4.8l1.4 2H18a2 2 0 0 1 2 2V18a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><circle cx="12" cy="13" r="3.4" fill="none" stroke="currentColor" stroke-width="1.8"/>"#);
vayu_icon!(IC_DOWNLOAD, "vayu-download", r#"<path d="M12 4v11M7 10l5 5 5-5M5 19h14" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_TRASH, "vayu-trash", r#"<path d="M4 7h16M9 7V5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2M6 7l1 13a1.5 1.5 0 0 0 1.5 1.5h7A1.5 1.5 0 0 0 17 20l1-13" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#);
vayu_icon!(IC_QR, "vayu-qr", r#"<rect x="3" y="3" width="7" height="7" rx="1.2" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="14" y="3" width="7" height="7" rx="1.2" fill="none" stroke="currentColor" stroke-width="1.8"/><rect x="3" y="14" width="7" height="7" rx="1.2" fill="none" stroke="currentColor" stroke-width="1.8"/><path d="M14 14h3v3h-3zM20 14v3M14 20h3M20 20h1" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#);
vayu_icon!(IC_VOLUME, "vayu-volume", r#"<path d="M11 5L6 9H3v6h3l5 4V5z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><path d="M15.5 8.5a5 5 0 0 1 0 7M18.5 5.5a9 9 0 0 1 0 13" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
vayu_icon!(IC_VOLUME_OFF, "vayu-volume-off", r#"<path d="M11 5L6 9H3v6h3l5 4V5z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/><path d="M16 9l5 6M21 9l-5 6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/>"#);
