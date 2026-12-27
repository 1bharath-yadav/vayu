//! Left warm-charcoal/warm-alabaster sidebar with flush right hairline (no 4-sided box border),
//! separated Pinned/Recents groups, press-to-arm delete, and `Ctrl+K` quick jump pill.

use rune::{El, Icon, ScrollSpec, col, el, icon, row, text_input};

use crate::components::confirm_pill;
use crate::icons::{
    IC_ARTIFACTS, IC_CHAT, IC_COMMAND, IC_FOLDER, IC_NEW, IC_PIN, IC_PLUGINS, IC_SEARCH,
    IC_SETTINGS,
};
use crate::models::{ActiveTab, SessionItem, SettingsSubTab};
use crate::platform_ui::UiContext;
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, divider, drawer_bg, green, icon_btn, lbl, lbl_b, mint, muted, nav_inactive, red,
    search_bg, status_dot, surface_alt, text_col, white,
};

fn nav_row(key: &str, ic: &'static Icon, label: &str, active: bool, target: ActiveTab, ui_ctx: UiContext) -> El {
    let fg = if active { white() } else { nav_inactive() };
    let close_on_tap = ui_ctx.metrics.use_single_pane_settings;
    let h = if ui_ctx.metrics.use_single_pane_settings { ui_ctx.metrics.min_tap_height } else { 36.0 };
    row()
        .key(key.to_string())
        .role("button")
        .w_full()
        .h(h)
        .px(10.0)
        .gap(10.0)
        .radius(8.0)
        .fill(if active { surface_alt() } else { drawer_bg() })
        .center_y()
        .child(icon(ic, 16.5).color(fg))
        .child(lbl_b(label, if close_on_tap { 14.5 } else { 13.2 }, if active { white() } else { text_col() }))
        .on_press(move |s: &mut DesktopState| {
            s.active_tab = target.clone();
            if close_on_tap {
                s.sidebar_open = false;
            }
            if matches!(target, ActiveTab::Settings) {
                s.settings_tab = if close_on_tap { SettingsSubTab::Home } else { SettingsSubTab::Appearance };
            }
            if matches!(target, ActiveTab::Artifacts) {
                if s.artifacts.is_empty() {
                    s.send_rpc(RpcCmd::SyncAll);
                } else {
                    s.send_rpc(RpcCmd::ListJobs);
                }
            }
        })
}

fn session_row(s: &DesktopState, sess: &SessionItem) -> El {
    let sid = sess.id.clone();
    let del_id = sess.id.clone();
    let arm_key = format!("sess-del-{}", sess.id);
    let armed = s.confirm_state.is_armed(&arm_key, s.now);
    let active = sid == s.active_session_id && s.active_tab == ActiveTab::Chat;
    let max_chars = if armed { 11 } else if sess.has_memory { 18 } else { 20 };
    let short = if sess.title.chars().count() > max_chars {
        let cut: String = sess.title.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    } else {
        sess.title.clone()
    };

    row()
        .key(format!("sess-{sid}"))
        .w_full()
        .h(32.0)
        .px(8.0)
        .radius(8.0)
        .fill(if active { surface_alt() } else { drawer_bg() })
        .center_y()
        .gap(6.0)
        .child(if sess.has_memory { status_dot(mint(), 5.0) } else { el() })
        .child(
            el().role("button")
                .grow(1.0)
                .min_w(0.0)
                .child(lbl(short, 12.5, if active { white() } else { text_col() }))
                .on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SwitchSession(sid.clone()));
                }),
        )
        .child(if armed {
            confirm_pill(format!("sess-del-btn-{del_id}"), "×", "Del?", true).on_press(
                move |st: &mut DesktopState, tx: &mut rune::Tx| {
                    if st.confirm_state.press(&arm_key, st.now, tx) {
                        st.send_rpc(RpcCmd::DeleteSession(del_id.clone()));
                    }
                },
            )
        } else {
            row().center_y().gap(4.0)
                .child(lbl(format!("{}", sess.turns), 10.5, muted()))
                .child(
                    el().key(format!("sess-del-btn-{del_id}"))
                        .role("button")
                        .px(4.0)
                        .py(2.0)
                        .child(lbl("×", 12.5, muted()))
                        .on_press(move |st: &mut DesktopState, tx: &mut rune::Tx| {
                            if st.confirm_state.press(&arm_key, st.now, tx) {
                                st.send_rpc(RpcCmd::DeleteSession(del_id.clone()));
                            }
                        }),
                )
        })
}

