//! Settings → Swarm (Firstmate) configuration matching Android `SwarmConfigView.kt`:
//! role/contract, supervision/calm, capacity limits, and crew dispatch profiles.

use rune::{El, col, el, row};
use serde_json::{Value, json};

use crate::rpc::RpcCmd;
use crate::state::{AGENTS, DesktopState};
use crate::theme::{
    accent, border, muted, red, surface_alt, text_col, card, chip_row, hairline,
    input_box, lbl, lbl_b, primary_pill, secondary_pill, setting_section, tab_chip, toggle_row,
};

fn str_field(s: &DesktopState, key: &str, default: &str) -> String {
    s.swarm_config.get(key).and_then(Value::as_str).unwrap_or(default).to_string()
}

fn bool_field(s: &DesktopState, key: &str, default: bool) -> bool {
    s.swarm_config.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn set_field(st: &mut DesktopState, key: &str, val: Value) {
    if !st.swarm_config.is_object() { st.swarm_config = json!({}); }
    if let Some(m) = st.swarm_config.as_object_mut() { m.insert(key.to_string(), val); }
}

fn sw_input(s: &DesktopState, key: &str, label: &str, placeholder: &str) -> El {
    let k = key.to_string();
    let input = if let Some(ed) = s.swarm_edits.get(key) {
        input_box(ed, format!("sw-in-{key}"), label, placeholder)
            .on_edit(move |st: &mut DesktopState| st.swarm_edits.entry(k.clone()).or_insert_with(|| rune::TextEdit::new("")))
    } else {
        let tmp = rune::TextEdit::new("");
        input_box(&tmp, format!("sw-in-{key}"), label, placeholder)
            .on_edit(move |st: &mut DesktopState| st.swarm_edits.entry(k.clone()).or_insert_with(|| rune::TextEdit::new("")))
    };
    col().w_full().gap(4.0).child(lbl(label.to_string(), 11.5, muted())).child(input)
}

fn sw_chips(s: &DesktopState, key: &str, label: &str, opts: &[&str], default: &str) -> El {
    let cur = str_field(s, key, default);
    let mut r = chip_row();
    for &o in opts {
        let disp = if o.is_empty() { "Default" } else { o };
        let k = key.to_string();
        let v = o.to_string();
        r = r.child(tab_chip(format!("sw-c-{key}-{disp}"), disp, cur == o).on_press(
            move |st: &mut DesktopState| set_field(st, &k, Value::String(v.clone())),
        ));
    }
    col().w_full().gap(4.0).child(lbl(label.to_string(), 11.5, muted())).child(r)
}

fn sw_toggle(s: &DesktopState, key: &str, title: &str, sub: &str, default: bool, danger: bool) -> El {
    let on = bool_field(s, key, default);
    let k = key.to_string();
    toggle_row(format!("sw-t-{key}"), title, sub, on, danger).on_press(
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
    let fm_card = card()
        .child(sw_chips(s, "role", "Role", &["firstmate", "captain", "solo"], "firstmate"))
        .child(sw_chips(s, "backend", "Runtime backend", &["auto", "herdr", "tmux"], "auto"))
        .child(sw_chips(s, "worktree_tool", "Worktree tool", &["auto", "git", "treehouse"], "auto"))
        .child(sw_chips(s, "default_agent", "Default crew agent", AGENTS, "omp"))
        .child(sw_chips(s, "default_delivery_mode", "Delivery mode", &["direct-PR", "local-only", "no-mistakes"], "direct-PR"))
        .child(sw_input(s, "branch_prefix", "Branch prefix", "fm/"))
        .child(hairline())
        .child(sw_toggle(s, "default_yolo", "Standing auto-merge (yolo)", "Allows merging without asking per task", false, true));

    let sup_card = card()
        .child(sw_input(s, "supervision_model", "Supervision model", "Optional model pin for watcher triage"))
        .child(sw_chips(s, "supervision_effort", "Supervision effort", &["", "low", "medium", "high", "xhigh", "max"], ""))
        .child(sw_toggle(s, "calm", "Calm mode", "Hide routine mid-turn chatter", false, false))
        .child(sw_chips(s, "calm_ship", "Calm sprite", &["boat", "spaceship"], "boat"))
        .child(sw_toggle(s, "wait_no_turns", "Wait spends zero turns", "Keep idle watchers in deterministic scripts", true, false))
        .child(sw_toggle(s, "fast_wake", "Fast wake", "Wake promptly on worker completion", true, false))
        .child(sw_toggle(s, "orphan_terminal_alarms", "Orphan terminal alarms", "Alert when background terminals linger", true, false));

    let cap_card = card()
        .child(row().w_full().gap(8.0)
            .child(sw_input(s, "max_workers", "Max workers", "3").grow(1.0))
            .child(sw_input(s, "stall_sec", "Stall timeout (s)", "300").grow(1.0)))
        .child(row().w_full().gap(8.0)
            .child(sw_input(s, "progress_sweep_sec", "Sweep interval (s)", "120").grow(1.0))
            .child(sw_input(s, "startup_memory_budget", "Memory budget (words)", "7500").grow(1.0)))
        .child(row().w_full().gap(8.0)
            .child(sw_input(s, "min_avail_gb", "Min RAM reserve (GB)", "2").grow(1.0))
            .child(sw_input(s, "min_disk_gb", "Min disk reserve (GB)", "10").grow(1.0)));

    let rules = s.swarm_config.get("dispatch_rules").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut disp_card = card()
        .child(sw_chips(s, "preferred_provider", "Preferred provider", &["", "codex", "claude", "omp", "opencode", "agy"], ""))
        .child(sw_toggle(s, "shared_quota", "Shared quota budget", "Skip per-provider quota ranking", false, false))
        .child(hairline());

    if rules.is_empty() {
        disp_card = disp_card.child(lbl("No dispatch rules yet — load Firstmate presets to route tasks cleanly.", 12.0, muted()));
    } else {
        for (i, r) in rules.iter().enumerate() {
            let when = r.get("when").and_then(Value::as_str).unwrap_or("Task rule").to_string();
            let ag = r.get("agent").and_then(Value::as_str).unwrap_or("codex").to_string();
            let eff = r.get("effort").and_then(Value::as_str).unwrap_or("").to_string();
            let meta = if eff.is_empty() { ag } else { format!("{ag} · {eff}") };
            disp_card = disp_card.child(
                row().w_full().padding(10.0).radius(12.0).fill(surface_alt()).border(1.0, border()).center_y().gap(8.0)
                    .child(
                        col().grow(1.0).min_w(0.0).gap(2.0)
                            .child(lbl_b(format!("Rule {} · {meta}", i + 1), 12.0, accent()))
                            .child(lbl(when, 11.8, text_col())),
                    )
                    .child(secondary_pill(format!("sw-rdel-{i}"), "Delete", red()).on_press(move |st: &mut DesktopState| {
                        let mut list = st.swarm_config.get("dispatch_rules").and_then(Value::as_array).cloned().unwrap_or_default();
                        if i < list.len() { list.remove(i); }
                        set_field(st, "dispatch_rules", Value::Array(list));
                    })),
            );
        }
    }

    col().w_full().gap(12.0)
        .child(setting_section("First Mate & Contract"))
        .child(fm_card)
        .child(setting_section("Supervision & Calm"))
        .child(sup_card)
        .child(setting_section("Capacity & Limits"))
        .child(cap_card)
        .child(
            row().w_full().center_y().gap(8.0)
                .child(setting_section("Crew Dispatch Profiles").grow(1.0))
                .child(secondary_pill("sw-presets", "Load presets", accent()).on_press(|st: &mut DesktopState| {
                    set_field(st, "dispatch_rules", firstmate_presets());
                    st.show_toast("Loaded Firstmate dispatch presets");
                })),
        )
        .child(disp_card)
        .child(
            row().w_full().gap(10.0)
                .child(secondary_pill("sw-refresh", "Reload", text_col()).on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SyncAll);
                }))
                .child(el().grow(1.0))
                .child(primary_pill("sw-save", "Save swarm config").on_press(|st: &mut DesktopState| {
                    st.apply_swarm_edits();
                    st.send_rpc(RpcCmd::SaveSwarmConfig(st.swarm_config.clone()));
                })),
        )
        .child(el().w_full().pb(4.0).child(lbl("Changes apply to ~/.config/vayu/config.toml on save.", 11.2, muted())))
}
