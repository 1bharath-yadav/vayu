//! Artifacts Gallery, Concept Showcase, and full Runner matching Android 1:1:
//! - Gallery: List/Grid toggle, category filter, search, Import sheet, Make your own.
//! - Showcase: Deps sheet (live status + Install), concept cards.
//! - Runner: Concept drawer, Open in Browser (for HTML artifacts), live `list-formats` picker,
//!   persisted Output folder (default ~/Downloads/Vayu), Save preset, animated job card,
//!   and sticky Preview / Run / Automate bar.

use rune::{El, ScrollSpec, Tx, col, el, icon, row, text_input};
use serde_json::{Value, json};

use crate::artifact_panel::render_concepts_panel;
use crate::components::{
    PAGE_PAD, confirm_pill, content_rail, empty_state, group_heading, page_header,
    segmented_groove, segmented_item, settings_group, settings_row, status_badge, tone_ok,
    tone_warn,
};
use crate::icons::{IC_ARTIFACTS, IC_GRID, IC_LIST, IC_SEARCH};
use crate::models::{ActiveTab, ArtifactItem, JobItem};
use crate::rpc::{RpcCmd, open_external};
use crate::state::DesktopState;
use crate::theme::{
    accent, amber, bg, border, divider, green, IC_BACK, IC_CHECK, IC_CHEVRON, IC_CLOSE, IC_PANEL,
    ink, mint, muted, red, search_bg, surface, surface_alt, text_col, white, card, chip_row,
    icon_btn, input_box, multiline_input, pill_badge, primary_pill, secondary_pill, section_label,
    tab_chip,
};

