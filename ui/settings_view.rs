//! Two-pane flat-hairline Settings shell (left icon nav + keyword search + divider groups
//! + `API keys ↗` footer; right centered 720 px rail). Collapses to a compact top strip `< 760 px`.

use rune::{El, Icon, ScrollSpec, col, el, icon, row, text_input};
use serde_json::{Value, json};

use crate::components::{
    PAGE_PAD, confirm_pill, content_rail, group_heading, page_header, segmented_groove,
    segmented_item, settings_group, settings_row, settings_switch_row, shortcut_pill, status_badge,
    tone_bad, tone_ok, tone_warn,
};
use crate::icons::{
    IC_AGENTS, IC_ALERT, IC_BACK, IC_CHECK_CIRCLE, IC_COPY, IC_DEVICE, IC_EXTERNAL, IC_HUD,
    IC_INFO, IC_KEY, IC_KEYBOARD, IC_LIVE, IC_POWER, IC_SEARCH, IC_SETUP, IC_SHIELD, IC_SWARM,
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
    accent, bg, divider, drawer_bg, green, input_box, lbl, lbl_b, muted, primary_pill, red,
    search_bg, secondary_pill, status_dot, surface_alt, text_col, white,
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

fn render_appearance(s: &DesktopState) -> El {
    let cur = s.prefs.theme.to_ascii_lowercase();
    let theme_seg = segmented_groove(
        [("system", "System"), ("black", "Black"), ("white", "White")]
            .into_iter()
            .map(|(id, label)| {
                let active = cur == id || (id == "system" && cur.is_empty());
                let v = id.to_string();
                segmented_item(format!("theme-{id}"), label, active).on_press(move |st: &mut DesktopState| {
                    st.prefs.theme = v.clone();
                    st.prefs.save();
                })
            })
            .collect(),
    );

    col()
        .w_full()
        .gap(18.0)
        .child(page_header("Appearance", Some("Theme, floating HUD overlay, and window tray behavior"), Vec::new()))
        .child(
            col().w_full().child(group_heading("Interface")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_THEME),
                    "Theme",
                    "Match system appearance or force Black / White",
                    muted(),
                    theme_seg,
                ),
                settings_switch_row(
                    "app-hud-visible",
                    Some(&IC_HUD),
                    "Overlay HUD",
                    if s.hud_hidden { "Hidden · floating voice & swarm strip" } else { "Visible · draggable orb & status pill" },
                    !s.hud_hidden,
                    false,
                )
                .on_press(|st: &mut DesktopState| st.send_rpc(RpcCmd::ToggleHud)),
                settings_switch_row(
                    "app-close-tray",
                    Some(&IC_POWER),
                    "Keep running in tray",
                    "Closing the main window keeps the HUD overlay active",
                    s.prefs.close_to_tray,
                    false,
                )
                .on_press(|st: &mut DesktopState| {
                    st.prefs.close_to_tray = !st.prefs.close_to_tray;
                    st.prefs.save();
                }),
            ])),
        )
}

