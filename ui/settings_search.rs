//! Indexed live Settings Search modeled on OpenCode's `features/settings/src/search/`.
//! Searches categories AND individual rows, descriptions, and keywords in both desktop rail and mobile list.

use rune::{El, Icon, col, el, icon, row};

use crate::icons::{
    IC_AGENTS, IC_CHECK_CIRCLE, IC_CHEVRON, IC_DEVICE, IC_INFO, IC_KEY, IC_KEYBOARD, IC_LIVE,
    IC_SETUP, IC_SHIELD, IC_THEME, IC_VOICE,
};
use crate::models::SettingsSubTab;
use crate::platform_ui::{PlatformCapabilities, UiContext};
use crate::state::DesktopState;
use crate::theme::{accent, divider, lbl, lbl_b, muted, surface, surface_alt, text_col, white};

pub struct SearchEntry {
    pub id: &'static str,
    pub title: &'static str,
    pub section: &'static str,
    pub keywords: &'static str,
    pub tab: SettingsSubTab,
    pub ic: &'static Icon,
}

const INDEX: &[SearchEntry] = &[
    SearchEntry { id: "theme", title: "Theme", section: "Appearance", keywords: "dark light black white system color mode", tab: SettingsSubTab::Appearance, ic: &IC_THEME },
    SearchEntry { id: "hud", title: "Overlay HUD / Floating Bubble", section: "Appearance", keywords: "orb pill overlay floating bubble show hide", tab: SettingsSubTab::Appearance, ic: &IC_THEME },
    SearchEntry { id: "tray", title: "Keep running in tray", section: "Appearance", keywords: "tray close minimize background", tab: SettingsSubTab::Appearance, ic: &IC_THEME },
    SearchEntry { id: "sc-quick", title: "Quick Entry hotkey", section: "Shortcuts", keywords: "shortcut keybind hotkey focus composer", tab: SettingsSubTab::Shortcuts, ic: &IC_KEYBOARD },
    SearchEntry { id: "sc-dict", title: "Dictation hotkey", section: "Shortcuts", keywords: "push to talk voice shortcut mic", tab: SettingsSubTab::Shortcuts, ic: &IC_KEYBOARD },
    SearchEntry { id: "stt", title: "Speech-to-Text (STT)", section: "Voice", keywords: "stt transcription whisper sherpa parakeet ollama sarvam android mic", tab: SettingsSubTab::Voice, ic: &IC_VOICE },
    SearchEntry { id: "tts", title: "Text-to-Speech (TTS)", section: "Voice", keywords: "tts voice synthesis kokoro sherpa ollama sarvam android speak", tab: SettingsSubTab::Voice, ic: &IC_VOICE },
    SearchEntry { id: "lang", title: "Voice Language", section: "Voice", keywords: "language locale telugu hindi english auto", tab: SettingsSubTab::Voice, ic: &IC_VOICE },
    SearchEntry { id: "vad", title: "Voice Activity (VAD)", section: "Voice", keywords: "vad silero energy silence detection", tab: SettingsSubTab::Voice, ic: &IC_VOICE },
    SearchEntry { id: "denoise", title: "Audio Denoise (GTCRN)", section: "Voice", keywords: "noise cleaner gtcrn onnx ffmpeg", tab: SettingsSubTab::Voice, ic: &IC_VOICE },
    SearchEntry { id: "live-cfg", title: "Live Reflex (gemini-4-live)", section: "Live", keywords: "live duplex gemini vision grid frame fps ttl", tab: SettingsSubTab::Live, ic: &IC_LIVE },
    SearchEntry { id: "agents", title: "Default Agent & Models", section: "Agents", keywords: "codex claude omp opencode agy model effort flags", tab: SettingsSubTab::Agents, ic: &IC_AGENTS },
    SearchEntry { id: "dots", title: "Specialist Dots & Memory", section: "Agents", keywords: "dot persona memory route grace cancel", tab: SettingsSubTab::Agents, ic: &IC_AGENTS },
    SearchEntry { id: "swarm", title: "Swarm / Firstmate Crew", section: "Agents", keywords: "swarm herdr tmux worktree capacity dispatch rule", tab: SettingsSubTab::Agents, ic: &IC_AGENTS },
    SearchEntry { id: "endpoint", title: "Daemon Endpoint", section: "Device", keywords: "endpoint tcp host port socket 7878 tailscale", tab: SettingsSubTab::Device, ic: &IC_DEVICE },
    SearchEntry { id: "token", title: "Bearer Token", section: "Device", keywords: "auth bearer token password secret", tab: SettingsSubTab::Device, ic: &IC_DEVICE },
    SearchEntry { id: "outdir", title: "Output Folder", section: "Device", keywords: "output download folder directory path browse", tab: SettingsSubTab::Device, ic: &IC_DEVICE },
    SearchEntry { id: "cache", title: "Artifact Cache Storage", section: "Device", keywords: "cache storage clean delete bytes", tab: SettingsSubTab::Device, ic: &IC_DEVICE },
    SearchEntry { id: "gate", title: "Safety Gate Mode", section: "Safety", keywords: "gate smart strict off confirm destructive", tab: SettingsSubTab::Safety, ic: &IC_SHIELD },
    SearchEntry { id: "speed", title: "Action Speed", section: "Safety", keywords: "speed fast normal safe click typing delay", tab: SettingsSubTab::Safety, ic: &IC_SHIELD },
    SearchEntry { id: "setup", title: "Models & Runtimes Catalog", section: "Setup", keywords: "install download weights catalog onnx runtime", tab: SettingsSubTab::Setup, ic: &IC_SETUP },
    SearchEntry { id: "ready", title: "Readiness", section: "Readiness", keywords: "doctor health grim ydotool wtype permissions", tab: SettingsSubTab::Readiness, ic: &IC_CHECK_CIRCLE },
    SearchEntry { id: "about", title: "About", section: "About", keywords: "version export diagnostics autostart systemd", tab: SettingsSubTab::About, ic: &IC_INFO },
    SearchEntry { id: "keys", title: "API Keys", section: "Keys", keywords: "gemini openai sarvam secret env key", tab: SettingsSubTab::ApiKeys, ic: &IC_KEY },
];

