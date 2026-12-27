//! Two-pane flat-hairline Settings shell (left icon nav + keyword search + divider groups
//! + `API keys ↗` footer; right centered 720 px rail). Collapses to a compact top strip `< 760 px`.

use rune::{El, Icon, ScrollSpec, col, el, icon, row, text_input};

use crate::components::{
    content_rail, group_heading, settings_group,
};
use crate::icons::{
    IC_AGENTS, IC_BACK, IC_CHECK_CIRCLE, IC_CHEVRON, IC_DEVICE, IC_EXTERNAL,
    IC_INFO, IC_KEY, IC_KEYBOARD, IC_LIVE, IC_SEARCH, IC_SETUP, IC_SHIELD,
    IC_THEME, IC_VOICE,
};
use crate::models::{ActiveTab, SettingsSubTab};
use crate::platform_ui::{PlatformCapabilities, UiContext};
use crate::rpc::RpcCmd;
use crate::settings_live::{render_api_keys_pane, render_live};
use crate::settings_orchestration::render_orchestration;
use crate::settings_setup::render_setup;
use crate::settings_voice::render_voice;
use crate::state::DesktopState;
use crate::theme::{
    bg, divider, drawer_bg, lbl, lbl_b, muted,
    search_bg, surface_alt, text_col, white,
};

struct NavSpec {
    tab: SettingsSubTab,
    label: &'static str,
    ic: &'static Icon,
}

const NAV_GROUPS: &[(&str, &[NavSpec])] = &[
    (
        "General",
        &[
            NavSpec { tab: SettingsSubTab::Appearance, label: "Appearance", ic: &IC_THEME },
            NavSpec { tab: SettingsSubTab::Shortcuts, label: "Shortcuts", ic: &IC_KEYBOARD },
        ],
    ),
    (
        "AI",
        &[
            NavSpec { tab: SettingsSubTab::Voice, label: "Voice", ic: &IC_VOICE },
            NavSpec { tab: SettingsSubTab::Live, label: "Live", ic: &IC_LIVE },
            NavSpec { tab: SettingsSubTab::Agents, label: "Agents", ic: &IC_AGENTS },
        ],
    ),
    (
        "System",
        &[
            NavSpec { tab: SettingsSubTab::Device, label: "Device", ic: &IC_DEVICE },
            NavSpec { tab: SettingsSubTab::Safety, label: "Safety", ic: &IC_SHIELD },
            NavSpec { tab: SettingsSubTab::Setup, label: "Setup", ic: &IC_SETUP },
            NavSpec { tab: SettingsSubTab::Readiness, label: "Readiness", ic: &IC_CHECK_CIRCLE },
            NavSpec { tab: SettingsSubTab::About, label: "About", ic: &IC_INFO },
        ],
    ),
];

fn tab_allowed(tab: SettingsSubTab, caps: PlatformCapabilities) -> bool {
    match tab {
        SettingsSubTab::Shortcuts => caps.keyboard_shortcuts,
        _ => true,
    }
}

fn active_subtab(s: &DesktopState, single_pane: bool, caps: PlatformCapabilities) -> SettingsSubTab {
    let resolved = match s.settings_tab {
        SettingsSubTab::Home if !single_pane => SettingsSubTab::Appearance,
        SettingsSubTab::Swarm => SettingsSubTab::Agents,
        other => other,
    };
    if tab_allowed(resolved, caps) {
        resolved
    } else if single_pane {
        SettingsSubTab::Home
    } else {
        SettingsSubTab::Appearance
    }
}

fn select_tab(st: &mut DesktopState, tab: SettingsSubTab) {
    if tab == SettingsSubTab::Swarm {
        st.orch.subtab = "swarm".into();
        st.settings_tab = SettingsSubTab::Agents;
    } else {
        st.settings_tab = tab;
    }
    match tab {
        SettingsSubTab::Agents | SettingsSubTab::Swarm => {
            let cur = st.orch.selected_dot_id.clone();
            st.send_rpc(RpcCmd::ListDots);
            st.send_rpc(RpcCmd::GetDot(cur.clone()));
            st.send_rpc(RpcCmd::GetRouteConfig);
        }
        SettingsSubTab::Readiness => {
            st.readiness_loading = true;
            st.send_rpc(RpcCmd::CheckReadiness { refresh: false });
        }
        SettingsSubTab::Setup => {
            st.overlays.setup_page = 0;
            st.send_rpc(RpcCmd::GetSystemInfo);
            st.send_rpc(RpcCmd::GetCatalog);
        }
        SettingsSubTab::About => st.send_rpc(RpcCmd::GetSystemInfo),
        SettingsSubTab::Safety => st.send_rpc(RpcCmd::GetAppConfig),
        SettingsSubTab::Live | SettingsSubTab::ApiKeys => st.send_rpc(RpcCmd::GetLiveConfig),
        SettingsSubTab::Device => st.send_rpc(RpcCmd::GetArtifactStorage),
        _ => {}
    }
}

