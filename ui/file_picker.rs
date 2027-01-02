//! Cross-platform in-app File & Folder Picker modal (Linux, Windows, and Android).
//! Uses `std::fs::read_dir` directly with quick-jump chips and keeps native OS picker as an optional button.

use std::path::{Path, PathBuf};

use rune::{Color, El, ScrollSpec, col, el, icon, row, text_input};

use crate::icons::{IC_BACK, IC_CLOSE, IC_FILE, IC_FOLDER, IC_SEARCH};
use crate::models::{config_dir, default_output_dir};
use crate::platform_ui::{UiContext, WindowSizeClass};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, divider, lbl, lbl_b, muted, primary_pill, search_bg, secondary_pill, surface,
    surface_alt, text_col, white,
};
use crate::ui_overlays::{FileEntry, FilePickerMode};

fn format_size(b: u64) -> String {
    if b < 1024 {
        format!("{b} B")
    } else if b < 1024 * 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    }
}

fn expand_home(raw: &str, home: Option<&str>) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~"
        && let Some(h) = home
    {
        return PathBuf::from(h);
    }
    if let Some(rest) = trimmed.strip_prefix("~/").or_else(|| trimmed.strip_prefix("~\\"))
        && let Some(h) = home
    {
        return PathBuf::from(h).join(rest);
    }
    PathBuf::from(trimmed)
}

fn resolve_initial_dir(initial: Option<&str>, home: Option<&str>) -> Option<String> {
    let raw = initial?.trim();
    if raw.is_empty() {
        return None;
    }
    let p = expand_home(raw, home);
    if p.is_dir() {
        return Some(p.to_string_lossy().into_owned());
    }
    // Walk up when given a file path or not-yet-created nested path (e.g. ~/.local/share/vayu/models/x.onnx).
    let mut cur = p.parent();
    while let Some(dir) = cur {
        if dir.as_os_str().is_empty() {
            break;
        }
        if dir.is_dir() {
            return Some(dir.to_string_lossy().into_owned());
        }
        cur = dir.parent();
    }
    None
}

pub fn load_dir(st: &mut DesktopState, path: &str) {
    let home = std::env::var("HOME").ok();
    let p = expand_home(path, home.as_deref());
    let show_hidden = st.overlays.file_picker.show_hidden;
    st.overlays.file_picker.cwd = p.to_string_lossy().into_owned();
    st.overlays.file_picker.search.clear();
    match std::fs::read_dir(&p) {
        Ok(rd) => {
            let mut entries = Vec::new();
            for item in rd.flatten() {
                let name = item.file_name().to_string_lossy().into_owned();
                if !show_hidden && name.starts_with('.') {
                    continue;
                }
                let meta = item.metadata().ok();
                let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
                let size_bytes = if is_dir { 0 } else { meta.as_ref().map_or(0, |m| m.len()) };
                let full = item.path().to_string_lossy().into_owned();
                entries.push(FileEntry { name, path: full, is_dir, size_bytes });
            }
            entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
            st.overlays.file_picker.entries = entries;
            st.overlays.file_picker.err.clear();
        }
        Err(e) => {
            st.overlays.file_picker.entries.clear();
            st.overlays.file_picker.err = format!("Cannot open directory: {e}");
        }
    }
}

pub fn open_picker(st: &mut DesktopState, mode: FilePickerMode, target: impl Into<String>, initial_dir: Option<&str>) {
    let home = std::env::var("HOME").ok();
    let start = resolve_initial_dir(initial_dir, home.as_deref())
        .or_else(|| {
            let out = default_output_dir();
            resolve_initial_dir(Some(&out), home.as_deref())
        })
        .or_else(|| home.filter(|h| Path::new(h).is_dir()))
        .unwrap_or_else(|| {
            let cfg = config_dir();
            if cfg.is_dir() { cfg.to_string_lossy().into_owned() } else { "/".into() }
        });
    st.overlays.file_picker.open = true;
    st.overlays.file_picker.mode = mode;
    st.overlays.file_picker.target = target.into();
    load_dir(st, &start);
}

fn commit_picked(st: &mut DesktopState, path: String) {
    let target = st.overlays.file_picker.target.clone();
    st.overlays.file_picker.open = false;
    match target.as_str() {
        "cfg_outdir" => {
            st.cfg_outdir = rune::TextEdit::new(&path);
            st.output_dir_edit = rune::TextEdit::new(&path);
            st.prefs.output_dir = path;
            st.prefs.save();
            st.show_toast("Output folder updated");
        }
        "chat_attach" => {
            st.show_toast(format!("Selected: {path}"));
            let _ = st.ui_ev_tx.send(crate::rpc::UiEvent::PickedPath { target, path });
        }
        _ => {
            let _ = st.ui_ev_tx.send(crate::rpc::UiEvent::PickedPath { target, path });
        }
    }
}

