//! Settings → Setup & Models view powered by the shared cross-platform `ops/models.json`
//! catalog (`get_catalog` / `install_catalog_item` daemon RPCs).

use rune::{El, col, el, row};

use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, amber, bg, green, mint, muted, red, surface_alt, text_col, white, card, chip_row,
    hairline, kv_row, lbl, lbl_b, pill_badge, primary_pill, secondary_pill, section_label,
    setting_section, tab_chip,
};

fn status_action(id: &str, installed: bool, has_cmd: bool, installing: bool) -> El {
    if installed {
        pill_badge("Installed", green(), bg())
    } else if installing {
        pill_badge("Installing…", mint(), surface_alt())
    } else if has_cmd {
        let item_id = id.to_string();
        primary_pill(format!("cat-inst-{id}"), "Install").on_press(move |st: &mut DesktopState| {
            st.send_rpc(RpcCmd::InstallCatalogItem(item_id.clone()));
        })
    } else {
        pill_badge("Manual", muted(), surface_alt())
    }
}

pub fn render_setup(s: &DesktopState) -> El {
    let filters = [("all", "All"), ("Inferences", "Inferences"), ("Tools", "Tools"), ("Agents", "Agents"), ("Models", "Models")];
    let mut f_row = chip_row();
    for (k, label) in filters {
        let kv = k.to_string();
        f_row = f_row.child(tab_chip(format!("set-f-{k}"), label, s.setup_filter == k).on_press(
            move |st: &mut DesktopState| { st.setup_filter = kv.clone(); },
        ));
    }

    let inst_rt = s.catalog.runtimes.iter().filter(|r| r.installed).count();
    let inst_mod = s.catalog.models.iter().filter(|m| m.installed).count();
    let env_card = card()
        .child(section_label("DESKTOP ENVIRONMENT"))
        .child(kv_row("Platform", format!("{} · {}", if s.catalog.platform.is_empty() { std::env::consts::OS } else { &s.catalog.platform }, std::env::consts::ARCH)))
        .child(kv_row("UI Runtime", "anomalyco/rune (native GPU)"))
        .child(kv_row("Installed", format!("{inst_rt}/{} runtimes · {inst_mod}/{} models", s.catalog.runtimes.len(), s.catalog.models.len())))
        .child(if !s.catalog.models_dir.is_empty() { kv_row("Models dir", s.catalog.models_dir.clone()) } else { el() })
        .child(row().w_full().gap(8.0)
            .child(primary_pill("setup-sync", "Refresh catalog").on_press(|st: &mut DesktopState| {
                st.send_rpc(RpcCmd::GetCatalog);
                st.send_rpc(RpcCmd::SyncAll);
                st.show_toast("Refreshing platform catalog");
            }))
            .child(pill_badge("Shared ops/models.json", accent(), surface_alt())));

    let mut body = col().w_full().gap(12.0).child(env_card).child(f_row);

    // Show active catalog install job when running/recent.
    if let Some(j) = &s.active_job && j.artifact_id == "catalog" {
        let color = if j.status == "done" { mint() } else if j.status == "running" { green() } else { red() };
        body = body.child(
            card().child(
                row().w_full().center_y().gap(8.0)
                    .child(lbl_b(format!("{} · {}", j.label, j.status), 13.0, color).grow(1.0))
                    .child(lbl(j.status_line.clone(), 11.5, muted())),
            ),
        );
    }

    if s.setup_filter != "Models" {
        let rts: Vec<_> = s.catalog.runtimes.iter()
            .filter(|r| s.setup_filter == "all" || r.group.eq_ignore_ascii_case(&s.setup_filter))
            .collect();
        let mut rt_card = card();
        if rts.is_empty() {
            rt_card = rt_card.child(lbl(if s.online { "No runtimes in this filter." } else { "Connect to daemon to inspect installed runtimes and models." }, 12.5, if s.online { muted() } else { amber() }));
        } else {
            for (i, r) in rts.iter().enumerate() {
                if i > 0 { rt_card = rt_card.child(hairline()); }
                rt_card = rt_card.child(
                    row().w_full().center_y().gap(10.0).py(4.0)
                        .child(
                            col().grow(1.0).min_w(0.0).gap(2.0)
                                .child(
                                    row().center_y().gap(6.0)
                                        .child(lbl_b(r.title.clone(), 13.5, white()))
                                        .child(pill_badge(r.badge.clone(), muted(), bg()))
                                        .child(if r.recommended { pill_badge("Recommended", accent(), bg()) } else { el() }),
                                )
                                .child(lbl(format!("{} · {} · {}", r.group, r.kind, r.size), 11.2, muted())),
                        )
                        .child(status_action(
                            &r.id,
                            r.installed,
                            r.install_cmd.is_some(),
                            s.active_job.as_ref().is_some_and(|j| j.artifact_id == "catalog" && j.action_id == r.id && j.status == "running"),
                        )),
                );
            }
        }
        body = body.child(setting_section("Runtimes & Agents")).child(rt_card);
    }

    if s.setup_filter == "all" || s.setup_filter == "Models" {
        let mut mod_card = card();
        if s.catalog.models.is_empty() {
            mod_card = mod_card.child(lbl("No models loaded yet — click Refresh catalog.", 12.5, muted()));
        } else {
            for (i, m) in s.catalog.models.iter().enumerate() {
                if i > 0 { mod_card = mod_card.child(hairline()); }
                mod_card = mod_card.child(
                    row().w_full().center_y().gap(10.0).py(4.0)
                        .child(
                            col().grow(1.0).min_w(0.0).gap(2.0)
                                .child(
                                    row().center_y().gap(6.0)
                                        .child(lbl_b(m.label.clone(), 13.5, white()))
                                        .child(if m.recommended { pill_badge("Recommended", accent(), bg()) } else { el() }),
                                )
                                .child(lbl(format!("{} · {} · {}", m.runtime, m.kind.to_uppercase(), m.size), 11.2, muted())),
                        )
                        .child(status_action(
                            &m.id,
                            m.installed,
                            m.install_cmd.is_some(),
                            s.active_job.as_ref().is_some_and(|j| j.artifact_id == "catalog" && j.action_id == m.id && j.status == "running"),
                        )),
                );
            }
        }
        body = body.child(setting_section("Local Models")).child(mod_card);
    }

    body.child(
        row().w_full().gap(8.0).center_y()
            .child(lbl("Catalog is curated per platform (Linux, Windows, Android) from ops/models.json.", 11.2, muted()).grow(1.0))
            .child(secondary_pill("setup-all-sync", "Sync", text_col()).on_press(|st: &mut DesktopState| {
                st.send_rpc(RpcCmd::SyncAll);
            })),
    )
}
