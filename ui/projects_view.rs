//! Projects view with centered 720 px rail, flat hairline rows, Edit support (`update_project`),
//! and press-to-arm Delete confirmation.

use rune::{El, ScrollSpec, TextEdit, col, el, row};

use crate::components::{
    PAGE_PAD, confirm_pill, content_rail, empty_state, group_heading, page_header,
    segmented_groove, segmented_item, settings_group, settings_row, status_badge, tone_ok,
};
use crate::icons::{IC_EDIT, IC_FOLDER, IC_FOLDER_OPEN};
use crate::models::ActiveTab;
use crate::rpc::RpcCmd;
use crate::state::{AGENTS, DesktopState};
use crate::theme::{
    IC_BACK, accent, bg, icon_btn, input_box, muted, primary_pill, secondary_pill, surface_alt, text_col,
};

pub fn render_projects_view(s: &DesktopState) -> El {
    let mut inner = col().w_full().gap(16.0).child(
        row().w_full().center_y().gap(10.0)
            .child(icon_btn("proj-back", &IC_BACK, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                st.active_tab = ActiveTab::Chat;
            }))
            .child(el().grow(1.0).min_w(0.0).child(page_header(
                "Projects",
                None,
                vec![primary_pill("proj-toggle-new", if s.proj_form_open { "Cancel" } else { "+ New project" })
                    .on_press(|st: &mut DesktopState| {
                        st.proj_form_open = !st.proj_form_open;
                        if !st.proj_form_open {
                            st.proj_edit_id = None;
                            st.proj_name.clear();
                            st.proj_cwd.clear();
                            st.proj_inst.clear();
                        }
                    })],
            ))),
    );

    if s.proj_form_open {
        let is_edit = s.proj_edit_id.is_some();
        let ag_seg = segmented_groove(
            AGENTS.iter().map(|&ag| {
                let v = ag.to_string();
                segmented_item(format!("pag-{ag}"), ag, s.proj_agent == ag).on_press(move |st: &mut DesktopState| {
                    st.proj_agent = v.clone();
                })
            }).collect(),
        );
        inner = inner.child(
            col().w_full().child(group_heading(if is_edit { "Edit Project" } else { "Create Project" })).child(settings_group(vec![
                settings_row(None, None, "Project name", "Shown in sidebar and composer chip", muted(), el().w(260.0).child(
                    input_box(&s.proj_name, "proj-name-in", "Project name", "Name")
                        .on_edit(|st: &mut DesktopState| &mut st.proj_name),
                )),
                settings_row(None, None, "Folder", "Working directory passed to agents", muted(), row().gap(6.0).center_y()
                    .child(el().w(220.0).child(
                        input_box(&s.proj_cwd, "proj-cwd-in", "Folder", "~/projects/my-app")
                            .on_edit(|st: &mut DesktopState| &mut st.proj_cwd),
                    ))
                    .child(secondary_pill("proj-pick-cwd", "Browse", text_col()).on_press(|st: &mut DesktopState| {
                        let cur = st.proj_cwd.text.clone();
                        crate::file_picker::open_picker(st, crate::ui_overlays::FilePickerMode::Folder, "proj_cwd", Some(&cur));
                    }))),
                settings_row(None, None, "Instructions", "Optional system instructions for turns", muted(), el().w(260.0).child(
                    input_box(&s.proj_inst, "proj-inst-in", "Instructions", "Optional")
                        .on_edit(|st: &mut DesktopState| &mut st.proj_inst),
                )),
                settings_row(None, None, "Default agent", "Used automatically inside this project", muted(), ag_seg),
                settings_row(None, None, "", "", muted(), row().gap(8.0).child(
                    primary_pill("proj-save", if is_edit { "Save changes" } else { "Create" }).on_press(|st: &mut DesktopState| {
                        let name = st.proj_name.text.trim().to_string();
                        if name.is_empty() {
                            st.show_toast("Project name required");
                            return;
                        }
                        let cwd = st.proj_cwd.text.trim().to_string();
                        let inst = st.proj_inst.text.trim().to_string();
                        let ag = st.proj_agent.clone();
                        if let Some(eid) = st.proj_edit_id.take() {
                            st.send_rpc(RpcCmd::UpdateProject { id: eid, name, cwd, instructions: inst, agent: ag });
                        } else {
                            st.send_rpc(RpcCmd::CreateProject { name, cwd, instructions: inst, agent: ag });
                        }
                        st.proj_form_open = false;
                        st.proj_name.clear();
                        st.proj_cwd.clear();
                        st.proj_inst.clear();
                    }),
                )),
            ])),
        );
    }

    if s.projects.is_empty() {
        inner = inner.child(empty_state(
            &IC_FOLDER_OPEN,
            "No projects yet",
            "Create a project to scope chats, working directories, and agent instructions.",
            Some(primary_pill("proj-empty-new", "+ New project").on_press(|st: &mut DesktopState| {
                st.proj_edit_id = None;
                st.proj_form_open = true;
            })),
        ));
    } else {
        let rows: Vec<El> = s.projects.iter().map(|p| {
            let pid_open = p.id.clone();
            let pid_del = p.id.clone();
            let arm_id = format!("proj-del-{}", p.id);
            let armed = s.confirm_state.is_armed(&arm_id, s.now);
            let p_clone = p.clone();
            let active = p.id == s.active_project_id;
            let sub = format!("{} · {} · {} chats", p.cwd, p.default_agent, p.session_count);
            settings_row(
                Some(format!("proj-row-{}", p.id)),
                Some(&IC_FOLDER),
                p.name.clone(),
                sub,
                muted(),
                row().center_y().gap(6.0)
                    .child(if active { status_badge("Active", accent(), surface_alt()) } else { status_badge(p.default_agent.clone(), muted(), tone_ok()) })
                    .child(secondary_pill(format!("proj-open-{}", p.id), "Use", text_col()).on_press(move |st: &mut DesktopState| {
                        st.active_project_id = pid_open.clone();
                        st.active_tab = ActiveTab::Chat;
                        st.chat_mode = "chat".into();
                    }))
                    .child(el().key(format!("proj-edit-{}", p.id)).role("button").w(30.0).h(30.0).radius(8.0)
                        .fill(surface_alt()).center().child(rune::icon(&IC_EDIT, 14.0).color(text_col()))
                        .on_press(move |st: &mut DesktopState| {
                            st.proj_edit_id = Some(p_clone.id.clone());
                            st.proj_name = TextEdit::new(&p_clone.name);
                            st.proj_cwd = TextEdit::new(&p_clone.cwd);
                            st.proj_inst = TextEdit::new(&p_clone.instructions);
                            st.proj_agent = p_clone.default_agent.clone();
                            st.proj_form_open = true;
                        }))
                    .child(confirm_pill(format!("proj-del-btn-{}", p.id), "Delete", "Confirm?", armed).on_press(
                        move |st: &mut DesktopState, tx: &mut rune::Tx| {
                            if st.confirm_state.press(&arm_id, st.now, tx) {
                                st.send_rpc(RpcCmd::DeleteProject(pid_del.clone()));
                            }
                        },
                    )),
            )
        }).collect();
        inner = inner.child(settings_group(rows));
    }

    col()
        .key("projects-scroll")
        .w_full()
        .h_full()
        .fill(bg())
        .scroll(ScrollSpec { stick_bottom: false })
        .child(el().w_full().padding(PAGE_PAD).child(content_rail(inner)))
}
