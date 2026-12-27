//! Left warm-charcoal sidebar matching Android drawer (`#111111`) 1:1.

use rune::{El, Icon, ScrollSpec, col, el, icon, row, text_input};

use crate::models::ActiveTab;
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, border, drawer_bg, green, IC_ARTIFACTS, IC_CHAT, IC_FOLDER, IC_NEW, IC_PIN, IC_PLUGINS,
    IC_SEARCH, IC_SETTINGS, mint, muted, nav_inactive, red, search_bg, surface_alt, text_col, white,
    hairline, icon_btn, status_dot,
};

fn nav_row(key: &str, ic: &'static Icon, label: &str, active: bool, target: ActiveTab) -> El {
    let fg = if active { white() } else { nav_inactive() };
    row()
        .key(key.to_string())
        .role("button")
        .w_full()
        .h(38.0)
        .px(10.0)
        .gap(10.0)
        .radius(10.0)
        .fill(if active { surface_alt() } else { drawer_bg() })
        .center_y()
        .child(icon(ic, 17.0).color(fg))
        .child(crate::theme::lbl_b(label, 13.5, if active { white() } else { text_col() }))
        .on_press(move |s: &mut DesktopState| {
            s.active_tab = target.clone();
            if matches!(target, ActiveTab::Settings) {
                s.settings_tab = crate::models::SettingsSubTab::Home;
            }
            if matches!(target, ActiveTab::Artifacts) && s.artifacts.is_empty() {
                s.send_rpc(RpcCmd::SyncAll);
            }
        })
}

pub fn render_sidebar(s: &DesktopState) -> El {
    let q = s.search_input.text.trim().to_lowercase();
    let mut recents = col().w_full().gap(2.0);
    for sess in s.sessions.iter().filter(|x| q.is_empty() || x.title.to_lowercase().contains(&q)).take(25) {
        let sid = sess.id.clone();
        let del_id = sess.id.clone();
        let active = sid == s.active_session_id && s.active_tab == ActiveTab::Chat;
        recents = recents.child(
            row()
                .key(format!("sess-{sid}"))
                .w_full()
                .h(34.0)
                .px(10.0)
                .radius(8.0)
                .fill(if active { surface_alt() } else { drawer_bg() })
                .center_y()
                .gap(6.0)
                .child(if sess.pinned { icon(&IC_PIN, 11.0).color(accent()) } else { el() })
                .child(if sess.has_memory { status_dot(mint(), 5.0) } else { el() })
                .child({
                    let max_chars = if sess.pinned || sess.has_memory { 16 } else { 19 };
                    let short = if sess.title.chars().count() > max_chars {
                        let cut: String = sess.title.chars().take(max_chars.saturating_sub(1)).collect();
                        format!("{}…", cut.trim_end())
                    } else {
                        sess.title.clone()
                    };
                    el().role("button")
                        .grow(1.0)
                        .min_w(0.0)
                        .child(crate::theme::lbl(short, 12.5, if active { white() } else { text_col() }))
                        .on_press(move |st: &mut DesktopState| {
                            st.send_rpc(RpcCmd::SwitchSession(sid.clone()));
                        })
                })
                .child(crate::theme::lbl(format!("{}", sess.turns), 10.5, muted()))
                .child(
                    el().key(format!("sess-del-{del_id}"))
                        .role("button")
                        .px(5.0)
                        .py(2.0)
                        .child(crate::theme::lbl("×", 13.0, muted()))
                        .on_press(move |st: &mut DesktopState| {
                            st.send_rpc(RpcCmd::DeleteSession(del_id.clone()));
                        }),
                ),
        );
    }
    if s.sessions.is_empty() {
        recents = recents.child(el().px(10.0).py(8.0).child(crate::theme::lbl("No saved sessions yet", 12.0, muted())));
    }

    let search = row()
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(8.0)
        .radius(10.0)
        .fill(search_bg())
        .center_y()
        .child(icon(&IC_SEARCH, 15.0).color(muted()))
        .child(
            text_input(&s.search_input, rune::tok::type_::BODY)
                .key("drawer-search").single_line().py(7.0)
                .label("Search chats")
                .placeholder("Search chats…", muted())
                .color(text_col())
                .grow(1.0)
                .on_edit(|st: &mut DesktopState| &mut st.search_input),
        );

    col()
        .key("sidebar")
        .w(248.0)
        .h_full()
        .fill(drawer_bg())
        .border(1.0, border())
        .padding(12.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(crate::theme::lbl_b("Vayu", 18.0, white()).grow(1.0))
                .child(
                    icon_btn("sb-new-chat", &IC_NEW, 32.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                        st.clear_active_session();
                        st.active_tab = ActiveTab::Chat;
                        st.chat_mode = "chat".into();
                        st.send_rpc(RpcCmd::NewSession { project_id: st.active_project_id.clone() });
                    }),
                ),
        )
        .child(search)
        .child(
            col()
                .w_full()
                .gap(3.0)
                .child(nav_row("nav-chat", &IC_CHAT, "Chat", s.active_tab == ActiveTab::Chat, ActiveTab::Chat))
                .child(nav_row("nav-proj", &IC_FOLDER, "Projects", s.active_tab == ActiveTab::Projects, ActiveTab::Projects))
                .child(nav_row("nav-plug", &IC_PLUGINS, "Plugins", s.active_tab == ActiveTab::Plugins, ActiveTab::Plugins))
                .child(nav_row("nav-art", &IC_ARTIFACTS, "Artifacts", s.active_tab == ActiveTab::Artifacts, ActiveTab::Artifacts)),
        )
        .child(hairline())
        .child(el().px(10.0).child(crate::theme::lbl_b("RECENTS", 10.5, muted())))
        .child(
            col()
                .key("drawer-recents")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(recents),
        )
        .child(hairline())
        .child(
            row()
                .key("nav-settings")
                .role("button")
                .w_full()
                .h(40.0)
                .px(10.0)
                .gap(10.0)
                .radius(10.0)
                .fill(if s.active_tab == ActiveTab::Settings { surface_alt() } else { drawer_bg() })
                .center_y()
                .child(icon(&IC_SETTINGS, 17.0).color(if s.active_tab == ActiveTab::Settings { white() } else { nav_inactive() }))
                .child(crate::theme::lbl_b("Settings", 13.5, text_col()).grow(1.0))
                .child(status_dot(if s.online { green() } else { red() }, 8.0))
                .on_press(|st: &mut DesktopState| {
                    st.active_tab = ActiveTab::Settings;
                    st.settings_tab = crate::models::SettingsSubTab::Home;
                }),
        )
}
