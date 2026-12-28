//! Anchored composer popovers (AddMenu, Project, Model, Effort, Permission, Slash, Mention).

use rune::{El, col, el, icon, row, text_input};

use crate::icons::{
    IC_CHECK, IC_CHEVRON, IC_FILE, IC_FOLDER, IC_IMAGE, IC_PLUS, IC_SEARCH, IC_SETTINGS,
    IC_TERMINAL, IC_CAMERA, agent_icon,
};
use crate::models::{ActiveTab, ComposerPopover, SettingsSubTab};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{accent, divider, lbl, lbl_b, muted, search_bg, surface, surface_alt, text_col, white};
use crate::composer::{AGENT_META, BUILTIN_SLASH, EFFORT_META, PERM_META, menu_item, option_row, popover_shell, run_slash, title_case};

pub(super) fn render_add_menu() -> El {
    popover_shell(
        248.0,
        col().w_full().gap(1.0)
            .child(menu_item("add-capture", &IC_CAMERA, "Capture screenshot", Some("PNG")).on_press(|st: &mut DesktopState| {
                st.composer_popover = ComposerPopover::None;
                st.staging_count += 1;
                st.send_rpc(RpcCmd::StageScreenCapture);
            }))
            .child(menu_item("add-img", &IC_IMAGE, "Paste clipboard image", Some("PNG")).on_press(|st: &mut DesktopState| {
                st.composer_popover = ComposerPopover::None;
                st.staging_count += 1;
                st.send_rpc(RpcCmd::StageClipboardImage);
            }))
            .child(menu_item("add-file", &IC_FILE, "Attach file…", None).on_press(|st: &mut DesktopState| {
                st.composer_popover = ComposerPopover::None;
                crate::file_picker::open_picker(st, crate::ui_overlays::FilePickerMode::File, "chat_attach", None);
            }))
            .child(menu_item("add-stage", &IC_TERMINAL, "Stage draft as file", None).on_press(|st: &mut DesktopState| {
                st.composer_popover = ComposerPopover::None;
                let txt = st.composer.text.clone();
                if txt.trim().is_empty() {
                    st.show_toast("Draft is empty");
                } else {
                    st.composer.clear();
                    st.staging_count += 1;
                    st.send_rpc(RpcCmd::StageLargeText { text: txt, name: Some("draft.txt".into()) });
                }
            })),
    )
}

pub(super) fn render_project_popover(s: &DesktopState) -> El {
    let q = s.proj_search.text.trim().to_ascii_lowercase();
    let mut rows = col().w_full().gap(1.0)
        .child(
            row().w_full().px(9.0).py(3.0).radius(8.0).fill(search_bg()).center_y().gap(6.0)
                .child(icon(&IC_SEARCH, 13.5).color(muted()))
                .child(
                    text_input(&s.proj_search, rune::tok::type_::BODY)
                        .key("proj-pop-search")
                        .py(5.0)
                        .label("Search projects")
                        .placeholder("Search projects", muted())
                        .color(text_col())
                        .grow(1.0)
                        .on_edit(|st: &mut DesktopState| &mut st.proj_search),
                ),
        )
        .child(el().h(4.0));

    let mut matched = 0usize;
    for p in &s.projects {
        if !q.is_empty() && !p.name.to_ascii_lowercase().contains(&q) {
            continue;
        }
        matched += 1;
        let pid = p.id.clone();
        let active = s.active_project_id == p.id;
        rows = rows.child(
            row().key(format!("pop-proj-{pid}")).role("button").w_full().px(10.0).py(7.5).radius(8.0).center_y().gap(9.0)
                .fill(if active { surface_alt().alpha(0.65) } else { surface() })
                .child(icon(&IC_FOLDER, 14.5).color(if active { accent() } else { muted() }))
                .child(lbl(p.name.clone(), 12.6, if active { white() } else { text_col() }).grow(1.0))
                .child(if active { icon(&IC_CHECK, 14.0).color(accent()) } else { el() })
                .on_press(move |st: &mut DesktopState| {
                    st.active_project_id = pid.clone();
                    st.composer_popover = ComposerPopover::None;
                    st.proj_search.clear();
                }),
        );
    }
    if matched == 0 {
        rows = rows.child(el().px(10.0).py(8.0).child(lbl("No matching projects", 11.8, muted())));
    }
    rows = rows
        .child(el().w_full().h(1.0).fill(divider()).my(4.0))
        .child(
            row().key("pop-proj-new").role("button").w_full().px(10.0).py(7.5).radius(8.0).center_y().gap(8.0)
                .child(icon(&IC_PLUS, 14.5).color(text_col()))
                .child(lbl_b("New project", 12.5, text_col()))
                .on_press(|st: &mut DesktopState| {
                    st.composer_popover = ComposerPopover::None;
                    st.proj_search.clear();
                    st.proj_form_open = true;
                    st.active_tab = ActiveTab::Projects;
                }),
        );
    popover_shell(236.0, rows)
}

