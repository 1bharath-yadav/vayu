//! Right-side Concepts & Presets drawer for the Artifact Runner, matching Android `ArtifactPanel.kt`.

use rune::{El, ScrollSpec, col, el, row};
use serde_json::Value;

use crate::models::ArtifactItem;
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, amber, bg, border, drawer_bg, IC_CLOSE, mint, muted, red, surface, surface_alt, text_col,
    white, hairline, icon_btn, lbl, lbl_b, pill_badge, secondary_pill, section_label,
};

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let cut: String = s.chars().take(max.saturating_sub(1)).collect();
        format!("{}…", cut.trim_end())
    } else {
        s.to_string()
    }
}

fn preset_summary(p: &Value) -> String {
    let Some(vals) = p.get("values").and_then(Value::as_object) else {
        return String::new();
    };
    let mut keys: Vec<&String> = vals.keys().collect();
    keys.sort();
    keys.into_iter()
        .take(4)
        .filter_map(|k| {
            let v = vals.get(k)?.as_str()?;
            (!v.is_empty()).then(|| format!("{k}={v}"))
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn render_concepts_panel(s: &DesktopState, art: &ArtifactItem) -> El {
    let concepts = art.concepts();
    let cur_concept = concepts
        .iter()
        .find(|c| c.get("id").and_then(Value::as_str) == Some(s.selected_concept_id.as_str()))
        .or_else(|| concepts.first());
    let cur_cid = cur_concept
        .and_then(|c| c.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut content = col()
        .w_full()
        .padding(14.0)
        .gap(6.0)
        .child(lbl_b(truncate_chars(&art.name, 30), 14.0, white()))
        .child(lbl(art.category.clone(), 11.0, muted()));

    if !concepts.is_empty() {
        content = content.child(el().pt(6.0).child(section_label("MENU")));
        for c in &concepts {
            let cid = c.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let title = c.get("label").and_then(Value::as_str).unwrap_or(&cid).to_string();
            let desc = c.get("description").and_then(Value::as_str).unwrap_or("");
            let active = cid == cur_cid;
            let builtin_count = c
                .get("presets")
                .and_then(Value::as_array)
                .map(|a| a.len())
                .unwrap_or(0);
            let saved_count = art
                .saved_presets
                .iter()
                .filter(|sp| sp.get("concept_id").and_then(Value::as_str) == Some(cid.as_str()))
                .count();
            let total = builtin_count + saved_count;
            let cid_click = cid.clone();

            content = content.child(
                row()
                    .key(format!("panel-c-{cid}"))
                    .role("button")
                    .w_full()
                    .px(12.0)
                    .py(10.0)
                    .radius(12.0)
                    .fill(if active { surface_alt() } else { drawer_bg() })
                    .border(1.0, if active { border() } else { drawer_bg() })
                    .center_y()
                    .gap(8.0)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(lbl_b(truncate_chars(&title, 26), 13.0, if active { white() } else { text_col() }))
                            .child(if !desc.is_empty() {
                                lbl(truncate_chars(desc, 34), 11.0, muted())
                            } else {
                                el()
                            }),
                    )
                    .child(if total > 0 {
                        lbl_b(total.to_string(), 11.0, if active { accent() } else { muted() })
                    } else {
                        el()
                    })
                    .on_press(move |st: &mut DesktopState| {
                        st.open_concept(&cid_click);
                        st.panel_open = true;
                    }),
            );
        }
    }

    if let Some(c) = cur_concept {
        let mut presets: Vec<(Value, bool)> = c
            .get("presets")
            .and_then(Value::as_array)
            .map(|a| a.iter().cloned().map(|p| (p, false)).collect())
            .unwrap_or_default();
        for sp in &art.saved_presets {
            if sp.get("concept_id").and_then(Value::as_str) == Some(cur_cid.as_str()) {
                presets.push((sp.clone(), true));
            }
        }
        if !presets.is_empty() {
            content = content
                .child(el().py(6.0).child(hairline()))
                .child(section_label("PRESETS"));
            for (p, is_saved) in presets {
                let pid = p.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                let title = p.get("label").and_then(Value::as_str).unwrap_or(&pid).to_string();
                let desc = p.get("description").and_then(Value::as_str).unwrap_or("");
                let active = pid == s.selected_preset_id;
                let summary = preset_summary(&p);
                let p_clone = p.clone();
                let aid_del = art.id.clone();
                let cid_del = cur_cid.clone();
                let pid_del = pid.clone();

                let badge = if active {
                    pill_badge(
                        if s.preset_dirty { "Edited" } else { "Loaded" },
                        if s.preset_dirty { amber() } else { accent() },
                        bg(),
                    )
                } else if is_saved {
                    pill_badge("Saved", mint(), bg())
                } else {
                    el()
                };

                content = content.child(
                    col()
                        .key(format!("panel-p-{pid}"))
                        .role("button")
                        .w_full()
                        .px(12.0)
                        .py(10.0)
                        .radius(12.0)
                        .fill(if active { surface_alt() } else { surface() })
                        .border(1.0, if active { accent() } else { border() })
                        .gap(4.0)
                        .child(
                            row()
                                .w_full()
                                .center_y()
                                .gap(6.0)
                                .child(lbl_b(truncate_chars(&title, 22), 13.0, if active { white() } else { text_col() }).grow(1.0))
                                .child(badge)
                                .child(if is_saved {
                                    secondary_pill(format!("panel-pdel-{pid}"), "×", red()).on_press(
                                        move |st: &mut DesktopState| {
                                            st.send_rpc(RpcCmd::DeleteArtifactPreset {
                                                artifact_id: aid_del.clone(),
                                                concept_id: cid_del.clone(),
                                                preset_id: pid_del.clone(),
                                            });
                                        },
                                    )
                                } else {
                                    el()
                                }),
                        )
                        .child(if !desc.is_empty() {
                            lbl(truncate_chars(desc, 42), 11.0, muted())
                        } else {
                            el()
                        })
                        .child(if !summary.is_empty() {
                            lbl(truncate_chars(&summary, 42), 10.5, mint())
                        } else {
                            el()
                        })
                        .on_press(move |st: &mut DesktopState| {
                            st.apply_preset(&p_clone);
                        }),
                );
            }
        }
    }

    col()
        .key("artifact-right-panel")
        .w(300.0)
        .h_full()
        .fill(drawer_bg())
        .border(1.0, border())
        .child(
            row()
                .w_full()
                .px(16.0)
                .py(14.0)
                .center_y()
                .gap(8.0)
                .child(lbl_b("Concepts", 18.0, white()).grow(1.0))
                .child(
                    icon_btn("panel-close", &IC_CLOSE, 30.0, surface_alt(), muted()).on_press(
                        |st: &mut DesktopState| {
                            st.panel_open = false;
                        },
                    ),
                ),
        )
        .child(hairline())
        .child(
            col()
                .key("artifact-panel-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(content),
        )
}
