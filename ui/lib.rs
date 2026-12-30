//! Vayu cross-platform UI library built with `anomalyco/rune` (Linux, Windows, Android).
//!
//! - Desktop (`ui/main.rs`): links `vayu_ui` rlib for the main window, HUD overlay, and tray.
//! - Android (`cdylib`): exports `JNI_OnLoad` via `rune::android_main!(android_start)`.

#![deny(unsafe_code)]

pub mod android_jni;
mod annotate;
mod artifact_panel;
mod artifact_runner;
mod artifacts_view;
mod call_mode;
mod chat_disclosures;
mod chat_render;
mod chat_view;
mod code_highlight;
mod components;
mod composer;
mod composer_cards;
mod composer_popovers;
mod file_picker;
mod find_bar;
mod hud;
mod hud_ipc;
mod hud_shell;
mod icons;
mod models;
mod onboarding;
mod opencode_anim;
mod openui_view;
mod palette;
mod palettes;
mod platform_ui;
mod plugins_view;
mod projects_view;
mod qr_decode;
mod rpc;
mod rpc_dots;
mod rpc_handlers;
mod select;
mod session_menu;
mod settings_agents;
mod settings_dots;
mod settings_live;
mod settings_orchestration;
mod settings_panes;
mod settings_search;
mod settings_setup;
mod state_actions;
mod settings_swarm;
mod settings_view;
mod settings_voice;
mod sidebar;
mod state;
mod state_demo;
mod state_events;
mod swarm_orbit;
mod swarm_view;
mod theme;
mod toast;
mod ui_overlays;

use std::time::Duration;

#[cfg(target_os = "android")]
use rune::AppSpec;
use rune::{Cx, El, Tx, el, row};

pub use annotate::SharedAnnotate;
pub use hud::ORB_BOX;
pub use hud_shell::{
    AnnotateState, HudState, SharedHud, annotate_view, attach_hud_overlay, hud_poll, hud_view,
    spawn_system_tray,
};
pub use models::{ActiveTab, UiPrefs};
pub use rpc::{RpcCmd, spawn_rpc};
pub use state::DesktopState;
use theme::bg;

