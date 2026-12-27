//! Plugins & Skills view (Primary + On-Demand toggles, delete, and local import).

use rune::{El, ScrollSpec, col, el, row};

use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, bg, green, muted, red, surface, white, card, input_box, multiline_input, pill_badge,
    primary_pill, secondary_pill, section_label,
};

pub fn render_plugins_view(s: &DesktopState) -> El {
    let q = s.skill_filter.text.trim().to_lowercase();
    let mut body = col().w_full().gap(12.0).padding(24.0);

    body = body.child(
        row()
            .w_full()
            .center_y()
            .gap(10.0)
            .child(crate::theme::lbl_b("Plugins & Skills", 24.0, white()).grow(1.0))
            .child(
                primary_pill("skill-toggle-imp", if s.skill_import_open { "Cancel" } else { "+ Import skill" })
                    .on_press(|st: &mut DesktopState| { st.skill_import_open = !st.skill_import_open; }),
            ),
    );

    if s.skill_import_open {
        body = body.child(
            card()
                .child(section_label("IMPORT SKILL"))
                .child(
                    input_box(&s.skill_id_in, "sk-id", "Skill ID", "my-skill")
                        .on_edit(|st: &mut DesktopState| &mut st.skill_id_in),
                )
                .child(
                    input_box(&s.skill_name_in, "sk-name", "Name", "Display name")
                        .on_edit(|st: &mut DesktopState| &mut st.skill_name_in),
                )
                .child(
                    input_box(&s.skill_desc_in, "sk-desc", "Description", "Short description")
                        .on_edit(|st: &mut DesktopState| &mut st.skill_desc_in),
                )
                .child(
                    multiline_input(&s.skill_body_in, "sk-body", "SKILL.md content", "Paste SKILL.md markdown…")
                        .on_edit(|st: &mut DesktopState| &mut st.skill_body_in),
                )
                .child(row().w_full().child(el().grow(1.0)).child(
                    primary_pill("sk-save", "Install").on_press(|st: &mut DesktopState| {
                        let id = st.skill_id_in.text.trim().to_string();
                        if id.is_empty() { st.show_toast("Skill ID required"); return; }
                        st.send_rpc(RpcCmd::InstallSkill {
                            id: id.clone(),
                            name: st.skill_name_in.text.trim().to_string(),
                            description: st.skill_desc_in.text.trim().to_string(),
                            content: st.skill_body_in.text.clone(),
                        });
                        st.skill_import_open = false;
                        st.skill_id_in.clear();
                        st.skill_name_in.clear();
                        st.skill_desc_in.clear();
                        st.skill_body_in.clear();
                    }),
                )),
        );
    }

    body = body.child(
        input_box(&s.skill_filter, "skill-search", "Filter skills", "Filter skills…")
            .fill(surface())
            .on_edit(|st: &mut DesktopState| &mut st.skill_filter),
    );

    let filtered: Vec<_> = s.skills.iter()
        .filter(|sk| q.is_empty() || sk.name.to_lowercase().contains(&q) || sk.description.to_lowercase().contains(&q))
        .collect();

    if filtered.is_empty() {
        body = body.child(card().child(crate::theme::lbl("No skills found.", 13.0, muted())));
    } else {
        for sk in filtered {
            let sid = sk.id.clone();
            let del_id = sk.id.clone();
            let next_on = !sk.enabled;
            let is_builtin = sk.source == "builtin";
            body = body.child(
                card().child(
                    row().w_full().center_y().gap(10.0)
                        .child(
                            col().grow(1.0).gap(3.0)
                                .child(
                                    row().center_y().gap(6.0)
                                        .child(crate::theme::lbl_b(sk.name.clone(), 14.5, white()))
                                        .child(pill_badge(sk.tier.clone(), if sk.tier == "primary" { accent() } else { muted() }, surface())),
                                )
                                .child(crate::theme::lbl(sk.description.clone(), 12.0, muted())),
                        )
                        .child(
                            secondary_pill(
                                format!("sk-tog-{sid}"),
                                if sk.enabled { "On" } else { "Off" },
                                if sk.enabled { green() } else { muted() },
                            )
                            .on_press(move |st: &mut DesktopState| {
                                st.send_rpc(RpcCmd::ToggleSkill { id: sid.clone(), enabled: next_on });
                            }),
                        )
                        .child(if !is_builtin {
                            secondary_pill(format!("sk-del-{del_id}"), "Delete", red())
                                .on_press(move |st: &mut DesktopState| {
                                    st.send_rpc(RpcCmd::DeleteSkill(del_id.clone()));
                                })
                        } else {
                            el()
                        }),
                ),
            );
        }
    }

    col()
        .key("plugins-scroll")
        .w_full()
        .h_full()
        .fill(bg())
        .scroll(ScrollSpec { stick_bottom: false })
        .child(body)
}
