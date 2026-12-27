//! Artifacts Gallery, Concept Showcase, and full Runner matching Android 1:1:
//! - Gallery: List/Grid toggle, category filter, search, Import sheet, Make your own.
//! - Showcase: Deps sheet (live status + Install), concept cards.
//! - Runner: Concept drawer, Open in Browser (for HTML artifacts), live `list-formats` picker,
//!   persisted Output folder (default ~/Downloads/Vayu), Save preset, animated job card,
//!   and sticky Preview / Run / Automate bar.

use rune::{El, ScrollSpec, Tx, col, el, icon, row, text_input};
use serde_json::Value;

use crate::components::{
    PAGE_PAD, confirm_pill, content_rail, empty_state, group_heading,
    settings_group, settings_row, status_badge, tone_ok, tone_warn,
};
use crate::icons::{IC_ARTIFACTS, IC_GRID, IC_LIST, IC_SEARCH};
use crate::models::{ActiveTab, ArtifactItem, JobItem};
use crate::platform_ui::{UiContext, WindowSizeClass};
use crate::rpc::{RpcCmd, open_external};
use crate::state::DesktopState;
use crate::theme::{
    accent, amber, bg, border, divider, green, IC_BACK, IC_CHECK, IC_CHEVRON, IC_CLOSE,
    ink, mint, muted, red, search_bg, surface, surface_alt, text_col, white, card,
    icon_btn, multiline_input, pill_badge, primary_pill, secondary_pill, section_label,
    tab_chip,
};

