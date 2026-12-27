//! OpenCode-inspired top-right `⋮` Session Menu, Rename Dialog, and Delete Confirmation Dialog.

use rune::{Color, El, col, el, icon, row, text_input};

use crate::icons::{
    IC_COPY, IC_DOWNLOAD, IC_EDIT, IC_NEW, IC_PANEL, IC_PIN, IC_SEARCH, IC_TRASH,
};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, divider, lbl, lbl_b, muted, primary_pill, red, secondary_pill, surface, surface_alt,
    text_col, white,
};

fn menu_row(key: &str, ic: &'static rune::Icon, label: &str, danger: bool) -> El {
    let fg = if danger { red() } else { text_col() };
    row()
        .key(key.to_string())
        .role("button")
        .w_full()
        .min_h(40.0)
        .px(12.0)
        .gap(10.0)
        .radius(8.0)
        .fill(surface())
        .center_y()
        .child(icon(ic, 15.0).color(if danger { red() } else { muted() }))
        .child(lbl_b(label, 12.8, fg).grow(1.0))
}

fn format_transcript_md(s: &DesktopState) -> String {
    let mut out = String::new();
    let title = if s.active_session_title.is_empty() { "Vayu Session" } else { &s.active_session_title };
    out.push_str(&format!("# {title}\n\n"));
    for m in &s.messages {
        let who = if m.from_user { "User" } else { "Assistant" };
        out.push_str(&format!("## {who}\n\n{}\n\n", m.text));
    }
    out
}

pub fn render_session_menu(s: &DesktopState) -> El {
    if !s.overlays.session_menu_open {
        return el();
    }
    let has_sess = !s.active_session_id.is_empty();
    let sid_pin = s.active_session_id.clone();
    let next_pin = !s.active_session_pinned;
    let sid_exp = s.active_session_id.clone();

    let mut card = col()
        .key("session-menu-card")
        .w(238.0)
        .padding(6.0)
        .gap(2.0)
        .radius(12.0)
        .fill(surface())
        .border(1.0, divider());

    card = card.child(menu_row("sm-new", &IC_NEW, "New session", false).on_press(|st: &mut DesktopState| {
        st.overlays.session_menu_open = false;
        st.clear_active_session();
        st.chat_mode = "chat".into();
        st.send_rpc(RpcCmd::NewSession { project_id: st.active_project_id.clone() });
    }));
    card = card.child(menu_row("sm-find", &IC_SEARCH, "Find in chat", false).on_press(|st: &mut DesktopState| {
        st.overlays.session_menu_open = false;
        st.overlays.find_bar.open = true;
    }));
    card = card.child(menu_row("sm-sync", &IC_PANEL, "Sync sessions now", false).on_press(|st: &mut DesktopState| {
        st.overlays.session_menu_open = false;
        st.send_rpc(RpcCmd::SyncAll);
        st.show_toast("Syncing sessions…");
    }));

    if has_sess {
        card = card.child(el().w_full().h(1.0).fill(divider()).my(3.0));
        card = card.child(
            menu_row("sm-pin", &IC_PIN, if s.active_session_pinned { "Unpin session" } else { "Pin session" }, false)
                .on_press(move |st: &mut DesktopState| {
                    st.overlays.session_menu_open = false;
                    st.active_session_pinned = next_pin;
                    st.send_rpc(RpcCmd::PinSession { id: sid_pin.clone(), pinned: next_pin });
                }),
        );
        card = card.child(menu_row("sm-rename", &IC_EDIT, "Rename session…", false).on_press(|st: &mut DesktopState| {
            st.overlays.session_menu_open = false;
            st.overlays.rename_dialog_open = true;
            st.overlays.rename_input = rune::TextEdit::new(&st.active_session_title);
        }));
        card = card.child(menu_row("sm-mem", &IC_PANEL, if s.session_panel_open { "Hide session memory" } else { "Session memory" }, false).on_press(|st: &mut DesktopState| {
            st.overlays.session_menu_open = false;
            st.session_panel_open = !st.session_panel_open;
        }));
        card = card.child(menu_row("sm-copy-url", &IC_COPY, "Copy session URL", false).on_press(|st: &mut DesktopState, tx: &mut rune::Tx| {
            st.overlays.session_menu_open = false;
            let url = crate::qr_decode::session_sync_url(&st.prefs.endpoint, &st.active_session_id);
            tx.copy(url.clone());
            #[cfg(target_os = "android")]
            {
                let pay = serde_json::json!({ "text": url }).to_string();
                let _ = crate::android_jni::dispatch_android_cmd("copy_text", &pay);
            }
            st.show_toast(format!("Copied {url}"));
        }));
        card = card.child(menu_row("sm-copy", &IC_COPY, "Copy transcript (MD)", false).on_press(|st: &mut DesktopState| {
            st.overlays.session_menu_open = false;
            let md = format_transcript_md(st);
            #[cfg(target_os = "android")]
            {
                let pay = serde_json::json!({ "text": md }).to_string();
                let _ = crate::android_jni::dispatch_android_cmd("copy_text", &pay);
            }
            st.show_toast(format!("Transcript ready ({} chars)", md.len()));
        }));
        card = card.child(menu_row("sm-export", &IC_DOWNLOAD, "Export Markdown", false).on_press(move |st: &mut DesktopState| {
            st.overlays.session_menu_open = false;
            st.send_rpc(RpcCmd::ExportSession(sid_exp.clone()));
            st.show_toast("Exporting session Markdown…");
        }));
        card = card.child(el().w_full().h(1.0).fill(divider()).my(3.0));
        card = card.child(menu_row("sm-delete", &IC_TRASH, "Delete session…", true).on_press(|st: &mut DesktopState| {
            st.overlays.session_menu_open = false;
            st.overlays.delete_confirm_open = true;
        }));
    }

    el().key("session-menu-backdrop")
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.28))
        .child(el().pin(None, Some(58.0), Some(14.0), None).child(card))
        .on_press(|st: &mut DesktopState| st.overlays.session_menu_open = false)
}

