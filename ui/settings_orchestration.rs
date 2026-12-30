//! Unified Settings → Agents, Dots & Swarm hub (`Agents | Dots | Swarm`)
//! plus `OrchestrationState` (kept out of `state.rs` to stay modular and under 700 lines).

use std::collections::BTreeMap;

use rune::{El, TextEdit, col, row};
use serde_json::{Value, json};

use crate::components::{segmented_groove, segmented_item};
use crate::rpc::RpcCmd;
use crate::settings_agents::render_agents;
use crate::settings_dots::render_dots;
use crate::settings_swarm::render_swarm;
use crate::state::DesktopState;

pub struct OrchestrationState {
    pub subtab: String, // "agents" | "dots" | "swarm"
    pub selected_dot_id: String,
    pub dot_detail: Value,
    pub dot_mem: Vec<Value>,
    pub dot_mem_query: TextEdit,
    pub dot_mem_add_text: TextEdit,
    pub dot_mem_add_kind: String,
    pub dot_mem_add_pin: bool,
    pub dot_new_open: bool,
    pub dot_new_id: TextEdit,
    pub dot_new_name: TextEdit,
    pub dot_new_role: TextEdit,
    pub dot_new_agent: String,
    pub dot_edits: BTreeMap<String, TextEdit>,
    pub dot_edits_dirty: bool,
    pub route_config: Value,
    pub route_grace_in: TextEdit,
    pub sw_proj_name: TextEdit,
    pub sw_proj_cap: TextEdit,
    pub sw_rule_open: bool,
    pub sw_rule_when: TextEdit,
    pub sw_rule_model: TextEdit,
    pub sw_rule_why: TextEdit,
    pub sw_rule_agent: String,
    pub sw_rule_effort: String,
    pub ui_mode: String, // "markdown" (primary) | "openui"
}

impl Default for OrchestrationState {
    fn default() -> Self {
        Self {
            subtab: "agents".into(),
            selected_dot_id: "firstmate".into(),
            dot_detail: json!({}),
            dot_mem: Vec::new(),
            dot_mem_query: TextEdit::new(""),
            dot_mem_add_text: TextEdit::new(""),
            dot_mem_add_kind: "fact".into(),
            dot_mem_add_pin: false,
            dot_new_open: false,
            dot_new_id: TextEdit::new(""),
            dot_new_name: TextEdit::new(""),
            dot_new_role: TextEdit::new("specialist"),
            dot_new_agent: "codex".into(),
            dot_edits: BTreeMap::new(),
            dot_edits_dirty: false,
            route_config: json!({
                "mic_stt_target": "firstmate",
                "mic_grace_ms": 1800,
                "mic_speak_reply": true,
                "live_strict_fail_loud": true,
            }),
            route_grace_in: TextEdit::new("1800"),
            sw_proj_name: TextEdit::new(""),
            sw_proj_cap: TextEdit::new("2"),
            sw_rule_open: false,
            sw_rule_when: TextEdit::new(""),
            sw_rule_model: TextEdit::new(""),
            sw_rule_why: TextEdit::new(""),
            sw_rule_agent: "codex".into(),
            sw_rule_effort: "high".into(),
            ui_mode: "markdown".into(),
        }
    }
}

impl OrchestrationState {
    pub fn sync_dot_edits(&mut self) {
        let obj = self.dot_detail.as_object();
        self.dot_edits.clear();
        self.dot_edits_dirty = false;
        for k in ["name", "role", "model", "effort", "instructions", "schedule", "default_agent"] {
            let v = obj.and_then(|m| m.get(k)).and_then(Value::as_str).unwrap_or("");
            self.dot_edits.insert(k.to_string(), TextEdit::new(v));
        }
        for k in ["allowed_skills", "allowed_actuators"] {
            let v = obj
                .and_then(|m| m.get(k))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            self.dot_edits.insert(k.to_string(), TextEdit::new(&v));
        }
    }

    pub fn build_dot_patch(&self) -> Value {
        let get_s = |k: &str| self.dot_edits.get(k).map(|e| e.text.trim().to_string()).unwrap_or_default();
        let get_list = |k: &str| -> Vec<String> {
            get_s(k)
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        };
        json!({
            "id": self.selected_dot_id,
            "name": get_s("name"),
            "role": get_s("role"),
            "default_agent": get_s("default_agent"),
            "model": get_s("model"),
            "effort": get_s("effort"),
            "instructions": get_s("instructions"),
            "allowed_skills": get_list("allowed_skills"),
            "allowed_actuators": get_list("allowed_actuators"),
            "schedule": get_s("schedule"),
        })
    }

    pub fn sync_route_edits(&mut self) {
        let g = self.route_config.get("mic_grace_ms").and_then(Value::as_u64).unwrap_or(1800);
        self.route_grace_in = TextEdit::new(&g.to_string());
    }
}

pub fn render_orchestration(s: &DesktopState) -> El {
    let cur = s.orch.subtab.as_str();
    let switcher = segmented_groove(
        [("agents", "Agents"), ("dots", "Dots"), ("swarm", "Swarm")]
            .into_iter()
            .map(|(id, label)| {
                let id_s = id.to_string();
                segmented_item(format!("orch-tab-{id}"), label, cur == id).on_press(move |st: &mut DesktopState| {
                    st.orch.subtab = id_s.clone();
                    match id_s.as_str() {
                        "dots" => {
                            let target = st.orch.selected_dot_id.clone();
                            st.send_rpc(RpcCmd::ListDots);
                            st.send_rpc(RpcCmd::GetDot(target.clone()));
                            st.send_rpc(RpcCmd::DotMemLs { id: target, query: st.orch.dot_mem_query.text.clone() });
                            st.send_rpc(RpcCmd::GetRouteConfig);
                        }
                        "swarm" => st.send_rpc(RpcCmd::SyncAll),
                        _ => {}
                    }
                })
            })
            .collect(),
    );

    let body = match cur {
        "dots" => render_dots(s),
        "swarm" => render_swarm(s),
        _ => render_agents(s),
    };

    col().w_full().gap(14.0).child(row().w_full().child(switcher)).child(body)
}
