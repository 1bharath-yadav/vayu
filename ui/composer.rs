//! Claude-Desktop-inspired two-row rounded composer card, selector strip, anchored popovers,
//! dotted dictation waveform, Live active `[||| Stop]` pill, `@` file mentions, `/` commands,
//! quote strip, and Orca-style staging triggers.

use rune::{Color, El, Icon, Shape, Tx, col, el, icon, row, text_input};

use crate::composer_cards::render_attachment_strip;
use crate::icons::{
    IC_CAMERA, IC_CHECK, IC_CHEVRON, IC_CHEVRON_DOWN, IC_CLOSE, IC_FILE, IC_FOLDER, IC_IMAGE,
    IC_LIVE, IC_MIC, IC_PLUS, IC_QUOTE, IC_SEARCH, IC_SEND, IC_SETTINGS, IC_STOP, IC_TERMINAL,
    IC_WAVEFORM,
};
use crate::models::{ActiveTab, ChatMessage, ComposerPopover, SettingsSubTab};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, border, divider, lbl, lbl_b, muted, red, search_bg, surface, surface_alt,
    text_col, white,
};

pub const COMPOSER_MAX_W: f32 = 720.0;
pub const LARGE_PASTE_CHARS: usize = 2000;
pub const LARGE_PASTE_LINES: usize = 40;

const POPOVER_OFFSET_Y: f32 = 138.0;

const AGENT_META: &[(&str, &str, &str)] = &[
    ("codex", "Codex CLI", "Deep multi-file coding and debugging"),
    ("claude", "Claude Code", "Careful edits, refactors, and reviews"),
    ("omp", "Oh My Pi", "Fast local terminal agent workflow"),
    ("opencode", "OpenCode", "Flexible open-source coding agent"),
    ("agy", "Antigravity", "Long-horizon planning and execution"),
];

const EFFORT_META: &[(&str, &str, &str)] = &[
    ("low", "Low", "Fastest replies for quick checks"),
    ("medium", "Medium", "Balanced reasoning and speed"),
    ("high", "High", "Thorough reasoning for complex work"),
    ("xhigh", "Extra High", "Maximum depth for hard bugs"),
];

const PERM_META: &[(&str, &str, &str)] = &[
    ("manual", "Manual", "Asks before running new tools or risky actions."),
    ("auto", "Auto", "Runs on its own and pauses if anything looks unsafe."),
    ("strict", "Strict", "Confirms every desktop input and shell command."),
];

const BUILTIN_SLASH: &[(&str, &str)] = &[
    ("/new", "Start a new chat session"),
    ("/stop", "Abort the active agent run"),
    ("/live", "Toggle Gemini Live voice session"),
    ("/hud", "Show or hide the floating HUD overlay"),
    ("/project", "Pick an active workspace project"),
    ("/clear", "Clear draft, quotes, and attachments"),
];

fn agent_label(id: &str) -> &'static str {
    AGENT_META.iter().find(|(k, _, _)| *k == id).map(|(_, l, _)| *l).unwrap_or("Agent")
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

fn run_slash(s: &mut DesktopState, cmd: &str) -> bool {
    match cmd {
        "/new" => {
            s.clear_active_session();
            s.chat_mode = "chat".into();
            s.send_rpc(RpcCmd::NewSession { project_id: s.active_project_id.clone() });
            true
        }
        "/stop" => {
            s.send_rpc(RpcCmd::AbortRun);
            s.prompt_busy = false;
            true
        }
        "/live" => {
            if s.live_running { s.send_rpc(RpcCmd::LiveStop); } else { s.send_rpc(RpcCmd::LiveStart); }
            true
        }
        "/hud" => {
            s.send_rpc(RpcCmd::ToggleHud);
            true
        }
        "/project" => {
            s.composer_popover = ComposerPopover::Project;
            true
        }
        "/clear" => {
            s.composer.clear();
            s.quoted_reply = None;
            s.pending_attachments.clear();
            s.composer_popover = ComposerPopover::None;
            true
        }
        _ => false,
    }
}

