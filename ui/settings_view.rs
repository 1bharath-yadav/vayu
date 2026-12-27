//! Warm-charcoal Settings Home + Device & Daemon + sub-view router matching Android 1:1.

use rune::{El, ScrollSpec, col, el, icon, row};

use crate::models::{ActiveTab, SettingsSubTab};
use crate::rpc::RpcCmd;
use crate::settings_agents::render_agents;
use crate::settings_live::render_live;
use crate::settings_setup::render_setup;
use crate::settings_swarm::render_swarm;
use crate::settings_voice::render_voice;
use crate::state::DesktopState;
use crate::theme::{
    accent, bg, border, green, IC_BACK, IC_CHEVRON, muted, red, surface, surface_alt, text_col, white,
    card, chip_row, icon_btn, input_box, kv_row, lbl, lbl_b, pill_badge, primary_pill,
    secondary_pill, section_label, setting_section, status_dot, tab_chip,
};

fn sub_row(key: &str, title: &str, sub: &str, meta: &str, dest: SettingsSubTab) -> El {
    row().key(key.to_string()).role("button").w_full().padding(14.0).radius(14.0)
        .fill(surface()).border(1.0, border()).center_y().gap(10.0)
        .child(
            col().grow(1.0).min_w(0.0).gap(2.0)
                .child(lbl_b(title, 14.5, white()))
                .child(lbl(sub, 12.0, muted())),
        )
        .child(if !meta.is_empty() { pill_badge(meta, muted(), surface_alt()) } else { el() })
        .child(icon(&IC_CHEVRON, 16.0).color(muted()))
        .on_press(move |st: &mut DesktopState| {
            st.settings_tab = dest.clone();
            if matches!(dest, SettingsSubTab::Setup | SettingsSubTab::Voice | SettingsSubTab::Agents)
                && st.catalog.runtimes.is_empty()
            {
                st.send_rpc(RpcCmd::GetCatalog);
            }
            if matches!(dest, SettingsSubTab::Agents) { st.sync_agent_edits(); }
            if matches!(dest, SettingsSubTab::Swarm) { st.sync_swarm_edits(); }
        })
}

fn render_home(s: &DesktopState) -> El {
    let inst_rt = s.catalog.runtimes.iter().filter(|r| r.installed).count();
    let inst_mod = s.catalog.models.iter().filter(|m| m.installed).count();
    let skills_on = s.skills.iter().filter(|sk| sk.enabled).count();
    let fm_role = s.swarm_config.get("role").and_then(|v| v.as_str()).unwrap_or("firstmate");
    let daemon_lbl = if s.online { &s.voice_state } else { "Offline" };

    col().w_full().gap(10.0)
        .child(setting_section("Preferences"))
        .child(sub_row("set-voice", "Voice & Audio", "Speech, TTS, language & VAD", &format!("{} · {}", s.prefs.stt_provider, s.prefs.voice_lang), SettingsSubTab::Voice))
        .child(sub_row("set-live", "Live Providers", "Gemini Live, streaming & API keys", s.live_config.get("model").and_then(|v| v.as_str()).unwrap_or("gemini-4-live"), SettingsSubTab::Live))
        .child(sub_row("set-agents", "Agents", "Default agent & CLI flags", &s.prefs.default_agent, SettingsSubTab::Agents))
        .child(sub_row("set-swarm", "Swarm (Firstmate)", "Orchestrator, capacity & dispatch profiles", fm_role, SettingsSubTab::Swarm))
        .child(
            row().key("set-plugins-nav").role("button").w_full().padding(14.0).radius(14.0)
                .fill(surface()).border(1.0, border()).center_y().gap(10.0)
                .child(
                    col().grow(1.0).gap(2.0)
                        .child(lbl_b("Plugins & Skills", 14.5, white()))
                        .child(lbl("Built-in and imported skills", 12.0, muted())),
                )
                .child(pill_badge(format!("{skills_on} on"), muted(), surface_alt()))
                .child(icon(&IC_CHEVRON, 16.0).color(muted()))
                .on_press(|st: &mut DesktopState| { st.active_tab = ActiveTab::Plugins; }),
        )
        .child(setting_section("System"))
        .child(sub_row("set-device", "Device & Daemon", "Endpoint, output folder & HUD overlay", daemon_lbl, SettingsSubTab::Device))
        .child(sub_row("set-setup", "Setup & Models", "Curated runtimes, agents & local weights", &format!("{inst_rt} · {inst_mod}"), SettingsSubTab::Setup))
        .child(setting_section("App"))
        .child(
            card()
                .child(
                    row().w_full().center_y().gap(10.0)
                        .child(
                            col().grow(1.0).gap(2.0)
                                .child(lbl_b("Theme", 14.0, white()))
                                .child(lbl("Choose System, Black (dark), or White (light)", 11.8, muted())),
                        ),
                )
                .child({
                    let cur = s.prefs.theme.to_ascii_lowercase();
                    let mut r = chip_row();
                    for (id, label) in [("system", "System"), ("black", "Black"), ("white", "White")] {
                        let active = cur == id || (id == "system" && cur.is_empty());
                        let v = id.to_string();
                        r = r.child(tab_chip(format!("theme-{id}"), label, active).on_press(
                            move |st: &mut DesktopState| {
                                st.prefs.theme = v.clone();
                                st.prefs.save();
                            },
                        ));
                    }
                    r
                }),
        )
        .child(
            card().child(
                row().w_full().center_y().gap(10.0)
                    .child(
                        col().grow(1.0).gap(2.0)
                            .child(lbl_b("Overlay HUD", 14.0, white()))
                            .child(lbl(if s.hud_hidden { "Hidden · floating voice/swarm strip" } else { "Visible · floating voice/swarm strip" }, 11.8, muted())),
                    )
                    .child(secondary_pill("set-toggle-hud", if s.hud_hidden { "Show HUD" } else { "Hide HUD" }, accent()).on_press(|st: &mut DesktopState| {
                        st.send_rpc(RpcCmd::ToggleHud);
                    })),
            ),
        )
}

