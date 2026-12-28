//! Individual Settings panes (Appearance, Shortcuts, Device, Safety, Readiness, About).

use rune::{El, col, el, row};
use serde_json::{Value, json};
use crate::components::{
    confirm_pill, group_heading, page_header, segmented_groove, segmented_item,
    settings_group, settings_row, settings_switch_row, shortcut_pill, status_badge,
    tone_bad, tone_ok, tone_warn,
};
use crate::icons::{
    IC_ALERT, IC_CHECK_CIRCLE, IC_DEVICE, IC_HUD, IC_INFO, IC_KEY, IC_KEYBOARD,
    IC_POWER, IC_SEARCH, IC_SETUP, IC_SHIELD, IC_THEME, IC_VOICE,
};
use crate::platform_ui::UiContext;
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, green, input_box, lbl_b, muted, primary_pill, red, secondary_pill, status_dot,
    surface_alt, text_col,
};

pub(super) fn render_appearance(s: &DesktopState, ctx: UiContext) -> El {
    let cur = s.prefs.theme.to_ascii_lowercase();
    let full_seg = ctx.metrics.segmented_full_width;
    let seg_h = (ctx.metrics.min_tap_height - 10.0).max(28.0);
    let mut theme_seg = segmented_groove(
        [("system", "System"), ("black", "Black"), ("white", "White")]
            .into_iter()
            .map(|(id, label)| {
                let active = cur == id || (id == "system" && cur.is_empty());
                let v = id.to_string();
                let mut item = segmented_item(format!("theme-{id}"), label, active);
                if full_seg {
                    item = item.grow(1.0).h(seg_h);
                }
                item.on_press(move |st: &mut DesktopState| {
                    st.prefs.theme = v.clone();
                    st.prefs.save();
                })
            })
            .collect(),
    );
    if full_seg {
        theme_seg = theme_seg.w_full();
    }

    let mut rows = vec![settings_row(
        None,
        Some(&IC_THEME),
        "Theme",
        "Match system appearance or force Black / White",
        muted(),
        theme_seg,
    )];
    if ctx.caps.desktop_overlay_hud {
        rows.push(
            settings_switch_row(
                "app-hud-visible",
                Some(&IC_HUD),
                "Overlay HUD",
                if s.hud_hidden { "Hidden · floating voice & swarm strip" } else { "Visible · draggable orb & status pill" },
                !s.hud_hidden,
                false,
            )
            .on_press(|st: &mut DesktopState| st.send_rpc(RpcCmd::ToggleHud)),
        );
    }
    if ctx.caps.android_floating_bubble {
        rows.push(
            settings_switch_row(
                "app-floating-bubble",
                Some(&IC_HUD),
                "Floating Bubble",
                if s.bubble_active { "Active · overlay pill over other apps" } else { "Off · tap to show overlay pill over other apps" },
                s.bubble_active,
                false,
            )
            .on_press(|st: &mut DesktopState| {
                let next = !st.bubble_active;
                let cmd = if next { "bubble_start" } else { "bubble_stop" };
                let pay = serde_json::json!({
                    "endpoint": st.prefs.endpoint,
                    "token": st.prefs.token,
                    "runtime": st.prefs.default_agent,
                }).to_string();
                if crate::android_jni::dispatch_android_cmd(cmd, &pay) {
                    st.bubble_active = next;
                }
            }),
        );
    }
    if ctx.caps.system_tray {
        rows.push(
            settings_switch_row(
                "app-close-tray",
                Some(&IC_POWER),
                "Keep running in tray",
                "Closing the main window keeps the HUD overlay active",
                s.prefs.close_to_tray,
                false,
            )
            .on_press(|st: &mut DesktopState| {
                st.prefs.close_to_tray = !st.prefs.close_to_tray;
                st.prefs.save();
            }),
        );
    }

    let _ = ctx;
    col()
        .w_full()
        .gap(18.0)
        .child(page_header("Appearance", None, Vec::new()))
        .child(col().w_full().child(group_heading("Interface")).child(settings_group(rows)))
        .child(
            col().w_full().child(group_heading("Color palette")).child(settings_group(vec![
                el().w_full().py(12.0).child(crate::palettes::render_palette_swatches(s)),
            ])),
        )
}