pub fn main_view(s: &DesktopState, cx: &mut Cx<DesktopState>) -> El {
    theme::set_palette(&s.prefs.palette_id);
    theme::apply_theme(&s.prefs.theme, cx.system_dark());
    let (win_w, win_h) = cx.window_size();
    let ui_ctx = platform_ui::UiContext::from_width(win_w);
    let [safe_top, safe_right, safe_bottom, safe_left] = cx.safe_area();
    let pad_bottom = safe_bottom.max(cx.keyboard_inset());
    if !s.prefs.onboarded {
        let mut ob = el()
            .w_full()
            .h_full()
            .pt(safe_top)
            .pr(safe_right)
            .pb(pad_bottom)
            .pl(safe_left)
            .fill(bg())
            .child(onboarding::render_onboarding(s, ui_ctx));
        if !s.overlays.toasts.is_empty() {
            ob = ob.child(
                el().pin(Some(safe_left), None, Some(safe_right), Some(pad_bottom + 14.0))
                    .center()
                    .child(toast::render_toasts(s)),
            );
        }
        return ob
            .on_back_gesture(|st: &mut DesktopState, ev: rune::BackGestureEvent, _tx: &mut Tx| {
                ev.is_commit() && handle_onboarding_back(st)
            })
            .on_key(|st: &mut DesktopState, ev: &rune::KeyEvent, _tx: &mut Tx| {
                ev.key == rune::Key::Escape && handle_onboarding_back(st)
            });
    }
    let content = match s.active_tab {
        ActiveTab::Chat => chat_view::render_chat_view(s, win_w, win_h),
        ActiveTab::Projects => projects_view::render_projects_view(s),
        ActiveTab::Plugins => plugins_view::render_plugins_view(s),
        ActiveTab::Artifacts => artifacts_view::render_artifacts_view(s, ui_ctx),
        ActiveTab::Settings => settings_view::render_settings_view(s, ui_ctx),
    };
    let is_compact = ui_ctx.size_class == platform_ui::WindowSizeClass::Compact;
    let narrow_drawer = s.sidebar_open && s.active_tab != ActiveTab::Settings && is_compact;
    let show_bottom_nav = is_compact
        && cx.keyboard_inset() <= 1.0
        && matches!(s.active_tab, ActiveTab::Chat | ActiveTab::Projects | ActiveTab::Artifacts)
        && !(s.active_tab == ActiveTab::Artifacts && !s.selected_artifact_id.is_empty());

    let mut shell = row().w_full().grow(1.0).min_h(0.0).fill(bg());
    if s.sidebar_open && s.active_tab != ActiveTab::Settings && !narrow_drawer {
        shell = shell.child(sidebar::render_sidebar(s, ui_ctx));
    }
    shell = shell.child(el().grow(1.0).min_w(0.0).h_full().child(content));

    let body = if s.overlays.call_mode_open {
        call_mode::render_call_mode(s)
    } else if show_bottom_nav {
        rune::col().w_full().h_full().fill(bg()).child(shell).child(render_bottom_nav(s))
    } else {
        rune::col().w_full().h_full().fill(bg()).child(shell)
    };

    let mut root = el()
        .w_full()
        .h_full()
        .pt(safe_top)
        .pr(safe_right)
        .pb(pad_bottom)
        .pl(safe_left)
        .fill(bg())
        .child(body);
    if narrow_drawer {
        root = root.child(
            row()
                .pin(Some(safe_left), Some(safe_top), Some(safe_right), Some(pad_bottom))
                .child(sidebar::render_sidebar(s, ui_ctx))
                .child(
                    el().key("drawer-backdrop")
                        .role("button")
                        .grow(1.0)
                        .h_full()
                        .fill(rune::Color { r: 0.0, g: 0.0, b: 0.0, a: 0.55 })
                        .on_press(|st: &mut DesktopState| st.sidebar_open = false),
                ),
        );
    }
    if s.palette_open {
        root = root.child(
            el().pin(Some(safe_left), Some(safe_top), Some(safe_right), Some(pad_bottom))
                .child(palette::render_palette(s, win_w, ui_ctx)),
        );
    }
    if s.overlays.select.is_some() {
        root = root.child(
            el().pin(Some(safe_left), Some(safe_top), Some(safe_right), Some(pad_bottom))
                .child(select::render_select_overlay(s, win_w, ui_ctx)),
        );
    }
    if s.overlays.file_picker.open {
        root = root.child(
            el().pin(Some(safe_left), Some(safe_top), Some(safe_right), Some(pad_bottom))
                .child(file_picker::render_file_picker(s, win_w, ui_ctx)),
        );
    }
    if s.overlays.session_menu_open {
        root = root.child(
            el().pin(Some(safe_left), Some(safe_top), Some(safe_right), Some(pad_bottom))
                .child(session_menu::render_session_menu(s)),
        );
    }
    if s.overlays.rename_dialog_open {
        root = root.child(
            el().pin(Some(safe_left), Some(safe_top), Some(safe_right), Some(pad_bottom))
                .child(session_menu::render_rename_dialog(s)),
        );
    }
    if s.overlays.delete_confirm_open {
        root = root.child(
            el().pin(Some(safe_left), Some(safe_top), Some(safe_right), Some(pad_bottom))
                .child(session_menu::render_delete_dialog(s)),
        );
    }
    if !s.overlays.toasts.is_empty() {
        root = root.child(
            el().pin(Some(safe_left), None, Some(safe_right), Some(pad_bottom + 14.0))
                .center()
                .child(toast::render_toasts(s)),
        );
    }
    root.on_back_gesture(|st: &mut DesktopState, ev: rune::BackGestureEvent, _tx: &mut Tx| {
        ev.is_commit() && handle_back(st)
    })
    .on_key(|st: &mut DesktopState, ev: &rune::KeyEvent, _tx: &mut Tx| {
        if ev.key == rune::Key::Escape && handle_back(st) {
            return true;
        }
        if (ev.mods.ctrl || ev.mods.cmd)
            && matches!(&ev.key, rune::Key::Text(c) if c.eq_ignore_ascii_case("k"))
        {
            st.palette_open = !st.palette_open;
            if st.palette_open {
                st.palette_query.clear();
            }
            return true;
        }
        if (ev.mods.ctrl || ev.mods.cmd)
            && matches!(&ev.key, rune::Key::Text(c) if c.eq_ignore_ascii_case("f"))
            && st.active_tab == ActiveTab::Chat
        {
            st.overlays.find_bar.open = !st.overlays.find_bar.open;
            if !st.overlays.find_bar.open {
                st.overlays.find_bar.query.clear();
            }
            return true;
        }
        false
    })
}