fn render_nav_sidebar(s: &DesktopState, active: SettingsSubTab, ctx: UiContext) -> El {
    let q = s.settings_search.text.trim().to_string();
    let mut first_match = None;
    let mut nav_col = col().w_full().gap(2.0);
    let mut shown_groups = 0usize;
    for (group_title, items) in NAV_GROUPS {
        let matched: Vec<&NavSpec> = items
            .iter()
            .filter(|n| tab_allowed(n.tab, ctx.caps) && n.tab.matches_query(n.label, &q))
            .collect();
        if matched.is_empty() {
            continue;
        }
        if first_match.is_none() {
            first_match = Some(matched[0].tab);
        }
        if shown_groups > 0 {
            nav_col = nav_col.child(el().w_full().py(6.0).child(el().w_full().h(1.0).fill(divider())));
        }
        shown_groups += 1;
        nav_col = nav_col.child(el().px(10.0).pb(4.0).pt(2.0).child(lbl_b(*group_title, 10.5, muted())));
        for n in matched {
            let is_on = n.tab == active;
            let dest = n.tab;
            nav_col = nav_col.child(
                row()
                    .key(format!("snav-{}", n.label))
                    .role("button")
                    .w_full()
                    .h(34.0)
                    .px(10.0)
                    .gap(9.0)
                    .radius(8.0)
                    .fill(if is_on { surface_alt() } else { drawer_bg() })
                    .center_y()
                    .child(icon(n.ic, 15.5).color(if is_on { white() } else { muted() }))
                    .child(lbl_b(n.label, 12.8, if is_on { white() } else { text_col() }))
                    .on_press(move |st: &mut DesktopState| select_tab(st, dest)),
            );
        }
    }
    if shown_groups == 0 {
        nav_col = nav_col.child(el().px(10.0).py(8.0).child(lbl("No matching settings", 12.0, muted())));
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
            text_input(&s.settings_search, rune::tok::type_::BODY)
                .key("settings-search")
                .single_line()
                .py(5.0)
                .label("Search settings")
                .placeholder("Search…", muted())
                .color(text_col())
                .grow(1.0)
                .on_edit(|st: &mut DesktopState| &mut st.settings_search)
                .on_submit(move |st: &mut DesktopState, _| {
                    if let Some(tab) = first_match {
                        select_tab(st, tab);
                    }
                }),
        );

    let api_footer = row()
        .key("snav-api-keys")
        .role("button")
        .w_full()
        .h(34.0)
        .px(10.0)
        .gap(9.0)
        .radius(8.0)
        .fill(if active == SettingsSubTab::ApiKeys { surface_alt() } else { drawer_bg() })
        .center_y()
        .child(icon(&IC_KEY, 15.0).color(if active == SettingsSubTab::ApiKeys { white() } else { muted() }))
        .child(lbl_b("Keys", 12.8, if active == SettingsSubTab::ApiKeys { white() } else { text_col() }).grow(1.0))
        .child(icon(&IC_EXTERNAL, 13.0).color(muted()))
        .on_press(|st: &mut DesktopState| select_tab(st, SettingsSubTab::ApiKeys));

    row()
        .w(218.0)
        .h_full()
        .fill(drawer_bg())
        .child(
            col()
                .grow(1.0)
                .h_full()
                .padding(12.0)
                .gap(10.0)
                .child(
                    row().w_full().center_y().gap(6.0).px(2.0)
                        .child(
                            el().key("settings-back-app").role("button").w(28.0).h(28.0).radius(8.0)
                                .fill(surface_alt()).center()
                                .child(icon(&IC_BACK, 15.0).color(text_col()))
                                .on_press(|st: &mut DesktopState| { st.active_tab = ActiveTab::Chat; }),
                        )
                        .child(lbl_b("Settings", 16.0, white()).grow(1.0)),
                )
                .child(search)
                .child(
                    col()
                        .key("settings-nav-scroll")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .scroll(ScrollSpec { stick_bottom: false })
                        .child(if q.is_empty() {
                            nav_col
                        } else {
                            crate::settings_search::render_results(&q, ctx, |st, tab| select_tab(st, tab))
                        }),
                )
                .child(el().w_full().h(1.0).fill(divider()))
                .child(api_footer),
        )
        .child(el().w(1.0).h_full().fill(divider()))
}

fn render_top_bar(title: &str, back_key: &'static str, to_chat: bool, ctx: UiContext) -> El {
    let btn_sz = ctx.metrics.min_tap_height.max(48.0);
    let bar = row()
        .w_full()
        .h(btn_sz + 8.0)
        .px(6.0)
        .gap(4.0)
        .fill(drawer_bg())
        .center_y()
        .child(
            el().key(back_key)
                .role("button")
                .w(btn_sz)
                .h(btn_sz)
                .radius(12.0)
                .center()
                .child(icon(&IC_BACK, 20.0).color(text_col()))
                .on_press(move |st: &mut DesktopState| {
                    if to_chat {
                        st.active_tab = ActiveTab::Chat;
                    } else {
                        st.settings_tab = SettingsSubTab::Home;
                    }
                }),
        )
        .child(lbl_b(title, 18.0, white()).grow(1.0));
    col().w_full().child(bar).child(el().w_full().h(1.0).fill(divider()))
}