pub(super) fn render_shortcuts(s: &DesktopState) -> El {
    let quick = if s.prefs.quick_entry_shortcut.is_empty() { "Not set" } else { &s.prefs.quick_entry_shortcut };
    let dict = if s.prefs.dictation_shortcut.is_empty() { "Not set" } else { &s.prefs.dictation_shortcut };

    col()
        .w_full()
        .gap(18.0)
        .child(page_header("Shortcuts", None, Vec::new()))
        .child(
            col().w_full().child(group_heading("Global hotkeys")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_KEYBOARD),
                    "Quick Entry",
                    "Focus Vayu chat composer from anywhere",
                    muted(),
                    shortcut_pill("sc-quick-pill", quick, (!s.prefs.quick_entry_shortcut.is_empty()).then(|| "sc-quick-clr".into()))
                        .on_press(|st: &mut DesktopState| {
                            st.prefs.quick_entry_shortcut.clear();
                            st.shortcut_quick_in.clear();
                            st.prefs.save();
                        }),
                ),
                settings_row(
                    None,
                    Some(&IC_VOICE),
                    "Dictation",
                    "Toggle push-to-talk speech capture",
                    muted(),
                    shortcut_pill("sc-dict-pill", dict, (!s.prefs.dictation_shortcut.is_empty()).then(|| "sc-dict-clr".into()))
                        .on_press(|st: &mut DesktopState| {
                            st.prefs.dictation_shortcut.clear();
                            st.shortcut_dict_in.clear();
                            st.prefs.save();
                        }),
                ),
                settings_row(
                    None,
                    Some(&IC_SEARCH),
                    "Command Palette",
                    "Jump across tabs, settings, and sessions",
                    muted(),
                    shortcut_pill("sc-palette-pill", "Ctrl+K", None),
                ),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Customize bindings")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "Quick Entry chord",
                    "Example: Super+Alt+V",
                    muted(),
                    el().w(180.0).child(
                        input_box(&s.shortcut_quick_in, "sc-quick-in", "Quick Entry", "Super+Alt+V")
                            .on_edit(|st: &mut DesktopState| &mut st.shortcut_quick_in),
                    ),
                ),
                settings_row(
                    None,
                    None,
                    "Dictation chord",
                    "Example: Super+Alt+Space",
                    muted(),
                    el().w(180.0).child(
                        input_box(&s.shortcut_dict_in, "sc-dict-in", "Dictation", "Super+Alt+Space")
                            .on_edit(|st: &mut DesktopState| &mut st.shortcut_dict_in),
                    ),
                ),
            ])),
        )
        .child(
            row().w_full().child(el().grow(1.0)).child(
                primary_pill("sc-save", "Save shortcuts").on_press(|st: &mut DesktopState| {
                    st.prefs.quick_entry_shortcut = st.shortcut_quick_in.text.trim().to_string();
                    st.prefs.dictation_shortcut = st.shortcut_dict_in.text.trim().to_string();
                    st.prefs.save();
                    st.show_toast("Shortcuts saved");
                }),
            ),
        )
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_073_741_824 {
        format!("{:.1} GB", bytes as f64 / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

pub(super) fn render_device(s: &DesktopState, ctx: UiContext) -> El {
    let total_bytes = s.artifact_storage.get("total_bytes").and_then(Value::as_u64).unwrap_or(0);
    let armed_clean = s.confirm_state.is_armed("clean-storage", s.now);
    let full = ctx.metrics.segmented_full_width;
    let in_box = |inner: El| if full { el().w_full().child(inner) } else { el().w(240.0).child(inner) };
    col()
        .w_full()
        .gap(18.0)
        .child(page_header(
            "Device",
            None,
            vec![
                status_badge(
                    if s.online { "Online" } else { "Offline" },
                    if s.online { green() } else { red() },
                    if s.online { tone_ok() } else { tone_bad() },
                ),
                secondary_pill("dev-reconnect", "Reconnect", text_col()).on_press(|st: &mut DesktopState| {
                    let ep = st.cfg_endpoint.text.trim().to_string();
                    let tok = st.cfg_token.text.trim().to_string();
                    if !ep.is_empty() && (ep != st.prefs.endpoint || tok != st.prefs.token) {
                        st.prefs.endpoint = ep;
                        st.prefs.token = tok;
                        st.prefs.save();
                    }
                    st.send_rpc(RpcCmd::SyncAll);
                }),
            ],
        ))
        .child(
            col().w_full().child(group_heading("Connection")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_DEVICE),
                    "Endpoint",
                    "TCP host:port (Unix socket is used automatically on Linux)",
                    muted(),
                    in_box(
                        input_box(&s.cfg_endpoint, "dev-ep", "Endpoint", "127.0.0.1:7878")
                            .on_edit(|st: &mut DesktopState| &mut st.cfg_endpoint),
                    ),
                ),
                settings_row(
                    None,
                    Some(&IC_KEY),
                    "Server password / token",
                    "Optional; when set, every client must send it",
                    muted(),
                    in_box(
                        input_box(&s.cfg_token, "dev-tok", "Token", "Optional (blank = open)")
                            .on_edit(|st: &mut DesktopState| &mut st.cfg_token),
                    ),
                ),
                settings_row(
                    None,
                    None,
                    "Output folder",
                    "Default destination for downloaded media and exports",
                    muted(),
                    row().w_full().flex_wrap().gap(6.0).center_y()
                        .child(el().grow(1.0).min_w(160.0).child(
                            input_box(&s.cfg_outdir, "dev-out", "Output folder", "~/Downloads/Vayu")
                                .on_edit(|st: &mut DesktopState| &mut st.cfg_outdir),
                        ))
                        .child(secondary_pill("dev-pick-out", "Browse", text_col()).on_press(|st: &mut DesktopState| {
                            let cur = st.cfg_outdir.text.clone();
                            crate::file_picker::open_picker(
                                st,
                                crate::ui_overlays::FilePickerMode::Folder,
                                "cfg_outdir",
                                Some(&cur),
                            );
                        })),
                ),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Security & Pairing")).child(settings_group(vec![
                {
                    let auth_mode = s.server_status.get("auth_mode").and_then(Value::as_str).unwrap_or(
                        if s.server_status.get("token_ready").and_then(Value::as_bool).unwrap_or(false) { "bearer" } else { "open" }
                    );
                    let is_protected = auth_mode == "bearer";
                    let armed_clear_auth = s.confirm_state.is_armed("clear-daemon-auth", s.now);
                    settings_row(
                        None,
                        Some(&IC_SHIELD),
                        "Server auth mode",
                        if is_protected {
                            "Password required on TCP & IPC (OpenCode model)"
                        } else {
                            "Unauthenticated — set a password before exposing TCP"
                        },
                        if is_protected { green() } else { red() },
                        row().flex_wrap().gap(6.0).center_y()
                            .child(status_badge(
                                if is_protected { "Protected" } else { "Open" },
                                if is_protected { green() } else { red() },
                                if is_protected { tone_ok() } else { tone_bad() },
                            ))
                            .child(secondary_pill("dev-auth-rotate", "Rotate", text_col()).on_press(|st: &mut DesktopState| {
                                st.send_rpc(RpcCmd::SetDaemonAuth { token: String::new(), rotate: true });
                            }))
                            .child(if is_protected {
                                confirm_pill("dev-auth-clear", "Clear", "Confirm open?", armed_clear_auth)
                                    .on_press(|st: &mut DesktopState, tx: &mut rune::Tx| {
                                        if st.confirm_state.press("clear-daemon-auth", st.now, tx) {
                                            st.send_rpc(RpcCmd::SetDaemonAuth { token: String::new(), rotate: false });
                                        }
                                    })
                            } else {
                                el()
                            }),
                    )
                },
                settings_row(
                    None,
                    Some(&IC_SHIELD),
                    "One-time pairing code",
                    if s.overlays.issued_pair_code.is_empty() {
                        "Generate a single-use 6-digit code to pair another device".into()
                    } else {
                        format!("Active code: {} · {}", s.overlays.issued_pair_code, s.overlays.issued_pair_link)
                    },
                    muted(),
                    row().gap(6.0).center_y()
                        .child(if s.overlays.issued_pair_link.is_empty() {
                            el()
                        } else {
                            secondary_pill("dev-pair-copy", "Copy URL", text_col()).on_press(|st: &mut DesktopState, tx: &mut rune::Tx| {
                                let url = st.overlays.issued_pair_link.clone();
                                tx.copy(url.clone());
                                #[cfg(target_os = "android")]
                                {
                                    let _ = crate::android_jni::dispatch_android_cmd("copy_text", &serde_json::json!({ "text": url }).to_string());
                                }
                                st.show_toast("Copied pairing URL");
                            })
                        })
                        .child(
                            secondary_pill("dev-pair-code", "Generate code", text_col()).on_press(|st: &mut DesktopState| {
                                st.send_rpc(RpcCmd::RequestPairCode);
                            }),
                        ),
                ),
                settings_row(
                    None,
                    Some(&IC_KEY),
                    "Setup & pairing wizard",
                    "Re-open first-run pairing and recommended platform model setup",
                    muted(),
                    secondary_pill("dev-rerun-wizard", "Open wizard", text_col()).on_press(|st: &mut DesktopState| {
                        st.overlays.onboarding_step = 0;
                        st.prefs.onboarded = false;
                        st.prefs.save();
                    }),
                ),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Storage")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_SETUP),
                    "Artifact cache",
                    format!("{} used across temporary artifact files", format_bytes(total_bytes)),
                    muted(),
                    confirm_pill("dev-clean-cache", "Clean cache", "Confirm clean?", armed_clean)
                        .on_press(|st: &mut DesktopState, tx: &mut rune::Tx| {
                            if st.confirm_state.press("clean-storage", st.now, tx) {
                                st.send_rpc(RpcCmd::CleanArtifactStorage);
                            }
                        }),
                ),
            ])),
        )
        .child(
            row().w_full().child(el().grow(1.0)).child(
                primary_pill("dev-save", "Save & connect").on_press(|st: &mut DesktopState| {
                    st.prefs.endpoint = st.cfg_endpoint.text.trim().to_string();
                    st.prefs.token = st.cfg_token.text.trim().to_string();
                    st.prefs.output_dir = st.cfg_outdir.text.trim().to_string();
                    st.output_dir_edit = rune::TextEdit::new(&st.prefs.output_dir);
                    st.prefs.save();
                    st.send_rpc(RpcCmd::SyncAll);
                    st.show_toast("Saved daemon settings");
                }),
            ),
        )
}