pub fn render_sidebar(s: &DesktopState, ui_ctx: UiContext) -> El {
    let single = ui_ctx.metrics.use_single_pane_settings;
    let q = s.search_input.text.trim().to_lowercase();
    let matches: Vec<&SessionItem> = s
        .sessions
        .iter()
        .filter(|x| q.is_empty() || x.title.to_lowercase().contains(&q))
        .take(30)
        .collect();
    let pinned: Vec<&SessionItem> = matches.iter().copied().filter(|x| x.pinned).collect();
    let recents: Vec<&SessionItem> = matches.iter().copied().filter(|x| !x.pinned).collect();

    let mut list = col().w_full().gap(2.0);
    if !pinned.is_empty() {
        list = list.child(
            row().px(8.0).pt(2.0).pb(4.0).gap(5.0).center_y()
                .child(icon(&IC_PIN, 11.0).color(accent()))
                .child(lbl_b("PINNED", 10.2, muted())),
        );
        for sess in pinned {
            list = list.child(session_row(s, sess));
        }
        list = list.child(el().h(8.0));
    }
    list = list.child(el().px(8.0).pt(2.0).pb(4.0).child(lbl_b("RECENTS", 10.2, muted())));
    for sess in recents {
        list = list.child(session_row(s, sess));
    }
    if matches.is_empty() {
        list = list.child(el().px(8.0).py(8.0).child(lbl(
            if q.is_empty() { "No saved sessions yet" } else { "No matching chats" },
            12.0,
            muted(),
        )));
    }

    let search = row()
        .w_full()
        .h(34.0)
        .px(10.0)
        .gap(7.0)
        .radius(8.0)
        .fill(search_bg())
        .center_y()
        .child(icon(&IC_SEARCH, 14.0).color(muted()))
        .child(
            text_input(&s.search_input, rune::tok::type_::BODY)
                .key("drawer-search")
                .single_line()
                .py(5.0)
                .label("Search chats")
                .placeholder("Search chats…", muted())
                .color(text_col())
                .grow(1.0)
                .on_edit(|st: &mut DesktopState| &mut st.search_input)
                .on_submit(|st: &mut DesktopState, _| {
                    let query = st.search_input.text.trim().to_string();
                    st.send_rpc(RpcCmd::SearchSessions(query));
                }),
        );

    let mut quick_jump = row()
        .key("sb-palette")
        .role("button")
        .w_full()
        .h(if single { 44.0 } else { 32.0 })
        .px(10.0)
        .gap(7.0)
        .radius(8.0)
        .fill(surface_alt())
        .center_y()
        .child(icon(&IC_COMMAND, 13.5).color(muted()))
        .child(lbl("Quick jump…", if single { 13.5 } else { 12.0 }, muted()).grow(1.0));
    if ui_ctx.metrics.show_shortcut_hints {
        quick_jump = quick_jump.child(lbl_b("Ctrl+K", 10.2, muted()));
    }
    let quick_jump = quick_jump.on_press(move |st: &mut DesktopState| {
        st.palette_open = true;
        st.palette_query.clear();
        if single {
            st.sidebar_open = false;
        }
    });

    // Flush right hairline only — no 4-sided box border double-seam.
    row()
        .key("sidebar")
        .w(244.0)
        .h_full()
        .fill(drawer_bg())
        .child(
            col()
                .grow(1.0)
                .h_full()
                .padding(12.0)
                .gap(9.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(lbl_b("Vayu", 18.0, white()).grow(1.0))
                        .child(
                            icon_btn("sb-new-chat", &IC_NEW, if single { 40.0 } else { 32.0 }, surface_alt(), text_col()).on_press(move |st: &mut DesktopState| {
                                st.clear_active_session();
                                st.active_tab = ActiveTab::Chat;
                                st.chat_mode = "chat".into();
                                if single {
                                    st.sidebar_open = false;
                                }
                                st.send_rpc(RpcCmd::NewSession { project_id: st.active_project_id.clone() });
                            }),
                        ),
                )
                .child(search)
                .child(quick_jump)
                .child(
                    col()
                        .w_full()
                        .gap(2.0)
                        .child(nav_row("nav-chat", &IC_CHAT, "Chat", s.active_tab == ActiveTab::Chat, ActiveTab::Chat, ui_ctx))
                        .child(nav_row("nav-proj", &IC_FOLDER, "Projects", s.active_tab == ActiveTab::Projects, ActiveTab::Projects, ui_ctx))
                        .child(nav_row("nav-plug", &IC_PLUGINS, "Plugins", s.active_tab == ActiveTab::Plugins, ActiveTab::Plugins, ui_ctx))
                        .child(nav_row("nav-art", &IC_ARTIFACTS, "Artifacts", s.active_tab == ActiveTab::Artifacts, ActiveTab::Artifacts, ui_ctx)),
                )
                .child(el().w_full().h(1.0).fill(divider()))
                .child(
                    col()
                        .key("drawer-recents")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .scroll(ScrollSpec { stick_bottom: false })
                        .child(list),
                )
                .child(el().w_full().h(1.0).fill(divider()))
                .child(
                    row()
                        .key("nav-settings")
                        .role("button")
                        .w_full()
                        .h(if single { ui_ctx.metrics.min_tap_height } else { 38.0 })
                        .px(10.0)
                        .gap(10.0)
                        .radius(8.0)
                        .fill(if s.active_tab == ActiveTab::Settings { surface_alt() } else { drawer_bg() })
                        .center_y()
                        .child(icon(&IC_SETTINGS, 16.5).color(if s.active_tab == ActiveTab::Settings { white() } else { nav_inactive() }))
                        .child(lbl_b("Settings", if single { 14.5 } else { 13.2 }, text_col()).grow(1.0))
                        .child(status_dot(if s.online { green() } else { red() }, 8.0))
                        .on_press(move |st: &mut DesktopState| {
                            st.active_tab = ActiveTab::Settings;
                            if single {
                                st.sidebar_open = false;
                                st.settings_tab = SettingsSubTab::Home;
                            } else {
                                st.settings_tab = SettingsSubTab::Appearance;
                            }
                        }),
                ),
        )
        .child(el().w(1.0).h_full().fill(divider()))
}
