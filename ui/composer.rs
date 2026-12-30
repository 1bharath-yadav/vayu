//! Claude-Desktop-inspired two-row rounded composer card, selector strip, anchored popovers,
//! dotted dictation waveform, Live active `[||| Stop]` pill, `@` file mentions, `/` commands,
//! quote strip, and Orca-style staging triggers.

use rune::{Color, El, Icon, Shape, Tx, col, el, icon, row, text_input};

use crate::composer_cards::render_attachment_strip;
use crate::icons::{
    IC_CHECK, IC_CHEVRON_DOWN, IC_CLOSE, IC_MARKDOWN, IC_MIC, IC_OPENUI, IC_PLUS, IC_QUOTE,
    IC_SEND, IC_SHIELD, IC_STOP, IC_WAVEFORM, agent_icon,
};
use crate::models::{ChatMessage, ComposerPopover};
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, border, divider, green, lbl, lbl_b, muted, red, surface, surface_alt,
    text_col, white,
};

pub const COMPOSER_MAX_W: f32 = 720.0;
pub const LARGE_PASTE_CHARS: usize = 2000;
pub const LARGE_PASTE_LINES: usize = 40;

const POPOVER_OFFSET_Y: f32 = 138.0;

pub(super) const AGENT_META: &[(&str, &str, &str)] = &[
    ("codex", "Codex CLI", "Deep multi-file coding and debugging"),
    ("claude", "Claude Code", "Careful edits, refactors, and reviews"),
    ("omp", "Oh My Pi", "Fast local terminal agent workflow"),
    ("opencode", "OpenCode", "Flexible open-source coding agent"),
    ("agy", "Antigravity", "Long-horizon planning and execution"),
];

pub(super) const EFFORT_META: &[(&str, &str, &str)] = &[
    ("low", "Low", "Fastest replies for quick checks"),
    ("medium", "Medium", "Balanced reasoning and speed"),
    ("high", "High", "Thorough reasoning for complex work"),
    ("xhigh", "Extra High", "Maximum depth for hard bugs"),
];

pub(super) const PERM_META: &[(&str, &str, &str)] = &[
    ("manual", "Manual", "Asks before running new tools or risky actions."),
    ("auto", "Auto", "Runs on its own and pauses if anything looks unsafe."),
    ("strict", "Strict", "Confirms every desktop input and shell command."),
];

pub(super) const BUILTIN_SLASH: &[(&str, &str)] = &[
    ("/new", "Start a new chat session"),
    ("/stop", "Abort the active agent run"),
    ("/live", "Toggle Live voice session"),
    ("/hud", "Show or hide the floating HUD overlay"),
    ("/project", "Pick an active workspace project"),
    ("/clear", "Clear draft, quotes, and attachments"),
];

#[cfg(test)]
fn agent_label(id: &str) -> &'static str {
    AGENT_META.iter().find(|(k, _, _)| *k == id).map(|(_, l, _)| *l).unwrap_or("Agent")
}