pub(super) fn render_model_popover(s: &DesktopState) -> El {
    let cur = s.active_agent();
    let effort = title_case(&s.current_agent_effort());
    let cur_model = s.current_agent_model();
    let model_disp = if cur_model.is_empty() { "Default".to_string() } else { cur_model };
    let mut rows = col().w_full().gap(1.0);
    let has_installed = !s.installed_agents.is_empty();
    for &(id, title, desc) in AGENT_META {
        if has_installed && !s.installed_agents.iter().any(|a| a.eq_ignore_ascii_case(id)) {
            continue;
        }
        let aid = id.to_string();
        let aid_fetch = id.to_string();
        let selected = cur == id;
        rows = rows.child(
            row().key(format!("pop-ag-{id}")).role("button").w_full().px(10.0).py(8.0).radius(9.0).center_y().gap(9.0)
                .fill(if selected { surface_alt().alpha(0.55) } else { surface() })
                .child(icon(agent_icon(id), 18.0).color(if selected { white() } else { text_col() }))
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0)
                        .child(lbl_b(title.to_string(), 12.8, white()))
                        .child(lbl(desc.to_string(), 11.2, muted()).wrap().w_full()),
                )
                .child(if selected { icon(&IC_CHECK, 15.0).color(accent()) } else { el().w(15.0) })
                .on_press(move |st: &mut DesktopState| {
                    st.active_agent_override = aid.clone();
                    st.agent_models_loading = true;
                    st.send_rpc(RpcCmd::ListAgentModels(aid_fetch.clone()));
                    st.composer_popover = ComposerPopover::None;
                }),
        );
    }
    rows = rows
        .child(el().w_full().h(1.0).fill(divider()).my(3.0))
        .child(
            row().key("pop-model-open").role("button").w_full().px(10.0).py(8.0).radius(8.0).center_y().gap(8.0)
                .child(lbl_b("Model", 12.6, white()).grow(1.0))
                .child(lbl(model_disp, 11.8, muted()))
                .child(icon(&IC_CHEVRON, 14.0).color(muted()))
                .on_press(|st: &mut DesktopState| {
                    let ag = st.active_agent();
                    st.model_search.clear();
                    st.agent_models_loading = true;
                    st.send_rpc(RpcCmd::ListAgentModels(ag));
                    st.composer_popover = ComposerPopover::ModelList;
                }),
        )
        .child(
            row().key("pop-effort-open").role("button").w_full().px(10.0).py(8.0).radius(8.0).center_y().gap(8.0)
                .child(lbl_b("Effort", 12.6, white()).grow(1.0))
                .child(lbl(effort, 12.0, muted()))
                .child(icon(&IC_CHEVRON, 14.0).color(muted()))
                .on_press(|st: &mut DesktopState| { st.composer_popover = ComposerPopover::Effort; }),
        )
        .child(el().w_full().h(1.0).fill(divider()).my(3.0))
        .child(
            row().key("pop-more-agents").role("button").w_full().px(10.0).py(8.0).radius(8.0).center_y().gap(8.0)
                .child(icon(&IC_SETTINGS, 14.0).color(muted()))
                .child(lbl("More settings", 12.4, text_col()).grow(1.0))
                .child(icon(&IC_CHEVRON, 14.0).color(muted()))
                .on_press(|st: &mut DesktopState| {
                    st.composer_popover = ComposerPopover::None;
                    st.active_tab = ActiveTab::Settings;
                    st.settings_tab = SettingsSubTab::Agents;
                }),
        );
    popover_shell(296.0, rows)
}

