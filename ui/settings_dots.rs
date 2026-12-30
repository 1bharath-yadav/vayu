//! Settings → Agents & Swarm → Dots view: persistent isolated agents (`firstmate` + specialists),
//! Mic/STT direct routing (`[route]`), many-to-many project bindings, and `memory.jsonl` management.

use rune::{El, TextEdit, col, el, row};
use serde_json::{Value, json};

use crate::components::{
    confirm_pill, group_heading, page_header, segmented_groove, segmented_item, settings_group,
    settings_row, settings_switch_row, status_badge, tone_ok,
};
use crate::rpc::RpcCmd;
use crate::state::{AGENTS, DesktopState};
use crate::theme::{accent, green, input_box, lbl_b, muted, primary_pill, red, secondary_pill, text_col};

pub(crate) fn save_route_config_now(st: &mut DesktopState) {
    let target = st.orch.route_config.get("mic_stt_target").and_then(Value::as_str).unwrap_or("firstmate").to_string();
    let grace = st.orch.route_grace_in.text.trim().parse::<u64>().unwrap_or(1800).min(5000);
    let sp = st.orch.route_config.get("mic_speak_reply").and_then(Value::as_bool).unwrap_or(true);
    let fl = st.orch.route_config.get("live_strict_fail_loud").and_then(Value::as_bool).unwrap_or(true);
    st.send_rpc(RpcCmd::SaveRouteConfig { mic_target: target, mic_grace_ms: grace, mic_speak_reply: sp, live_strict_fail_loud: fl });
}

fn dot_input_row(s: &DesktopState, key: &str, title: &str, sub: &str, placeholder: &str) -> El {
    let k = key.to_string();
    let input = if let Some(ed) = s.orch.dot_edits.get(key) {
        input_box(ed, format!("dot-in-{}-{key}", s.orch.selected_dot_id), title, placeholder)
            .on_edit(move |st: &mut DesktopState| {
                st.orch.dot_edits_dirty = true;
                st.schedule_autosave("dot");
                st.orch.dot_edits.entry(k.clone()).or_insert_with(|| TextEdit::new(""))
            })
    } else {
        let tmp = TextEdit::new("");
        input_box(&tmp, format!("dot-in-{}-{key}", s.orch.selected_dot_id), title, placeholder)
            .on_edit(move |st: &mut DesktopState| {
                st.orch.dot_edits_dirty = true;
                st.schedule_autosave("dot");
                st.orch.dot_edits.entry(k.clone()).or_insert_with(|| TextEdit::new(""))
            })
    };
    settings_row(None, None, title, sub, muted(), el().w(260.0).child(input))
}

