//! Projects view matching Android (`cwd`, instructions, default agent, project-scoped chat).

use rune::{El, ScrollSpec, col, el, row};

use crate::models::ActiveTab;
use crate::rpc::RpcCmd;
use crate::state::{AGENTS, DesktopState};
use crate::theme::{
    accent, bg, muted, red, surface, text_col, white, card, chip_row, input_box, pill_badge,
    primary_pill, secondary_pill, section_label, tab_chip,
};

pub fn render_projects_view(s: &DesktopState) -> El {
    let mut body = col().w_full().gap(12.0).padding(24.0);

    body = body.child(
        row()
            .w_full()
            .center_y()
            .child(crate::theme::lbl_b("Projects", 24.0, white()).grow(1.0))
            .child(
                primary_pill("proj-toggle-new", if s.proj_form_open { "Cancel" } else { "+ New project" })
                    .on_press(|st: &mut DesktopState| { st.proj_form_open = !st.proj_form_open; }),
            ),
    );

    if s.proj_form_open {
        let mut agent_row = chip_row();
        for ag in AGENTS {
            let a = ag.to_string();
            agent_row = agent_row.child(
                tab_chip(format!("proj-ag-{ag}"), *ag, s.proj_agent == *ag)
                    .on_press(move |st: &mut DesktopState| { st.proj_agent = a.clone(); }),
            );
        }
        body = body.child(
            card()
                .child(section_label("CREATE PROJECT"))
                .child(
                    input_box(&s.proj_name, "proj-name-in", "Project name", "Name")
                        .on_edit(|st: &mut DesktopState| &mut st.proj_name),
                )
                .child(
                    row().w_full().gap(8.0).center_y()
                        .child(
                            input_box(&s.proj_cwd, "proj-cwd-in", "Folder", "~/projects/my-app")
                                .grow(1.0)
                                .on_edit(|st: &mut DesktopState| &mut st.proj_cwd),
                        )
                        .child(secondary_pill("proj-pick-cwd", "Folder", text_col()).on_press(|st: &mut DesktopState| {
                            st.send_rpc(RpcCmd::PickFolder { target: "proj_cwd".into() });
                        })),
                )
                .child(
                    input_box(&s.proj_inst, "proj-inst-in", "Instructions", "Project instructions (optional)")
                        .on_edit(|st: &mut DesktopState| &mut st.proj_inst),
                )
                .child(agent_row)
                .child(
                    row().w_full().child(el().grow(1.0)).child(
                        primary_pill("proj-save", "Create").on_press(|st: &mut DesktopState| {
                            let name = st.proj_name.text.trim().to_string();
                            let cwd = st.proj_cwd.text.trim().to_string();
                            if name.is_empty() || cwd.is_empty() {
                                st.show_toast("Name and folder are required");
                                return;
                            }
                            st.send_rpc(RpcCmd::CreateProject {
                                name,
                                cwd,
                                instructions: st.proj_inst.text.trim().to_string(),
                                agent: st.proj_agent.clone(),
                            });
                            st.proj_name.clear();
                            st.proj_cwd.clear();
                            st.proj_inst.clear();
                            st.proj_form_open = false;
                        }),
                    ),
                ),
        );
    }

    if s.projects.is_empty() {
        body = body.child(
            card().child(crate::theme::lbl("No projects yet. Create one to scope sessions and instructions to a folder.", 13.0, muted())),
        );
    } else {
        for p in &s.projects {
            let pid = p.id.clone();
            let del_id = p.id.clone();
            let agent_lbl = if p.default_agent.is_empty() { s.prefs.default_agent.clone() } else { p.default_agent.clone() };
            body = body.child(
                card()
                    .child(
                        row().w_full().center_y().gap(8.0)
                            .child(crate::theme::lbl_b(p.name.clone(), 16.0, white()).grow(1.0))
                            .child(pill_badge(agent_lbl, accent(), surface()))
                            .child(pill_badge(format!("{} chats", p.session_count), muted(), surface())),
                    )
                    .child(crate::theme::lbl(p.cwd.clone(), 12.0, muted()))
                    .child(if !p.instructions.is_empty() { crate::theme::lbl(p.instructions.clone(), 12.5, text_col()) } else { el() })
                    .child(
                        row().w_full().gap(8.0)
                            .child(primary_pill(format!("proj-open-{pid}"), "Open chat").on_press(move |st: &mut DesktopState| {
                                st.active_project_id = pid.clone();
                                st.messages.clear();
                                st.active_session_id.clear();
                                st.active_tab = ActiveTab::Chat;
                                st.chat_mode = "chat".into();
                                st.send_rpc(RpcCmd::NewSession { project_id: pid.clone() });
                            }))
                            .child(secondary_pill(format!("proj-del-{del_id}"), "Delete", red()).on_press(move |st: &mut DesktopState| {
                                st.send_rpc(RpcCmd::DeleteProject(del_id.clone()));
                            })),
                    ),
            );
        }
    }

    col()
        .key("projects-scroll")
        .w_full()
        .h_full()
        .fill(bg())
        .scroll(ScrollSpec { stick_bottom: false })
        .child(body)
}