fn render_gallery(s: &DesktopState, ui_ctx: UiContext) -> El {
    let compact = ui_ctx.size_class == WindowSizeClass::Compact;
    let q = s.artifact_search.text.trim().to_lowercase();
    let cats = ["all", "Inference", "DevStack", "Media", "Audio", "Utility"];
    let mut cat_seg = row().w_full().flex_wrap().center_y().gap(6.0);
    for c in cats {
        let cs = c.to_string();
        let active = s.artifact_cat == c;
        let label = if c == "all" { "All" } else { c };
        cat_seg = cat_seg.child(
            el().key(format!("art-cat-{c}"))
                .role("button")
                .px(13.0)
                .py(6.5)
                .radius(999.0)
                .fill(if active { white() } else { surface() })
                .border(1.0, if active { white() } else { divider() })
                .center()
                .child(if active {
                    crate::theme::lbl_b(label, 12.0, ink())
                } else {
                    crate::theme::lbl(label, 12.0, muted())
                })
                .on_press(move |st: &mut DesktopState| { st.artifact_cat = cs.clone(); }),
        );
    }

    let items: Vec<&ArtifactItem> = s
        .artifacts
        .iter()
        .filter(|a| s.artifact_cat == "all" || a.category.eq_ignore_ascii_case(&s.artifact_cat))
        .filter(|a| q.is_empty() || a.name.to_lowercase().contains(&q) || a.description.to_lowercase().contains(&q))
        .collect();

    let mut body = col().w_full().gap(16.0);
    let actions = row().flex_wrap().center_y().gap(8.0)
        .child(
            icon_btn("art-view-mode", if s.artifact_grid { &IC_LIST } else { &IC_GRID }, 34.0, surface_alt(), text_col())
                .on_press(|st: &mut DesktopState| { st.artifact_grid = !st.artifact_grid; }),
        )
        .child(
            secondary_pill("art-import-btn", "Import", text_col())
                .on_press(|st: &mut DesktopState| { st.import_open = !st.import_open; }),
        )
        .child(
            primary_pill("art-make-btn", if compact { "Create" } else { "Make your own" })
                .on_press(|st: &mut DesktopState| {
                    st.composer = rune::TextEdit::new("Create a Vayu artifact JSON manifest (concepts, presets, parameterized argv[] actions) for: ");
                    st.active_tab = ActiveTab::Chat;
                    st.chat_mode = "chat".into();
                }),
        );
    body = body.child(
        row().w_full().flex_wrap().center_y().gap(10.0)
            .child(
                row().center_y().gap(10.0).grow(1.0).min_w(140.0)
                    .child(icon_btn("art-gal-back", &IC_BACK, 34.0, surface_alt(), text_col()).on_press(|st: &mut DesktopState| {
                        st.active_tab = ActiveTab::Chat;
                    }))
                    .child(crate::theme::lbl_b("Artifacts", 22.0, white())),
            )
            .child(actions),
    );

    if s.import_open {
        body = body.child(
            card()
                .child(section_label("IMPORT ARTIFACT BUNDLE"))
                .child(multiline_input(&s.import_manifest, "art-imp-m", "artifact.json", "Paste artifact.json manifest…")
                    .on_edit(|st: &mut DesktopState| &mut st.import_manifest))
                .child(multiline_input(&s.import_html, "art-imp-h", "ui.html", "Optional ui.html calling window.vayu.invoke(action, params)")
                    .on_edit(|st: &mut DesktopState| &mut st.import_html))
                .child(crate::theme::lbl("Only import bundles you trust. Review required binaries in Deps before installing.", 11.0, amber()).wrap())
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
    } else if s.artifact_grid && !compact {
        let mut r = row().w_full().gap(10.0);
        for (idx, a) in items.iter().enumerate() {
            let aid = a.id.clone();
            r = r.child(
                col().key(format!("ag-{aid}")).role("button").grow(1.0).min_w(0.0).padding(14.0).radius(14.0)
                    .fill(surface()).border(1.0, divider()).gap(6.0)
                    .child(status_badge(if a.has_html { "HTML" } else { &a.category }, accent(), tone_warn()))
                    .child(crate::theme::lbl_b(a.name.clone(), 14.0, white()).wrap())
                    .child(crate::theme::lbl(a.description.clone(), 11.8, muted()).wrap())
                    .on_press(move |st: &mut DesktopState| st.open_artifact(&aid)),
            );
            if idx % 2 == 1 { body = body.child(r); r = row().w_full().gap(10.0); }
        }
        if items.len() % 2 == 1 { body = body.child(r.child(el().grow(1.0))); }
    } else if s.artifact_grid {
        for a in items {
            let aid = a.id.clone();
            body = body.child(
                col().key(format!("ag-{aid}")).role("button").w_full().min_w(0.0).padding(14.0).radius(14.0)
                    .fill(surface()).border(1.0, divider()).gap(6.0)
                    .child(status_badge(if a.has_html { "HTML" } else { &a.category }, accent(), tone_warn()))
                    .child(crate::theme::lbl_b(a.name.clone(), 14.5, white()).wrap())
                    .child(crate::theme::lbl(a.description.clone(), 12.0, muted()).wrap())
                    .on_press(move |st: &mut DesktopState| st.open_artifact(&aid)),
            );
        }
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

pub(super) fn render_deps_card(_s: &DesktopState, art: &ArtifactItem) -> El {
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

pub(super) fn render_showcase(s: &DesktopState, art: &ArtifactItem) -> El {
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
    body = body.child(crate::theme::lbl(art.description.clone(), 13.0, muted()).wrap());
    if s.deps_open { body = body.child(render_deps_card(s, art)); }

    for c in art.concepts() {
        let cid = c.get("id").and_then(Value::as_str).unwrap_or("").to_string();
        let lbl = c.get("label").and_then(Value::as_str).unwrap_or(&cid).to_string();
        let desc = c.get("description").and_then(Value::as_str).unwrap_or("").to_string();
        let pcount = c.get("presets").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
        body = body.child(
            col().key(format!("concept-{cid}")).role("button").w_full().min_w(0.0).padding(15.0).radius(16.0)
                .fill(surface()).border(1.0, border()).gap(6.0)
                .child(
                    row().w_full().center_y().gap(8.0)
                        .child(crate::theme::lbl_b(lbl, 15.5, white()).grow(1.0).min_w(0.0).wrap())
                        .child(pill_badge(format!("{pcount} presets"), accent(), surface_alt()))
                        .child(icon(&IC_CHEVRON, 15.0).color(muted())),
                )
                .child(crate::theme::lbl(desc, 12.2, muted()).wrap())
                .on_press(move |st: &mut DesktopState| st.open_concept(&cid)),
        );
    }
    col().key("art-show-scroll").w_full().h_full().fill(bg()).scroll(ScrollSpec { stick_bottom: false }).child(body)
}

pub(super) fn render_job_card(s: &DesktopState, job: &JobItem) -> El {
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

pub(super) fn render_formats_card(s: &DesktopState, art_id: &str) -> El {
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


use crate::artifact_runner::render_runner;

pub fn render_artifacts_view(s: &DesktopState, ui_ctx: UiContext) -> El {
    let Some(art) = s.selected_artifact() else { return render_gallery(s, ui_ctx); };
    if !art.concepts().is_empty() && s.selected_concept_id.is_empty() {
        render_showcase(s, art)
    } else {
        render_runner(s, art)
    }
}
