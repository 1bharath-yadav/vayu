//! Settings → Agents view with flat hairline rows, segmented controls, and sliding switches
//! for `codex`, `claude`, `omp`, `opencode`, and `agy`.

use rune::{El, col, el, row};
use serde_json::Value;

use crate::components::{
    group_heading, page_header, segmented_groove, segmented_item, settings_group, settings_row,
    settings_switch_row, status_badge, tone_ok,
};
use crate::icons::IC_AGENTS;
use crate::rpc::RpcCmd;
use crate::state::{AGENTS, DesktopState};
use crate::theme::{green, input_box, muted, primary_pill, secondary_pill, status_dot, text_col};

fn agent_title(id: &str) -> &'static str {
    match id {
        "codex" => "Codex CLI",
        "claude" => "Claude Code",
        "opencode" => "OpenCode",
        "omp" => "Oh My Pi (omp)",
        "agy" => "Antigravity (agy)",
        _ => "Agent",
    }
}

fn str_val(s: &DesktopState, key: &str) -> String {
    s.agent_configs
        .get(&s.selected_agent_cfg)
        .and_then(|o| o.get(key))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn bool_val(s: &DesktopState, key: &str) -> bool {
    s.agent_configs
        .get(&s.selected_agent_cfg)
        .and_then(|o| o.get(key))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn set_agent_field(st: &mut DesktopState, key: &str, val: Value) {
    st.set_agent_field_value(key, val);
}

fn field_row_input(s: &DesktopState, key: &str, title: &str, sub: &str, placeholder: &str) -> El {
    let k = key.to_string();
    let input = if let Some(edit) = s.agent_edits.get(key) {
        input_box(edit, format!("ag-in-{}-{key}", s.selected_agent_cfg), title, placeholder)
            .on_edit(move |st: &mut DesktopState| st.agent_edits.entry(k.clone()).or_insert_with(|| rune::TextEdit::new("")))
    } else {
        let tmp = rune::TextEdit::new("");
        input_box(&tmp, format!("ag-in-{}-{key}", s.selected_agent_cfg), title, placeholder)
            .on_edit(move |st: &mut DesktopState| st.agent_edits.entry(k.clone()).or_insert_with(|| rune::TextEdit::new("")))
    };
    settings_row(None, None, title, sub, muted(), el().w(240.0).child(input))
}

fn field_row_seg(s: &DesktopState, key: &str, title: &str, sub: &str, opts: &[&str]) -> El {
    let cur = str_val(s, key);
    let seg = segmented_groove(
        opts.iter().map(|&o| {
            let disp = if o.is_empty() { "Default" } else { o };
            let k = key.to_string();
            let v = o.to_string();
            segmented_item(format!("ag-c-{}-{key}-{disp}", s.selected_agent_cfg), disp, cur == o).on_press(
                move |st: &mut DesktopState| set_agent_field(st, &k, Value::String(v.clone())),
            )
        }).collect(),
    );
    settings_row(None, None, title, sub, muted(), seg)
}

fn field_row_toggle(s: &DesktopState, key: &str, title: &str, sub: &str, danger: bool) -> El {
    let on = bool_val(s, key);
    let k = key.to_string();
    settings_switch_row(format!("ag-t-{}-{key}", s.selected_agent_cfg), None, title, sub, on, danger).on_press(
        move |st: &mut DesktopState| set_agent_field(st, &k, Value::Bool(!on)),
    )
}

pub fn render_agents(s: &DesktopState) -> El {
    let tabs = segmented_groove(
        AGENTS.iter().map(|&ag| {
            let a = ag.to_string();
            let is_def = s.prefs.default_agent == ag;
            let active = s.selected_agent_cfg == ag;
            let inner = row().center_y().gap(5.0)
                .child(if is_def { status_dot(green(), 6.0) } else { el() })
                .child(crate::theme::lbl_b(ag, 11.6, if active { crate::theme::ink() } else { muted() }));
            el().key(format!("ag-tab-{ag}")).role("button").px(11.0).py(5.0).radius(7.0)
                .fill(if active { crate::theme::white() } else { crate::theme::bg().alpha(0.0) })
                .center().child(inner)
                .on_press(move |st: &mut DesktopState| {
                    st.selected_agent_cfg = a.clone();
                    st.sync_agent_edits();
                })
        }).collect(),
    );

    let is_def = s.prefs.default_agent == s.selected_agent_cfg;
    let rt = s.catalog.runtimes.iter().find(|r| r.id == s.selected_agent_cfg);
    let inst_el = match rt {
        Some(r) if r.installed => status_badge("Installed", green(), tone_ok()),
        Some(r) if r.install_cmd.is_some() => {
            let id = r.id.clone();
            secondary_pill(format!("ag-inst-{id}"), "Install", text_col()).on_press(move |st: &mut DesktopState| {
                st.send_rpc(RpcCmd::InstallCatalogItem(id.clone()));
            })
        }
        _ => el(),
    };

    let def_el = if is_def {
        status_badge("Default", green(), tone_ok())
    } else {
        secondary_pill("ag-set-def", "Set as default", text_col()).on_press(|st: &mut DesktopState| {
            st.prefs.default_agent = st.selected_agent_cfg.clone();
            st.prefs.save();
            st.apply_agent_edits();
            st.send_rpc(RpcCmd::SaveAgentConfig { default_backend: st.prefs.default_agent.clone(), agents: st.agent_configs.clone() });
        })
    };

    let mut cfg_rows = Vec::new();
    let mut flag_rows = Vec::new();

    match s.selected_agent_cfg.as_str() {
        "codex" => {
            cfg_rows.push(field_row_input(s, "model", "Model", "Optional model pin", "e.g. o4-mini, gpt-5"));
            cfg_rows.push(field_row_seg(s, "effort", "Effort", "Reasoning effort level", &["", "low", "medium", "high", "xhigh"]));
            cfg_rows.push(field_row_seg(s, "sandbox", "Sandbox", "Filesystem & command isolation", &["", "read-only", "workspace-write", "danger-full-access"]));
            cfg_rows.push(field_row_seg(s, "service_tier", "Service tier", "Latency/cost tier", &["", "fast", "flex"]));
            cfg_rows.push(field_row_seg(s, "web_search", "Web search", "Search mode for turns", &["", "disabled", "cached", "indexed", "live"]));
            cfg_rows.push(field_row_input(s, "profile", "Profile", "Optional --profile name", ""));
            flag_rows.push(field_row_toggle(s, "ephemeral", "Ephemeral", "Don't persist CLI session files", false));
            flag_rows.push(field_row_toggle(s, "approve_for_me", "Approve for me", "Auto-approve safe actions", false));
            flag_rows.push(field_row_toggle(s, "no_read_memories", "Skip memories", "Pass --no-read-memories", false));
            flag_rows.push(field_row_toggle(s, "no_subagents", "Disable subagents", "Pass --no-subagents", false));
            flag_rows.push(field_row_toggle(s, "oss", "OSS mode", "Use local OSS provider", false));
            flag_rows.push(field_row_toggle(s, "bypass_approvals_and_sandbox", "Bypass approvals & sandbox", "Runs commands without prompts or sandbox", true));
        }
        "omp" => {
            cfg_rows.push(field_row_input(s, "model", "Model", "Optional model pin", "e.g. sonnet, openai/gpt-5.2"));
            cfg_rows.push(field_row_seg(s, "thinking", "Thinking", "Reasoning depth", &["", "off", "minimal", "low", "medium", "high", "xhigh", "max"]));
            cfg_rows.push(field_row_seg(s, "approval_mode", "Approval mode", "Tool execution policy", &["", "always-ask", "write", "yolo"]));
            cfg_rows.push(field_row_input(s, "profile", "Profile", "Isolated profile name", ""));
            cfg_rows.push(field_row_input(s, "tools", "Tools", "Comma-separated tools", "blank = default"));
            cfg_rows.push(field_row_input(s, "max_time", "Max time", "e.g. 120, 5m", "optional"));
            cfg_rows.push(field_row_input(s, "max_cost", "Max cost (USD)", "e.g. 1.50", "optional"));
            flag_rows.push(field_row_toggle(s, "auto_approve", "Auto-approve", "Skip tool approval prompts", true));
            flag_rows.push(field_row_toggle(s, "print_thoughts", "Print thoughts", "Include thinking blocks in reply", false));
            flag_rows.push(field_row_toggle(s, "no_session", "Ephemeral", "Pass --no-session", false));
            flag_rows.push(field_row_toggle(s, "no_skills", "No skills", "Disable skill discovery", false));
            flag_rows.push(field_row_toggle(s, "no_rules", "No rules", "Disable rules discovery", false));
            flag_rows.push(field_row_toggle(s, "no_context_files", "No context files", "Skip AGENTS.md / CLAUDE.md", false));
        }
        "claude" => {
            cfg_rows.push(field_row_input(s, "model", "Model", "Optional model pin", "e.g. sonnet, opus"));
            cfg_rows.push(field_row_input(s, "fallback_model", "Fallback model", "Used if primary fails", "optional"));
            cfg_rows.push(field_row_seg(s, "effort", "Effort", "Reasoning effort", &["", "low", "medium", "high", "max"]));
            cfg_rows.push(field_row_seg(s, "permission_mode", "Permissions", "Default approval mode", &["", "default", "acceptEdits", "plan", "bypassPermissions"]));
            cfg_rows.push(field_row_input(s, "max_budget_usd", "Max budget (USD)", "Optional turn cap", "e.g. 1.00"));
            flag_rows.push(field_row_toggle(s, "dangerously_skip_permissions", "Skip permissions", "Bypass confirmation prompts", true));
            flag_rows.push(field_row_toggle(s, "no_session_persistence", "Ephemeral", "Don't save session history", false));
        }
        "opencode" => {
            cfg_rows.push(field_row_input(s, "model", "Model", "Provider/model", "e.g. anthropic/claude-sonnet-4"));
            cfg_rows.push(field_row_seg(s, "effort", "Effort", "Reasoning effort", &["", "low", "medium", "high"]));
            cfg_rows.push(field_row_seg(s, "mode", "Mode", "Execution mode", &["", "plan", "build"]));
            cfg_rows.push(field_row_input(s, "agent", "Agent profile", "Optional --agent name", ""));
            cfg_rows.push(field_row_input(s, "cwd", "Working dir", "Optional --cwd override", ""));
            flag_rows.push(field_row_toggle(s, "auto_approve", "Auto-approve", "Skip permission prompts", true));
            flag_rows.push(field_row_toggle(s, "thinking", "Thinking", "Show reasoning output", false));
            flag_rows.push(field_row_toggle(s, "worktree", "Worktree", "Isolate in a git worktree", false));
        }
        _ => {
            cfg_rows.push(field_row_input(s, "model", "Model", "Model name", "e.g. Gemini Helium (High)"));
            cfg_rows.push(field_row_seg(s, "effort", "Effort", "Reasoning effort", &["", "low", "medium", "high", "xhigh"]));
            cfg_rows.push(field_row_seg(s, "mode", "Mode", "Execution mode", &["", "plan", "agent"]));
            cfg_rows.push(field_row_input(s, "project", "Project", "Optional --project", ""));
            cfg_rows.push(field_row_input(s, "print_timeout", "Print timeout", "e.g. 120s", ""));
            flag_rows.push(field_row_toggle(s, "sandbox", "Sandbox", "Run inside sandbox", false));
            flag_rows.push(field_row_toggle(s, "disable_slash_commands", "Disable slash commands", "Skip slash expansion", false));
            flag_rows.push(field_row_toggle(s, "dangerously_skip_permissions", "Skip permissions", "Bypass confirmation prompts", true));
        }
    }
    cfg_rows.push(field_row_input(s, "extra_args", "Extra CLI args", "Space-separated flags", "optional"));

    col()
        .w_full()
        .gap(16.0)
        .child(page_header(
            "Agents",
            Some("Persisted to ~/.config/vayu/config.toml on the daemon and applied on the next turn"),
            vec![
                secondary_pill("ag-reset", "Reload", text_col()).on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SyncAll);
                    st.show_toast("Reloaded agent config from daemon");
                }),
                primary_pill("ag-save", "Save").on_press(|st: &mut DesktopState| {
                    st.apply_agent_edits();
                    st.send_rpc(RpcCmd::SaveAgentConfig { default_backend: st.prefs.default_agent.clone(), agents: st.agent_configs.clone() });
                }),
            ],
        ))
        .child(row().w_full().child(tabs))
        .child(settings_group(vec![
            settings_row(
                None,
                Some(&IC_AGENTS),
                agent_title(&s.selected_agent_cfg),
                if is_def { "Default agent for chat & voice" } else { "Switch default runtime for new turns" },
                if is_def { green() } else { muted() },
                row().center_y().gap(8.0).child(inst_el).child(def_el),
            ),
        ]))
        .child(col().w_full().child(group_heading("Configuration")).child(settings_group(cfg_rows)))
        .child(col().w_full().child(group_heading("Flags & Safety")).child(settings_group(flag_rows)))
}