fn render_bottom_nav(s: &DesktopState) -> El {
    let items: &[(ActiveTab, &'static rune::Icon, &'static str)] = &[
        (ActiveTab::Chat, &icons::IC_CHAT, "Chat"),
        (ActiveTab::Projects, &icons::IC_FOLDER, "Projects"),
        (ActiveTab::Artifacts, &icons::IC_ARTIFACTS, "Artifacts"),
    ];
    let mut bar = row()
        .key("mobile-bottom-nav")
        .w_full()
        .px(14.0)
        .pt(6.0)
        .pb(8.0)
        .center_y()
        .fill(bg());
    for &(ref tab, ic, label) in items {
        let active = s.active_tab == *tab;
        let dest = tab.clone();
        let fg = if active { theme::white() } else { theme::muted() };
        bar = bar.child(
            rune::col()
                .key(format!("bnav-{label}"))
                .role("button")
                .grow(1.0)
                .min_w(0.0)
                .py(7.0)
                .radius(999.0)
                .fill(if active { theme::surface_alt() } else { bg() })
                .center()
                .gap(3.0)
                .child(rune::icon(ic, 20.0).color(fg))
                .child(if active {
                    theme::lbl_b(label, 11.2, fg)
                } else {
                    theme::lbl(label, 11.2, fg)
                })
                .on_press(move |st: &mut DesktopState| {
                    st.sidebar_open = false;
                    st.active_tab = dest.clone();
                    if dest == ActiveTab::Artifacts {
                        st.selected_artifact_id.clear();
                        st.selected_concept_id.clear();
                    }
                }),
        );
    }
    bar
}

fn handle_onboarding_back(st: &mut DesktopState) -> bool {
    if st.overlays.pair_sheet != 0 {
        st.overlays.pair_sheet = 0;
        st.overlays.pair_error.clear();
        st.overlays.pair_busy = false;
        return true;
    }
    if st.overlays.onboarding_step == 1 && st.overlays.setup_page != 0 {
        st.overlays.setup_page = 0;
        return true;
    }
    false
}

fn handle_back(st: &mut DesktopState) -> bool {
    if st.overlays.call_mode_open {
        if st.overlays.live_menu_open {
            st.overlays.live_menu_open = false;
            return true;
        }
        call_mode::close_live_mode(st);
        return true;
    }
    if st.overlays.delete_confirm_open {
        st.overlays.delete_confirm_open = false;
        return true;
    }
    if st.overlays.rename_dialog_open {
        st.overlays.rename_dialog_open = false;
        return true;
    }
    if st.overlays.session_menu_open {
        st.overlays.session_menu_open = false;
        return true;
    }
    if st.overlays.select.take().is_some() {
        return true;
    }
    if st.overlays.file_picker.open {
        st.overlays.file_picker.open = false;
        return true;
    }
    if st.overlays.find_bar.open {
        st.overlays.find_bar.open = false;
        st.overlays.find_bar.query.clear();
        return true;
    }
    if st.palette_open {
        st.palette_open = false;
        return true;
    }
    if st.composer_popover != crate::models::ComposerPopover::None {
        st.composer_popover = crate::models::ComposerPopover::None;
        return true;
    }
    if st.confirm_state.disarm() {
        return true;
    }
    if st.active_tab == ActiveTab::Settings {
        if st.settings_tab == crate::models::SettingsSubTab::Setup && st.overlays.setup_page != 0 {
            st.overlays.setup_page = 0;
        } else if st.settings_tab != crate::models::SettingsSubTab::Home {
            st.settings_tab = crate::models::SettingsSubTab::Home;
        } else {
            st.active_tab = ActiveTab::Chat;
        }
        return true;
    }
    if st.active_tab == ActiveTab::Artifacts {
        if !st.selected_concept_id.is_empty() {
            st.selected_concept_id.clear();
        } else if !st.selected_artifact_id.is_empty() {
            st.selected_artifact_id.clear();
        } else {
            st.active_tab = ActiveTab::Chat;
        }
        return true;
    }
    if matches!(st.active_tab, ActiveTab::Plugins | ActiveTab::Projects) {
        st.active_tab = ActiveTab::Chat;
        return true;
    }
    if st.sidebar_open {
        st.sidebar_open = false;
        return true;
    }
    false
}