fn render_shortcuts(s: &DesktopState) -> El {
    let quick = if s.prefs.quick_entry_shortcut.is_empty() { "Not set" } else { &s.prefs.quick_entry_shortcut };
    let dict = if s.prefs.dictation_shortcut.is_empty() { "Not set" } else { &s.prefs.dictation_shortcut };

    col()
        .w_full()
        .gap(18.0)
        .child(page_header("Shortcuts", Some("Desktop keybinds stored locally (bind matching keys in Hyprland/OS settings)"), Vec::new()))
        .child(
            col().w_full().child(group_heading("Global hotkeys")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_KEYBOARD),
                    "Quick Entry",
                    "Focus Vayu chat composer from anywhere",
                    muted(),
                    shortcut_pill("sc-quick-pill", quick, (!s.prefs.quick_entry_shortcut.is_empty()).then(|| "sc-quick-clr".into()))
                        .on_press(|st: &mut DesktopState| {
                            st.prefs.quick_entry_shortcut.clear();
                            st.shortcut_quick_in.clear();
                            st.prefs.save();
                        }),
                ),
                settings_row(
                    None,
                    Some(&IC_VOICE),
                    "Dictation",
                    "Toggle push-to-talk speech capture",
                    muted(),
                    shortcut_pill("sc-dict-pill", dict, (!s.prefs.dictation_shortcut.is_empty()).then(|| "sc-dict-clr".into()))
                        .on_press(|st: &mut DesktopState| {
                            st.prefs.dictation_shortcut.clear();
                            st.shortcut_dict_in.clear();
                            st.prefs.save();
                        }),
                ),
                settings_row(
                    None,
                    Some(&IC_SEARCH),
                    "Command Palette",
                    "Jump across tabs, settings, and sessions",
                    muted(),
                    shortcut_pill("sc-palette-pill", "Ctrl+K", None),
                ),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Customize bindings")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "Quick Entry chord",
                    "Example: Super+Alt+V",
                    muted(),
                    el().w(180.0).child(
                        input_box(&s.shortcut_quick_in, "sc-quick-in", "Quick Entry", "Super+Alt+V")
                            .on_edit(|st: &mut DesktopState| &mut st.shortcut_quick_in),
                    ),
                ),
                settings_row(
                    None,
                    None,
                    "Dictation chord",
                    "Example: Super+Alt+Space",
                    muted(),
                    el().w(180.0).child(
                        input_box(&s.shortcut_dict_in, "sc-dict-in", "Dictation", "Super+Alt+Space")
                            .on_edit(|st: &mut DesktopState| &mut st.shortcut_dict_in),
                    ),
                ),
            ])),
        )
        .child(
            row().w_full().child(el().grow(1.0)).child(
                primary_pill("sc-save", "Save shortcuts").on_press(|st: &mut DesktopState| {
                    st.prefs.quick_entry_shortcut = st.shortcut_quick_in.text.trim().to_string();
                    st.prefs.dictation_shortcut = st.shortcut_dict_in.text.trim().to_string();
                    st.prefs.save();
                    st.show_toast("Shortcuts saved");
                }),
            ),
        )
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.1} GB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

fn render_device(s: &DesktopState) -> El {
    let total_bytes = s.artifact_storage.get("total_bytes").and_then(Value::as_u64).unwrap_or(0);
    let armed_clean = s.confirm_state.is_armed("clean-storage", s.now);
    col()
        .w_full()
        .gap(18.0)
        .child(page_header(
            "Device & Daemon",
            Some("Local or remote daemon connection, output folder, and artifact cache"),
            vec![
                status_badge(
                    if s.online { "Online" } else { "Offline" },
                    if s.online { green() } else { red() },
                    if s.online { tone_ok() } else { tone_bad() },
                ),
                secondary_pill("dev-reconnect", "Reconnect", text_col()).on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SyncAll);
                }),
            ],
        ))
        .child(
            col().w_full().child(group_heading("Connection")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_DEVICE),
                    "Endpoint",
                    "TCP host:port (Unix socket is used automatically on Linux)",
                    muted(),
                    el().w(240.0).child(
                        input_box(&s.cfg_endpoint, "dev-ep", "Endpoint", "127.0.0.1:7878")
                            .on_edit(|st: &mut DesktopState| &mut st.cfg_endpoint),
                    ),
                ),
                settings_row(
                    None,
                    Some(&IC_KEY),
                    "Bearer token",
                    "Optional auth token for remote TCP daemon",
                    muted(),
                    el().w(240.0).child(
                        input_box(&s.cfg_token, "dev-tok", "Token", "Optional")
                            .on_edit(|st: &mut DesktopState| &mut st.cfg_token),
                    ),
                ),
                settings_row(
                    None,
                    None,
                    "Output folder",
                    "Default destination for downloaded media and exports",
                    muted(),
                    row().gap(6.0).center_y()
                        .child(el().w(210.0).child(
                            input_box(&s.cfg_outdir, "dev-out", "Output folder", "~/Downloads/Vayu")
                                .on_edit(|st: &mut DesktopState| &mut st.cfg_outdir),
                        ))
                        .child(secondary_pill("dev-pick-out", "Browse", text_col()).on_press(|st: &mut DesktopState| {
                            st.send_rpc(RpcCmd::PickFolder { target: "cfg_outdir".into() });
                        })),
                ),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Storage")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_SETUP),
                    "Artifact cache",
                    format!("{} used across temporary artifact files", format_bytes(total_bytes)),
                    muted(),
                    confirm_pill("dev-clean-cache", "Clean cache", "Confirm clean?", armed_clean)
                        .on_press(|st: &mut DesktopState, tx: &mut rune::Tx| {
                            if st.confirm_state.press("clean-storage", st.now, tx) {
                                st.send_rpc(RpcCmd::CleanArtifactStorage);
                            }
                        }),
                ),
            ])),
        )
        .child(
            row().w_full().child(el().grow(1.0)).child(
                primary_pill("dev-save", "Save & connect").on_press(|st: &mut DesktopState| {
                    st.prefs.endpoint = st.cfg_endpoint.text.trim().to_string();
                    st.prefs.token = st.cfg_token.text.trim().to_string();
                    st.prefs.output_dir = st.cfg_outdir.text.trim().to_string();
                    st.output_dir_edit = rune::TextEdit::new(&st.prefs.output_dir);
                    st.prefs.save();
                    st.send_rpc(RpcCmd::SyncAll);
                    st.show_toast("Saved daemon settings");
                }),
            ),
        )
}