pub(super) fn render_model_list_popover(s: &DesktopState) -> El {
    let ag = s.active_agent();
    let cur = s.current_agent_model();
    let list = s.agent_models.get(&ag).map(Vec::as_slice).unwrap_or(&[]);
    let q = s.model_search.text.trim().to_ascii_lowercase();
    let header = row().key("pop-models-hdr").role("button").w_full().px(10.0).py(6.5).radius(8.0).center_y().gap(6.0)
        .child(icon(agent_icon(&ag), 15.0).color(text_col()))
        .child(lbl_b(format!("‹  {} models", ag.to_ascii_uppercase()), 11.8, muted()).grow(1.0))
        .on_press(|st: &mut DesktopState| { st.composer_popover = ComposerPopover::Model; });
    let mut body = col().w_full().gap(1.0)
        .child(header)
        .child(el().w_full().h(1.0).fill(divider()).my(2.0));
    if list.len() > 6 {
        body = body
            .child(
                row().w_full().px(9.0).py(3.0).radius(8.0).fill(search_bg()).center_y().gap(6.0)
                    .child(icon(&IC_SEARCH, 13.5).color(muted()))
                    .child(
                        text_input(&s.model_search, rune::tok::type_::BODY)
                            .key("model-pop-search")
                            .py(5.0)
                            .label("Filter models")
                            .placeholder("Filter models", muted())
                            .color(text_col())
                            .grow(1.0)
                            .on_edit(|st: &mut DesktopState| &mut st.model_search),
                    ),
            )
            .child(el().h(3.0));
    }
    body = body.child(
        option_row("pop-mod-default", "Default", "Use the CLI's default model", cur.is_empty()).on_press(|st: &mut DesktopState| {
            st.set_active_agent_model("");
            st.composer_popover = ComposerPopover::None;
        }),
    );
    let mut shown = 0usize;
    for (i, (id, label)) in list.iter().enumerate() {
        if !q.is_empty() && !id.to_ascii_lowercase().contains(&q) && !label.to_ascii_lowercase().contains(&q) {
            continue;
        }
        shown += 1;
        let mid = id.clone();
        let desc = if label != id { id.as_str() } else { "" };
        body = body.child(
            option_row(format!("pop-mod-{i}"), label, desc, cur == *id).on_press(move |st: &mut DesktopState| {
                st.set_active_agent_model(&mid);
                st.composer_popover = ComposerPopover::None;
            }),
        );
    }
    if list.is_empty() {
        let msg = if s.agent_models_loading { "Loading models…" } else { "No models reported by CLI" };
        body = body.child(el().px(10.0).py(8.0).child(lbl(msg, 11.8, muted())));
    } else if shown == 0 {
        body = body.child(el().px(10.0).py(8.0).child(lbl("No matching models", 11.8, muted())));
    }
    popover_shell(296.0, body)
}

pub(super) fn render_effort_popover(s: &DesktopState) -> El {
    let cur = s.current_agent_effort();
    let header = row().key("pop-effort-hdr").role("button").w_full().px(10.0).py(6.5).radius(8.0).center_y().gap(6.0)
        .child(lbl_b("‹  Effort level", 11.8, muted()))
        .on_press(|st: &mut DesktopState| { st.composer_popover = ComposerPopover::Model; });
    let mut body = col().w_full().gap(1.0)
        .child(header)
        .child(el().w_full().h(1.0).fill(divider()).my(2.0));
    for &(id, title, desc) in EFFORT_META {
        let eff = id.to_string();
        body = body.child(
            option_row(format!("pop-eff-{id}"), title, desc, cur == id).on_press(move |st: &mut DesktopState| {
                st.set_active_agent_effort(&eff);
                st.composer_popover = ComposerPopover::None;
            }),
        );
    }
    popover_shell(276.0, body)
}