fn render_gallery(s: &DesktopState) -> El {
    let q = s.artifact_search.text.trim().to_lowercase();
    let cats = ["all", "Inference", "DevStack", "Media", "Audio", "Utility"];
    let cat_seg = segmented_groove(
        cats.into_iter().map(|c| {
            let cs = c.to_string();
            segmented_item(format!("art-cat-{c}"), if c == "all" { "All" } else { c }, s.artifact_cat == c)
                .on_press(move |st: &mut DesktopState| { st.artifact_cat = cs.clone(); })
        }).collect(),
    );

    let items: Vec<&ArtifactItem> = s
        .artifacts
        .iter()
        .filter(|a| s.artifact_cat == "all" || a.category.eq_ignore_ascii_case(&s.artifact_cat))
        .filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q) || a.description.to_lowercase().contains(&q))
        .collect();

    let mut body = col().w_full().gap(16.0);
    body = body.child(page_header(
        "Artifacts",
        Some("Interactive local tool studios and Inference engines"),
        vec![
            icon_btn("art-view-mode", if s.artifact_grid { &IC_LIST } else { &IC_GRID }, 34.0, surface_alt(), text_col())
                .on_press(|st: &mut DesktopState| { st.artifact_grid = !st.artifact_grid; }),
            secondary_pill("art-import-btn", "Import", text_col())
                .on_press(|st: &mut DesktopState| { st.import_open = !st.import_open; }),
            primary_pill("art-make-btn", "Make your own")
                .on_press(|st: &mut DesktopState| {
                    st.composer = rune::TextEdit::new("Create a Vayu artifact JSON manifest (concepts, presets, parameterized argv[] actions) for: ");
                    st.active_tab = ActiveTab::Chat;
                    st.chat_mode = "chat".into();
                }),
        ],
    ));

    if s.import_open {
        body = body.child(
            card()
                .child(section_label("IMPORT ARTIFACT BUNDLE"))
                .child(multiline_input(&s.import_manifest, "art-imp-m", "artifact.json", "Paste artifact.json manifest…")
                    .on_edit(|st: &mut DesktopState| &mut st.import_manifest))
                .child(multiline_input(&s.import_html, "art-imp-h", "ui.html", "Optional ui.html calling window.vayu.invoke(action, params)")
                    .on_edit(|st: &mut DesktopState| &mut st.import_html))
                .child(crate::theme::lbl("Only import bundles you trust. Review required binaries in Deps before installing.", 11.0, amber()))
                .child(row().gap(8.0)
                    .child(secondary_pill("art-imp-cancel", "Cancel", muted()).on_press(|st: &mut DesktopState| { st.import_open = false; }))
                    .child(primary_pill("art-imp-go", "Import").on_press(|st: &mut DesktopState| {
                        let m = st.import_manifest.text.trim().to_string();
                        if m.is_empty() { st.show_toast("Manifest JSON required"); return; }
                        let h = Some(st.import_html.text.trim().to_string()).filter(|x| !x.is_empty());
                        st.send_rpc(RpcCmd::InstallArtifact { manifest_json: m, html: h });
                        st.import_open = false;
                        st.import_manifest.clear();
                        st.import_html.clear();
                    }))),
        );
    }

    body = body.child(
        row().w_full().h(36.0).px(12.0).gap(8.0).radius(10.0)
            .fill(search_bg()).border(1.0, divider()).center_y()
            .child(icon(&IC_SEARCH, 15.0).color(muted()))
            .child(
                text_input(&s.artifact_search, rune::tok::type_::BODY).key("art-search").single_line().py(5.0)
                    .label("Search artifacts").placeholder("Search artifacts…", muted())
                    .color(text_col()).grow(1.0)
                    .on_edit(|st: &mut DesktopState| &mut st.artifact_search),
            ),
    );
    body = body.child(row().w_full().child(cat_seg));

    if items.is_empty() {
        body = body.child(empty_state(
            &IC_ARTIFACTS,
            "No artifacts match",
            "Connect daemon or import an artifact manifest JSON bundle.",
            None,
        ));
    } else if s.artifact_grid {
        let mut r = row().w_full().gap(10.0);
        for (idx, a) in items.iter().enumerate() {
            let aid = a.id.clone();
            r = r.child(
                col().key(format!("ag-{aid}")).role("button").grow(1.0).min_w(220.0).padding(14.0).radius(14.0)
                    .fill(surface()).border(1.0, divider()).gap(6.0)
                    .child(status_badge(if a.has_html { "HTML" } else { &a.category }, accent(), tone_warn()))
                    .child(crate::theme::lbl_b(a.name.clone(), 14.0, white()))
                    .child(crate::theme::lbl(a.description.clone(), 11.8, muted()))
                    .on_press(move |st: &mut DesktopState| st.open_artifact(&aid)),
            );
            if idx % 2 == 1 { body = body.child(r); r = row().w_full().gap(10.0); }
        }
        if items.len() % 2 == 1 { body = body.child(r.child(el().grow(1.0))); }
    } else {
        let rows: Vec<El> = items.into_iter().map(|a| {
            let aid = a.id.clone();
            settings_row(
                Some(format!("al-{aid}")),
                Some(&IC_ARTIFACTS),
                a.name.clone(),
                a.description.clone(),
                muted(),
                row().center_y().gap(8.0)
                    .child(status_badge(if a.has_html { "Web" } else { &a.category }, accent(), tone_warn()))
                    .child(icon(&IC_CHEVRON, 15.0).color(muted())),
            )
            .role("button")
            .on_press(move |st: &mut DesktopState| st.open_artifact(&aid))
        }).collect();
        body = body.child(settings_group(rows));
    }

    if !s.jobs_list.is_empty() {
        let jrows: Vec<El> = s.jobs_list.iter().take(4).map(|j| {
            settings_row(
                None,
                None,
                j.label.clone(),
                j.status_line.clone(),
                muted(),
                status_badge(j.status.clone(), if j.status == "done" { green() } else { accent() }, if j.status == "done" { tone_ok() } else { tone_warn() }),
            )
        }).collect();
        body = body.child(col().w_full().child(group_heading("Recent Jobs")).child(settings_group(jrows)));
    }

    let bytes = s.artifact_storage.get("total_bytes").and_then(Value::as_u64).unwrap_or(0);
    if bytes > 0 {
        let armed = s.confirm_state.is_armed("art-clean-cache", s.now);
        let mb = bytes as f64 / 1_048_576.0;
        body = body.child(settings_group(vec![
            settings_row(
                None,
                None,
                "Artifact storage cache",
                format!("{mb:.1} MB used on disk"),
                muted(),
                confirm_pill("art-clean-btn", "Clean cache", "Confirm?", armed).on_press(
                    |st: &mut DesktopState, tx: &mut rune::Tx| {
                        if st.confirm_state.press("art-clean-cache", st.now, tx) {
                            st.send_rpc(RpcCmd::CleanArtifactStorage);
                        }
                    },
                ),
            ),
        ]));
    }

    col().key("art-gal-scroll").w_full().h_full().fill(bg()).scroll(ScrollSpec { stick_bottom: false })
        .child(el().w_full().padding(PAGE_PAD).child(content_rail(body)))
}