pub fn matches(query: &str, caps: PlatformCapabilities) -> Vec<&'static SearchEntry> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    INDEX
        .iter()
        .filter(|e| match e.tab {
            SettingsSubTab::Shortcuts => caps.keyboard_shortcuts,
            _ => true,
        })
        .filter(|e| {
            if e.id == "tray" && !caps.system_tray {
                return false;
            }
            e.title.to_ascii_lowercase().contains(&q)
                || e.section.to_ascii_lowercase().contains(&q)
                || e.keywords.to_ascii_lowercase().contains(&q)
        })
        .take(18)
        .collect()
}

pub fn render_results(
    query: &str,
    ctx: UiContext,
    on_pick: impl Fn(&mut DesktopState, SettingsSubTab) + Clone + 'static,
) -> El {
    let hits = matches(query, ctx.caps);
    let compact = ctx.metrics.use_single_pane_settings;
    if hits.is_empty() {
        return el()
            .w_full()
            .px(12.0)
            .py(18.0)
            .center()
            .child(lbl("No matching settings", 12.5, muted()));
    }
    let mut c = col().w_full().gap(2.0);
    if compact {
        c = c.radius(14.0).fill(surface()).border(1.0, divider()).px(10.0).py(6.0);
    }
    let len = hits.len();
    for (i, h) in hits.into_iter().enumerate() {
        let tab = h.tab;
        let id = h.id.to_string();
        let cb = on_pick.clone();
        c = c.child(
            row()
                .key(format!("sres-{}", h.id))
                .role("button")
                .w_full()
                .min_h(if compact { 52.0 } else { 42.0 })
                .px(8.0)
                .py(6.0)
                .gap(10.0)
                .radius(8.0)
                .fill(if compact { surface() } else { surface_alt().alpha(0.35) })
                .center_y()
                .child(icon(h.ic, if compact { 17.0 } else { 14.5 }).color(accent()))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(lbl_b(h.title, if compact { 14.0 } else { 12.5 }, white()))
                        .child(lbl(h.section, if compact { 11.5 } else { 10.5 }, muted())),
                )
                .child(if compact { icon(&IC_CHEVRON, 15.0).color(muted()) } else { el() })
                .on_press(move |st: &mut DesktopState| {
                    st.overlays.highlighted_setting = Some((tab, id.clone(), st.now + 2.0));
                    cb(st, tab);
                }),
        );
        if compact && i + 1 < len {
            c = c.child(el().w_full().h(1.0).fill(divider()));
        }
    }
    let _ = text_col();
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_search_hides_desktop_only_items_on_android_caps() {
        let android = PlatformCapabilities {
            system_tray: false,
            keyboard_shortcuts: false,
            desktop_overlay_hud: false,
            android_floating_bubble: true,
            touch_primary: true,
        };
        assert!(matches("shortcut", android).is_empty());
        assert!(matches("tray", android).is_empty());
        assert!(!matches("stt", android).is_empty());
        assert!(!matches("swarm", android).is_empty());
    }
}