pub(super) fn title_case(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

pub(super) fn run_slash(s: &mut DesktopState, cmd: &str) -> bool {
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
    s.overlays.record_prompt(&raw);
    let display = if quote.is_some() { payload.clone() } else { raw };
    s.messages.push(ChatMessage { from_user: true, sender: String::new(), text: display, meta: String::new(), turn_id: 0, attachments: atts.clone(), tools: Vec::new(), thought: String::new(), duration_ms: 0, out_tokens: 0 });
    s.composer.clear();
    s.composer_popover = ComposerPopover::None;
    s.mention_files.clear();
    s.last_mention_query.clear();
    s.thinking_expanded = false;
    s.prompt_busy = true;
    s.prompt_started_at = s.now;
    let ag = s.active_agent();
    let pid = s.active_project_id.clone();
    let ui_plugin = (s.orch.ui_mode == "openui").then(|| "openui".to_string());
    s.send_rpc(RpcCmd::SendPrompt {
        text: payload,
        agent: ag,
        project_id: pid,
        attachments: atts,
        dot_id: s.active_dot_id.clone(),
        grace_ms: 0,
        job_id: String::new(),
        ui_plugin,
    });
    tx.scroll_to_bottom("chat-messages");
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Dotted centerline capsule waveform reflecting real mic RMS dBFS levels (silent bars collapse to dots).
fn render_dotted_waveform(levels: &[f32]) -> El {
    let bars = 36usize;
    let bar_w = 2.4f32;
    let gap = 3.6f32;
    let slot = bar_w + gap;
    let w = bars as f32 * slot;
    let h = 28.0f32;
    let cy = h * 0.5;
    let start = levels.len().saturating_sub(bars);
    let pad = bars.saturating_sub(levels.len());

    let mut shape = Shape::new().view_box(w, h);
    for i in 0..bars {
        let raw = if i < pad { 0.0 } else { levels[start + (i - pad)].clamp(0.0, 1.0) };
        let edge = smoothstep(0.0, 4.0, i as f32).min(smoothstep(0.0, 4.0, (bars - 1 - i) as f32));
        let amp = raw * (0.28 + 0.72 * edge);
        let bh = (amp * (h - 4.0)).max(bar_w);
        let left = i as f32 * slot + gap * 0.5;
        let alpha = (0.32 + 0.64 * amp) * (0.20 + 0.80 * edge);
        shape = shape.rounded_rect([left, cy - bh * 0.5, bar_w, bh], bar_w * 0.5, text_col().alpha(alpha));
    }
    el().key("comp-inline-wave").grow(1.0).min_w(0.0).h(h).clip_x().center()
        .child(el().w_full().max_w(w).h(h).shape(shape))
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

pub(super) fn popover_shell(width: f32, body: El) -> El {
    col().w(width).max_h(320.0).scroll(rune::ScrollSpec::default()).radius(14.0).fill(surface()).border(1.0, border()).padding(6.0).gap(2.0).child(body)
}

pub(super) fn option_row(key: impl Into<String>, title: &str, desc: &str, selected: bool) -> El {
    row().key(key.into()).role("button").w_full().px(10.0).py(8.0).radius(9.0).center_y().gap(8.0)
        .fill(if selected { surface_alt().alpha(0.55) } else { surface() })
        .child(
            col().grow(1.0).min_w(0.0).gap(2.0)
                .child(lbl_b(title.to_string(), 12.8, white()))
                .child(lbl(desc.to_string(), 11.2, muted()).wrap().w_full()),
        )
        .child(if selected { icon(&IC_CHECK, 15.0).color(accent()) } else { el().w(15.0) })
}

pub(super) fn menu_item(key: impl Into<String>, ic: &'static Icon, label: &str, hint: Option<&str>) -> El {
    row().key(key.into()).role("button").w_full().px(10.0).py(8.0).radius(9.0).center_y().gap(9.0)
        .child(icon(ic, 15.0).color(muted()))
        .child(lbl(label.to_string(), 12.6, text_col()).grow(1.0))
        .child(hint.map_or_else(el, |h| lbl(h.to_string(), 11.0, muted())))
}


use crate::composer_popovers::{
    render_add_menu, render_effort_popover, render_mention_popover, render_model_list_popover, render_model_popover,
    render_permission_popover, render_project_popover, render_slash_popover,
};

fn render_quote_and_attachments(s: &DesktopState) -> El {
    let mut box_col = col().w_full().gap(6.0);
    if let Some((role, snippet)) = &s.quoted_reply {
        let clean = snippet.replace("**", "").replace("__", "").replace('`', "");
        let flat = clean.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut preview: String = flat.chars().take(90).collect();
        if flat.chars().count() > 90 {
            preview.push('…');
        }
        box_col = box_col.child(
            row().key("comp-quote-strip").w_full().min_w(0.0).px(10.0).py(6.0).radius(9.0)
                .fill(surface_alt().alpha(0.65)).border(1.0, divider()).center_y().gap(7.0).clip_x()
                .child(icon(&IC_QUOTE, 13.5).color(accent()))
                .child(lbl(format!("{role}: {preview}"), 11.6, muted()).grow(1.0).min_w(0.0).wrap())
                .child(el().key("comp-quote-rm").role("button").child(icon(&IC_CLOSE, 12.5).color(muted()))
                    .on_press(|st: &mut DesktopState| { st.quoted_reply = None; })),
        );
    }
    if let Some((job_id, target, _)) = &s.pending_grace {
        let jid = job_id.clone();
        box_col = box_col.child(
            row().key("comp-grace-strip").w_full().min_w(0.0).px(10.0).py(6.0).radius(9.0)
                .fill(surface_alt().alpha(0.72)).border(1.0, accent()).center_y().gap(8.0).clip_x()
                .child(lbl(format!("Sending to {target}…"), 11.8, text_col()).grow(1.0).min_w(0.0).wrap())
                .child(
                    row().key("comp-grace-cancel").role("button").px(8.0).py(3.0).radius(7.0)
                        .fill(surface()).border(1.0, red())
                        .child(lbl_b("Cancel", 11.4, red()))
                        .on_press(move |st: &mut DesktopState| {
                            st.send_rpc(RpcCmd::CancelGrace { job_id: jid.clone() });
                            st.pending_grace = None;
                            st.prompt_busy = false;
                        }),
                ),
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
        #[cfg(target_os = "android")]
        let _ = crate::android_jni::dispatch_android_cmd("voice_stop", "{}");
        return;
    }
    st.composer_popover = ComposerPopover::None;
    st.voice_busy = true;
    #[cfg(target_os = "android")]
    {
        let pay = serde_json::json!({
            "target": "composer",
            "lang": if st.prefs.voice_lang.is_empty() { "en-US" } else { st.prefs.voice_lang.as_str() },
        }).to_string();
        if crate::android_jni::dispatch_android_cmd("voice_listen", &pay) {
            return;
        }
    }
    #[cfg(not(target_os = "android"))]
    st.send_rpc(RpcCmd::VoiceListen {
        target: "composer".into(),
        stt_provider: st.prefs.stt_provider.clone(),
        stt_model: st.prefs.stt_model.clone(),
        lang: st.prefs.voice_lang.clone(),
        sarvam_key: st.prefs.sarvam_key.clone(),
        seconds: 4,
    });
}

/// Opens the full-page Live view and starts/stops the Live WebSocket session directly,
/// matching the bubble HUD preflight (stop dictation, request mic permission, show connecting state).
fn trigger_live_speech(st: &mut DesktopState) {
    st.composer_popover = ComposerPopover::None;
    if st.voice_busy {
        st.voice_busy = false;
        st.mic_levels.clear();
        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
        #[cfg(target_os = "android")]
        let _ = crate::android_jni::dispatch_android_cmd("voice_stop", "{}");
    }
    st.overlays.call_mode_open = true;
    if st.live_running {
        play_cue_safe(st, "done");
        st.send_rpc(RpcCmd::LiveStop);
    } else {
        #[cfg(target_os = "android")]
        let _ = crate::android_jni::dispatch_android_cmd("request_permissions", r#"{"only":"mic"}"#);
        st.voice_state = "CONNECTING".into();
        st.mic_levels.clear();
        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
        play_cue_safe(st, "listen");
        st.send_rpc(RpcCmd::LiveStart);
    }
}

fn play_cue_safe(st: &DesktopState, cue: &str) {
    crate::call_mode::play_cue(st, cue);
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
                        #[cfg(target_os = "android")]
                        let _ = crate::android_jni::dispatch_android_cmd("voice_stop", "{}");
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
                        #[cfg(target_os = "android")]
                        let _ = crate::android_jni::dispatch_android_cmd("voice_stop", "{}");
                    }),
            )
            .child(
                flat_icon_btn("comp-voice-send", &IC_SEND, if has_content { white() } else { muted() })
                    .on_press(|st: &mut DesktopState, tx: &mut Tx| {
                        st.voice_busy = false;
                        st.mic_levels.clear();
                        if let Ok(mut lv) = st.shared_levels.lock() { lv.clear(); }
                        #[cfg(target_os = "android")]
                        let _ = crate::android_jni::dispatch_android_cmd("voice_stop", "{}");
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
                .on_press(trigger_live_speech)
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

    let model_open = matches!(s.composer_popover, ComposerPopover::Model | ComposerPopover::ModelList | ComposerPopover::Effort);
    let perm_open = s.composer_popover == ComposerPopover::Permission;
    let perm_label = s.current_agent_perm_label();
    let effort_lbl = title_case(&s.current_agent_effort());

    let model_pill = row().key("comp-agent-chip").role("button").px(9.0).py(4.5).radius(8.0)
        .fill(if model_open { surface_alt() } else { surface().alpha(0.0) })
        .center_y().gap(5.0)
        .child(icon(agent_icon(&s.active_agent()), 16.0).color(if model_open { white() } else { text_col() }))
        .child(if s.live_running { el() } else { lbl(effort_lbl, 11.8, muted()) })
        .on_press(|st: &mut DesktopState| {
            if matches!(st.composer_popover, ComposerPopover::Model | ComposerPopover::ModelList | ComposerPopover::Effort) {
                st.composer_popover = ComposerPopover::None;
            } else {
                let ag = st.active_agent();
                if !st.agent_models.contains_key(&ag) {
                    st.agent_models_loading = true;
                    st.send_rpc(RpcCmd::ListAgentModels(ag));
                }
                st.composer_popover = ComposerPopover::Model;
            }
        });

    let perm_cur = s.current_agent_perm();
    let perm_tint = match perm_cur.as_str() {
        "never" | "bypassPermissions" | "full" | "yolo" | "auto" => red(),
        "untrusted" | "manual" | "strict" | "ask" => accent(),
        _ => green(),
    };
    let perm_pill = if cfg!(target_os = "android") {
        el().key("comp-gate-chip").role("button").px(7.0).py(4.5).radius(8.0)
            .fill(if perm_open { surface_alt() } else { surface().alpha(0.0) })
            .center()
            .child(icon(&IC_SHIELD, 15.0).color(if perm_open { white() } else { perm_tint }))
            .on_press(|st: &mut DesktopState| {
                st.composer_popover = if st.composer_popover == ComposerPopover::Permission {
                    ComposerPopover::None
                } else {
                    ComposerPopover::Permission
                };
            })
    } else {
        el().key("comp-gate-chip").role("button").px(9.0).py(4.5).radius(8.0)
            .fill(if perm_open { surface_alt() } else { surface().alpha(0.0) })
            .child(lbl_b(perm_label, 12.0, if perm_open { white() } else { text_col() }))
            .on_press(|st: &mut DesktopState| {
                st.composer_popover = if st.composer_popover == ComposerPopover::Permission {
                    ComposerPopover::None
                } else {
                    ComposerPopover::Permission
                };
            })
    };

    let is_openui = s.orch.ui_mode == "openui";
    let ui_chip = el().key("comp-ui-mode").role("button").w(28.0).h(26.0).radius(8.0).center()
        .fill(if is_openui { surface_alt() } else { surface().alpha(0.0) })
        .label(if is_openui { "OpenUI enabled (switch to Markdown)" } else { "Markdown enabled (switch to OpenUI)" })
        .child(
            icon(if is_openui { &IC_OPENUI } else { &IC_MARKDOWN }, 15.5)
                .color(if is_openui { accent() } else { muted() }),
        )
        .on_press(|st: &mut DesktopState| {
            let next_openui = st.orch.ui_mode != "openui";
            st.orch.ui_mode = if next_openui { "openui".into() } else { "markdown".into() };
            if st.skills.iter().any(|sk| sk.id == "ui-openui") {
                st.send_rpc(RpcCmd::ToggleSkill { id: "ui-openui".into(), enabled: next_openui });
            }
            st.show_toast(if next_openui { "Chat view: OpenUI" } else { "Chat view: Markdown" });
        });

    let selector_strip = row().w_full().flex_wrap().pt(8.0).px(2.0).center_y().gap(4.0)
        .child(proj_chip)
        .child(ui_chip)
        .child(el().grow(1.0).min_w(0.0))
        .child(model_pill)
        .child(perm_pill);

    let extra_offset = (if s.quoted_reply.is_some() { 38.0 } else { 0.0 })
        + (if has_files { 72.0 } else { 0.0 });
    let up_y = POPOVER_OFFSET_Y + extra_offset;
    let floating = match s.composer_popover {
        ComposerPopover::AddMenu => Some(el().pin(Some(0.0), None, None, Some(up_y)).child(render_add_menu())),
        ComposerPopover::Model => Some(el().pin(None, None, Some(0.0), Some(up_y)).child(render_model_popover(s))),
        ComposerPopover::ModelList => Some(el().pin(None, None, Some(0.0), Some(up_y)).child(render_model_list_popover(s))),
        ComposerPopover::Effort => Some(el().pin(None, None, Some(0.0), Some(up_y)).child(render_effort_popover(s))),
        ComposerPopover::Project => {
            let p = render_project_popover(s);
            if is_empty_chat {
                Some(el().pin(Some(0.0), Some(up_y), None, None).child(p))
            } else {
                Some(el().pin(Some(0.0), None, None, Some(up_y)).child(p))
            }
        }
        ComposerPopover::Permission => Some(el().pin(None, None, Some(0.0), Some(up_y)).child(render_permission_popover(s))),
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