pub(super) fn render_safety(s: &DesktopState, ctx: UiContext) -> El {
    let gate_mode = s.app_config.pointer("/gate/mode").and_then(Value::as_str).unwrap_or("smart");
    let strict_exit = s.app_config.pointer("/gate/strict_exit").and_then(Value::as_bool).unwrap_or(false);
    let speed = s.app_config.pointer("/execution/action_speed").and_then(Value::as_str).unwrap_or("fast");
    let full_obs = s.app_config.pointer("/observe/full_screen").and_then(Value::as_bool).unwrap_or(false);
    let full = ctx.metrics.segmented_full_width;
    let mh = ctx.metrics.min_tap_height;

    let gate_opts = vec![
        crate::ui_overlays::SelectOption::new("smart", "Smart", "Confirm risky or destructive UI actions"),
        crate::ui_overlays::SelectOption::new("strict", "Strict", "Prompt before every state-changing action"),
        crate::ui_overlays::SelectOption::new("off", "Off", "Skip interactive confirmation gates"),
    ];
    let gate_disp = gate_opts.iter().find(|o| o.value == gate_mode).map(|o| o.label.clone()).unwrap_or_else(|| gate_mode.to_string());
    let gate_seg = crate::select::select_trigger("safe-gate", "Safety Gate Mode", gate_mode, gate_disp, gate_opts, full, mh);

    let speed_opts = vec![
        crate::ui_overlays::SelectOption::new("fast", "Fast", "Minimal delay between synthesized inputs"),
        crate::ui_overlays::SelectOption::new("normal", "Normal", "Balanced human-paced interaction"),
        crate::ui_overlays::SelectOption::new("safe", "Safe", "Extra settle time for slow apps"),
    ];
    let speed_disp = speed_opts.iter().find(|o| o.value == speed).map(|o| o.label.clone()).unwrap_or_else(|| speed.to_string());
    let speed_seg = crate::select::select_trigger("safe-speed", "Action Speed", speed, speed_disp, speed_opts, full, mh);

    col()
        .w_full()
        .gap(18.0)
        .child(page_header("Safety", None, Vec::new()))
        .child(
            col().w_full().child(group_heading("Action gating")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_SHIELD),
                    "Gate mode",
                    "Prompt before destructive or sensitive UI clicks",
                    muted(),
                    gate_seg,
                ),
                settings_switch_row(
                    "safe-strict-exit",
                    None,
                    "Strict exit on deny",
                    "Abort entire task when a user denies a gated action",
                    strict_exit,
                    true,
                )
                .on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SaveAppConfig(json!({ "gate": { "strict_exit": !strict_exit } })));
                }),
            ])),
        )
        .child(
            col().w_full().child(group_heading("Execution & perception")).child(settings_group(vec![
                settings_row(
                    None,
                    None,
                    "Action speed",
                    "Delay pacing between synthesized clicks and keystrokes",
                    muted(),
                    speed_seg,
                ),
                settings_switch_row(
                    "safe-full-obs",
                    Some(&IC_HUD),
                    "Full-screen observe default",
                    "Capture entire display instead of focused window for `vayu observe`",
                    full_obs,
                    false,
                )
                .on_press(move |st: &mut DesktopState| {
                    st.send_rpc(RpcCmd::SaveAppConfig(json!({ "observe": { "full_screen": !full_obs } })));
                }),
            ])),
        )
        .child({
            let rule_rows: Vec<El> = if s.permission_rules.is_empty() {
                vec![settings_row(
                    None,
                    Some(&IC_SHIELD),
                    "No saved rules",
                    "Tap Allow always on a permission card to save a reusable rule",
                    muted(),
                    el(),
                )]
            } else {
                s.permission_rules
                    .iter()
                    .enumerate()
                    .map(|(idx, (tool, target, allow))| {
                        settings_row(
                            None,
                            Some(&IC_SHIELD),
                            format!("[{tool}]"),
                            target.clone(),
                            muted(),
                            row().center_y().gap(6.0)
                                .child(status_badge(
                                    if *allow { "Allow" } else { "Deny" },
                                    if *allow { green() } else { red() },
                                    if *allow { tone_ok() } else { tone_bad() },
                                ))
                                .child(
                                    secondary_pill(format!("safe-rule-del-{idx}"), "Remove", red())
                                        .on_press(move |st: &mut DesktopState| {
                                            st.send_rpc(RpcCmd::DeletePermissionRule(idx));
                                        }),
                                ),
                        )
                    })
                    .collect()
            };
            col()
                .w_full()
                .child(
                    row().w_full().center_y().gap(8.0)
                        .child(el().grow(1.0).child(group_heading("Saved permission rules")))
                        .child(secondary_pill("safe-rules-refresh", "Refresh", text_col()).on_press(|st: &mut DesktopState| {
                            st.send_rpc(RpcCmd::ListPermissionRules);
                        })),
                )
                .child(settings_group(rule_rows))
        })
}

