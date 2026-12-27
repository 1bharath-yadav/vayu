//! Settings → Swarm (Firstmate) view using flat hairline rows, segmented controls,
//! sliding switches, and press-to-arm rule deletion.

use rune::{El, col, el};
use serde_json::{Value, json};

use crate::components::{
    confirm_pill, group_heading, page_header, segmented_groove, segmented_item, settings_group,
    settings_row, settings_switch_row,
};
use crate::rpc::RpcCmd;
use crate::state::{AGENTS, DesktopState};
use crate::theme::{accent, input_box, muted, primary_pill, secondary_pill, text_col};

fn str_field(s: &DesktopState, key: &str, default: &str) -> String {
    s.swarm_config.get(key).and_then(Value::as_str).unwrap_or(default).to_string()
}

fn bool_field(s: &DesktopState, key: &str, default: bool) -> bool {
    s.swarm_config.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn set_field(st: &mut DesktopState, key: &str, val: Value) {
    if !st.swarm_config.is_object() {
        st.swarm_config = json!({});
    }
    if let Some(m) = st.swarm_config.as_object_mut() {
        m.insert(key.to_string(), val);
    }
}

fn sw_input_row(s: &DesktopState, key: &str, title: &str, sub: &str, placeholder: &str, w: f32) -> El {
    let k = key.to_string();
    let input = if let Some(ed) = s.swarm_edits.get(key) {
        input_box(ed, format!("sw-in-{key}"), title, placeholder).on_edit(move |st: &mut DesktopState| {
            st.swarm_edits.entry(k.clone()).or_insert_with(|| rune::TextEdit::new(""))
        })
    } else {
        let tmp = rune::TextEdit::new("");
        input_box(&tmp, format!("sw-in-{key}"), title, placeholder).on_edit(move |st: &mut DesktopState| {
            st.swarm_edits.entry(k.clone()).or_insert_with(|| rune::TextEdit::new(""))
        })
    };
    settings_row(None, None, title, sub, muted(), el().w(w).child(input))
}

fn sw_seg_row(s: &DesktopState, key: &str, title: &str, sub: &str, opts: &[&str], default: &str) -> El {
    let cur = str_field(s, key, default);
    let seg = segmented_groove(
        opts.iter().map(|&o| {
            let disp = if o.is_empty() { "Default" } else { o };
            let k = key.to_string();
            let v = o.to_string();
            segmented_item(format!("sw-c-{key}-{disp}"), disp, cur == o).on_press(move |st: &mut DesktopState| {
                set_field(st, &k, Value::String(v.clone()));
            })
        }).collect(),
    );
    settings_row(None, None, title, sub, muted(), seg)
}

fn sw_toggle_row(s: &DesktopState, key: &str, title: &str, sub: &str, default: bool, danger: bool) -> El {
    let on = bool_field(s, key, default);
    let k = key.to_string();
    settings_switch_row(format!("sw-t-{key}"), None, title, sub, on, danger).on_press(
        move |st: &mut DesktopState| set_field(st, &k, Value::Bool(!on)),
    )
}

fn firstmate_presets() -> Value {
    json!([
        { "when": "Big multi-file feature, architecture, or deep debugging", "agent": "codex", "model": "", "effort": "high", "why": "High-reasoning model" },
        { "when": "Frontend UI components, themes, plugins, or visual polish", "agent": "agy", "model": "Gemini Helium (High)", "effort": "medium", "why": "Strong UI iteration" },
        { "when": "Fresh web context, docs lookup, or research", "agent": "claude", "model": "", "effort": "low", "why": "Fast grounded synthesis" },
        { "when": "Narrow mechanical edit, typo fix, or small test update", "agent": "codex", "model": "", "effort": "low", "why": "Fast low-cost execution" }
    ])
}

pub fn render_swarm(s: &DesktopState) -> El {
    let rules = s.swarm_config.get("dispatch_rules").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut disp_rows = vec![
        sw_seg_row(s, "preferred_provider", "Preferred provider", "Bias routing when quota is equal", &["", "codex", "claude", "omp", "opencode", "agy"], ""),
        sw_toggle_row(s, "shared_quota", "Shared quota budget", "Skip per-provider quota ranking", false, false),
    ];
    if rules.is_empty() {
        disp_rows.push(settings_row(
            None,
            None,
            "No dispatch rules yet",
            "Load Firstmate presets to route tasks by complexity",
            muted(),
            secondary_pill("sw-presets", "Load presets", accent()).on_press(|st: &mut DesktopState| {
                set_field(st, "dispatch_rules", firstmate_presets());
                st.show_toast("Loaded Firstmate dispatch presets");
            }),
        ));
    } else {
        for (i, r) in rules.iter().enumerate() {
            let when = r.get("when").and_then(Value::as_str).unwrap_or("Task rule").to_string();
            let ag = r.get("agent").and_then(Value::as_str).unwrap_or("codex").to_string();
            let eff = r.get("effort").and_then(Value::as_str).unwrap_or("").to_string();
            let meta = if eff.is_empty() { ag } else { format!("{ag} · {eff}") };
            let arm_id = format!("sw-rdel-{i}");
            let armed = s.confirm_state.is_armed(&arm_id, s.now);
            disp_rows.push(settings_row(
                None,
                None,
                format!("Rule {} · {meta}", i + 1),
                when,
                muted(),
                confirm_pill(format!("sw-rdel-btn-{i}"), "Delete", "Confirm?", armed).on_press(
                    move |st: &mut DesktopState, tx: &mut rune::Tx| {
                        if st.confirm_state.press(&arm_id, st.now, tx) {
                            let mut list = st.swarm_config.get("dispatch_rules").and_then(Value::as_array).cloned().unwrap_or_default();
                            if i < list.len() { list.remove(i); }
                            set_field(st, "dispatch_rules", Value::Array(list));
                        }
                    },
                ),
            ));
        }
    }

    col()
        .w_full()
        .gap(16.0)
        .child(page_header(
            "Swarm (Firstmate)",
            Some("Orchestrator contract, watcher behavior, capacity guards, and dispatch profiles"),
            vec![
                secondary_pill("sw-refresh", "Reload", text_col()).on_press(|st: &mut DesktopState| st.send_rpc(RpcCmd::SyncAll)),
                primary_pill("sw-save", "Save").on_press(|st: &mut DesktopState| {
                    st.apply_swarm_edits();
                    st.send_rpc(RpcCmd::SaveSwarmConfig(st.swarm_config.clone()));
                }),
            ],
        ))
        .child(
            col().w_full().child(group_heading("First Mate & Contract")).child(settings_group(vec![
                settings_row(None, None, "Role", "Default orchestration posture", muted(), segmented_groove(
                    ["firstmate", "captain", "solo"].into_iter().map(|o| {
                        let cur = str_field(s, "role", "firstmate");
                        let v = o.to_string();
                        segmented_item(format!("sw-c-role-{o}"), o, cur == o).on_press(move |st: &mut DesktopState| set_field(st, "role", Value::String(v.clone())))
                    }).collect(),
                )),
                sw_seg_row(s, "backend", "Runtime backend", "Process multiplexer for crew", &["auto", "herdr", "tmux"], "auto"),
                sw_seg_row(s, "worktree_tool", "Worktree tool", "Branch isolation tool", &["auto", "git", "treehouse"], "auto"),
                sw_seg_row(s, "default_agent", "Default crew agent", "Fallback worker runtime", AGENTS, "omp"),
                sw_seg_row(s, "default_delivery_mode", "Delivery mode", "How completed branches land", &["direct-PR", "local-only", "no-mistakes"], "direct-PR"),
                sw_input_row(s, "branch_prefix", "Branch prefix", "Prefix for crew branches", "fm/", 120.0),
                sw_toggle_row(s, "default_yolo", "Standing auto-merge (yolo)", "Allow merging without per-task prompt", false, true),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Supervision & Calm")).child(settings_group(vec![
                sw_input_row(s, "supervision_model", "Supervision model", "Optional model pin for watcher triage", "default", 190.0),
                sw_seg_row(s, "supervision_effort", "Supervision effort", "Watcher reasoning depth", &["", "low", "medium", "high", "xhigh"], ""),
                sw_toggle_row(s, "calm", "Calm mode", "Hide routine mid-turn chatter", false, false),
                sw_seg_row(s, "calm_ship", "Calm sprite", "Status indicator style", &["boat", "spaceship"], "boat"),
                sw_toggle_row(s, "wait_no_turns", "Wait spends zero turns", "Keep idle watchers in deterministic scripts", true, false),
                sw_toggle_row(s, "fast_wake", "Fast wake", "Wake promptly on worker completion", true, false),
                sw_toggle_row(s, "orphan_terminal_alarms", "Orphan terminal alarms", "Alert when background terminals linger", true, false),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Capacity & Limits")).child(settings_group(vec![
                sw_input_row(s, "max_workers", "Max workers", "Concurrent crew limit", "3", 100.0),
                sw_input_row(s, "stall_sec", "Stall timeout (s)", "Alert threshold for silent worker", "300", 100.0),
                sw_input_row(s, "progress_sweep_sec", "Sweep interval (s)", "Periodic health sweep", "120", 100.0),
                sw_input_row(s, "startup_memory_budget", "Memory budget (words)", "Prompt context cap on start", "7500", 100.0),
                sw_input_row(s, "min_avail_gb", "Min RAM reserve (GB)", "Pause spawning below free RAM", "2", 100.0),
                sw_input_row(s, "min_disk_gb", "Min disk reserve (GB)", "Pause spawning below free disk", "10", 100.0),
            ])),
        )
        .child(col().w_full().child(group_heading("Crew Dispatch Profiles")).child(settings_group(disp_rows)))
}