pub fn main_poll(s: &mut DesktopState, t: f64, tx: &mut Tx) -> bool {
    s.now = t;
    let mut dirty = s.drain_events(tx);
    for ev in android_jni::drain_events() {
        dirty = true;
        match ev.kind.as_str() {
            "voice_transcript" => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.payload_json) {
                    let _ = s.ui_ev_tx.send(rpc::UiEvent::VoiceTranscript {
                        target: v.get("target").and_then(|x| x.as_str()).unwrap_or("mic_send").into(),
                        ok: v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
                        text: v.get("text").and_then(|x| x.as_str()).unwrap_or("").into(),
                        err: v.get("err").and_then(|x| x.as_str()).unwrap_or("").into(),
                        keep_listening: v.get("keep_listening").and_then(|x| x.as_bool()).unwrap_or(false),
                    });
                }
            }
            "voice_rms" => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.payload_json)
                    && let Some(db) = v.get("db").and_then(|x| x.as_f64())
                {
                    let norm = ((db as f32) + 2.0).clamp(0.0, 12.0) / 12.0;
                    if let Ok(mut lv) = s.shared_levels.lock() {
                        if lv.len() >= 96 { lv.remove(0); }
                        lv.push(norm);
                    }
                }
            }
            "qr_scanned" => {
                let (ep, code, tok) = qr_decode::parse_pair_payload(&ev.payload_json);
                apply_pair_link(s, ep, code, tok);
            }
            "open_url" => match qr_decode::parse_vayu_url(&ev.payload_json) {
                Some(qr_decode::VayuLink::Pair { ep, code, token }) => {
                    apply_pair_link(s, ep, code, token);
                }
                Some(qr_decode::VayuLink::Session { ep, id }) => {
                    if let Some(ep_val) = ep {
                        s.prefs.endpoint = ep_val.clone();
                        s.cfg_endpoint = rune::TextEdit::new(&ep_val);
                    }
                    s.active_tab = ActiveTab::Chat;
                    s.chat_mode = "chat".into();
                    s.send_rpc(RpcCmd::SyncAll);
                    s.send_rpc(RpcCmd::SwitchSession(id.clone()));
                    s.show_toast(format!("Opening session {id}"));
                }
                None => s.show_toast("Unsupported vayu:// link"),
            },
            "bubble_state" => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.payload_json)
                    && let Some(active) = v.get("active").and_then(|x| x.as_bool())
                {
                    s.bubble_active = active;
                }
            }
            "qr_manual" => {
                s.overlays.pair_error.clear();
                s.overlays.pair_sheet = 1;
            }
            "adb_pair_state" => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.payload_json) {
                    if let Some(st) = v.get("state").and_then(|x| x.as_u64()) {
                        s.overlays.adb_pair_state = st.min(3) as u8;
                    }
                    if let Some(d) = v.get("detail").and_then(|x| x.as_str()) {
                        s.overlays.adb_pair_detail = d.to_string();
                    }
                }
            }
            "camera_frame" => {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&ev.payload_json)
                    && let Some(b64) = v.get("jpeg_b64").and_then(|x| x.as_str())
                    && s.live_running
                    && s.live_camera_on
                {
                    s.send_rpc(RpcCmd::LivePushFrame { jpeg_b64: b64.to_string() });
                }
            }
            "toast" => s.show_toast(ev.payload_json),
            _ => {}
        }
    }
    s.check_composer_triggers();
    s.flush_autosaves(t);
    if (s.voice_busy || s.live_running || s.overlays.call_mode_open)
        && let Ok(lv) = s.shared_levels.lock()
        && !lv.is_empty()
        && *lv != s.mic_levels
    {
        s.mic_levels.clone_from(&lv);
        dirty = true;
    }
    if s.confirm_state.has_active() && s.confirm_state.tick(t) {
        dirty = true;
    }
    if !s.toast.is_empty() && t >= s.toast_until {
        s.toast.clear();
        dirty = true;
    }
    if s.overlays.prune_toasts(t) {
        dirty = true;
    }
    if t - s.last_ping > 6.0 {
        s.last_ping = t;
        s.send_rpc(RpcCmd::Ping);
    }
    let job_running = s.active_job.as_ref().is_some_and(|j| j.status == "running");
    if let Some(j) = &s.active_job
        && j.status == "running"
        && t - s.last_job_poll > 0.35
    {
        s.last_job_poll = t;
        s.send_rpc(RpcCmd::PollJob(j.id.clone()));
    }
    if !s.pulses.is_empty() {
        let before = s.pulses.len();
        s.pulses.retain(|p| (t - p.started_at).max(0.0) < crate::swarm_orbit::PULSE_LIFE_SEC);
        if s.pulses.len() != before && s.chat_mode == "swarm" {
            dirty = true;
        }
    }
    let pulse_anim = s.chat_mode == "swarm" && crate::swarm_orbit::has_live_pulse(s);
    let ob_anim = !s.prefs.onboarded && s.overlays.onboarding_step == 0;
    let live_anim = s.overlays.call_mode_open || s.live_running;
    let busy = s.prompt_busy || s.voice_busy || live_anim || pulse_anim || s.staging_count > 0 || s.formats_loading || job_running || ob_anim;
    let delay = if s.voice_busy || s.prompt_busy || ob_anim || live_anim { 33 } else if pulse_anim { 45 } else if s.staging_count > 0 { 60 } else if busy { 120 } else { 300 };
    tx.wake_after(Duration::from_millis(delay));
    dirty || busy
}