pub(super) fn render_readiness(s: &DesktopState) -> El {
    let checks = s.readiness.get("checks").and_then(Value::as_array).cloned().unwrap_or_default();
    let passed = s.readiness.get("passed").and_then(Value::as_u64).unwrap_or(0);
    let total = s.readiness.get("total").and_then(Value::as_u64).unwrap_or(checks.len() as u64);

    let mut rows = Vec::new();
    if checks.is_empty() {
        rows.push(settings_row(
            None,
            Some(&IC_CHECK_CIRCLE),
            if s.readiness_loading { "Probing system tools…" } else { "No readiness report loaded yet" },
            "Click Refresh to probe local binaries and API key state without blocking the daemon.",
            muted(),
            el(),
        ));
    } else {
        for c in &checks {
            let label = c.get("label").and_then(Value::as_str).unwrap_or("");
            let ok = c.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let detail = c.get("detail").and_then(Value::as_str).unwrap_or("");
            let hint = c.get("fix_hint").and_then(Value::as_str).unwrap_or("");
            let sub = if !ok && !hint.is_empty() {
                format!("{detail} · {hint}")
            } else {
                detail.to_string()
            };
            rows.push(settings_row(
                None,
                Some(if ok { &IC_CHECK_CIRCLE } else { &IC_ALERT }),
                label,
                sub,
                if ok { muted() } else { accent() },
                status_badge(
                    if ok { "Ready" } else { "Missing" },
                    if ok { green() } else { accent() },
                    if ok { tone_ok() } else { tone_warn() },
                ),
            ));
        }
    }

    col()
        .w_full()
        .gap(18.0)
        .child(page_header(
            "Readiness",
            None,
            vec![
                if total > 0 {
                    status_badge(
                        format!("{passed}/{total} ready"),
                        if passed == total { green() } else { accent() },
                        if passed == total { tone_ok() } else { tone_warn() },
                    )
                } else {
                    el()
                },
                secondary_pill("ready-refresh", if s.readiness_loading { "Checking…" } else { "Refresh" }, text_col())
                    .on_press(|st: &mut DesktopState| {
                        st.readiness_loading = true;
                        st.send_rpc(RpcCmd::CheckReadiness { refresh: true });
                    }),
            ],
        ))
        .child(settings_group(rows))
}

