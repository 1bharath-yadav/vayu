//! Settings → Agents view with full headless CLI configuration matching Android `AgentsView.kt`
//! for `codex`, `claude`, `omp`, `opencode`, and `agy`.

use rune::{El, col, el, row};
use serde_json::Value;

use crate::rpc::RpcCmd;
use crate::state::{AGENTS, DesktopState};
use crate::theme::{
    accent, bg, green, muted, surface_alt, text_col, white, card, chip_row, hairline, input_box,
    lbl, lbl_b, pill_badge, primary_pill, secondary_pill, section_label, tab_chip, toggle_row,
};

fn agent_title(id: &str) -> &'static str {
    match id {
        "agy" => "agy · Google Antigravity",
        "codex" => "codex · OpenAI Codex",
        "claude" => "claude · Claude Code",
        "omp" => "omp · Oh My Pi",
        "opencode" => "opencode · OpenCode",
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

fn field_input(s: &DesktopState, key: &str, label: &str, placeholder: &str) -> El {
    let ed = s.agent_edits.get(key);
    let k = key.to_string();
    let input = if let Some(edit) = ed {
        input_box(edit, format!("ag-in-{}-{key}", s.selected_agent_cfg), label, placeholder)
            .on_edit(move |st: &mut DesktopState| st.agent_edits.entry(k.clone()).or_insert_with(|| rune::TextEdit::new("")))
    } else {
        let tmp = rune::TextEdit::new("");
        input_box(&tmp, format!("ag-in-{}-{key}", s.selected_agent_cfg), label, placeholder)
            .on_edit(move |st: &mut DesktopState| st.agent_edits.entry(k.clone()).or_insert_with(|| rune::TextEdit::new("")))
    };
    col().w_full().gap(4.0).child(lbl(label.to_string(), 11.5, muted())).child(input)
}

fn field_chips(s: &DesktopState, key: &str, label: &str, opts: &[&str]) -> El {
    let cur = str_val(s, key);
    let mut r = chip_row();
    for &o in opts {
        let disp = if o.is_empty() { "Default" } else { o };
        let k = key.to_string();
        let v = o.to_string();
        r = r.child(tab_chip(format!("ag-c-{}-{key}-{disp}", s.selected_agent_cfg), disp, cur == o).on_press(
            move |st: &mut DesktopState| set_agent_field(st, &k, Value::String(v.clone())),
        ));
    }
    col().w_full().gap(4.0).child(lbl(label.to_string(), 11.5, muted())).child(r)
}

fn field_toggle(s: &DesktopState, key: &str, title: &str, sub: &str, danger: bool) -> El {
    let on = bool_val(s, key);
    let k = key.to_string();
    toggle_row(format!("ag-t-{}-{key}", s.selected_agent_cfg), title, sub, on, danger).on_press(
        move |st: &mut DesktopState| set_agent_field(st, &k, Value::Bool(!on)),
    )
}

fn render_agent_fields(s: &DesktopState) -> El {
    let mut c = card().child(section_label("CONFIGURATION"));
    match s.selected_agent_cfg.as_str() {
        "codex" => {
            c = c
                .child(field_input(s, "model", "Model", "e.g. o4-mini, gpt-5"))
                .child(field_chips(s, "effort", "Effort", &["", "low", "medium", "high", "xhigh"]))
                .child(field_chips(s, "sandbox", "Sandbox", &["", "read-only", "workspace-write", "danger-full-access"]))
                .child(field_chips(s, "service_tier", "Service tier", &["", "fast", "flex"]))
                .child(field_chips(s, "web_search", "Web search", &["", "disabled", "cached", "indexed", "live"]))
                .child(field_chips(s, "local_provider", "Local OSS provider", &["", "lmstudio", "ollama"]))
                .child(field_input(s, "profile", "Profile", "Optional --profile name"))
                .child(hairline())
                .child(field_toggle(s, "ephemeral", "Ephemeral", "Don't persist CLI session files", false))
                .child(field_toggle(s, "approve_for_me", "Approve for me", "Auto-approve safe actions", false))
                .child(field_toggle(s, "no_read_memories", "Skip memories", "Pass --no-read-memories", false))
                .child(field_toggle(s, "no_subagents", "Disable subagents", "Pass --no-subagents", false))
                .child(field_toggle(s, "oss", "OSS mode", "Use local OSS provider", false))
                .child(field_toggle(s, "bypass_approvals_and_sandbox", "Bypass approvals & sandbox", "Runs commands without prompts or sandbox", true));
        }
        "omp" => {
            c = c
                .child(field_input(s, "model", "Model", "e.g. sonnet, openai/gpt-5.2"))
                .child(field_chips(s, "thinking", "Thinking", &["", "off", "minimal", "low", "medium", "high", "xhigh", "max", "auto"]))
                .child(field_chips(s, "approval_mode", "Approval mode", &["", "always-ask", "always-ask-cached", "write", "yolo"]))
                .child(field_input(s, "profile", "Profile", "Isolated profile name"))
                .child(field_input(s, "tools", "Tools", "Comma-separated tools (blank = default)"))
                .child(row().w_full().gap(8.0)
                    .child(field_input(s, "max_time", "Max time", "e.g. 120, 5m").grow(1.0))
                    .child(field_input(s, "max_cost", "Max cost (USD)", "e.g. 1.50").grow(1.0)))
                .child(hairline())
                .child(field_toggle(s, "auto_approve", "Auto-approve", "Skip tool approval prompts", true))
                .child(field_toggle(s, "print_thoughts", "Print thoughts", "Include thinking blocks in reply", false))
                .child(field_toggle(s, "no_session", "Ephemeral", "Pass --no-session", false))
                .child(field_toggle(s, "no_skills", "No skills", "Disable skill discovery", false))
                .child(field_toggle(s, "no_rules", "No rules", "Disable rules discovery", false))
                .child(field_toggle(s, "no_context_files", "No context files", "Skip AGENTS.md / CLAUDE.md", false));
        }
        "claude" => {
            c = c
                .child(field_input(s, "model", "Model", "e.g. claude-sonnet-4-6"))
                .child(field_input(s, "fallback_model", "Fallback model", "Optional fallback"))
                .child(field_chips(s, "effort", "Effort", &["", "low", "medium", "high", "max"]))
                .child(field_chips(s, "permission_mode", "Permission mode", &["", "default", "acceptEdits", "plan", "bypassPermissions"]))
                .child(field_input(s, "max_budget_usd", "Max budget (USD)", "e.g. 2.00"))
                .child(field_input(s, "tools", "Tools", "Optional allowed tools list"))
                .child(hairline())
                .child(field_toggle(s, "bare", "Bare mode", "Minimal system prompt", false))
                .child(field_toggle(s, "no_session_persistence", "Ephemeral", "Skip saving CLI sessions", false))
                .child(field_toggle(s, "disable_slash_commands", "Disable slash commands", "Pass --disable-slash-commands", false))
                .child(field_toggle(s, "dangerously_skip_permissions", "Skip permissions", "Bypass confirmation prompts", true));
        }
        "opencode" => {
            c = c
                .child(field_input(s, "model", "Model", "e.g. provider/model"))
                .child(field_chips(s, "effort", "Effort", &["", "low", "medium", "high"]))
                .child(field_chips(s, "mode", "Mode", &["", "plan", "build"]))
                .child(field_input(s, "agent", "Agent profile", "Optional --agent name"))
                .child(field_input(s, "cwd", "Working dir", "Optional --cwd override"))
                .child(hairline())
                .child(field_toggle(s, "auto_approve", "Auto-approve", "Skip permission prompts", true))
                .child(field_toggle(s, "thinking", "Thinking", "Show reasoning output", false))
                .child(field_toggle(s, "worktree", "Worktree", "Isolate in a git worktree", false));
        }
        _ => {
            // agy
            c = c
                .child(field_input(s, "model", "Model", "e.g. Gemini Helium (High)"))
                .child(field_chips(s, "effort", "Effort", &["", "low", "medium", "high", "xhigh"]))
                .child(field_chips(s, "mode", "Mode", &["", "plan", "agent"]))
                .child(field_input(s, "project", "Project", "Optional --project"))
                .child(field_input(s, "print_timeout", "Print timeout", "e.g. 120s"))
                .child(hairline())
                .child(field_toggle(s, "sandbox", "Sandbox", "Run inside sandbox", false))
                .child(field_toggle(s, "disable_slash_commands", "Disable slash commands", "Skip slash expansion", false))
                .child(field_toggle(s, "dangerously_skip_permissions", "Skip permissions", "Bypass confirmation prompts", true));
        }
    }
    c.child(hairline())
        .child(field_input(s, "extra_args", "Extra CLI args", "Space-separated flags"))
}

pub fn render_agents(s: &DesktopState) -> El {
    let mut tabs = chip_row();
    for &ag in AGENTS {
        let a = ag.to_string();
        let is_def = s.prefs.default_agent == ag;
        let label = if is_def { format!("{ag} •") } else { ag.to_string() };
        tabs = tabs.child(tab_chip(format!("ag-tab-{ag}"), label, s.selected_agent_cfg == ag).on_press(
            move |st: &mut DesktopState| {
                st.selected_agent_cfg = a.clone();
                st.sync_agent_edits();
            },
        ));
    }

    let is_def = s.prefs.default_agent == s.selected_agent_cfg;
    let rt = s.catalog.runtimes.iter().find(|r| r.id == s.selected_agent_cfg);
    let inst_pill = match rt {
        Some(r) if r.installed => pill_badge("Installed", green(), bg()),
        Some(r) if r.install_cmd.is_some() => {
            let id = r.id.clone();
            secondary_pill(format!("ag-inst-{id}"), "Install", accent()).on_press(move |st: &mut DesktopState| {
                st.send_rpc(RpcCmd::InstallCatalogItem(id.clone()));
            })
        }
        _ => el(),
    };

    col().w_full().gap(12.0)
        .child(tabs)
        .child(
            card()
                .child(
                    row().w_full().center_y().gap(8.0)
                        .child(
                            col().grow(1.0).gap(2.0)
                                .child(lbl_b(agent_title(&s.selected_agent_cfg), 16.0, white()))
                                .child(lbl(if is_def { "Default agent for chat & voice" } else { "Select Set as default to switch active runtime" }, 11.5, if is_def { green() } else { muted() })),
                        )
                        .child(inst_pill)
                        .child(if is_def {
                            pill_badge("Default", green(), surface_alt())
                        } else {
                            primary_pill("ag-set-def", "Set as default").on_press(|st: &mut DesktopState| {
                                st.prefs.default_agent = st.selected_agent_cfg.clone();
                                st.prefs.save();
                                st.apply_agent_edits();
                                st.send_rpc(RpcCmd::SaveAgentConfig { default_backend: st.prefs.default_agent.clone(), agents: st.agent_configs.clone() });
                            })
                        }),
                ),
        )
        .child(render_agent_fields(s))
        .child(
            row().w_full().gap(10.0)
                .child(secondary_pill("ag-reset", "Reset", text_col()).on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SyncAll);
                    st.show_toast("Reloaded agent config from daemon");
                }))
                .child(el().grow(1.0))
                .child(primary_pill("ag-save", "Save configuration").on_press(|st: &mut DesktopState| {
                    st.apply_agent_edits();
                    st.send_rpc(RpcCmd::SaveAgentConfig { default_backend: st.prefs.default_agent.clone(), agents: st.agent_configs.clone() });
                })),
        )
        .child(lbl("Persisted to ~/.config/vayu/config.toml on the daemon and applied on the next turn.", 11.2, muted()))
}