pub(super) fn render_permission_popover(s: &DesktopState) -> El {
    let (_, heading, agent_opts) = s.agent_perm_spec();
    let cur_ag = s.current_agent_perm();
    let cur_gate = s.permission_mode();
    let mut body = col().w_full().gap(1.0)
        .child(el().px(10.0).pt(6.0).pb(4.0).child(lbl(heading, 11.6, muted())));
    for &(id, title, desc) in agent_opts {
        let val = id.to_string();
        body = body.child(
            option_row(format!("pop-agp-{id}"), title, desc, cur_ag == id).on_press(move |st: &mut DesktopState| {
                st.set_active_agent_perm(&val);
                st.composer_popover = ComposerPopover::None;
            }),
        );
    }
    body = body
        .child(el().w_full().h(1.0).fill(divider()).my(3.0))
        .child(el().px(10.0).pt(2.0).pb(3.0).child(lbl("Vayu safety gate", 11.0, muted())));
    for &(id, title, desc) in PERM_META {
        let mode = id.to_string();
        body = body.child(
            option_row(format!("pop-perm-{id}"), title, desc, cur_gate == id).on_press(move |st: &mut DesktopState| {
                st.set_permission_mode(&mode);
                st.composer_popover = ComposerPopover::None;
            }),
        );
    }
    popover_shell(284.0, body)
}

pub(super) fn render_slash_popover(s: &DesktopState, query: &str) -> Option<El> {
    let mut items: Vec<(String, String, bool)> = BUILTIN_SLASH
        .iter()
        .filter(|(cmd, desc)| {
            query.is_empty()
                || cmd.to_ascii_lowercase().contains(query)
                || desc.to_ascii_lowercase().contains(query)
        })
        .map(|(c, d)| (c.to_string(), d.to_string(), true))
        .collect();
    for sk in &s.skills {
        let cmd = format!("/{}", sk.id);
        if query.is_empty() || cmd.to_ascii_lowercase().contains(query) || sk.description.to_ascii_lowercase().contains(query) {
            items.push((cmd, sk.description.clone(), false));
        }
    }
    if items.is_empty() {
        return None;
    }
    let mut body = col().w_full().gap(1.0);
    for (i, (cmd, desc, is_builtin)) in items.into_iter().take(7).enumerate() {
        let c_exec = cmd.clone();
        body = body.child(
            row().key(format!("slash-{i}")).role("button").w_full().px(10.0).py(7.0).radius(8.0).center_y().gap(8.0)
                .child(icon(&IC_TERMINAL, 14.0).color(if is_builtin { accent() } else { muted() }))
                .child(lbl_b(cmd, 12.2, white()))
                .child(lbl(desc, 11.4, muted()).grow(1.0))
                .on_press(move |st: &mut DesktopState| {
                    if is_builtin && run_slash(st, &c_exec) {
                        if c_exec != "/project" { st.composer.clear(); }
                    } else {
                        st.composer = rune::TextEdit::new(&format!("{c_exec} "));
                    }
                }),
        );
    }
    Some(popover_shell(380.0, body))
}

pub(super) fn render_mention_popover(s: &DesktopState) -> Option<El> {
    if s.mention_files.is_empty() {
        return None;
    }
    let mut body = col().w_full().gap(1.0);
    for (i, path) in s.mention_files.iter().take(7).enumerate() {
        let ins = path.clone();
        let is_dir = path.ends_with('/');
        body = body.child(
            row().key(format!("mention-{i}")).role("button").w_full().px(10.0).py(6.5).radius(8.0).center_y().gap(8.0)
                .child(icon(if is_dir { &IC_FOLDER } else { &IC_FILE }, 14.0).color(muted()))
                .child(lbl(path.clone(), 12.2, text_col()).grow(1.0))
                .on_press(move |st: &mut DesktopState| {
                    let prefix = match st.composer.text.rfind('@') {
                        Some(idx) => &st.composer.text[..idx],
                        None => st.composer.text.as_str(),
                    };
                    st.composer = rune::TextEdit::new(&format!("{prefix}@{ins} "));
                    st.mention_files.clear();
                    st.last_mention_query.clear();
                }),
        );
    }
    Some(popover_shell(380.0, body))
}