fn render_category_list(s: &DesktopState, ctx: UiContext) -> El {
    let row_h = ctx.metrics.min_tap_height.max(48.0);
    let q = s.settings_search.text.trim().to_string();
    let search_bar = row()
        .grow(1.0)
        .min_w(0.0)
        .h(44.0)
        .px(12.0)
        .gap(8.0)
        .radius(10.0)
        .fill(search_bg())
        .center_y()
        .child(icon(&IC_SEARCH, 15.0).color(muted()))
        .child(
            text_input(&s.settings_search, rune::tok::type_::BODY)
                .key("settings-search-m")
                .single_line()
                .py(6.0)
                .label("Search settings")
                .placeholder("Search settings…", muted())
                .color(text_col())
                .grow(1.0)
                .on_edit(|st: &mut DesktopState| &mut st.settings_search),
        );
    let top_row = row().w_full().gap(8.0).center_y()
        .child(
            el().key("settings-list-back").role("button").w(40.0).h(40.0).radius(12.0)
                .fill(surface_alt()).center()
                .child(icon(&IC_BACK, 18.0).color(text_col()))
                .on_press(|st: &mut DesktopState| { st.active_tab = ActiveTab::Chat; }),
        )
        .child(search_bar);
    let mut body = col().w_full().gap(16.0).padding(ctx.metrics.outer_pad).child(top_row);
    if !q.is_empty() {
        body = body.child(crate::settings_search::render_results(&q, ctx, |st, tab| select_tab(st, tab)));
        return col()
            .w_full()
            .h_full()
            .fill(bg())
            .child(
                col()
                    .key("settings-list-scroll")
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .scroll(ScrollSpec { stick_bottom: false })
                    .child(body),
            );
    }
    for (group_title, items) in NAV_GROUPS {
        let rows: Vec<El> = items
            .iter()
            .filter(|n| tab_allowed(n.tab, ctx.caps))
            .map(|n| {
                let dest = n.tab;
                row()
                    .key(format!("slist-{}", n.label))
                    .role("button")
                    .w_full()
                    .h(row_h)
                    .gap(12.0)
                    .center_y()
                    .child(el().w(22.0).center().child(icon(n.ic, 18.0).color(muted())))
                    .child(lbl_b(n.label, 14.5, text_col()).grow(1.0))
                    .child(icon(&IC_CHEVRON, 16.0).color(muted()))
                    .on_press(move |st: &mut DesktopState| select_tab(st, dest))
            })
            .collect();
        if !rows.is_empty() {
            body = body.child(col().w_full().child(group_heading(*group_title)).child(settings_group(rows)));
        }
    }
    body = body.child(settings_group(vec![
        row()
            .key("slist-api-keys")
            .role("button")
            .w_full()
            .h(row_h)
            .gap(12.0)
            .center_y()
            .child(el().w(22.0).center().child(icon(&IC_KEY, 18.0).color(muted())))
            .child(lbl_b("Keys", 14.5, text_col()).grow(1.0))
            .child(icon(&IC_EXTERNAL, 15.0).color(muted()))
            .on_press(|st: &mut DesktopState| select_tab(st, SettingsSubTab::ApiKeys)),
    ]));
    col()
        .w_full()
        .h_full()
        .fill(bg())
        .child(
            col()
                .key("settings-list-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(body),
        )
}

use crate::settings_panes::{
    render_about, render_appearance, render_device, render_readiness, render_safety, render_shortcuts,
};

pub fn render_settings_view(s: &DesktopState, ctx: UiContext) -> El {
    let single_pane = ctx.metrics.use_single_pane_settings;
    let active = active_subtab(s, single_pane, ctx.caps);
    if single_pane && active == SettingsSubTab::Home {
        return render_category_list(s, ctx);
    }

    let pane_inner = match active {
        SettingsSubTab::Home | SettingsSubTab::Appearance => render_appearance(s, ctx),
        SettingsSubTab::Shortcuts => render_shortcuts(s),
        SettingsSubTab::Voice => render_voice(s, ctx),
        SettingsSubTab::Live => render_live(s),
        SettingsSubTab::ApiKeys => render_api_keys_pane(s),
        SettingsSubTab::Agents | SettingsSubTab::Swarm => render_orchestration(s),
        SettingsSubTab::Device => render_device(s, ctx),
        SettingsSubTab::Safety => render_safety(s, ctx),
        SettingsSubTab::Setup => render_setup(s),
        SettingsSubTab::Readiness => render_readiness(s),
        SettingsSubTab::About => render_about(s),
    };

    let right_scroll = col()
        .key("settings-scroll")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(bg())
        .scroll(ScrollSpec { stick_bottom: false })
        .child(el().w_full().padding(ctx.metrics.outer_pad).child(content_rail(pane_inner)));

    if single_pane {
        col()
            .w_full()
            .h_full()
            .fill(bg())
            .child(render_top_bar("Settings", "settings-back-list", false, ctx))
            .child(right_scroll)
    } else {
        row()
            .w_full()
            .h_full()
            .fill(bg())
            .child(render_nav_sidebar(s, active, ctx))
            .child(right_scroll)
    }
}