fn apply_pair_link(s: &mut DesktopState, ep: Option<String>, code: Option<String>, tok: Option<String>) {
    if let Some(ep_val) = ep {
        s.prefs.endpoint = ep_val.clone();
        s.cfg_endpoint = rune::TextEdit::new(&ep_val);
    }
    s.overlays.pair_error.clear();
    if let Some(c) = code {
        s.overlays.pair_code_in = rune::TextEdit::new(&c);
        s.overlays.pair_sheet = 1;
        if s.prefs.endpoint.trim().is_empty() {
            s.overlays.pair_error = "Enter your server endpoint, then tap Pair & Verify".into();
        } else {
            s.overlays.pair_busy = true;
            s.send_rpc(RpcCmd::PairExchange { code: c });
        }
    } else if let Some(tk) = tok {
        s.prefs.token = tk.clone();
        s.cfg_token = rune::TextEdit::new(&tk).secure();
        s.overlays.pair_sheet = 2;
        if s.prefs.endpoint.trim().is_empty() {
            s.overlays.pair_error = "Enter your server endpoint, then tap Connect & Verify".into();
        } else {
            s.overlays.pair_busy = true;
            s.send_rpc(RpcCmd::VerifyManualServer);
        }
    } else {
        s.overlays.pair_error = "Unrecognized QR code — scan a Vayu pairing QR".into();
        s.overlays.pair_sheet = 1;
    }
}

pub fn display_logical_bounds(displays: &[rune::Display]) -> (f32, f32) {
    if let Some(d) = displays.iter().find(|d| d.primary).or_else(|| displays.first()) {
        let s = d.scale.max(0.5) as f32;
        return (d.size.0 as f32 / s, d.size.1 as f32 / s);
    }
    (1280.0, 720.0)
}

#[cfg(target_os = "android")]
pub fn android_start() {
    let (rpc, ev_tx, ev_rx) = spawn_rpc();
    let prefs = UiPrefs::load();
    let sync_pay = serde_json::json!({
        "endpoint": prefs.endpoint,
        "token": prefs.token,
        "runtime": prefs.default_agent,
    }).to_string();
    let _ = android_jni::dispatch_android_cmd("sync_prefs", &sync_pay);
    let _ = android_jni::dispatch_android_cmd("bubble_status", "{}");
    rpc.send(&prefs.endpoint, &prefs.token, RpcCmd::SyncAll);
    let mut init = DesktopState::new_with_tx(rpc, ev_rx, ev_tx);
    init.sidebar_open = false;
    init.last_ping = 0.0;
    let spec = AppSpec {
        poll: Some(main_poll),
        ..AppSpec::new("Vayu", (360.0, 800.0), move || {
            let (r, tx, rx) = spawn_rpc();
            let mut st = DesktopState::new_with_tx(r, rx, tx);
            st.sidebar_open = false;
            st
        }, main_view)
    };
    rune::App::new(spec).with_state(init).run();
}

#[cfg(target_os = "android")]
rune::android_main!(android_start);