fn render_safety(s: &DesktopState) -> El {
    let gate_mode = s.app_config.pointer("/gate/mode").and_then(Value::as_str).unwrap_or("smart");
    let strict_exit = s.app_config.pointer("/gate/strict_exit").and_then(Value::as_bool).unwrap_or(false);
    let speed = s.app_config.pointer("/execution/action_speed").and_then(Value::as_str).unwrap_or("fast");
    let full_obs = s.app_config.pointer("/observe/full_screen").and_then(Value::as_bool).unwrap_or(false);

    let gate_seg = segmented_groove(
        [("smart", "Smart"), ("strict", "Strict"), ("off", "Off")]
            .into_iter()
            .map(|(id, label)| {
                let v = id.to_string();
                segmented_item(format!("gate-{id}"), label, gate_mode == id).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SaveAppConfig(json!({ "gate": { "mode": v } })));
                })
            })
            .collect(),
    );
    let speed_seg = segmented_groove(
        [("fast", "Fast"), ("normal", "Normal"), ("safe", "Safe")]
            .into_iter()
            .map(|(id, label)| {
                let v = id.to_string();
                segmented_item(format!("speed-{id}"), label, speed == id).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SaveAppConfig(json!({ "execution": { "action_speed": v } })));
                })
            })
            .collect(),
    );

    col()
        .w_full()
        .gap(18.0)
        .child(page_header("Safety & Gate", Some("Confirmation policy, action speed, and capture defaults stored in config.toml"), Vec::new()))
        .child(
            col().w_full().child(group_heading("Action gating")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_SHIELD),
                    "Gate mode",
                    "Prompt before destructive or sensitive UI clicks",
                    muted(),
                    gate_seg,
                ),
                settings_switch_row(
                    "safe-strict-exit",
                    None,
                    "Strict exit on deny",
                    "Abort entire task when a user denies a gated action",
                    strict_exit,
                    true,
                )
                .on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SaveAppConfig(json!({ "gate": { "strict_exit": !strict_exit } })));
                }),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Execution & perception")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "Action speed",
                    "Delay pacing between synthesized clicks and keystrokes",
                    muted(),
                    speed_seg,
                ),
                settings_switch_row(
                    "safe-full-obs",
                    Some(&IC_HUD),
                    "Full-screen observe default",
                    "Capture entire display instead of focused window for `vayu observe`",
                    full_obs,
                    false,
                )
                .on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SaveAppConfig(json!({ "observe": { "full_screen": !full_obs } })));
                }),
            ])),
        )
}

