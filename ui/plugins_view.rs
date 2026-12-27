//! Plugins & Skills view with centered 720 px rail, sliding switches, and press-to-arm delete.

use rune::{El, ScrollSpec, col, el, icon, row};

use crate::components::{
    PAGE_PAD, confirm_pill, content_rail, empty_state, group_heading, page_header, settings_group,
    settings_row, status_badge, switch_control, tone_ok,
};
use crate::icons::{IC_PLUGINS, IC_SEARCH};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::models::ActiveTab;
use crate::theme::{
    IC_BACK, bg, divider, green, icon_btn, input_box, multiline_input, muted, primary_pill,
    search_bg, surface_alt, text_col,
};

pub fn render_plugins_view(s: &DesktopState) -> El {
    let q = s.skill_filter.text.trim().to_lowercase();
    let enabled_n = s.skills.iter().filter(|sk| sk.enabled).count();
    let mut inner = col().w_full().gap(16.0).child(
        row().w_full().center_y().gap(10.0)
            .child(icon_btn("plug-back", &IC_BACK, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                st.active_tab = ActiveTab::Chat;
            }))
            .child(el().grow(1.0).min_w(0.0).child(page_header(
                "Plugins",
                None,
                vec![
                    status_badge(format!("{enabled_n} enabled"), green(), tone_ok()),
                    primary_pill("skill-toggle-imp", if s.skill_import_open { "Cancel" } else { "+ Import skill" })
                        .on_press(|st: &mut DesktopState| { st.skill_import_open = !st.skill_import_open; }),
                ],
            ))),
    );

    if s.skill_import_open {
        inner = inner.child(
            col().w_full().child(group_heading("Import Skill")).child(settings_group(vec![
                settings_row(None, None, "Skill ID", "Unique slug identifier", muted(), el().w(240.0).child(
                    input_box(&s.skill_id_in, "sk-id", "Skill ID", "my-skill")
                        .on_edit(|st: &mut DesktopState| &mut st.skill_id_in),
                )),
                settings_row(None, None, "Display name", "Human-readable title", muted(), el().w(240.0).child(
                    input_box(&s.skill_name_in, "sk-name", "Name", "My Skill")
                        .on_edit(|st: &mut DesktopState| &mut st.skill_name_in),
                )),
                settings_row(None, None, "Description", "When agents should activate this skill", muted(), el().w(280.0).child(
                    input_box(&s.skill_desc_in, "sk-desc", "Description", "Short summary")
                        .on_edit(|st: &mut DesktopState| &mut st.skill_desc_in),
                )),
                col().w_full().py(10.0).gap(6.0)
                    .child(crate::theme::lbl_b("SKILL.md content", 12.8, text_col()))
                    .child(multiline_input(&s.skill_body_in, "sk-body", "Content", "Instructions for the agent…")
                        .on_edit(|st: &mut DesktopState| &mut st.skill_body_in)),
                row().w_full().py(8.0).child(el().grow(1.0)).child(
                    primary_pill("sk-save", "Install skill").on_press(|st: &mut DesktopState| {
                        let id = st.skill_id_in.text.trim().to_string();
                        let name = st.skill_name_in.text.trim().to_string();
                        if id.is_empty() || name.is_empty() {
                            st.show_toast("Skill ID and Name required");
                            return;
                        }
                        st.send_rpc(RpcCmd::InstallSkill {
                            id,
                            name,
                            description: st.skill_desc_in.text.trim().to_string(),
                            content: st.skill_body_in.text.clone(),
                        });
                        st.skill_import_open = false;
                        st.skill_id_in.clear();
                        st.skill_name_in.clear();
                        st.skill_desc_in.clear();
                        st.skill_body_in.clear();
                    }),
                ),
            ])),
        );
    }

    let search = row().w_full().h(36.0).px(12.0).gap(8.0).radius(10.0)
        .fill(search_bg()).border(1.0, divider()).center_y()
        .child(icon(&IC_SEARCH, 15.0).color(muted()))
        .child(
            rune::text_input(&s.skill_filter, rune::tok::type_::BODY)
                .key("skill-search").single_line().py(5.0)
                .label("Filter skills").placeholder("Filter skills…", muted())
                .color(text_col()).grow(1.0)
                .on_edit(|st: &mut DesktopState| &mut st.skill_filter),
        );
    inner = inner.child(search);

    let filtered: Vec<_> = s.skills.iter()
        .filter(|sk| q.is_empty() || sk.name.to_lowercase().contains(&q) || sk.description.to_lowercase().contains(&q))
        .collect();

    if filtered.is_empty() {
        inner = inner.child(empty_state(
            &IC_PLUGINS,
            "No skills found",
            if q.is_empty() { "Connect to daemon or import a custom SKILL.md bundle." } else { "Try a different filter term." },
            None,
        ));
    } else {
        let rows: Vec<El> = filtered.into_iter().map(|sk| {
            let sid_tog = sk.id.clone();
            let sid_del = sk.id.clone();
            let next_en = !sk.enabled;
            let arm_id = format!("sk-del-{}", sk.id);
            let armed = s.confirm_state.is_armed(&arm_id, s.now);
            let can_del = sk.source != "builtin";
            let mut right = row().center_y().gap(8.0)
                .child(status_badge(sk.tier.clone(), muted(), surface_alt()));
            if can_del {
                right = right.child(confirm_pill(format!("sk-del-btn-{}", sk.id), "Delete", "Confirm?", armed).on_press(
                    move |st: &mut DesktopState, tx: &mut rune::Tx| {
                        if st.confirm_state.press(&arm_id, st.now, tx) {
                            st.send_rpc(RpcCmd::DeleteSkill(sid_del.clone()));
                        }
                    },
                ));
            }
            right = right.child(
                el().key(format!("sk-tog-{}", sk.id)).role("switch").child(switch_control(sk.enabled, false))
                    .on_press(move |st: &mut DesktopState| {
                        st.send_rpc(RpcCmd::ToggleSkill { id: sid_tog.clone(), enabled: next_en });
                    }),
            );
            settings_row(
                Some(format!("sk-row-{}", sk.id)),
                Some(&IC_PLUGINS),
                sk.name.clone(),
                sk.description.clone(),
                muted(),
                right,
            )
        }).collect();
        inner = inner.child(settings_group(rows));
    }

    col()
        .key("plugins-scroll")
        .w_full()
        .h_full()
        .fill(bg())
        .scroll(ScrollSpec { stick_bottom: false })
        .child(el().w_full().padding(PAGE_PAD).child(content_rail(inner)))
}