fn render_deps_card(_s: &DesktopState, art: &ArtifactItem) -> El {
    let mut c = card().child(
        row().w_full().center_y()
            .child(section_label("DEPENDENCIES").grow(1.0))
            .child(secondary_pill("deps-close", "Close", muted()).on_press(|st: &mut DesktopState| { st.deps_open = false; })),
    );
    if !art.install_hint.is_empty() {
        c = c.child(crate::theme::lbl(art.install_hint.clone(), 12.0, muted()));
    }
    for (bin, ok) in &art.bin_status {
        let aid = art.id.clone();
        let b = bin.clone();
        c = c.child(
            row().w_full().center_y().gap(8.0)
                .child(crate::theme::lbl_b(bin.clone(), 13.0, white()).grow(1.0))
                .child(pill_badge(if *ok { "Installed" } else { "Missing" }, if *ok { green() } else { amber() }, surface_alt()))
                .child(if !ok {
                    primary_pill(format!("dep-inst-{b}"), "Install").on_press(move |st: &mut DesktopState| {
                        st.send_rpc(RpcCmd::InstallArtifactDep { artifact_id: aid.clone(), bin: Some(b.clone()) });
                    })
                } else {
                    el()
                }),
        );
    }
    c
}

fn render_showcase(s: &DesktopState, art: &ArtifactItem) -> El {
    let mut body = col().w_full().gap(9.0).padding(18.0);
    body = body.child(
        row().w_full().center_y().gap(10.0)
            .child(icon_btn("art-back", &IC_BACK, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                st.selected_artifact_id.clear();
            }))
            .child(crate::theme::lbl_b(art.name.clone(), 22.0, white()).grow(1.0))
            .child(if art.has_html && !art.http_url.is_empty() {
                let u = art.http_url.clone();
                primary_pill("art-open-web", "Open Dashboard").on_press(move |_: &mut DesktopState| open_external(&u))
            } else {
                el()
            })
            .child(if art.source != "builtin" {
                let aid = art.id.clone();
                secondary_pill("art-del-btn", "Delete", red()).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::DeleteArtifact(aid.clone()));
                    st.selected_artifact_id.clear();
                })
            } else {
                el()
            })
            .child(secondary_pill("art-deps-btn", "Deps", text_col()).on_press(|st: &mut DesktopState| { st.deps_open = !st.deps_open; })),
    );
    body = body.child(crate::theme::lbl(art.description.clone(), 13.0, muted()));
    if s.deps_open { body = body.child(render_deps_card(s, art)); }

    for c in art.concepts() {
        let cid = c.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let lbl = c.get("label").and_then(Value::as_str).unwrap_or(&cid).to_string();
        let desc = c.get("description").and_then(Value::as_str).unwrap_or("").to_string();
        let pcount = c.get("presets").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
        body = body.child(
            row().key(format!("concept-{cid}")).role("button").w_full().padding(16.0).radius(16.0)
                .fill(surface()).border(1.0, border()).center_y().gap(12.0)
                .child(
                    col().grow(1.0).gap(3.0)
                        .child(crate::theme::lbl_b(lbl, 16.0, white()))
                        .child(crate::theme::lbl(desc, 12.5, muted())),
                )
                .child(pill_badge(format!("{pcount} presets"), accent(), surface_alt()))
                .child(icon(&IC_CHEVRON, 16.0).color(muted()))
                .on_press(move |st: &mut DesktopState| st.open_concept(&cid)),
        );
    }
    col().key("art-show-scroll").w_full().h_full().fill(bg()).scroll(ScrollSpec { stick_bottom: false }).child(body)
}

fn render_job_card(s: &DesktopState, job: &JobItem) -> El {
    let is_done = job.status == "done";
    let is_run = job.status == "running";
    let color = if is_done { mint() } else if is_run { green() } else { red() };
    let badge_el = if is_done {
        el().w(22.0).h(22.0).radius(11.0).fill(mint()).center().child(icon(&IC_CHECK, 13.0).color(ink()))
    } else if is_run {
        el().w(22.0).h(22.0).radius(11.0).fill(surface_alt()).border(2.0, green())
    } else {
        el().w(22.0).h(22.0).radius(11.0).fill(red()).center().child(icon(&IC_CLOSE, 13.0).color(rune::Color::WHITE))
    };

    let mut c = card().child(
        row().w_full().center_y().gap(10.0)
            .child(badge_el)
            .child(
                col().grow(1.0).gap(1.0)
                    .child(crate::theme::lbl_b(format!("{} · {}", job.label, job.status), 13.5, color))
                    .child(crate::theme::lbl(job.status_line.clone(), 11.5, muted())),
            )
            .child(secondary_pill("job-verb", if s.show_verbose { "Hide logs" } else { "Verbose" }, text_col())
                .on_press(|st: &mut DesktopState| { st.show_verbose = !st.show_verbose; }))
            .child(if is_run {
                let jid = job.id.clone();
                secondary_pill("job-cancel", "Cancel", red()).on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::CancelJob(jid.clone()));
                })
            } else {
                el()
            }),
    );

    if is_done {
        for out in &job.outputs {
            let p1 = out.clone();
            let p2 = out.clone();
            let nm = out.rsplit(['/', '\\']).next().unwrap_or(out).to_string();
            c = c.child(
                row().w_full().center_y().gap(8.0).pt(4.0)
                    .child(crate::theme::lbl_b(nm, 12.5, white()).grow(1.0))
                    .child(primary_pill(format!("out-open-{out}"), "Open").on_press(move |_: &mut DesktopState| open_external(&p1)))
                    .child(secondary_pill(format!("out-copy-{out}"), "Copy path", text_col()).on_press(move |_: &mut DesktopState, tx: &mut Tx| {
                        tx.copy(p2.clone());
                    })),
            );
        }
    }
    if s.show_verbose && !job.logs.is_empty() {
        let joined = job.logs.iter().rev().take(24).rev().cloned().collect::<Vec<_>>().join("\n");
        c = c.child(el().w_full().padding(10.0).radius(10.0).fill(bg()).border(1.0, border()).child(crate::theme::lbl(joined, 11.0, muted())));
    }
    c
}