fn render_readiness(s: &DesktopState) -> El {
    let checks = s.readiness.get("checks").and_then(Value::as_array).cloned().unwrap_or_default();
    let passed = s.readiness.get("passed").and_then(Value::as_u64).unwrap_or(0);
    let total = s.readiness.get("total").and_then(Value::as_u64).unwrap_or(checks.len() as u64);

    let mut rows = Vec::new();
    if checks.is_empty() {
        rows.push(settings_row(
            None,
            Some(&IC_CHECK_CIRCLE),
            if s.readiness_loading { "Probing system tools…" } else { "No readiness report loaded yet" },
            "Click Refresh to probe local binaries and API key state without blocking the daemon.",
            muted(),
            el(),
        ));
    } else {
        for c in &checks {
            let label = c.get("label").and_then(Value::as_str).unwrap_or("");
            let ok = c.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let detail = c.get("detail").and_then(Value::as_str).unwrap_or("");
            let hint = c.get("fix_hint").and_then(Value::as_str).unwrap_or("");
            let sub = if !ok && !hint.is_empty() {
                format!("{detail} · {hint}")
            } else {
                detail.to_string()
            };
            rows.push(settings_row(
                None,
                Some(if ok { &IC_CHECK_CIRCLE } else { &IC_ALERT }),
                label,
                sub,
                if ok { muted() } else { accent() },
                status_badge(
                    if ok { "Ready" } else { "Missing" },
                    if ok { green() } else { accent() },
                    if ok { tone_ok() } else { tone_warn() },
                ),
            ));
        }
    }

    col()
        .w_full()
        .gap(18.0)
        .child(page_header(
            "Readiness",
            Some("Cached system & permission checks (non-blocking 500 ms probe per tool)"),
            vec![
                if total > 0 {
                    status_badge(
                        format!("{passed}/{total} ready"),
                        if passed == total { green() } else { accent() },
                        if passed == total { tone_ok() } else { tone_warn() },
                    )
                } else {
                    el()
                },
                secondary_pill("ready-refresh", if s.readiness_loading { "Checking…" } else { "Refresh" }, text_col())
                    .on_press(|st: &mut DesktopState| {
                        st.readiness_loading = true;
                        st.send_rpc(RpcCmd::CheckReadiness { refresh: true });
                    }),
            ],
        ))
        .child(settings_group(rows))
}

fn render_about(s: &DesktopState) -> El {
    let ver = s.system_info.get("version").and_then(Value::as_str).unwrap_or(env!("CARGO_PKG_VERSION"));
    let os = s.system_info.get("os").and_then(Value::as_str).unwrap_or(std::env::consts::OS);
    let arch = s.system_info.get("arch").and_then(Value::as_str).unwrap_or(std::env::consts::ARCH);
    let cfg_p = s.system_info.get("config_path").and_then(Value::as_str).unwrap_or("~/.config/vayu/config.toml");
    let env_p = s.system_info.get("env_path").and_then(Value::as_str).unwrap_or("~/.config/vayu/env");
    let sessions = s.system_info.get("sessions_count").and_then(Value::as_u64).unwrap_or(s.sessions.len() as u64);
    let auto_sup = s.system_info.pointer("/autostart/supported").and_then(Value::as_bool).unwrap_or(false);
    let auto_on = s.system_info.pointer("/autostart/enabled").and_then(Value::as_bool).unwrap_or(false);
    let auto_state = s.system_info.pointer("/autostart/state").and_then(Value::as_str).unwrap_or("unavailable");
    let feat = s.system_info.get("features").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| "default".into());

    col()
        .w_full()
        .gap(18.0)
        .child(page_header(
            "About",
            Some("Desktop app version, daemon startup service, and redacted diagnostics"),
            vec![
                secondary_pill("about-export", "Copy diagnostics", text_col())
                    .on_press(|st: &mut DesktopState| st.send_rpc(RpcCmd::ExportDiagnostics)),
            ],
        ))
        .child(
            col().w_full().child(group_heading("Application")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_INFO),
                    "Vayu",
                    format!("Version {ver} · {os}/{arch} · features: {feat}"),
                    muted(),
                    status_badge(format!("v{ver}"), text_col(), surface_alt()),
                ),
                settings_switch_row(
                    "about-autostart",
                    Some(&IC_POWER),
                    "Run daemon on login",
                    if auto_sup {
                        format!("systemd user service ({auto_state})")
                    } else {
                        "Managed by OS startup settings on this platform".into()
                    },
                    auto_on,
                    false,
                )
                .on_press(move |st: &mut DesktopState| {
                    if auto_sup {
                        st.send_rpc(RpcCmd::SetAutostart(!auto_on));
                    } else {
                        st.show_toast("Autostart toggle is Linux systemd only");
                    }
                }),
                settings_row(
                    None,
                    Some(&IC_DEVICE),
                    "Daemon status",
                    format!("{} · {sessions} saved sessions", s.status_note),
                    muted(),
                    row().gap(6.0).center_y()
                        .child(status_dot(if s.online { green() } else { red() }, 8.0))
                        .child(lbl_b(if s.online { "Connected" } else { "Offline" }, 12.0, text_col())),
                ),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Paths & Diagnostics")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_COPY),
                    "Config file",
                    cfg_p.to_string(),
                    muted(),
                    el(),
                ),
                settings_row(
                    None,
                    Some(&IC_KEY),
                    "Secrets env file (0600)",
                    env_p.to_string(),
                    muted(),
                    el(),
                ),
            ])),
        )
}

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