fn render_device(s: &DesktopState) -> El {
    col().w_full().gap(12.0)
        .child(
            card()
                .child(
                    row().w_full().center_y().gap(8.0)
                        .child(status_dot(if s.online { green() } else { red() }, 9.0))
                        .child(lbl_b(if s.online { "Daemon Online" } else { "Daemon Offline" }, 15.0, white()).grow(1.0))
                        .child(secondary_pill("dev-hud", if s.hud_hidden { "Show HUD" } else { "Hide HUD" }, text_col()).on_press(|st: &mut DesktopState| {
                            st.send_rpc(RpcCmd::ToggleHud);
                        }))
                        .child(secondary_pill("dev-reconnect", "Reconnect", text_col()).on_press(|st: &mut DesktopState| {
                            st.send_rpc(RpcCmd::SyncAll);
                        })),
                )
                .child(kv_row("Status", s.status_note.clone()))
                .child(kv_row("Platform", format!("{} · {}", std::env::consts::OS, std::env::consts::ARCH)))
                .child(section_label("ENDPOINT"))
                .child(
                    input_box(&s.cfg_endpoint, "dev-ep", "Endpoint", "127.0.0.1:7878")
                        .on_edit(|st: &mut DesktopState| &mut st.cfg_endpoint),
                )
                .child(section_label("TOKEN (OPTIONAL)"))
                .child(
                    input_box(&s.cfg_token, "dev-tok", "Token", "Bearer token")
                        .on_edit(|st: &mut DesktopState| &mut st.cfg_token),
                )
                .child(section_label("DEFAULT OUTPUT FOLDER"))
                .child(
                    row().w_full().gap(8.0).center_y()
                        .child(
                            input_box(&s.cfg_outdir, "dev-out", "Output folder", "~/Downloads/Vayu")
                                .grow(1.0)
                                .on_edit(|st: &mut DesktopState| &mut st.cfg_outdir),
                        )
                        .child(secondary_pill("dev-pick-out", "Folder", text_col()).on_press(|st: &mut DesktopState| {
                            st.send_rpc(RpcCmd::PickFolder { target: "cfg_outdir".into() });
                        })),
                )
                .child(
                    row().w_full().pt(4.0)
                        .child(primary_pill("dev-save", "Save & connect").on_press(|st: &mut DesktopState| {
                            st.prefs.endpoint = st.cfg_endpoint.text.trim().to_string();
                            st.prefs.token = st.cfg_token.text.trim().to_string();
                            st.prefs.output_dir = st.cfg_outdir.text.trim().to_string();
                            st.output_dir_edit = rune::TextEdit::new(&st.prefs.output_dir);
                            st.prefs.save();
                            st.send_rpc(RpcCmd::SyncAll);
                            st.show_toast("Saved daemon settings");
                        })),
                ),
        )
}

pub fn render_settings_view(s: &DesktopState) -> El {
    let title = match s.settings_tab {
        SettingsSubTab::Home => "Settings",
        SettingsSubTab::Voice => "Voice & Audio",
        SettingsSubTab::Live => "Live Providers",
        SettingsSubTab::Agents => "Agents",
        SettingsSubTab::Swarm => "Swarm",
        SettingsSubTab::Device => "Device & Daemon",
        SettingsSubTab::Setup => "Setup & Models",
    };
    let mut body = col().w_full().gap(14.0).padding(24.0).child(
        row().w_full().center_y().gap(10.0)
            .child(if s.settings_tab != SettingsSubTab::Home {
                icon_btn("set-back", &IC_BACK, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                    st.settings_tab = SettingsSubTab::Home;
                })
            } else {
                el()
            })
            .child(lbl_b(title, 24.0, white()).grow(1.0)),
    );
    body = body.child(match s.settings_tab {
        SettingsSubTab::Home => render_home(s),
        SettingsSubTab::Voice => render_voice(s),
        SettingsSubTab::Live => render_live(s),
        SettingsSubTab::Agents => render_agents(s),
        SettingsSubTab::Swarm => render_swarm(s),
        SettingsSubTab::Device => render_device(s),
        SettingsSubTab::Setup => render_setup(s),
    });

    col().key("settings-scroll").w_full().h_full().fill(bg()).scroll(ScrollSpec { stick_bottom: false }).child(body)
}