pub fn render_file_picker(s: &DesktopState, window_w: f32, ui_ctx: UiContext) -> El {
    let fp = &s.overlays.file_picker;
    if !fp.open {
        return el();
    }
    let compact = ui_ctx.size_class == WindowSizeClass::Compact;
    let cw = if window_w > 0.0 { (window_w - 24.0).clamp(280.0, 560.0) } else { 520.0 };
    let title = if fp.mode == FilePickerMode::Folder { "Choose folder" } else { "Choose file" };
    let q = fp.search.text.trim().to_ascii_lowercase();

    let parent = Path::new(&fp.cwd).parent().map(|p| p.to_string_lossy().into_owned());
    let parent_hdr = parent.clone();
    let home_dir = std::env::var("HOME").ok().filter(|h| Path::new(h).is_dir());
    let downloads_dir = home_dir.as_ref().map(|h| PathBuf::from(h).join("Downloads")).filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned());
    let models_dir = home_dir.as_ref().map(|h| PathBuf::from(h).join(".local/share/vayu/models")).filter(|p| p.is_dir()).map(|p| p.to_string_lossy().into_owned());
    let app_dir = config_dir().to_string_lossy().into_owned();
    let show_hidden = fp.show_hidden;

    let mut chips = row().w_full().flex_wrap().gap(6.0).px(12.0).py(8.0);
    if let Some(par) = parent {
        chips = chips.child(secondary_pill("fp-up", "↑ Up", text_col()).on_press(move |st: &mut DesktopState| load_dir(st, &par)));
    }
    if let Some(h) = home_dir {
        chips = chips.child(secondary_pill("fp-home", "Home", text_col()).on_press(move |st: &mut DesktopState| load_dir(st, &h)));
    }
    if let Some(dl) = downloads_dir {
        chips = chips.child(secondary_pill("fp-dl", "Downloads", text_col()).on_press(move |st: &mut DesktopState| load_dir(st, &dl)));
    }
    if let Some(md) = models_dir {
        chips = chips.child(secondary_pill("fp-models", "Models", text_col()).on_press(move |st: &mut DesktopState| load_dir(st, &md)));
    }
    chips = chips.child(secondary_pill("fp-app", "App data", text_col()).on_press(move |st: &mut DesktopState| load_dir(st, &app_dir)));
    chips = chips.child(
        secondary_pill("fp-hidden", if show_hidden { "Hidden: on" } else { "Hidden" }, if show_hidden { accent() } else { muted() })
            .on_press(|st: &mut DesktopState| {
                st.overlays.file_picker.show_hidden = !st.overlays.file_picker.show_hidden;
                let cwd = st.overlays.file_picker.cwd.clone();
                load_dir(st, &cwd);
            }),
    );
    #[cfg(target_os = "android")]
    {
        chips = chips.child(secondary_pill("fp-sd", "Storage", text_col()).on_press(|st: &mut DesktopState| load_dir(st, "/storage/emulated/0")));
    }

    let mut list = col().w_full().gap(2.0).px(8.0).py(6.0);
    if !fp.err.is_empty() {
        list = list.child(el().px(10.0).py(12.0).child(lbl(fp.err.clone(), 12.2, muted()).wrap()));
    } else {
        let mut shown = 0usize;
        for entry in &fp.entries {
            if fp.mode == FilePickerMode::Folder && !entry.is_dir {
                continue;
            }
            if !q.is_empty() && !entry.name.to_ascii_lowercase().contains(&q) {
                continue;
            }
            shown += 1;
            let e_path = entry.path.clone();
            let is_dir = entry.is_dir;
            let meta = if is_dir { "Folder".into() } else { format_size(entry.size_bytes) };
            list = list.child(
                row()
                    .key(format!("fp-e-{}", entry.name))
                    .role("button")
                    .w_full()
                    .min_h(if compact { 46.0 } else { 36.0 })
                    .px(10.0)
                    .gap(10.0)
                    .radius(8.0)
                    .fill(surface())
                    .center_y()
                    .child(icon(if is_dir { &IC_FOLDER } else { &IC_FILE }, 16.0).color(if is_dir { accent() } else { muted() }))
                    .child(lbl(entry.name.clone(), if compact { 13.5 } else { 12.5 }, text_col()).grow(1.0))
                    .child(lbl(meta, 11.0, muted()))
                    .on_press(move |st: &mut DesktopState| {
                        if is_dir {
                            load_dir(st, &e_path);
                        } else {
                            commit_picked(st, e_path.clone());
                        }
                    }),
            );
        }
        if shown == 0 {
            list = list.child(el().py(18.0).center().child(lbl("No matching entries", 12.2, muted())));
        }
    }

    let cwd_sel = fp.cwd.clone();
    let mode_for_native = fp.mode;
    let target_for_native = fp.target.clone();
    let footer = row()
        .w_full()
        .flex_wrap()
        .px(12.0)
        .py(10.0)
        .gap(8.0)
        .center_y()
        .child(
            secondary_pill("fp-native", "System picker", text_col()).on_press(move |st: &mut DesktopState| {
                st.overlays.file_picker.open = false;
                if mode_for_native == FilePickerMode::Folder {
                    st.send_rpc(RpcCmd::PickFolder { target: target_for_native.clone() });
                } else {
                    st.send_rpc(RpcCmd::PickFile { target: target_for_native.clone() });
                }
            }),
        )
        .child(el().grow(1.0))
        .child(if fp.mode == FilePickerMode::Folder {
            primary_pill("fp-choose", "Select folder").on_press(move |st: &mut DesktopState| commit_picked(st, cwd_sel.clone()))
        } else {
            el()
        });

    let card = col()
        .w(cw)
        .radius(14.0)
        .fill(surface())
        .border(1.0, divider())
        .child(
            row().w_full().h(48.0).px(12.0).gap(8.0).center_y()
                .child(
                    el().key("fp-back").role("button").w(30.0).h(30.0).radius(8.0).center()
                        .child(icon(&IC_BACK, 16.0).color(if parent_hdr.is_some() { text_col() } else { muted() }))
                        .on_press(move |st: &mut DesktopState| {
                            if let Some(par) = parent_hdr.clone() { load_dir(st, &par); }
                        }),
                )
                .child(col().grow(1.0).min_w(0.0).gap(1.0)
                    .child(lbl_b(title, 14.5, white()))
                    .child(lbl(fp.cwd.clone(), 10.8, muted())))
                .child(
                    el().key("fp-close").role("button").w(32.0).h(32.0).radius(8.0).fill(surface_alt()).center()
                        .child(icon(&IC_CLOSE, 14.0).color(muted()))
                        .on_press(|st: &mut DesktopState| st.overlays.file_picker.open = false),
                ),
        )
        .child(el().w_full().h(1.0).fill(divider()))
        .child(chips)
        .child(
            el().w_full().px(12.0).pb(6.0).child(
                row().w_full().h(if compact { 40.0 } else { 34.0 }).px(10.0).gap(7.0).radius(8.0).fill(search_bg()).center_y()
                    .child(icon(&IC_SEARCH, 14.0).color(muted()))
                    .child(
                        text_input(&fp.search, rune::tok::type_::BODY)
                            .key("fp-search")
                            .single_line()
                            .py(4.0)
                            .label("Filter files")
                            .placeholder("Filter by name…", muted())
                            .color(text_col())
                            .grow(1.0)
                            .on_edit(|st: &mut DesktopState| &mut st.overlays.file_picker.search),
                    ),
            ),
        )
        .child(el().w_full().h(1.0).fill(divider()))
        .child(
            col().key("fp-scroll").w_full().max_h(if compact { 320.0 } else { 280.0 })
                .scroll(ScrollSpec { stick_bottom: false })
                .child(list),
        )
        .child(el().w_full().h(1.0).fill(divider()))
        .child(footer);

    el().key("fp-backdrop")
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.48))
        .center()
        .px(12.0)
        .child(card)
        .on_press(|st: &mut DesktopState| st.overlays.file_picker.open = false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_home_tilde_and_walks_up_from_file_path() {
        let dir = std::env::temp_dir().join(format!("vayu-fp-test-{}", std::process::id()));
        let sub = dir.join(".local/share/models");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&sub).unwrap();
        let file = sub.join("model.onnx");
        std::fs::write(&file, b"x").unwrap();

        let home = dir.to_string_lossy();
        assert_eq!(expand_home("~/.local/share/models", Some(&home)), sub);
        assert_eq!(
            resolve_initial_dir(Some("~/.local/share/models/model.onnx"), Some(&home)),
            Some(sub.to_string_lossy().into_owned())
        );
        assert_eq!(
            resolve_initial_dir(Some("~/.local/share/models/missing/sub.onnx"), Some(&home)),
            Some(sub.to_string_lossy().into_owned())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
