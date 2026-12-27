//! Settings → Setup & Models view powered by shared `ops/models.json` catalog
//! with flat hairline rows, borderless tinted badges, and consistent header actions.

use rune::{El, col, el, row};

use crate::components::{
    group_heading, page_header, segmented_groove, segmented_item, settings_group, settings_row,
    status_badge, tone_ok, tone_warn,
};
use crate::icons::{IC_DEVICE, IC_SETUP};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{accent, amber, green, mint, muted, primary_pill, red, secondary_pill, surface_alt, text_col};

fn status_action(id: &str, installed: bool, has_cmd: bool, installing: bool) -> El {
    if installed {
        status_badge("Installed", green(), tone_ok())
    } else if installing {
        status_badge("Installing…", mint(), tone_ok())
    } else if has_cmd {
        let key = format!("cat-inst-{id}");
        let item_id = id.to_string();
        primary_pill(key, "Install").on_press(move |st: &mut DesktopState| {
            st.send_rpc(RpcCmd::InstallCatalogItem(item_id.clone()));
            st.show_toast(format!("Installing {item_id}…"));
        })
    } else {
        status_badge("Manual", muted(), surface_alt())
    }
}

pub fn render_setup(s: &DesktopState) -> El {
    let filters = [("all", "All"), ("Inferences", "Inferences"), ("Tools", "Tools"), ("Agents", "Agents"), ("Models", "Models")];
    let filter_seg = segmented_groove(
        filters.into_iter().map(|(k, label)| {
            let v = k.to_string();
            segmented_item(format!("sf-{k}"), label, s.setup_filter == k).on_press(move |st: &mut DesktopState| {
                st.setup_filter = v.clone();
            })
        }).collect(),
    );

    let inst_rt = s.catalog.runtimes.iter().filter(|r| r.installed).count();
    let inst_mod = s.catalog.models.iter().filter(|m| m.installed).count();
    let plat = if s.catalog.platform.is_empty() { std::env::consts::OS } else { &s.catalog.platform };

    let mut body = col()
        .w_full()
        .gap(16.0)
        .child(page_header(
            "Setup & Models",
            Some("Curated runtimes, agents, and local weights from shared ops/models.json"),
            vec![
                status_badge("ops/models.json", accent(), tone_warn()),
                secondary_pill("setup-sync", "Refresh", text_col()).on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::GetCatalog);
                    st.send_rpc(RpcCmd::SyncAll);
                    st.show_toast("Refreshing platform catalog");
                }),
            ],
        ))
        .child(settings_group(vec![
            settings_row(
                None,
                Some(&IC_DEVICE),
                format!("{plat} · {}", std::env::consts::ARCH),
                format!("{} runtimes installed · {} models installed", format!("{inst_rt}/{}", s.catalog.runtimes.len()), format!("{inst_mod}/{}", s.catalog.models.len())),
                muted(),
                if !s.catalog.models_dir.is_empty() {
                    status_badge(s.catalog.models_dir.clone(), muted(), surface_alt())
                } else {
                    el()
                },
            ),
        ]))
        .child(row().w_full().child(filter_seg));

    if let Some(j) = &s.active_job && j.artifact_id == "catalog" {
        let color = if j.status == "done" { mint() } else if j.status == "running" { green() } else { red() };
        body = body.child(settings_group(vec![
            settings_row(None, Some(&IC_SETUP), format!("{} · {}", j.label, j.status), j.status_line.clone(), color, el()),
        ]));
    }

    if s.setup_filter != "Models" {
        let rts: Vec<_> = s.catalog.runtimes.iter()
            .filter(|r| s.setup_filter == "all" || r.group.eq_ignore_ascii_case(&s.setup_filter))
            .collect();
        let rows: Vec<El> = if rts.is_empty() {
            vec![settings_row(
                None,
                Some(&IC_SETUP),
                if s.online { "No runtimes in this filter" } else { "Daemon offline" },
                if s.online { "Switch filter to see other catalog entries." } else { "Connect to daemon to inspect installed runtimes and models." },
                if s.online { muted() } else { amber() },
                el(),
            )]
        } else {
            rts.into_iter().map(|r| {
                let busy = s.active_job.as_ref().is_some_and(|j| j.artifact_id == "catalog" && j.action_id == r.id && j.status == "running");
                let badge = if r.recommended {
                    row().center_y().gap(6.0)
                        .child(status_badge("Recommended", accent(), tone_warn()))
                        .child(status_action(&r.id, r.installed, r.install_cmd.is_some(), busy))
                } else {
                    status_action(&r.id, r.installed, r.install_cmd.is_some(), busy)
                };
                settings_row(
                    None,
                    None,
                    r.title.clone(),
                    format!("{} · {} · {} · {}", r.badge, r.group, r.kind, r.size),
                    muted(),
                    badge,
                )
            }).collect()
        };
        body = body.child(col().w_full().child(group_heading("Runtimes & Agents")).child(settings_group(rows)));
    }

    if s.setup_filter == "all" || s.setup_filter == "Models" {
        let rows: Vec<El> = if s.catalog.models.is_empty() {
            vec![settings_row(
                None,
                Some(&IC_SETUP),
                "No models loaded yet",
                "Click Refresh to load curated models for this platform.",
                muted(),
                el(),
            )]
        } else {
            s.catalog.models.iter().map(|m| {
                let busy = s.active_job.as_ref().is_some_and(|j| j.artifact_id == "catalog" && j.action_id == m.id && j.status == "running");
                let badge = if m.recommended {
                    row().center_y().gap(6.0)
                        .child(status_badge("Recommended", accent(), tone_warn()))
                        .child(status_action(&m.id, m.installed, m.install_cmd.is_some(), busy))
                } else {
                    status_action(&m.id, m.installed, m.install_cmd.is_some(), busy)
                };
                settings_row(
                    None,
                    None,
                    m.label.clone(),
                    format!("{} · {} · {}", m.runtime, m.kind.to_uppercase(), m.size),
                    muted(),
                    badge,
                )
            }).collect()
        };
        body = body.child(col().w_full().child(group_heading("Local Models")).child(settings_group(rows)));
    }

    body
}