pub(super) fn render_about(s: &DesktopState) -> El {
    let ver = s.system_info.get("version").and_then(Value::as_str).unwrap_or(env!("CARGO_PKG_VERSION"));
    let os = s.system_info.get("os").and_then(Value::as_str).unwrap_or(std::env::consts::OS);
    let arch = s.system_info.get("arch").and_then(Value::as_str).unwrap_or(std::env::consts::ARCH);
    let sessions = s.system_info.get("sessions_count").and_then(Value::as_u64).unwrap_or(s.sessions.len() as u64);
    let auto_sup = s.system_info.pointer("/autostart/supported").and_then(Value::as_bool).unwrap_or(false);
    let auto_on = s.system_info.pointer("/autostart/enabled").and_then(Value::as_bool).unwrap_or(false);
    let auto_state = s.system_info.pointer("/autostart/state").and_then(Value::as_str).unwrap_or("unavailable");
    let feat = s.system_info.get("features").and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", "))
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| "default".into());

    col()
        .w_full()
        .gap(18.0)
        .child(page_header(
            "About",
            None,
            vec![
                secondary_pill("about-export", "Copy diagnostics", text_col())
                    .on_press(|st: &mut DesktopState| st.send_rpc(RpcCmd::ExportDiagnostics)),
            ],
        ))
        .child(
            col().w_full().child(group_heading("Application")).child(settings_group(vec![
                settings_row(
                    None,
                    Some(&IC_INFO),
                    "Vayu",
                    format!("Version {ver} · {os}/{arch} · features: {feat}"),
                    muted(),
                    status_badge(format!("v{ver}"), text_col(), surface_alt()),
                ),
                settings_switch_row(
                    "about-autostart",
                    Some(&IC_POWER),
                    "Run daemon on login",
                    if auto_sup {
                        format!("systemd user service ({auto_state})")
                    } else {
                        "Managed by OS startup settings on this platform".into()
                    },
                    auto_on,
                    false,
                )
                .on_press(move |st: &mut DesktopState| {
                    if auto_sup {
                        st.send_rpc(RpcCmd::SetAutostart(!auto_on));
                    } else {
                        st.show_toast("Autostart toggle is Linux systemd only");
                    }
                }),
                settings_row(
                    None,
                    Some(&IC_DEVICE),
                    "Daemon status",
                    format!("{} · {sessions} saved sessions", s.status_note),
                    muted(),
                    row().gap(6.0).center_y()
                        .child(status_dot(if s.online { green() } else { red() }, 8.0))
                        .child(lbl_b(if s.online { "Connected" } else { "Offline" }, 12.0, text_col())),
                ),
            ])),
        )
        .child(render_updates_section(s, os, arch))
}