pub fn send_composer(s: &mut DesktopState, tx: &mut Tx) {
    let raw = s.composer.text.trim().to_string();
    if raw.is_empty() && s.pending_attachments.is_empty() {
        return;
    }
    if raw.starts_with('/') && !raw.contains(' ') && run_slash(s, &raw.to_ascii_lowercase()) {
        if raw.to_ascii_lowercase() != "/project" {
            s.composer.clear();
        }
        return;
    }
    if s.prompt_busy {
        return;
    }
    let atts = std::mem::take(&mut s.pending_attachments);
    let quote = s.quoted_reply.take();
    let payload = if let Some((role, snip)) = &quote {
        let lines = snip.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n");
        format!("Quoting {role}:\n{lines}\n\n{raw}")
    } else {
        raw.clone()
    };
    let display = if quote.is_some() { payload.clone() } else { raw };
    s.messages.push(ChatMessage { from_user: true, text: display, meta: String::new(), turn_id: 0, attachments: atts.clone() });
    s.composer.clear();
    s.composer_popover = ComposerPopover::None;
    s.mention_files.clear();
    s.last_mention_query.clear();
    s.thinking_expanded = false;
    s.prompt_busy = true;
    let ag = s.active_agent();
    let pid = s.active_project_id.clone();
    s.send_rpc(RpcCmd::SendPrompt { text: payload, agent: ag, project_id: pid, attachments: atts });
    tx.scroll_to_bottom("chat-messages");
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Dotted centerline capsule waveform reflecting real mic RMS dBFS levels (silent bars collapse to dots).
fn render_dotted_waveform(levels: &[f32]) -> El {
    let bars = 72usize;
    let bar_w = 2.4f32;
    let gap = 4.2f32;
    let slot = bar_w + gap;
    let w = bars as f32 * slot;
    let h = 28.0f32;
    let cy = h * 0.5;
    let start = levels.len().saturating_sub(bars);
    let pad = bars.saturating_sub(levels.len());

    let mut shape = Shape::new().view_box(w, h);
    for i in 0..bars {
        let raw = if i < pad { 0.0 } else { levels[start + (i - pad)].clamp(0.0, 1.0) };
        let edge = smoothstep(0.0, 5.0, i as f32).min(smoothstep(0.0, 5.0, (bars - 1 - i) as f32));
        let amp = raw * (0.28 + 0.72 * edge);
        let bh = (amp * (h - 4.0)).max(bar_w);
        let left = i as f32 * slot + gap * 0.5;
        let alpha = (0.32 + 0.64 * amp) * (0.20 + 0.80 * edge);
        shape = shape.rounded_rect([left, cy - bh * 0.5, bar_w, bh], bar_w * 0.5, text_col().alpha(alpha));
    }
    el().key("comp-inline-wave").grow(1.0).min_w(0.0).h(h).center()
        .child(el().w(w).h(h).shape(shape))
}

/// Three animated vertical accent bars inside the Live `[||| Stop]` pill.
fn render_live_bars(now: f64) -> El {
    let heights = [
        7.0 + ((now * 6.4).sin().abs() as f32) * 7.0,
        9.0 + ((now * 6.4 + 1.4).sin().abs() as f32) * 6.0,
        7.0 + ((now * 6.4 + 2.8).sin().abs() as f32) * 7.0,
    ];
    let mut r = row().gap(2.2).center_y().h(16.0);
    for h in heights {
        r = r.child(el().w(2.6).h(h).radius(1.3).fill(accent()));
    }
    r
}

fn flat_icon_btn(key: impl Into<String>, ic: &'static Icon, fg: Color) -> El {
    el().key(key.into())
        .role("button")
        .w(32.0)
        .h(32.0)
        .radius(9.0)
        .center()
        .child(icon(ic, 17.5).color(fg))
}

fn popover_shell(width: f32, body: El) -> El {
    col().w(width).radius(14.0).fill(surface()).border(1.0, border()).padding(6.0).gap(2.0).child(body)
}

fn option_row(key: impl Into<String>, title: &str, desc: &str, selected: bool) -> El {
    row().key(key.into()).role("button").w_full().px(10.0).py(8.0).radius(9.0).center_y().gap(8.0)
        .fill(if selected { surface_alt().alpha(0.55) } else { surface() })
        .child(
            col().grow(1.0).min_w(0.0).gap(2.0)
                .child(lbl_b(title.to_string(), 12.8, white()))
                .child(lbl(desc.to_string(), 11.2, muted()).wrap().w_full()),
        )
        .child(if selected { icon(&IC_CHECK, 15.0).color(accent()) } else { el().w(15.0) })
}

fn menu_item(key: impl Into<String>, ic: &'static Icon, label: &str, hint: Option<&str>) -> El {
    row().key(key.into()).role("button").w_full().px(10.0).py(8.0).radius(9.0).center_y().gap(9.0)
        .child(icon(ic, 15.0).color(muted()))
        .child(lbl(label.to_string(), 12.6, text_col()).grow(1.0))
        .child(hint.map_or_else(el, |h| lbl(h.to_string(), 11.0, muted())))
}

fn render_add_menu(live_running: bool) -> El {
    popover_shell(
        248.0,
        col().w_full().gap(1.0)
            .child(menu_item("add-capture", &IC_CAMERA, "Capture screenshot", Some("PNG")).on_press(|st: &mut DesktopState| {
                st.composer_popover = ComposerPopover::None;
                st.staging_count += 1;
                st.send_rpc(RpcCmd::StageScreenCapture);
            }))
            .child(menu_item("add-img", &IC_IMAGE, "Paste clipboard image", Some("PNG")).on_press(|st: &mut DesktopState| {
                st.composer_popover = ComposerPopover::None;
                st.staging_count += 1;
                st.send_rpc(RpcCmd::StageClipboardImage);
            }))
            .child(menu_item("add-file", &IC_FILE, "Attach file…", None).on_press(|st: &mut DesktopState| {
                st.composer_popover = ComposerPopover::None;
                st.send_rpc(RpcCmd::PickFile { target: "chat_attach".into() });
            }))
            .child(menu_item("add-stage", &IC_TERMINAL, "Stage draft as file", None).on_press(|st: &mut DesktopState| {
                st.composer_popover = ComposerPopover::None;
                let txt = st.composer.text.clone();
                if txt.trim().is_empty() {
                    st.show_toast("Draft is empty");
                } else {
                    st.composer.clear();
                    st.staging_count += 1;
                    st.send_rpc(RpcCmd::StageLargeText { text: txt, name: Some("draft.txt".into()) });
                }
            }))
            .child(el().w_full().h(1.0).fill(divider()).my(3.0))
            .child(menu_item("add-live", &IC_LIVE, if live_running { "Stop Live voice" } else { "Start Live voice" }, None).on_press(|st: &mut DesktopState| {
                st.composer_popover = ComposerPopover::None;
                if st.live_running { st.send_rpc(RpcCmd::LiveStop); } else { st.send_rpc(RpcCmd::LiveStart); }
            })),
    )
}

fn render_project_popover(s: &DesktopState) -> El {
    let q = s.proj_search.text.trim().to_ascii_lowercase();
    let mut rows = col().w_full().gap(1.0)
        .child(
            row().w_full().px(9.0).py(3.0).radius(8.0).fill(search_bg()).center_y().gap(6.0)
                .child(icon(&IC_SEARCH, 13.5).color(muted()))
                .child(
                    text_input(&s.proj_search, rune::tok::type_::BODY)
                        .key("proj-pop-search")
                        .py(5.0)
                        .label("Search projects")
                        .placeholder("Search projects", muted())
                        .color(text_col())
                        .grow(1.0)
                        .on_edit(|st: &mut DesktopState| &mut st.proj_search),
                ),
        )
        .child(el().h(4.0));

    let mut matched = 0usize;
    for p in &s.projects {
        if !q.is_empty() && !p.name.to_ascii_lowercase().contains(&q) {
            continue;
        }
        matched += 1;
        let pid = p.id.clone();
        let active = s.active_project_id == p.id;
        rows = rows.child(
            row().key(format!("pop-proj-{pid}")).role("button").w_full().px(10.0).py(7.5).radius(8.0).center_y().gap(9.0)
                .fill(if active { surface_alt().alpha(0.65) } else { surface() })
                .child(icon(&IC_FOLDER, 14.5).color(if active { accent() } else { muted() }))
                .child(lbl(p.name.clone(), 12.6, if active { white() } else { text_col() }).grow(1.0))
                .child(if active { icon(&IC_CHECK, 14.0).color(accent()) } else { el() })
                .on_press(move |st: &mut DesktopState| {
                    st.active_project_id = pid.clone();
                    st.composer_popover = ComposerPopover::None;
                    st.proj_search.clear();
                }),
        );
    }
    if matched == 0 {
        rows = rows.child(el().px(10.0).py(8.0).child(lbl("No matching projects", 11.8, muted())));
    }
    rows = rows
        .child(el().w_full().h(1.0).fill(divider()).my(4.0))
        .child(
            row().key("pop-proj-new").role("button").w_full().px(10.0).py(7.5).radius(8.0).center_y().gap(8.0)
                .child(icon(&IC_PLUS, 14.5).color(text_col()))
                .child(lbl_b("New project", 12.5, text_col()))
                .on_press(|st: &mut DesktopState| {
                    st.composer_popover = ComposerPopover::None;
                    st.proj_search.clear();
                    st.proj_form_open = true;
                    st.active_tab = ActiveTab::Projects;
                }),
        );
    popover_shell(236.0, rows)
}

fn render_model_popover(s: &DesktopState) -> El {
    let cur = s.active_agent();
    let effort = title_case(&s.current_agent_effort());
    let mut rows = col().w_full().gap(1.0);
    for &(id, title, desc) in AGENT_META {
        let aid = id.to_string();
        rows = rows.child(
            option_row(format!("pop-ag-{id}"), title, desc, cur == id).on_press(move |st: &mut DesktopState| {
                st.active_agent_override = aid.clone();
                st.composer_popover = ComposerPopover::None;
            }),
        );
    }
    rows = rows
        .child(el().w_full().h(1.0).fill(divider()).my(3.0))
        .child(
            row().key("pop-effort-open").role("button").w_full().px(10.0).py(8.0).radius(8.0).center_y().gap(8.0)
                .child(lbl_b("Effort", 12.6, white()).grow(1.0))
                .child(lbl(effort, 12.0, muted()))
                .child(icon(&IC_CHEVRON, 14.0).color(muted()))
                .on_press(|st: &mut DesktopState| { st.composer_popover = ComposerPopover::Effort; }),
        )
        .child(el().w_full().h(1.0).fill(divider()).my(3.0))
        .child(
            row().key("pop-more-agents").role("button").w_full().px(10.0).py(8.0).radius(8.0).center_y().gap(8.0)
                .child(icon(&IC_SETTINGS, 14.0).color(muted()))
                .child(lbl("More settings", 12.4, text_col()).grow(1.0))
                .child(icon(&IC_CHEVRON, 14.0).color(muted()))
                .on_press(|st: &mut DesktopState| {
                    st.composer_popover = ComposerPopover::None;
                    st.active_tab = ActiveTab::Settings;
                    st.settings_tab = SettingsSubTab::Agents;
                }),
        );
    popover_shell(296.0, rows)
}

fn render_effort_popover(s: &DesktopState) -> El {
    let cur = s.current_agent_effort();
    let header = row().key("pop-effort-hdr").role("button").w_full().px(10.0).py(6.5).radius(8.0).center_y().gap(6.0)
        .child(lbl_b("‹  Effort level", 11.8, muted()))
        .on_press(|st: &mut DesktopState| { st.composer_popover = ComposerPopover::Model; });
    let mut body = col().w_full().gap(1.0)
        .child(header)
        .child(el().w_full().h(1.0).fill(divider()).my(2.0));
    for &(id, title, desc) in EFFORT_META {
        let eff = id.to_string();
        body = body.child(
            option_row(format!("pop-eff-{id}"), title, desc, cur == id).on_press(move |st: &mut DesktopState| {
                st.set_active_agent_effort(&eff);
                st.composer_popover = ComposerPopover::None;
            }),
        );
    }
    popover_shell(276.0, body)
}

fn render_permission_popover(s: &DesktopState) -> El {
    let cur = s.permission_mode();
    let mut body = col().w_full().gap(1.0)
        .child(el().px(10.0).pt(6.0).pb(4.0).child(lbl("Permission mode", 11.6, muted())));
    for &(id, title, desc) in PERM_META {
        let mode = id.to_string();
        body = body.child(
            option_row(format!("pop-perm-{id}"), title, desc, cur == id).on_press(move |st: &mut DesktopState| {
                st.set_permission_mode(&mode);
                st.composer_popover = ComposerPopover::None;
            }),
        );
    }
    popover_shell(276.0, body)
}

fn render_slash_popover(s: &DesktopState, query: &str) -> Option<El> {
    let mut items: Vec<(String, String, bool)> = BUILTIN_SLASH
        .iter()
        .filter(|(cmd, desc)| {
            query.is_empty()
                || cmd.to_ascii_lowercase().contains(query)
                || desc.to_ascii_lowercase().contains(query)
        })
        .map(|(c, d)| (c.to_string(), d.to_string(), true))
        .collect();
    for sk in &s.skills {
        let cmd = format!("/{}", sk.id);
        if query.is_empty() || cmd.to_ascii_lowercase().contains(query) || sk.description.to_ascii_lowercase().contains(query) {
            items.push((cmd, sk.description.clone(), false));
        }
    }
    if items.is_empty() {
        return None;
    }
    let mut body = col().w_full().gap(1.0);
    for (i, (cmd, desc, is_builtin)) in items.into_iter().take(7).enumerate() {
        let c_exec = cmd.clone();
        body = body.child(
            row().key(format!("slash-{i}")).role("button").w_full().px(10.0).py(7.0).radius(8.0).center_y().gap(8.0)
                .child(icon(&IC_TERMINAL, 14.0).color(if is_builtin { accent() } else { muted() }))
                .child(lbl_b(cmd, 12.2, white()))
                .child(lbl(desc, 11.4, muted()).grow(1.0))
                .on_press(move |st: &mut DesktopState| {
                    if is_builtin && run_slash(st, &c_exec) {
                        if c_exec != "/project" { st.composer.clear(); }
                    } else {
                        st.composer = rune::TextEdit::new(&format!("{c_exec} "));
                    }
                }),
        );
    }
    Some(popover_shell(380.0, body))
}

fn render_mention_popover(s: &DesktopState) -> Option<El> {
    if s.mention_files.is_empty() {
        return None;
    }
    let mut body = col().w_full().gap(1.0);
    for (i, path) in s.mention_files.iter().take(7).enumerate() {
        let ins = path.clone();
        let is_dir = path.ends_with('/');
        body = body.child(
            row().key(format!("mention-{i}")).role("button").w_full().px(10.0).py(6.5).radius(8.0).center_y().gap(8.0)
                .child(icon(if is_dir { &IC_FOLDER } else { &IC_FILE }, 14.0).color(muted()))
                .child(lbl(path.clone(), 12.2, text_col()).grow(1.0))
                .on_press(move |st: &mut DesktopState| {
                    let prefix = match st.composer.text.rfind('@') {
                        Some(idx) => &st.composer.text[..idx],
                        None => st.composer.text.as_str(),
                    };
                    st.composer = rune::TextEdit::new(&format!("{prefix}@{ins} "));
                    st.mention_files.clear();
                    st.last_mention_query.clear();
                }),
        );
    }
    Some(popover_shell(380.0, body))
}

fn render_quote_and_attachments(s: &DesktopState) -> El {
    let mut box_col = col().w_full().gap(6.0);
    if let Some((role, snippet)) = &s.quoted_reply {
        let preview: String = snippet.chars().take(96).collect();
        box_col = box_col.child(
            row().key("comp-quote-strip").w_full().px(10.0).py(6.0).radius(9.0)
                .fill(surface_alt().alpha(0.65)).border(1.0, divider()).center_y().gap(7.0)
                .child(icon(&IC_QUOTE, 13.5).color(accent()))
                .child(lbl(format!("{role}: {preview}"), 11.6, muted()).grow(1.0))
                .child(el().key("comp-quote-rm").role("button").child(icon(&IC_CLOSE, 12.5).color(muted()))
                    .on_press(|st: &mut DesktopState| { st.quoted_reply = None; })),
        );
    }
    if !s.pending_attachments.is_empty() || s.staging_count > 0 {
        box_col = box_col.child(render_attachment_strip(&s.pending_attachments, s.staging_count, s.now, true));
    }
    box_col
}

fn trigger_dictation(st: &mut DesktopState) {
    if st.voice_busy {
        st.voice_busy = false;
        st.mic_levels.clear();
        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
        return;
    }
    st.composer_popover = ComposerPopover::None;
    st.voice_busy = true;
    st.send_rpc(RpcCmd::VoiceListen {
        target: "composer".into(),
        stt_provider: st.prefs.stt_provider.clone(),
        stt_model: st.prefs.stt_model.clone(),
        lang: st.prefs.voice_lang.clone(),
        sarvam_key: st.prefs.sarvam_key.clone(),
        seconds: 4,
    });
}

/// Complete composer block: optional quote/chips, two-row rounded card, selector strip, and anchored popovers.
pub fn render_composer(s: &DesktopState, is_empty_chat: bool) -> El {
    let has_content = !s.composer.text.trim().is_empty() || !s.pending_attachments.is_empty();
    let placeholder = if s.voice_busy {
        "Listening…".to_string()
    } else if s.live_running {
        "Listening… or type a message (Enter to send)".to_string()
    } else if is_empty_chat {
        "How can I help you today?".to_string()
    } else {
        "Reply".to_string()
    };

    let top_input = text_input(&s.composer, rune::tok::type_::BODY)
        .key("chat-composer")
        .py(5.0)
        .label("Message Vayu")
        .placeholder(placeholder, muted())
        .color(text_col())
        .w_full()
        .on_edit(|st: &mut DesktopState| &mut st.composer)
        .on_submit(send_composer);

    let add_active = s.composer_popover == ComposerPopover::AddMenu;
    let bottom_row = if s.voice_busy {
        row().w_full().center_y().gap(8.0)
            .child(
                flat_icon_btn("comp-attach", &IC_PLUS, text_col())
                    .on_press(|st: &mut DesktopState| {
                        st.voice_busy = false;
                        st.mic_levels.clear();
                        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
                    }),
            )
            .child(render_dotted_waveform(&s.mic_levels))
            .child(
                el().key("comp-voice-stop").role("button").w(32.0).h(32.0).radius(9.0)
                    .fill(surface_alt()).center()
                    .child(icon(&IC_STOP, 14.0).color(white()))
                    .on_press(|st: &mut DesktopState| {
                        st.voice_busy = false;
                        st.mic_levels.clear();
                        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
                    }),
            )
            .child(
                flat_icon_btn("comp-voice-send", &IC_SEND, if has_content { white() } else { muted() })
                    .on_press(|st: &mut DesktopState, tx: &mut Tx| {
                        st.voice_busy = false;
                        st.mic_levels.clear();
                        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
                        send_composer(st, tx);
                    }),
            )
    } else {
        let right_primary = if s.live_running {
            row().key("comp-live-stop").role("button").px(11.0).h(32.0).radius(9.0)
                .fill(surface_alt()).border(1.0, divider()).center_y().gap(7.0)
                .child(render_live_bars(s.now))
                .child(lbl_b("Stop", 12.4, white()))
                .on_press(|st: &mut DesktopState| { st.send_rpc(RpcCmd::LiveStop); })
        } else if s.prompt_busy && !has_content {
            el().key("comp-primary").role("button").w(32.0).h(32.0).radius(9.0)
                .fill(red()).center()
                .child(icon(&IC_STOP, 14.5).color(Color::WHITE))
                .on_press(|st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::AbortRun);
                    st.prompt_busy = false;
                })
        } else if has_content {
            el().key("comp-primary").role("button").w(32.0).h(32.0).radius(9.0)
                .fill(accent()).center()
                .child(icon(&IC_SEND, 16.0).color(Color::WHITE))
                .on_press(send_composer)
        } else {
            flat_icon_btn("comp-primary", &IC_WAVEFORM, text_col())
                .on_press(|st: &mut DesktopState| {
                    st.composer_popover = ComposerPopover::None;
                    st.send_rpc(RpcCmd::LiveStart);
                })
        };

        row().w_full().center_y().gap(6.0)
            .child(
                flat_icon_btn("comp-attach", &IC_PLUS, if add_active { white() } else { text_col() })
                    .fill(if add_active { surface_alt() } else { surface().alpha(0.0) })
                    .on_press(|st: &mut DesktopState| {
                        st.composer_popover = if st.composer_popover == ComposerPopover::AddMenu {
                            ComposerPopover::None
                        } else {
                            ComposerPopover::AddMenu
                        };
                    }),
            )
            .child(el().grow(1.0))
            .child(if has_content && !s.live_running {
                flat_icon_btn("comp-live-inline", &IC_WAVEFORM, text_col()).on_press(|st: &mut DesktopState| {
                    st.composer_popover = ComposerPopover::None;
                    st.send_rpc(RpcCmd::LiveStart);
                })
            } else {
                el()
            })
            .child(flat_icon_btn("comp-mic", &IC_MIC, text_col()).on_press(trigger_dictation))
            .child(right_primary)
    };

    let has_files = !s.pending_attachments.is_empty() || s.staging_count > 0;
    let has_top_extras = s.quoted_reply.is_some() || has_files;
    let card_el = col()
        .key("chat-composer-pill")
        .w_full()
        .radius(18.0)
        .fill(surface())
        .border(1.0, border())
        .px(14.0)
        .pt(12.0)
        .pb(9.0)
        .gap(8.0)
        .child(if has_top_extras { render_quote_and_attachments(s) } else { el() })
        .child(top_input)
        .child(bottom_row);

    let proj_obj = (!s.active_project_id.is_empty())
        .then(|| s.projects.iter().find(|p| p.id == s.active_project_id))
        .flatten();
    let proj_open = s.composer_popover == ComposerPopover::Project;
    let proj_chip = if let Some(p) = proj_obj {
        row().key("comp-proj-chip").px(9.0).py(4.5).radius(8.0).fill(surface_alt()).center_y().gap(6.0)
            .child(
                el().key("comp-proj-pick").role("button").child(lbl(p.name.clone(), 12.0, text_col()))
                    .on_press(|st: &mut DesktopState| {
                        st.composer_popover = if st.composer_popover == ComposerPopover::Project {
                            ComposerPopover::None
                        } else {
                            ComposerPopover::Project
                        };
                    }),
            )
            .child(
                el().key("comp-proj-clear").role("button").child(icon(&IC_CLOSE, 12.0).color(muted()))
                    .on_press(|st: &mut DesktopState| { st.active_project_id.clear(); }),
            )
    } else {
        row().key("comp-proj-chip").role("button").px(8.0).py(4.5).radius(8.0)
            .fill(if proj_open { surface_alt() } else { surface().alpha(0.0) })
            .center_y().gap(5.0)
            .child(lbl("Project", 12.0, if proj_open { white() } else { muted() }))
            .child(icon(&IC_CHEVRON_DOWN, 13.0).color(if proj_open { white() } else { muted() }))
            .on_press(|st: &mut DesktopState| {
                st.composer_popover = if st.composer_popover == ComposerPopover::Project {
                    ComposerPopover::None
                } else {
                    ComposerPopover::Project
                };
            })
    };

    let model_open = matches!(s.composer_popover, ComposerPopover::Model | ComposerPopover::Effort);
    let perm_open = s.composer_popover == ComposerPopover::Permission;
    let perm_label = title_case(s.permission_mode());
    let effort_lbl = title_case(&s.current_agent_effort());

    let model_pill = row().key("comp-agent-chip").role("button").px(9.0).py(4.5).radius(8.0)
        .fill(if model_open { surface_alt() } else { surface().alpha(0.0) })
        .center_y().gap(5.0)
        .child(lbl_b(agent_label(&s.active_agent()), 12.0, if model_open { white() } else { text_col() }))
        .child(if s.live_running { el() } else { lbl(effort_lbl, 11.8, muted()) })
        .on_press(|st: &mut DesktopState| {
            st.composer_popover = if matches!(st.composer_popover, ComposerPopover::Model | ComposerPopover::Effort) {
                ComposerPopover::None
            } else {
                ComposerPopover::Model
            };
        });

    let perm_pill = el().key("comp-gate-chip").role("button").px(9.0).py(4.5).radius(8.0)
        .fill(if perm_open { surface_alt() } else { surface().alpha(0.0) })
        .child(lbl_b(perm_label, 12.0, if perm_open { white() } else { text_col() }))
        .on_press(|st: &mut DesktopState| {
            st.composer_popover = if st.composer_popover == ComposerPopover::Permission {
                ComposerPopover::None
            } else {
                ComposerPopover::Permission
            };
        });

    let selector_strip = row().w_full().pt(8.0).px(4.0).center_y().gap(6.0)
        .child(proj_chip)
        .child(el().grow(1.0))
        .child(model_pill)
        .child(perm_pill);

    let extra_offset = (if s.quoted_reply.is_some() { 38.0 } else { 0.0 })
        + (if has_files { 72.0 } else { 0.0 });
    let up_y = POPOVER_OFFSET_Y + extra_offset;
    let floating = match s.composer_popover {
        ComposerPopover::AddMenu => Some(el().pin(Some(0.0), None, None, Some(up_y)).child(render_add_menu(s.live_running))),
        ComposerPopover::Model => Some(el().pin(None, None, Some(0.0), Some(up_y)).child(render_model_popover(s))),
        ComposerPopover::Effort => Some(el().pin(None, None, Some(0.0), Some(up_y)).child(render_effort_popover(s))),
        ComposerPopover::Project => {
            let p = render_project_popover(s);
            if is_empty_chat {
                Some(el().pin(Some(0.0), Some(up_y), None, None).child(p))
            } else {
                Some(el().pin(Some(0.0), None, None, Some(up_y)).child(p))
            }
        }
        ComposerPopover::Permission => {
            let p = render_permission_popover(s);
            if is_empty_chat {
                Some(el().pin(None, Some(up_y), Some(0.0), None).child(p))
            } else {
                Some(el().pin(None, None, Some(0.0), Some(up_y)).child(p))
            }
        }
        ComposerPopover::None => {
            if let Some(q) = s.active_slash_query() {
                render_slash_popover(s, &q).map(|p| el().pin(Some(0.0), None, None, Some(up_y)).child(p))
            } else if s.active_mention_query().is_some() {
                render_mention_popover(s).map(|p| el().pin(Some(0.0), None, None, Some(up_y)).child(p))
            } else {
                None
            }
        }
    };

    let mut wrapper = el().w_full().max_w(COMPOSER_MAX_W).child(
        col().w_full().child(card_el).child(selector_strip),
    );
    if let Some(pop) = floating {
        wrapper = wrapper.child(pop);
    }
    wrapper
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mention_slash_and_permission_helpers_behave_cleanly() {
        let (rpc, tx, rx) = crate::rpc::spawn_rpc();
        let mut st = DesktopState::new_with_tx(rpc, rx, tx);
        st.composer = rune::TextEdit::new("check @ui/com");
        assert_eq!(st.active_mention_query().as_deref(), Some("ui/com"));
        st.composer = rune::TextEdit::new("check @ui/com ");
        assert_eq!(st.active_mention_query(), None);
        st.composer = rune::TextEdit::new("/liv");
        assert_eq!(st.active_slash_query().as_deref(), Some("liv"));
        st.composer = rune::TextEdit::new("/live now");
        assert_eq!(st.active_slash_query(), None);
        assert_eq!(st.permission_mode(), "auto"); // default "smart" maps cleanly to "auto"
        st.app_config = serde_json::json!({ "gate": { "mode": "strict" } });
        assert_eq!(st.permission_mode(), "strict");
        st.app_config = serde_json::json!({ "gate": { "mode": "manual" } });
        assert_eq!(st.permission_mode(), "manual");
        assert_eq!(title_case("xhigh"), "Xhigh");
        assert_eq!(agent_label("omp"), "Oh My Pi");
    }
}
