//! Artifact concept & action runner detail pane (split from `artifacts_view.rs`).

use rune::{El, ScrollSpec, Tx, col, el, row, text_input};
use serde_json::{Value, json};
use crate::artifact_panel::render_concepts_panel;
use crate::models::{ActiveTab, ArtifactItem};
use crate::rpc::{RpcCmd, open_html_artifact};
use crate::state::DesktopState;
use crate::theme::{
    accent, bg, border, green, IC_BACK, IC_PANEL,
    ink, mint, muted, red, surface, surface_alt, text_col, white, card, chip_row,
    icon_btn, input_box, pill_badge, primary_pill, secondary_pill, section_label, tab_chip,
};

use crate::artifacts_view::{render_deps_card, render_formats_card, render_job_card};

pub(super) fn render_runner(s: &DesktopState, art: &ArtifactItem) -> El {
    let concept = art.concepts().into_iter().find(|c| c.get("id").and_then(Value::as_str) == Some(s.selected_concept_id.as_str()));
    let title = concept.as_ref().and_then(|c| c.get("label")).and_then(Value::as_str).unwrap_or(&art.name).to_string();
    let act_meta = art.actions().into_iter().find(|a| a.get("id").and_then(Value::as_str) == Some(s.selected_action_id.as_str()));
    let has_out = act_meta.as_ref().and_then(|a| a.get("output_ext")).and_then(Value::as_str).is_some_and(|e| !e.is_empty());
    let is_ytdlp = act_meta.as_ref().and_then(|a| a.get("bin")).and_then(Value::as_str) == Some("yt-dlp");

    let mut body = col().w_full().gap(9.0).padding(18.0);
    body = body.child(
        row().w_full().center_y().gap(10.0)
            .child(icon_btn("run-back", &IC_BACK, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                if !st.selected_concept_id.is_empty() { st.selected_concept_id.clear(); } else { st.selected_artifact_id.clear(); }
            }))
            .child(crate::theme::lbl_b(&title, 20.0, white()).grow(1.0))
            .child(if art.has_html && !art.http_url.is_empty() {
                let u = art.http_url.clone();
                let aid = art.id.clone();
                let nm = title.clone();
                primary_pill("run-web", "Open").on_press(move |_: &mut DesktopState| {
                    open_html_artifact(&aid, &u, &nm);
                })
            } else { el() })
            .child(if !art.concepts().is_empty() {
                icon_btn(
                    "run-panel",
                    &IC_PANEL,
                    34.0,
                    if s.panel_open { white() } else { surface_alt() },
                    if s.panel_open { ink() } else { text_col() },
                )
                .on_press(|st: &mut DesktopState| {
                    st.panel_open = !st.panel_open;
                })
            } else { el() })
            .child(secondary_pill("run-deps", "Deps", text_col()).on_press(|st: &mut DesktopState| { st.deps_open = !st.deps_open; })),
    );

    if s.deps_open { body = body.child(render_deps_card(s, art)); }

    // One-click pointer binding for Inference Artifacts so Settings stays thin.
    if art.category == "Inference" && !s.selected_concept_id.is_empty() {
        let cid = s.selected_concept_id.clone();
        let aid = art.id.clone();
        let binding = match (aid.as_str(), cid.as_str()) {
            ("sherpa-onnx-studio", "parakeet-stt") => Some(("stt", "sherpa-onnx", "parakeet-tdt-0.6b-v3", "Set as active STT")),
            ("sherpa-onnx-studio", "whisper-stt") => Some(("stt", "sherpa-onnx", "sherpa-whisper-tiny", "Set as active STT")),
            ("sherpa-onnx-studio", "kokoro-tts") => Some(("tts", "sherpa-onnx", "kokoro-82m-int8", "Set as active TTS")),
            ("sherpa-onnx-studio", "piper-tts") => Some(("tts", "sherpa-onnx", "piper", "Set as active TTS")),
            ("sherpa-onnx-studio", "silero-vad") => Some(("vad", "silero-vad-v5", "", "Set as active VAD")),
            ("ollama-studio", "stt") => Some(("stt", "ollama", "", "Set as active STT")),
            ("ollama-studio", "tts") => Some(("tts", "ollama", "", "Set as active TTS")),
            ("whisper-cpp-studio", "transcribe") => Some(("stt", "whisper-cli", "", "Set as active STT")),
            _ => None,
        };
        if let Some((role, prov, def_model, btn_label)) = binding {
            let is_active = match role {
                "stt" => s.prefs.stt_artifact_id == aid && s.prefs.stt_concept_id == cid,
                "tts" => s.prefs.tts_artifact_id == aid && s.prefs.tts_concept_id == cid,
                _ => s.prefs.vad_artifact_id == aid && s.prefs.vad_concept_id == cid,
            };
            let cur_model = if role == "tts" && prov == "ollama" {
                s.params_draft.get("tts_model").cloned().unwrap_or_default()
            } else {
                s.params_draft.get("model")
                    .cloned()
                    .or_else(|| s.param_edits.get("model").map(|e| e.text.trim().to_string()))
                    .unwrap_or_default()
            };
            let chosen_model = if role != "vad" && prov == "ollama" && !cur_model.is_empty() {
                cur_model
            } else {
                def_model.to_string()
            };
            let chosen_voice = if role == "tts" {
                if prov == "ollama" {
                    s.params_draft.get("voice").cloned().unwrap_or_default()
                } else {
                    s.params_draft.get("sid").cloned().unwrap_or_default()
                }
            } else {
                String::new()
            };
            let model_matches = match role {
                "stt" => s.prefs.stt_model == chosen_model,
                "tts" => s.prefs.tts_model == chosen_model,
                _ => true,
            };
            let voice_matches = role != "tts" || s.prefs.tts_voice == chosen_voice;
            let exact_match = is_active && model_matches && voice_matches;
            let status_txt = if exact_match {
                format!("Active {} pointer in Settings", role.to_uppercase())
            } else if role == "tts" && !chosen_voice.is_empty() {
                format!("Point Settings TTS → {aid} / {cid} · voice {chosen_voice}")
            } else if !chosen_model.is_empty() {
                format!("Point Settings {} → {aid} / {cid} · {chosen_model}", role.to_uppercase())
            } else {
                format!("Point Settings {} → {aid} / {cid}", role.to_uppercase())
            };
            body = body.child(
                card().child(
                    row().w_full().center_y().gap(8.0)
                        .child(crate::theme::lbl(status_txt, 11.8, if exact_match { green() } else { muted() }).grow(1.0))
                        .child(if exact_match {
                            pill_badge("Active", green(), bg())
                        } else {
                            let label = if is_active { "Update" } else { btn_label };
                            primary_pill(format!("inf-use-{role}"), label).on_press(move |st: &mut DesktopState| {
                                match role {
                                    "stt" => {
                                        st.prefs.stt_provider = prov.into();
                                        st.prefs.stt_model = chosen_model.clone();
                                        st.prefs.stt_artifact_id = aid.clone();
                                        st.prefs.stt_concept_id = cid.clone();
                                    }
                                    "tts" => {
                                        st.prefs.tts_provider = prov.into();
                                        st.prefs.tts_model = chosen_model.clone();
                                        st.prefs.tts_voice = chosen_voice.clone();
                                        st.prefs.tts_artifact_id = aid.clone();
                                        st.prefs.tts_concept_id = cid.clone();
                                    }
                                    _ => {
                                        st.prefs.vad_provider = prov.into();
                                        st.prefs.vad_artifact_id = aid.clone();
                                        st.prefs.vad_concept_id = cid.clone();
                                    }
                                }
                                st.prefs.save();
                                st.show_toast(format!("Settings {} → {}", role.to_uppercase(), cid));
                            })
                        }),
                ),
            );
        }
    }

    // Inline preset selector bar (matches right-side drawer on Android)
    if let Some(c) = &concept
        && let Some(presets) = c.get("presets").and_then(Value::as_array)
        && (!presets.is_empty() || s.panel_open)
    {
        let mut p_row = chip_row();
        for p in presets {
            let pid = p.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let lbl = p.get("label").and_then(Value::as_str).unwrap_or(&pid).to_string();
            let p_clone = p.clone();
            p_row = p_row.child(tab_chip(format!("pre-{pid}"), lbl, s.selected_preset_id == pid)
                .on_press(move |st: &mut DesktopState| st.apply_preset(&p_clone)));
        }
        for sp in &art.saved_presets {
            if sp.get("concept_id").and_then(Value::as_str) != Some(s.selected_concept_id.as_str()) { continue; }
            let pid = sp.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let lbl = sp.get("label").and_then(Value::as_str).unwrap_or(&pid).to_string();
            let sp_clone = sp.clone();
            let aid_d = art.id.clone();
            let cid_d = s.selected_concept_id.clone();
            let pid_d = pid.clone();
            p_row = p_row
                .child(tab_chip(format!("spre-{pid}"), format!("★ {lbl}"), s.selected_preset_id == pid)
                    .on_press(move |st: &mut DesktopState| st.apply_preset(&sp_clone)))
                .child(secondary_pill(format!("spdel-{pid}"), "×", red()).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::DeleteArtifactPreset { artifact_id: aid_d.clone(), concept_id: cid_d.clone(), preset_id: pid_d.clone() });
                }));
        }
        if s.preset_dirty {
            p_row = p_row.child(primary_pill("save-pre-open", "Save preset").on_press(|st: &mut DesktopState| {
                st.save_preset_open = !st.save_preset_open;
            }));
        }
        body = body.child(p_row);
    }

    if s.save_preset_open {
        let aid = art.id.clone();
        let cid = s.selected_concept_id.clone();
        body = body.child(
            card().child(section_label("SAVE CUSTOM PRESET"))
                .child(text_input(&s.save_preset_name, rune::tok::type_::BODY).key("sp-name").label("Preset name")
                    .placeholder("Preset name", muted()).color(text_col()).w_full().px(12.0).py(9.0).radius(10.0).fill(bg()).border(1.0, border())
                    .on_edit(|st: &mut DesktopState| &mut st.save_preset_name))
                .child(text_input(&s.save_preset_desc, rune::tok::type_::BODY).key("sp-desc").label("Description")
                    .placeholder("Description (optional)", muted()).color(text_col()).w_full().px(12.0).py(9.0).radius(10.0).fill(bg()).border(1.0, border())
                    .on_edit(|st: &mut DesktopState| &mut st.save_preset_desc))
                .child(primary_pill("sp-save", "Save").on_press(move |st: &mut DesktopState| {
                    let lbl = st.save_preset_name.text.trim().to_string();
                    if lbl.is_empty() { return; }
                    let vals = st.build_params_json();
                    st.send_rpc(RpcCmd::SaveArtifactPreset {
                        artifact_id: aid.clone(), concept_id: cid.clone(), label: lbl,
                        description: st.save_preset_desc.text.trim().to_string(),
                        action: st.selected_action_id.clone(), values: vals,
                    });
                    st.save_preset_open = false;
                    st.preset_dirty = false;
                })),
        );
    }

    // Core form fields
    let scoped_ids: Option<Vec<String>> = concept.as_ref().and_then(|c| c.get("fields").and_then(Value::as_array))
        .map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect());
    let mut core_card = card();
    let mut adv_card = card();
    let mut adv_count = 0usize;
    for f in art.fields() {
        let fid = f.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(list) = &scoped_ids && !list.contains(&fid) { continue; }
        if has_out && fid == "output" { continue; }
        let label = f.get("label").and_then(Value::as_str).unwrap_or(&fid).to_string();
        let kind = f.get("kind").and_then(Value::as_str).unwrap_or("text");
        let is_adv = f.get("group").and_then(Value::as_str) == Some("advanced");
        let field_el = match kind {
            "toggle" => {
                let on = s.params_draft.get(&fid).is_some_and(|v| v.eq_ignore_ascii_case("true"));
                let k = fid.clone();
                row().w_full().center_y()
                    .child(crate::theme::lbl(label, 12.5, muted()).grow(1.0))
                    .child(secondary_pill(format!("tg-{fid}"), if on { "On" } else { "Off" }, if on { green() } else { muted() })
                        .on_press(move |st: &mut DesktopState| {
                            st.params_draft.insert(k.clone(), if on { "" } else { "true" }.into());
                            st.preset_dirty = !st.selected_preset_id.is_empty();
                        }))
            }
            "select" => {
                let cur = s.params_draft.get(&fid).cloned().unwrap_or_default();
                let allow_clear = f.get("default").and_then(Value::as_str).unwrap_or("").is_empty();
                let opts: Vec<&str> = f.get("options")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let opt_count = opts.len();
                let mut r = chip_row();
                for o in opts {
                    let k = fid.clone();
                    let val = o.to_string();
                    let active = cur == val;
                    let chip_label = if o.is_empty() { "auto" } else { o };
                    r = r.child(tab_chip(format!("sel-{fid}-{o}"), chip_label, active).on_press(move |st: &mut DesktopState| {
                        let next = if active && allow_clear { String::new() } else { val.clone() };
                        st.params_draft.insert(k.clone(), next);
                        st.preset_dirty = !st.selected_preset_id.is_empty();
                    }));
                }
                // Wrap inside a bounded scroll box for large catalogs (39 Ollama / 54 Kokoro voices).
                let opts_el = if opt_count > 12 {
                    col().key(format!("sel-scroll-{fid}")).w_full().max_h(168.0)
                        .scroll(ScrollSpec { stick_bottom: false })
                        .child(r)
                } else {
                    r
                };
                col().w_full().min_w(0.0).gap(4.0).child(crate::theme::lbl(label, 12.0, muted())).child(opts_el)
            }
            _ => {
                let k = fid.clone();
                let mut r = row().w_full().gap(8.0).center_y();
                if let Some(ed) = s.param_edits.get(&fid) {
                    r = r.child(text_input(ed, rune::tok::type_::BODY).key(format!("in-{fid}")).label(&label)
                        .placeholder(label.clone(), muted()).color(text_col()).grow(1.0).px(12.0).py(9.0)
                        .radius(10.0).fill(bg()).border(1.0, border())
                        .on_edit(move |st: &mut DesktopState| st.param_edits.entry(k.clone()).or_insert_with(|| rune::TextEdit::new(""))));
                }
                if kind == "file" || kind == "folder" {
                    let pk = fid.clone();
                    let is_dir = kind == "folder";
                    r = r.child(secondary_pill(format!("pk-{fid}"), if is_dir { "Folder" } else { "File" }, text_col())
                        .on_press(move |st: &mut DesktopState| {
                            let cur = st.param_edits.get(&pk).map(|e| e.text.clone())
                                .or_else(|| st.params_draft.get(&pk).cloned());
                            crate::file_picker::open_picker(
                                st,
                                if is_dir { crate::ui_overlays::FilePickerMode::Folder } else { crate::ui_overlays::FilePickerMode::File },
                                pk.clone(),
                                cur.as_deref(),
                            );
                        }));
                }
                col().w_full().min_w(0.0).gap(4.0).child(crate::theme::lbl(label, 12.0, muted())).child(r)
            }
        };
        if is_adv { adv_card = adv_card.child(field_el); adv_count += 1; } else { core_card = core_card.child(field_el); }
    }
    body = body.child(core_card);

    if art.has_list_formats() {
        body = body.child(render_formats_card(s, &art.id));
    }

    if has_out {
        body = body.child(
            card().child(section_label("OUTPUT FOLDER"))
                .child(row().w_full().gap(8.0).center_y()
                    .child(input_box(&s.output_dir_edit, "out-dir-in", "Output folder", "~/Downloads/Vayu")
                        .grow(1.0)
                        .on_edit(|st: &mut DesktopState| &mut st.output_dir_edit))
                    .child(secondary_pill("out-dir-pick", "Folder", text_col()).on_press(|st: &mut DesktopState| {
                        let cur = st.output_dir_edit.text.clone();
                        crate::file_picker::open_picker(st, crate::ui_overlays::FilePickerMode::Folder, "output_dir", Some(&cur));
                    })))
                .child(crate::theme::lbl(if is_ytdlp {
                    format!("→ {}/<title>.{}", s.output_dir_edit.text.trim(), act_meta.as_ref().and_then(|a| a.get("output_ext")).and_then(Value::as_str).unwrap_or("mp4"))
                } else {
                    format!("→ {}/{}", s.output_dir_edit.text.trim(), s.rename_tpl_edit.text.trim())
                }, 11.0, mint())),
        );
    }

    if adv_count > 0 {
        body = body.child(
            row().key("adv-toggle").role("button").w_full().padding(12.0).radius(12.0)
                .fill(surface()).border(1.0, border()).center_y()
                .child(crate::theme::lbl_b(format!("Advanced flags ({adv_count})"), 12.5, text_col()).grow(1.0))
                .child(crate::theme::lbl_b(if s.show_advanced { "Hide ▴" } else { "Show ▾" }, 11.5, accent()))
                .on_press(|st: &mut DesktopState| { st.show_advanced = !st.show_advanced; }),
        );
        if s.show_advanced { body = body.child(adv_card); }
    }

    if s.preview_open {
        let ptxt = s.preview_cmd.clone();
        body = body.child(
            card().child(section_label("COMMAND PREVIEW"))
                .child(crate::theme::lbl(s.preview_cmd.clone(), 12.0, mint()))
                .child(row().gap(8.0)
                    .child(primary_pill("pre-copy", "Copy").on_press(move |_: &mut DesktopState, tx: &mut Tx| { tx.copy(ptxt.clone()); }))
                    .child(secondary_pill("pre-close", "Close", muted()).on_press(|st: &mut DesktopState| { st.preview_open = false; }))),
        );
    }

    if let Some(j) = &s.active_job && j.artifact_id == art.id {
        body = body.child(render_job_card(s, j));
    }

    // Sticky bottom Preview / Run / Automate bar
    let aid_p = art.id.clone();
    let aid_r = art.id.clone();
    let art_name = art.name.clone();
    let bottom = row().w_full().px(24.0).py(12.0).gap(10.0).fill(bg()).border(1.0, border()).center_y()
        .child(secondary_pill("btn-preview", "Preview", text_col()).on_press(move |st: &mut DesktopState| {
            let params = st.build_params_json();
            st.send_rpc(RpcCmd::PreviewArtifact {
                artifact_id: aid_p.clone(), action_id: st.selected_action_id.clone(),
                concept_id: st.selected_concept_id.clone(), params,
                output_dir: st.output_dir_edit.text.trim().to_string(),
                rename_template: st.rename_tpl_edit.text.trim().to_string(),
                preset_id: st.selected_preset_id.clone(),
            });
        }))
        .child(el().key("btn-run").role("button").grow(1.0).h(40.0).radius(999.0).fill(white()).center()
            .child(crate::theme::lbl_b("Run", 13.5, ink()))
            .on_press(move |st: &mut DesktopState| {
                let params = st.build_params_json();
                st.prefs.output_dir = st.output_dir_edit.text.trim().to_string();
                st.prefs.save();
                st.send_rpc(RpcCmd::RunArtifact {
                    artifact_id: aid_r.clone(), action_id: st.selected_action_id.clone(),
                    concept_id: st.selected_concept_id.clone(), params,
                    output_dir: st.output_dir_edit.text.trim().to_string(),
                    rename_template: st.rename_tpl_edit.text.trim().to_string(),
                    preset_id: st.selected_preset_id.clone(),
                });
            }))
        .child(secondary_pill("btn-automate", "Automate", accent()).on_press(move |st: &mut DesktopState| {
            let params = st.build_params_json();
            let draft = format!("Automate '{art_name}' (action: {}, output: {}) with params: {}", st.selected_action_id, st.output_dir_edit.text.trim(), json!(params));
            st.composer = rune::TextEdit::new(&draft);
            st.active_tab = ActiveTab::Chat;
            st.chat_mode = "chat".into();
        }));

    let main_pane = col().w_full().h_full().fill(bg())
        .child(col().key("art-run-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(body))
        .child(bottom);
    if s.panel_open && !art.concepts().is_empty() {
        row().w_full().h_full().fill(bg())
            .child(el().grow(1.0).min_w(0.0).h_full().child(main_pane))
            .child(render_concepts_panel(s, art))
    } else {
        main_pane
    }
}