fn copy_cmd_btn(key: &'static str, cmd: String) -> El {
    secondary_pill(key, "Copy", text_col()).on_press(move |st: &mut DesktopState| {
        #[cfg(target_os = "android")]
        {
            let pay = serde_json::json!({ "text": cmd }).to_string();
            let _ = crate::android_jni::dispatch_android_cmd("copy_text", &pay);
        }
        st.show_toast(format!("Copied: {cmd}"));
    })
}

fn render_updates_section(s: &DesktopState, os: &str, arch: &str) -> El {
    let (target, ext, bin, script_cmd) = match (os, arch) {
        ("android", _) => (
            "aarch64-linux-android",
            "tar.gz",
            "vayu",
            "curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash",
        ),
        ("windows", _) => (
            "x86_64-pc-windows-msvc",
            "zip",
            "vayu.exe",
            "irm https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install-windows.ps1 | iex",
        ),
        (_, "aarch64") => (
            "aarch64-unknown-linux-gnu",
            "tar.gz",
            "vayu",
            "curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash",
        ),
        _ => (
            "x86_64-unknown-linux-gnu",
            "tar.gz",
            "vayu",
            "curl -fsSL https://raw.githubusercontent.com/1bharath-yadav/vayu/main/ops/install.sh | bash",
        ),
    };
    let mise_upgrade = "mise upgrade github:1bharath-yadav/vayu".to_string();
    let mise_use = format!(
        "mise use -g \"github:1bharath-yadav/vayu[asset_pattern=vayu-*-{target}.{ext},bin={bin}]@latest\""
    );
    let busy = s.active_job.as_ref().is_some_and(|j| {
        j.artifact_id == "self_update" && j.status == "running"
    });
    let update_act = if busy {
        status_badge("Updating…", accent(), tone_warn())
    } else {
        row().gap(6.0).center_y()
            .child(copy_cmd_btn("about-copy-up", mise_upgrade.clone()))
            .child(
                primary_pill("about-update-now", "Update")
                    .on_press(|st: &mut DesktopState| st.send_rpc(RpcCmd::SelfUpdate)),
            )
    };
    col().w_full().child(group_heading("Updates")).child(settings_group(vec![
        settings_row(
            None,
            None,
            "Upgrade via mise",
            mise_upgrade,
            muted(),
            update_act,
        ),
        settings_row(
            None,
            None,
            "Add to mise.toml",
            mise_use.clone(),
            muted(),
            copy_cmd_btn("about-copy-mise-use", mise_use),
        ),
        settings_row(
            None,
            None,
            "Install script",
            script_cmd,
            muted(),
            copy_cmd_btn("about-copy-script", script_cmd.to_string()),
        ),
    ]))
}