pub fn render_rename_dialog(s: &DesktopState) -> El {
    if !s.overlays.rename_dialog_open {
        return el();
    }
    let sid = s.active_session_id.clone();
    let card = col()
        .w(340.0)
        .max_w(380.0)
        .padding(18.0)
        .gap(12.0)
        .radius(14.0)
        .fill(surface())
        .border(1.0, divider())
        .child(lbl_b("Rename session", 16.0, white()))
        .child(
            row().w_full().h(40.0).px(12.0).radius(9.0).fill(surface_alt()).border(1.0, divider()).center_y().child(
                text_input(&s.overlays.rename_input, rune::tok::type_::BODY)
                    .key("rename-sess-in")
                    .single_line()
                    .label("Session title")
                    .placeholder("Session title…", muted())
                    .color(text_col())
                    .grow(1.0)
                    .on_edit(|st: &mut DesktopState| &mut st.overlays.rename_input),
            ),
        )
        .child(
            row().w_full().gap(8.0).child(el().grow(1.0))
                .child(secondary_pill("ren-cancel", "Cancel", text_col()).on_press(|st: &mut DesktopState| {
                    st.overlays.rename_dialog_open = false;
                }))
                .child(primary_pill("ren-save", "Save").on_press(move |st: &mut DesktopState| {
                    let next = st.overlays.rename_input.text.trim().to_string();
                    st.overlays.rename_dialog_open = false;
                    if !next.is_empty() && !sid.is_empty() {
                        st.active_session_title = next.clone();
                        st.send_rpc(RpcCmd::RenameSession { id: sid.clone(), title: next });
                        st.show_toast("Session renamed");
                    }
                })),
        );
    el().key("rename-backdrop")
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.48))
        .center()
        .px(16.0)
        .child(card)
        .on_press(|st: &mut DesktopState| st.overlays.rename_dialog_open = false)
}

pub fn render_delete_dialog(s: &DesktopState) -> El {
    if !s.overlays.delete_confirm_open {
        return el();
    }
    let sid = s.active_session_id.clone();
    let title = if s.active_session_title.is_empty() { "this session" } else { &s.active_session_title };
    let card = col()
        .w(340.0)
        .max_w(380.0)
        .padding(18.0)
        .gap(12.0)
        .radius(14.0)
        .fill(surface())
        .border(1.0, divider())
        .child(lbl_b("Delete session?", 16.0, white()))
        .child(lbl(format!("Permanently remove \"{title}\" and its conversation history."), 12.6, muted()).wrap())
        .child(
            row().w_full().gap(8.0).child(el().grow(1.0))
                .child(secondary_pill("del-cancel", "Cancel", text_col()).on_press(|st: &mut DesktopState| {
                    st.overlays.delete_confirm_open = false;
                }))
                .child(
                    el().key("del-confirm").role("button").px(14.0).py(7.0).radius(999.0).fill(red()).center()
                        .child(lbl_b("Delete", 12.4, white()))
                        .on_press(move |st: &mut DesktopState| {
                            st.overlays.delete_confirm_open = false;
                            if !sid.is_empty() {
                                st.send_rpc(RpcCmd::DeleteSession(sid.clone()));
                                st.clear_active_session();
                                st.show_toast("Session deleted");
                            }
                        }),
                ),
        );
    let _ = accent();
    el().key("delete-backdrop")
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.48))
        .center()
        .px(16.0)
        .child(card)
        .on_press(|st: &mut DesktopState| st.overlays.delete_confirm_open = false)
}
