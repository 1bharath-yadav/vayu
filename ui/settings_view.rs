//! Two-pane flat-hairline Settings shell (left icon nav + keyword search + divider groups
//! + `API keys ↗` footer; right centered 720 px rail). Collapses to a compact top strip `< 760 px`.

use rune::{El, Icon, ScrollSpec, col, el, icon, row, text_input};

use crate::components::{
    PAGE_PAD, content_rail,
};
use crate::icons::{
    IC_AGENTS, IC_BACK, IC_CHECK_CIRCLE, IC_DEVICE, IC_EXTERNAL,
    IC_INFO, IC_KEY, IC_KEYBOARD, IC_LIVE, IC_SEARCH, IC_SETUP, IC_SHIELD, IC_SWARM,
    IC_THEME, IC_VOICE,
};
use crate::models::{ActiveTab, SettingsSubTab};
use crate::rpc::RpcCmd;
use crate::settings_agents::render_agents;
use crate::settings_live::{render_api_keys_pane, render_live};
use crate::settings_setup::render_setup;
use crate::settings_swarm::render_swarm;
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
        "AI & Voice",
        &[
            NavSpec { tab: SettingsSubTab::Voice, label: "Voice & Audio", ic: &IC_VOICE },
            NavSpec { tab: SettingsSubTab::Live, label: "Live Providers", ic: &IC_LIVE },
            NavSpec { tab: SettingsSubTab::Agents, label: "Agents", ic: &IC_AGENTS },
            NavSpec { tab: SettingsSubTab::Swarm, label: "Swarm", ic: &IC_SWARM },
        ],
    ),
    (
        "System",
        &[
            NavSpec { tab: SettingsSubTab::Device, label: "Device & Daemon", ic: &IC_DEVICE },
            NavSpec { tab: SettingsSubTab::Safety, label: "Safety & Gate", ic: &IC_SHIELD },
            NavSpec { tab: SettingsSubTab::Setup, label: "Setup & Models", ic: &IC_SETUP },
            NavSpec { tab: SettingsSubTab::Readiness, label: "Readiness", ic: &IC_CHECK_CIRCLE },
            NavSpec { tab: SettingsSubTab::About, label: "About", ic: &IC_INFO },
        ],
    ),
];

fn active_subtab(s: &DesktopState) -> SettingsSubTab {
    if s.settings_tab == SettingsSubTab::Home {
        SettingsSubTab::Appearance
    } else {
        s.settings_tab
    }
}

fn select_tab(st: &mut DesktopState, tab: SettingsSubTab) {
    st.settings_tab = tab;
    match tab {
        SettingsSubTab::Readiness => {
            st.readiness_loading = true;
            st.send_rpc(RpcCmd::CheckReadiness { refresh: false });
        }
        SettingsSubTab::About => st.send_rpc(RpcCmd::GetSystemInfo),
        SettingsSubTab::Safety => st.send_rpc(RpcCmd::GetAppConfig),
        SettingsSubTab::Live | SettingsSubTab::ApiKeys => st.send_rpc(RpcCmd::GetLiveConfig),
        SettingsSubTab::Device => st.send_rpc(RpcCmd::GetArtifactStorage),
        _ => {}
    }
}

fn render_nav_sidebar(s: &DesktopState, active: SettingsSubTab) -> El {
    let q = s.settings_search.text.trim().to_string();
    let mut first_match = None;
    let mut nav_col = col().w_full().gap(2.0);
    let mut shown_groups = 0usize;
    for (group_title, items) in NAV_GROUPS {
        let matched: Vec<&NavSpec> = items.iter().filter(|n| n.tab.matches_query(n.label, &q)).collect();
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
        .child(lbl_b("API keys", 12.8, if active == SettingsSubTab::ApiKeys { white() } else { text_col() }).grow(1.0))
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
                        .child(nav_col),
                )
                .child(el().w_full().h(1.0).fill(divider()))
                .child(api_footer),
        )
        .child(el().w(1.0).h_full().fill(divider()))
}

fn render_compact_strip(active: SettingsSubTab) -> El {
    let mut strip = row().w_full().flex_wrap().gap(4.0).px(14.0).py(10.0).fill(drawer_bg()).center_y();
    strip = strip.child(
        el().key("settings-back-app-c").role("button").w(28.0).h(28.0).radius(7.0)
            .fill(surface_alt()).center()
            .child(icon(&IC_BACK, 14.0).color(text_col()))
            .on_press(|st: &mut DesktopState| { st.active_tab = ActiveTab::Chat; }),
    );
    for (_, items) in NAV_GROUPS {
        for n in *items {
            let is_on = n.tab == active;
            let dest = n.tab;
            strip = strip.child(
                row()
                    .key(format!("scnav-{}", n.label))
                    .role("button")
                    .px(9.0)
                    .py(5.0)
                    .gap(5.0)
                    .radius(7.0)
                    .fill(if is_on { surface_alt() } else { drawer_bg() })
                    .center_y()
                    .child(icon(n.ic, 13.5).color(if is_on { white() } else { muted() }))
                    .child(lbl_b(n.label, 11.5, if is_on { white() } else { muted() }))
                    .on_press(move |st: &mut DesktopState| select_tab(st, dest)),
            );
        }
    }
    let is_keys = active == SettingsSubTab::ApiKeys;
    strip = strip.child(
        row()
            .key("scnav-api-keys")
            .role("button")
            .px(9.0)
            .py(5.0)
            .gap(5.0)
            .radius(7.0)
            .fill(if is_keys { surface_alt() } else { drawer_bg() })
            .center_y()
            .child(icon(&IC_KEY, 13.5).color(if is_keys { white() } else { muted() }))
            .child(lbl_b("API keys", 11.5, if is_keys { white() } else { muted() }))
            .on_press(|st: &mut DesktopState| select_tab(st, SettingsSubTab::ApiKeys)),
    );
    col().w_full().child(strip).child(el().w_full().h(1.0).fill(divider()))
}

use crate::settings_panes::{
    render_about, render_appearance, render_device, render_readiness, render_safety, render_shortcuts,
};

pub fn render_settings_view(s: &DesktopState, window_w: f32) -> El {
    let active = active_subtab(s);
    let compact = window_w > 0.0 && window_w < 760.0;

    let pane_inner = match active {
        SettingsSubTab::Home | SettingsSubTab::Appearance => render_appearance(s),
        SettingsSubTab::Shortcuts => render_shortcuts(s),
        SettingsSubTab::Voice => render_voice(s),
        SettingsSubTab::Live => render_live(s),
        SettingsSubTab::ApiKeys => render_api_keys_pane(s),
        SettingsSubTab::Agents => render_agents(s),
        SettingsSubTab::Swarm => render_swarm(s),
        SettingsSubTab::Device => render_device(s),
        SettingsSubTab::Safety => render_safety(s),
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
        .child(el().w_full().padding(PAGE_PAD).child(content_rail(pane_inner)));

    if compact {
        col().w_full().h_full().fill(bg()).child(render_compact_strip(active)).child(right_scroll)
    } else {
        row().w_full().h_full().fill(bg()).child(render_nav_sidebar(s, active)).child(right_scroll)
    }
}
