//! `Ctrl+K` Command Palette overlay for instant keyboard navigation across tabs,
//! Settings panes (with keyword matching), recent sessions, theme, HUD, and Live actions.

use rune::{El, Icon, col, el, icon, row, text_input};

use crate::icons::{
    IC_AGENTS, IC_ARTIFACTS, IC_CHAT, IC_CLOSE, IC_DEVICE, IC_FOLDER, IC_HUD, IC_INFO, IC_KEY,
    IC_LIVE, IC_NEW, IC_PLUGINS, IC_SEARCH, IC_SETTINGS, IC_SHIELD, IC_SWARM, IC_THEME, IC_VOICE,
};
use crate::models::{ActiveTab, SettingsSubTab};
use crate::platform_ui::{PlatformCapabilities, UiContext, WindowSizeClass};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{divider, lbl, lbl_b, muted, search_bg, surface, surface_alt, text_col};

enum PaletteAct {
    Tab(ActiveTab),
    Setting(SettingsSubTab),
    NewChat,
    ToggleHud,
    LiveToggle,
    Theme(&'static str),
    Session(String),
}

struct PaletteItem {
    id: String,
    label: String,
    hint: String,
    ic: &'static Icon,
    act: PaletteAct,
}

fn build_items(s: &DesktopState, q: &str) -> Vec<PaletteItem> {
    let caps = PlatformCapabilities::current();
    let needle = q.trim().to_ascii_lowercase();
    let mut all = vec![
        PaletteItem { id: "new-chat".into(), label: "New chat".into(), hint: "Action".into(), ic: &IC_NEW, act: PaletteAct::NewChat },
        PaletteItem { id: "live-tog".into(), label: if s.live_running { "Stop Live session" } else { "Start Live session" }.into(), hint: "Live".into(), ic: &IC_LIVE, act: PaletteAct::LiveToggle },
        PaletteItem { id: "th-sys".into(), label: "Theme: System".into(), hint: "Appearance".into(), ic: &IC_THEME, act: PaletteAct::Theme("system") },
        PaletteItem { id: "th-blk".into(), label: "Theme: Black (dark)".into(), hint: "Appearance".into(), ic: &IC_THEME, act: PaletteAct::Theme("black") },
        PaletteItem { id: "th-wht".into(), label: "Theme: White (light)".into(), hint: "Appearance".into(), ic: &IC_THEME, act: PaletteAct::Theme("white") },
        PaletteItem { id: "t-chat".into(), label: "Go to Chat".into(), hint: "Tab".into(), ic: &IC_CHAT, act: PaletteAct::Tab(ActiveTab::Chat) },
        PaletteItem { id: "t-proj".into(), label: "Go to Projects".into(), hint: "Tab".into(), ic: &IC_FOLDER, act: PaletteAct::Tab(ActiveTab::Projects) },
        PaletteItem { id: "t-plug".into(), label: "Go to Plugins".into(), hint: "Tab".into(), ic: &IC_PLUGINS, act: PaletteAct::Tab(ActiveTab::Plugins) },
        PaletteItem { id: "t-art".into(), label: "Go to Artifacts".into(), hint: "Tab".into(), ic: &IC_ARTIFACTS, act: PaletteAct::Tab(ActiveTab::Artifacts) },
        PaletteItem { id: "s-app".into(), label: "Settings: Appearance".into(), hint: "Settings".into(), ic: &IC_THEME, act: PaletteAct::Setting(SettingsSubTab::Appearance) },
        PaletteItem { id: "s-voice".into(), label: "Settings: Voice".into(), hint: "Settings".into(), ic: &IC_VOICE, act: PaletteAct::Setting(SettingsSubTab::Voice) },
        PaletteItem { id: "s-live".into(), label: "Settings: Live".into(), hint: "Settings".into(), ic: &IC_LIVE, act: PaletteAct::Setting(SettingsSubTab::Live) },
        PaletteItem { id: "s-keys".into(), label: "Settings: Keys".into(), hint: "Settings".into(), ic: &IC_KEY, act: PaletteAct::Setting(SettingsSubTab::ApiKeys) },
        PaletteItem { id: "s-agents".into(), label: "Settings: Agents".into(), hint: "Settings".into(), ic: &IC_AGENTS, act: PaletteAct::Setting(SettingsSubTab::Agents) },
        PaletteItem { id: "s-swarm".into(), label: "Settings: Swarm".into(), hint: "Settings".into(), ic: &IC_SWARM, act: PaletteAct::Setting(SettingsSubTab::Swarm) },
        PaletteItem { id: "s-dev".into(), label: "Settings: Device".into(), hint: "Settings".into(), ic: &IC_DEVICE, act: PaletteAct::Setting(SettingsSubTab::Device) },
        PaletteItem { id: "s-safe".into(), label: "Settings: Safety".into(), hint: "Settings".into(), ic: &IC_SHIELD, act: PaletteAct::Setting(SettingsSubTab::Safety) },
        PaletteItem { id: "s-ready".into(), label: "Settings: Readiness".into(), hint: "Settings".into(), ic: &IC_SETTINGS, act: PaletteAct::Setting(SettingsSubTab::Readiness) },
        PaletteItem { id: "s-about".into(), label: "Settings: About".into(), hint: "Settings".into(), ic: &IC_INFO, act: PaletteAct::Setting(SettingsSubTab::About) },
    ];
    if caps.desktop_overlay_hud {
        all.insert(1, PaletteItem {
            id: "hud-tog".into(),
            label: if s.hud_hidden { "Show HUD overlay" } else { "Hide HUD overlay" }.into(),
            hint: "Action".into(),
            ic: &IC_HUD,
            act: PaletteAct::ToggleHud,
        });
    } else if caps.android_floating_bubble {
        all.insert(1, PaletteItem {
            id: "bub-tog".into(),
            label: if s.bubble_active { "Hide Floating Bubble" } else { "Show Floating Bubble" }.into(),
            hint: "Action".into(),
            ic: &IC_HUD,
            act: PaletteAct::ToggleHud,
        });
    }
    for sess in s.sessions.iter().take(6) {
        all.push(PaletteItem {
            id: format!("sess-{}", sess.id),
            label: sess.title.clone(),
            hint: "Session".into(),
            ic: &IC_CHAT,
            act: PaletteAct::Session(sess.id.clone()),
        });
    }
    all.into_iter()
        .filter(|it| {
            needle.is_empty()
                || it.label.to_ascii_lowercase().contains(&needle)
                || it.hint.to_ascii_lowercase().contains(&needle)
                || match it.act {
                    PaletteAct::Setting(sub) => sub.matches_query(&it.label, &needle),
                    _ => false,
                }
        })
        .take(10)
        .collect()
}

fn run_action(st: &mut DesktopState, act: PaletteAct) {
    st.palette_open = false;
    st.palette_query.clear();
    match act {
        PaletteAct::Tab(t) => st.active_tab = t,
        PaletteAct::Setting(sub) => {
            st.active_tab = ActiveTab::Settings;
            st.settings_tab = sub;
            if sub == SettingsSubTab::Readiness {
                st.readiness_loading = true;
                st.send_rpc(RpcCmd::CheckReadiness { refresh: false });
            } else if sub == SettingsSubTab::About {
                st.send_rpc(RpcCmd::GetSystemInfo);
            } else if sub == SettingsSubTab::Safety {
                st.send_rpc(RpcCmd::GetAppConfig);
            }
        }
        PaletteAct::NewChat => {
            st.clear_active_session();
            st.active_tab = ActiveTab::Chat;
            st.chat_mode = "chat".into();
            st.send_rpc(RpcCmd::NewSession { project_id: st.active_project_id.clone() });
        }
        PaletteAct::ToggleHud => {
            let caps = PlatformCapabilities::current();
            if caps.android_floating_bubble {
                let next = !st.bubble_active;
                let cmd = if next { "bubble_start" } else { "bubble_stop" };
                let pay = serde_json::json!({
                    "endpoint": st.prefs.endpoint,
                    "token": st.prefs.token,
                    "runtime": st.prefs.default_agent,
                }).to_string();
                if crate::android_jni::dispatch_android_cmd(cmd, &pay) {
                    st.bubble_active = next;
                }
            } else if caps.desktop_overlay_hud {
                st.send_rpc(RpcCmd::ToggleHud);
            }
        }
        PaletteAct::LiveToggle => {
            if st.live_running { st.send_rpc(RpcCmd::LiveStop); } else { st.send_rpc(RpcCmd::LiveStart); }
        }
        PaletteAct::Theme(mode) => {
            st.prefs.theme = mode.into();
            st.prefs.save();
        }
        PaletteAct::Session(id) => st.send_rpc(RpcCmd::SwitchSession(id)),
    }
}

pub fn render_palette(s: &DesktopState, window_w: f32, ui_ctx: UiContext) -> El {
    let items = build_items(s, &s.palette_query.text);
    let compact = ui_ctx.size_class == WindowSizeClass::Compact;
    let card_w = if window_w > 0.0 { (window_w - 24.0).clamp(260.0, 520.0) } else { 520.0 };
    let mut list = col().w_full().gap(2.0).px(8.0).py(8.0);
    if items.is_empty() {
        list = list.child(el().px(10.0).py(16.0).center().child(lbl("No matching commands", 12.5, muted())));
    } else {
        for (i, it) in items.into_iter().enumerate() {
            let act = it.act;
            list = list.child(
                row()
                    .key(format!("pal-{}", it.id))
                    .role("button")
                    .w_full()
                    .h(if compact { 44.0 } else { 38.0 })
                    .px(10.0)
                    .gap(10.0)
                    .radius(8.0)
                    .fill(if i == 0 { surface_alt() } else { surface() })
                    .center_y()
                    .child(icon(it.ic, 15.5).color(muted()))
                    .child(lbl_b(it.label, 13.0, text_col()).grow(1.0))
                    .child(lbl(it.hint, 11.0, muted()))
                    .on_press(move |st: &mut DesktopState| run_action(st, match &act {
                        PaletteAct::Tab(t) => PaletteAct::Tab(t.clone()),
                        PaletteAct::Setting(sub) => PaletteAct::Setting(*sub),
                        PaletteAct::NewChat => PaletteAct::NewChat,
                        PaletteAct::ToggleHud => PaletteAct::ToggleHud,
                        PaletteAct::LiveToggle => PaletteAct::LiveToggle,
                        PaletteAct::Theme(m) => PaletteAct::Theme(m),
                        PaletteAct::Session(id) => PaletteAct::Session(id.clone()),
                    })),
            );
        }
    }

    let modal = col()
        .key("palette-card")
        .w(card_w)
        .max_w(520.0)
        .radius(14.0)
        .fill(surface())
        .border(1.0, divider())
        .child(
            row().w_full().h(48.0).px(14.0).gap(10.0).center_y()
                .child(icon(&IC_SEARCH, 16.0).color(muted()))
                .child(
                    text_input(&s.palette_query, rune::tok::type_::BODY)
                        .key("palette-input").single_line().py(6.0)
                        .label("Command palette")
                        .placeholder("Jump to tabs, settings, sessions, actions…", muted())
                        .color(text_col()).grow(1.0)
                        .on_edit(|st: &mut DesktopState| &mut st.palette_query)
                        .on_submit(|st: &mut DesktopState, _| {
                            if let Some(first) = build_items(st, &st.palette_query.text).into_iter().next() {
                                run_action(st, first.act);
                            }
                        }),
                )
                .child(
                    el().key("palette-close").role("button").w(26.0).h(26.0).radius(7.0)
                        .fill(search_bg()).center().child(icon(&IC_CLOSE, 13.0).color(muted()))
                        .on_press(|st: &mut DesktopState| { st.palette_open = false; }),
                ),
        )
        .child(el().w_full().h(1.0).fill(divider()))
        .child(list);

    el().key("palette-backdrop")
        .w_full()
        .h_full()
        .px(12.0)
        .fill(rune::Color::BLACK.alpha(0.42))
        .center()
        .pt(if compact { 24.0 } else { 80.0 })
        .child(modal)
        .on_press(|st: &mut DesktopState| { st.palette_open = false; })
}