pub fn render_dots(s: &DesktopState) -> El {
    let sel_id = s.orch.selected_dot_id.clone();
    let is_builtin = sel_id == "firstmate";
    let is_active_chat = s.active_dot_id == sel_id;

    // 1. Mic / Speech routing (`[route]`)
    let mic_target = s.orch.route_config.get("mic_stt_target").and_then(Value::as_str).unwrap_or("firstmate").to_string();
    let speak_reply = s.orch.route_config.get("mic_speak_reply").and_then(Value::as_bool).unwrap_or(true);
    let fail_loud = s.orch.route_config.get("live_strict_fail_loud").and_then(Value::as_bool).unwrap_or(true);

    let mut dot_ids: Vec<String> = s
        .dots
        .iter()
        .filter_map(|d| d.get("id").and_then(Value::as_str).map(String::from))
        .collect();
    if dot_ids.is_empty() {
        dot_ids.push("firstmate".into());
    }

    let route_target_seg = segmented_groove(
        dot_ids
            .iter()
            .take(5)
            .map(|id| {
                let target = id.clone();
                segmented_item(format!("rt-tgt-{id}"), id.clone(), mic_target == *id).on_press(
                    move |st: &mut DesktopState| {
                        if let Some(m) = st.orch.route_config.as_object_mut() {
                            m.insert("mic_stt_target".into(), Value::String(target.clone()));
                        }
                        st.autosave_at.remove("route");
                        save_route_config_now(st);
                    },
                )
            })
            .collect(),
    );

    let route_group = settings_group(vec![
        settings_row(None, None, "Mic STT target", "Dot receiving direct Mic dispatches", muted(), route_target_seg),
        settings_row(
            None,
            None,
            "Grace window (ms)",
            "Cancel delay before spawning CLI (0–5000)",
            muted(),
            el().w(110.0).child(
                input_box(&s.orch.route_grace_in, "rt-grace-in", "Grace ms", "1800")
                    .on_edit(|st: &mut DesktopState| {
                        st.schedule_autosave("route");
                        &mut st.orch.route_grace_in
                    }),
            ),
        ),
        settings_switch_row("rt-speak", None, "Speak Mic replies", "Read agent answers aloud after Mic turns", speak_reply, false)
            .on_press(move |st: &mut DesktopState| {
                if let Some(m) = st.orch.route_config.as_object_mut() {
                    m.insert("mic_speak_reply".into(), Value::Bool(!speak_reply));
                }
                st.autosave_at.remove("route");
                save_route_config_now(st);
            }),
        settings_switch_row("rt-loud", None, "Strict Live fail-loud", "Show explicit error if live session cannot start", fail_loud, false)
            .on_press(move |st: &mut DesktopState| {
                if let Some(m) = st.orch.route_config.as_object_mut() {
                    m.insert("live_strict_fail_loud".into(), Value::Bool(!fail_loud));
                }
                st.autosave_at.remove("route");
                save_route_config_now(st);
            }),
    ]);

    // 2. Dot selector strip + optional create form
    let dot_tabs = segmented_groove(
        dot_ids
            .iter()
            .map(|id| {
                let id_c = id.clone();
                segmented_item(format!("dot-sel-{id}"), id.clone(), sel_id == *id).on_press(move |st: &mut DesktopState| {
                    if st.autosave_at.remove("dot").is_some() {
                        let patch = st.orch.build_dot_patch();
                        st.send_rpc(RpcCmd::UpdateDot(patch));
                    }
                    st.orch.dot_edits_dirty = false;
                    st.orch.selected_dot_id = id_c.clone();
                    st.send_rpc(RpcCmd::GetDot(id_c.clone()));
                    st.send_rpc(RpcCmd::DotMemLs { id: id_c.clone(), query: st.orch.dot_mem_query.text.clone() });
                })
            })
            .collect(),
    );

    let new_dot_form = if s.orch.dot_new_open {
        col().w_full().child(group_heading("Create Specialist Dot")).child(settings_group(vec![
            settings_row(None, None, "Dot ID", "ASCII slug (e.g. code-steward)", muted(),
                el().w(220.0).child(input_box(&s.orch.dot_new_id, "dn-id", "Dot ID", "code-steward").on_edit(|st: &mut DesktopState| &mut st.orch.dot_new_id))),
            settings_row(None, None, "Display name", "Human label", muted(),
                el().w(220.0).child(input_box(&s.orch.dot_new_name, "dn-name", "Name", "Code Steward").on_edit(|st: &mut DesktopState| &mut st.orch.dot_new_name))),
            settings_row(None, None, "Role", "Short role descriptor", muted(),
                el().w(220.0).child(input_box(&s.orch.dot_new_role, "dn-role", "Role", "specialist").on_edit(|st: &mut DesktopState| &mut st.orch.dot_new_role))),
            settings_row(None, None, "Default agent", "CLI harness for this Dot", muted(), segmented_groove(
                AGENTS.iter().map(|&ag| {
                    let v = ag.to_string();
                    segmented_item(format!("dn-ag-{ag}"), ag, s.orch.dot_new_agent == ag)
                        .on_press(move |st: &mut DesktopState| { st.orch.dot_new_agent = v.clone(); })
                }).collect(),
            )),
            settings_row(
                None, None, "Provision Dot", "Creates ~/.local/state/vayu/dots/<id>/", muted(),
                row().gap(8.0)
                    .child(secondary_pill("dn-cancel", "Cancel", text_col()).on_press(|st: &mut DesktopState| { st.orch.dot_new_open = false; }))
                    .child(primary_pill("dn-create", "Create").on_press(|st: &mut DesktopState| {
                        let id = st.orch.dot_new_id.text.trim().to_string();
                        if id.is_empty() { st.show_toast("Dot ID is required"); return; }
                        let name = st.orch.dot_new_name.text.trim().to_string();
                        let role = st.orch.dot_new_role.text.trim().to_string();
                        let agent = st.orch.dot_new_agent.clone();
                        st.send_rpc(RpcCmd::CreateDot { id: id.clone(), name, role, agent });
                        st.orch.selected_dot_id = id;
                        st.orch.dot_new_id.clear();
                        st.orch.dot_new_name.clear();
                        st.orch.dot_new_open = false;
                    })),
            ),
        ]))
    } else {
        el()
    };

    // 3. Selected Dot Profile editor
    let cur_agent = s.orch.dot_edits.get("default_agent").map(|e| e.text.clone()).unwrap_or_else(|| "codex".into());
    let cur_effort = s.orch.dot_edits.get("effort").map(|e| e.text.clone()).unwrap_or_default();
    let del_arm_id = format!("dot-del-{sel_id}");
    let del_armed = s.confirm_state.is_armed(&del_arm_id, s.now);
    let sel_for_del = sel_id.clone();
    let sel_for_active = sel_id.clone();

    let mut header_actions = vec![
        if is_active_chat {
            status_badge("Active chat Dot", green(), tone_ok())
        } else {
            secondary_pill("dot-set-active", "Use in chat", accent()).on_press(move |st: &mut DesktopState| {
                st.active_dot_id = sel_for_active.clone();
                st.show_toast(format!("Chat & Mic target: {sel_for_active}"));
            })
        },
    ];
    if !is_builtin {
        header_actions.push(
            confirm_pill("dot-del-btn", "Delete", "Confirm?", del_armed).on_press(move |st: &mut DesktopState, tx: &mut rune::Tx| {
                if st.confirm_state.press(&del_arm_id, st.now, tx) {
                    st.send_rpc(RpcCmd::DeleteDot(sel_for_del.clone()));
                    st.orch.selected_dot_id = "firstmate".into();
                }
            }),
        );
    }

    let profile_rows = vec![
        settings_row(
            None, None,
            if is_builtin { format!("{sel_id} (Built-in)") } else { sel_id.clone() },
            if is_builtin { "Mandatory coordinator Dot — protected from deletion" } else { "Isolated specialist Dot profile" },
            if is_builtin { green() } else { muted() },
            row().gap(8.0).children(header_actions),
        ),
        dot_input_row(s, "name", "Display name", "Shown in pickers & badges", "Firstmate"),
        dot_input_row(s, "role", "Role", "Coordinator or specialist role", "specialist"),
        settings_row(None, None, "Default agent", "CLI harness for turns", muted(), segmented_groove(
            AGENTS.iter().map(|&ag| {
                let v = ag.to_string();
                segmented_item(format!("dot-ag-{ag}"), ag, cur_agent == ag).on_press(move |st: &mut DesktopState| {
                    st.orch.dot_edits.insert("default_agent".into(), TextEdit::new(&v));
                    st.orch.dot_edits_dirty = true;
                    st.autosave_at.remove("dot");
                    let patch = st.orch.build_dot_patch();
                    st.send_rpc(RpcCmd::UpdateDot(patch));
                })
            }).collect(),
        )),
        dot_input_row(s, "model", "Model", "Optional model pin", "default"),
        settings_row(None, None, "Effort", "Reasoning effort", muted(), segmented_groove(
            ["", "low", "medium", "high", "xhigh"].into_iter().map(|ef| {
                let disp = if ef.is_empty() { "Default" } else { ef };
                let v = ef.to_string();
                segmented_item(format!("dot-ef-{disp}"), disp, cur_effort == ef).on_press(move |st: &mut DesktopState| {
                    st.orch.dot_edits.insert("effort".into(), TextEdit::new(&v));
                    st.orch.dot_edits_dirty = true;
                    st.autosave_at.remove("dot");
                    let patch = st.orch.build_dot_patch();
                    st.send_rpc(RpcCmd::UpdateDot(patch));
                })
            }).collect(),
        )),
        dot_input_row(s, "instructions", "Instructions", "System instructions injected on turns", "Be concise…"),
        dot_input_row(s, "allowed_skills", "Allowed skills", "Comma-separated skill IDs (blank = all)", "rust, git"),
        dot_input_row(s, "allowed_actuators", "Allowed actuators", "Comma-separated device tools", "click, type, press, screenshot"),
        dot_input_row(s, "schedule", "Schedule", "Optional cron trigger", "0 */6 * * *"),
    ];

    // 4. Linked Projects (many-to-many)
    let bound_projects: Vec<String> = s.orch.dot_detail.get("projects").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
    let proj_rows: Vec<El> = if s.projects.is_empty() {
        vec![settings_row(None, None, "No projects yet", "Create a project in Projects tab to bind Dots", muted(), el())]
    } else {
        s.projects.iter().map(|p| {
            let linked = bound_projects.iter().any(|id| id == &p.id);
            let pid = p.id.clone();
            let did = sel_id.clone();
            settings_switch_row(format!("dot-proj-{pid}"), None, p.name.clone(), p.cwd.clone(), linked, false).on_press(move |st: &mut DesktopState| {
                if linked {
                    st.send_rpc(RpcCmd::UnbindDotProject { dot_id: did.clone(), project_id: pid.clone() });
                } else {
                    st.send_rpc(RpcCmd::BindDotProject { dot_id: did.clone(), project_id: pid.clone() });
                }
            })
        }).collect()
    };

    // 5. Append-only Memory (`memory.jsonl`)
    let mem_query_id = sel_id.clone();
    let mem_add_id = sel_id.clone();
    let mem_reb_id = sel_id.clone();
    let mut mem_rows = vec![
        settings_row(
            None, None, "Search memory", "Pure-Rust keyword scan (< 1 ms)", muted(),
            row().gap(6.0)
                .child(el().w(180.0).child(input_box(&s.orch.dot_mem_query, "dot-mem-q", "Search", "keyword…").on_edit(|st: &mut DesktopState| &mut st.orch.dot_mem_query)))
                .child(secondary_pill("dot-mem-go", "Filter", text_col()).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::DotMemLs { id: mem_query_id.clone(), query: st.orch.dot_mem_query.text.clone() });
                })),
        ),
        settings_row(
            None, None, "Add memory", "Scrubbed by 3-layer secret filter before append", muted(),
            row().gap(6.0)
                .child(el().w(200.0).child(input_box(&s.orch.dot_mem_add_text, "dot-mem-txt", "Fact", "Prefer uv over pip").on_edit(|st: &mut DesktopState| &mut st.orch.dot_mem_add_text)))
                .child(secondary_pill("dot-mem-pin", if s.orch.dot_mem_add_pin { "Pinned" } else { "Pin" }, if s.orch.dot_mem_add_pin { accent() } else { muted() }).on_press(|st: &mut DesktopState| {
                    st.orch.dot_mem_add_pin = !st.orch.dot_mem_add_pin;
                }))
                .child(primary_pill("dot-mem-add", "Add").on_press(move |st: &mut DesktopState| {
                    let t = st.orch.dot_mem_add_text.text.trim().to_string();
                    if t.is_empty() { return; }
                    st.send_rpc(RpcCmd::DotMemAdd { id: mem_add_id.clone(), text: t, kind: st.orch.dot_mem_add_kind.clone(), pinned: st.orch.dot_mem_add_pin });
                    st.orch.dot_mem_add_text.clear();
                })),
        ),
    ];
    for r in &s.orch.dot_mem {
        let mid = r.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let txt = r.get("text").and_then(Value::as_str).unwrap_or("").to_string();
        let kind = r.get("kind").and_then(Value::as_str).unwrap_or("fact");
        let pinned = r.get("pinned").and_then(Value::as_bool).unwrap_or(false);
        let review = r.get("needs_review").and_then(Value::as_bool).unwrap_or(false);
        let tag = format!("[{kind}{}{}]", if pinned { " · pin" } else { "" }, if review { " · review" } else { "" });
        let did = sel_id.clone();
        let mid_c = mid.clone();
        mem_rows.push(settings_row(
            None, None, txt, tag, if review { red() } else { muted() },
            secondary_pill(format!("dot-mf-{mid}"), "Forget", red()).on_press(move |st: &mut DesktopState| {
                st.send_rpc(RpcCmd::DotMemForget { id: did.clone(), mem_id: mid_c.clone() });
            }),
        ));
    }

    col().w_full().gap(16.0)
        .child(page_header(
            "Dots",
            None,
            vec![
                secondary_pill("dot-reload", "Reload", text_col()).on_press(|st: &mut DesktopState| {
                    st.autosave_at.remove("dot");
                    st.autosave_at.remove("route");
                    st.orch.dot_edits_dirty = false;
                    let cur = st.orch.selected_dot_id.clone();
                    st.send_rpc(RpcCmd::ListDots);
                    st.send_rpc(RpcCmd::GetDot(cur.clone()));
                    st.send_rpc(RpcCmd::DotMemLs { id: cur, query: st.orch.dot_mem_query.text.clone() });
                    st.send_rpc(RpcCmd::GetRouteConfig);
                }),
                primary_pill("dot-new-open", "+ New Dot").on_press(|st: &mut DesktopState| { st.orch.dot_new_open = !st.orch.dot_new_open; }),
            ],
        ))
        .child(row().w_full().gap(8.0).center_y().child(lbl_b("Select Dot", 12.0, muted())).child(dot_tabs))
        .child(new_dot_form)
        .child(col().w_full().child(group_heading("Profile")).child(settings_group(profile_rows)))
        .child(col().w_full().child(group_heading("Linked Projects")).child(settings_group(proj_rows)))
        .child(col().w_full().child(group_heading("Voice Routing ([route])")).child(route_group))
        .child(
            col().w_full()
                .child(row().w_full().center_y().child(group_heading("Memory (memory.jsonl)")).child(el().grow(1.0)).child(
                    secondary_pill("dot-mem-rebuild", "Rebuild summary.md", text_col()).on_press(move |st: &mut DesktopState| {
                        st.send_rpc(RpcCmd::DotMemRebuild(mem_reb_id.clone()));
                    }),
                ))
                .child(settings_group(mem_rows)),
        )
        .child(json_note_spacer())
}

fn json_note_spacer() -> El {
    let _ = json!({});
    el().h(4.0)
}