fn render_formats_card(s: &DesktopState, art_id: &str) -> El {
    let cur_fmt = s.param_edits.get("format").map(|e| e.text.trim().to_string())
        .or_else(|| s.params_draft.get("format").cloned()).unwrap_or_default();
    let aid = art_id.to_string();
    let mut c = card().child(
        row().w_full().center_y()
            .child(section_label("AVAILABLE FORMATS").grow(1.0))
            .child(primary_pill(
                "fmt-fetch",
                if s.formats_loading { "Loading…" } else if s.formats_data.is_some() { "Refresh" } else { "Fetch formats" },
            ).on_press(move |st: &mut DesktopState| {
                if st.formats_loading { return; }
                let url = st.param_edits.get("url").map(|e| e.text.trim().to_string()).unwrap_or_default();
                if url.is_empty() { st.formats_error = "Enter a media URL first.".into(); return; }
                st.formats_loading = true;
                st.formats_error.clear();
                st.formats_url = url.clone();
                st.send_rpc(RpcCmd::FetchFormats { artifact_id: aid.clone(), url });
            })),
    );
    if !s.formats_error.is_empty() {
        c = c.child(crate::theme::lbl(s.formats_error.clone(), 11.5, red()));
    }
    if let Some(d) = &s.formats_data {
        if let Some(t) = d.get("title").and_then(Value::as_str).filter(|x| !x.is_empty()) {
            c = c.child(crate::theme::lbl_b(t.to_string(), 12.5, white()));
        }
        for (label, key, is_audio) in [("VIDEO (merged to MP4)", "video", false), ("AUDIO ONLY (saved as M4A)", "audio", true)] {
            if let Some(arr) = d.get(key).and_then(Value::as_array).filter(|a| !a.is_empty()) {
                c = c.child(section_label(label));
                let mut chips = row().gap(6.0);
                for (i, o) in arr.iter().take(6).enumerate() {
                    let sel = o.get("selector").and_then(Value::as_str).unwrap_or("").to_string();
                    let lbl = o.get("label").and_then(Value::as_str).unwrap_or(&sel).to_string();
                    let active = sel == cur_fmt;
                    chips = chips.child(
                        tab_chip(format!("fmt-{key}-{i}"), lbl, active).on_press(move |st: &mut DesktopState| {
                            st.params_draft.insert("format".into(), sel.clone());
                            st.param_edits.insert("format".into(), rune::TextEdit::new(&sel));
                            st.selected_action_id = if is_audio { "download-audio" } else { "download" }.into();
                            st.preset_dirty = !st.selected_preset_id.is_empty();
                        }),
                    );
                }
                c = c.child(el().w_full().scroll(ScrollSpec { stick_bottom: false }).child(chips));
            }
        }
    } else if !s.formats_loading && s.formats_error.is_empty() {
        c = c.child(crate::theme::lbl("Tap Fetch formats to pick an exact video or audio stream, or run a preset directly.", 11.5, muted()));
    }
    c
}

fn render_runner(s: &DesktopState, art: &ArtifactItem) -> El {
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
            .child(crate::theme::lbl_b(title, 20.0, white()).grow(1.0))
            .child(if art.has_html && !art.http_url.is_empty() {
                let u = art.http_url.clone();
                primary_pill("run-web", "Open in Browser").on_press(move |_: &mut DesktopState| open_external(&u))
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
                            st.send_rpc(if is_dir { RpcCmd::PickFolder { target: pk.clone() } } else { RpcCmd::PickFile { target: pk.clone() } });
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
                        st.send_rpc(RpcCmd::PickFolder { target: "output_dir".into() });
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

pub fn render_artifacts_view(s: &DesktopState) -> El {
    let Some(art) = s.selected_artifact() else { return render_gallery(s); };
    if !art.concepts().is_empty() && s.selected_concept_id.is_empty() {
        render_showcase(s, art)
    } else {
        render_runner(s, art)
    }
}
