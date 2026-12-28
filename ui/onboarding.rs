//! Minimalist dark pairing screen (original Vayu Chakra dot-wave aura + strict server-verified
//! pairing: NO bypass into Step 2 without a valid `pair_exchange` code or verified Bearer token).
//!
//! Flow: Step 0 (`Pair with your computer` — `Desktop | CLI` + Enter/Scan Code + Add Server Manually)
//!    -> Step 1 (`Models & Tools Setup` — platform-recommended catalog from `ops/models.json`)
//!    -> Main Chat.

use rune::{Color, El, ScrollSpec, col, el, icon, row, text_input};

use crate::components::{settings_group, settings_row, status_badge, tone_ok, tone_warn};
use crate::hud::render_chakra_orb;
use crate::icons::{
    IC_AGENTS, IC_BACK, IC_CHEVRON, IC_CLOSE, IC_COPY, IC_DEVICE, IC_KEY, IC_QR, IC_SETUP, IC_SHIELD,
};
use crate::platform_ui::UiContext;
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::theme::{
    accent, bg, divider, green, ink, lbl, lbl_b, muted, primary_pill, red,
    surface, surface_alt, text_col, white,
};

fn lerp_c(a: Color, b: Color, t: f32) -> Color {
    let k = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * k,
        g: a.g + (b.g - a.g) * k,
        b: a.b + (b.b - a.b) * k,
        a: a.a + (b.a - a.a) * k,
    }
}

/// Animated concentric radial dot-wave aura floating directly on pure black behind the borderless
/// Vayu ChakraCore mark. Tapping anywhere on the aura fires an expanding radial burst ripple.
fn render_chakra_aura(s: &DesktopState) -> El {
    let mut stage = el()
        .key("ob-aura")
        .role("button")
        .w(300.0)
        .h(276.0)
        .center()
        .on_press(|st: &mut DesktopState| st.overlays.aura_pulse_at = st.now);
    let cx = 150.0_f32;
    let cy = 138.0_f32;
    let pulse_age = (s.now - s.overlays.aura_pulse_at) as f32;
    let pulsing = (0.0..0.9).contains(&pulse_age);
    let ripple_r = 36.0 + pulse_age * 165.0;
    let fade = if pulsing { 1.0 - pulse_age / 0.9 } else { 0.0 };
    let warm_peak = Color { r: 0.98, g: 0.88, b: 0.68, a: 1.0 };
    let rings: &[(f32, usize, f32, Color)] = &[
        (54.0, 14, 3.6, accent()),
        (80.0, 22, 3.2, Color { r: 0.85, g: 0.42, b: 0.06, a: 1.0 }),
        (106.0, 30, 2.9, Color { r: 0.42, g: 0.14, b: 0.78, a: 1.0 }),
        (132.0, 38, 2.5, Color { r: 0.90, g: 0.88, b: 0.96, a: 1.0 }),
    ];
    for (r_idx, &(radius, count, base_sz, base_col)) in rings.iter().enumerate() {
        for i in 0..count {
            let spin = (s.now * 0.24 * if r_idx % 2 == 0 { 1.0 } else { -0.75 }) as f32;
            let angle = (i as f32 / count as f32) * std::f32::consts::TAU + spin;
            let wave = ((s.now * 3.1 - r_idx as f64 * 0.68 + i as f64 * 0.28).sin() * 0.5 + 0.5) as f32;
            let burst = if pulsing {
                (1.0 - (radius - ripple_r).abs() / 34.0).max(0.0) * fade
            } else {
                0.0
            };
            let dot_sz = base_sz + wave * 0.9 + burst * 2.8;
            let alpha = ((0.14 + wave * 0.56) * (1.0 - r_idx as f32 * 0.13) + burst * 0.82).min(1.0);
            let col = lerp_c(base_col, warm_peak, (wave * 0.24 + burst * 0.76).min(1.0)).alpha(alpha);
            let x = cx + angle.cos() * radius - dot_sz * 0.5;
            let y = cy + angle.sin() * radius - dot_sz * 0.5;
            stage = stage.child(
                el().pin(Some(x), Some(y), None, None)
                    .w(dot_sz)
                    .h(dot_sz)
                    .radius(dot_sz * 0.5)
                    .fill(col),
            );
        }
    }
    let bounce = if pulsing {
        (pulse_age * std::f32::consts::PI * 3.0).sin() * (-pulse_age * 5.0).exp() * 14.0
    } else {
        0.0
    };
    let orb_mode = if s.voice_state.eq_ignore_ascii_case("ERROR") {
        "ERROR"
    } else if pulsing {
        "PROCESSING"
    } else {
        "SPEAKING"
    };
    stage.child(render_chakra_orb(orb_mode, s.now, (70.0 + bounce).max(56.0)))
}

fn step_row(num: &str, body: El) -> El {
    row()
        .w_full()
        .gap(14.0)
        .child(
            el().w(20.0)
                .pt(2.0)
                .center()
                .child(lbl(num, 12.5, muted())),
        )
        .child(col().grow(1.0).min_w(0.0).gap(8.0).child(body))
}

fn copy_cmd_pill(cmd: &'static str) -> El {
    row()
        .key("ob-copy-cmd")
        .role("button")
        .w_full()
        .h(46.0)
        .px(14.0)
        .gap(10.0)
        .radius(10.0)
        .fill(surface())
        .border(1.0, divider())
        .center_y()
        .child(lbl("$", 13.0, muted()))
        .child(lbl_b(cmd, 13.0, text_col()).grow(1.0))
        .child(icon(&IC_COPY, 15.0).color(muted()))
        .on_press(move |st: &mut DesktopState| {
            #[cfg(target_os = "android")]
            {
                let pay = serde_json::json!({ "text": cmd }).to_string();
                let _ = crate::android_jni::dispatch_android_cmd("copy_text", &pay);
            }
            st.show_toast(format!("Copied: {cmd}"));
        })
}

fn render_pair_sheet(s: &DesktopState) -> El {
    let mode = s.overlays.pair_sheet;
    if mode == 0 {
        return el();
    }
    let is_code = mode == 1;
    let title = if is_code { "Enter pairing code" } else { "Add server manually" };
    let busy = s.overlays.pair_busy;

    let mut fields = col().w_full().gap(12.0).child(
        col().w_full().gap(5.0)
            .child(lbl_b("Server endpoint", 12.0, muted()))
            .child(
                row().w_full().h(46.0).px(12.0).radius(10.0).fill(surface_alt()).border(1.0, divider()).center_y().child(
                    text_input(&s.cfg_endpoint, rune::tok::type_::BODY)
                        .key("ps-ep")
                        .single_line()
                        .label("Server endpoint")
                        .placeholder("127.0.0.1:7878 or host.ts.net:7878", muted())
                        .color(text_col())
                        .grow(1.0)
                        .on_edit(|st: &mut DesktopState| &mut st.cfg_endpoint),
                ),
            ),
    );

    if is_code {
        fields = fields.child(
            col().w_full().gap(5.0)
                .child(lbl_b("6-digit single-use code", 12.0, muted()))
                .child(
                    row().w_full().h(50.0).px(14.0).radius(10.0).fill(surface_alt()).border(1.0, divider()).center_y().child(
                        text_input(&s.overlays.pair_code_in, rune::tok::type_::BODY)
                            .key("ps-code")
                            .single_line()
                            .label("6-digit pairing code")
                            .placeholder("000000", muted())
                            .color(white())
                            .grow(1.0)
                            .on_edit(|st: &mut DesktopState| &mut st.overlays.pair_code_in),
                    ),
                ),
        );
    } else {
        fields = fields.child(
            col().w_full().gap(5.0)
                .child(lbl_b("Paired Bearer token", 12.0, muted()))
                .child(
                    row().w_full().h(46.0).px(12.0).radius(10.0).fill(surface_alt()).border(1.0, divider()).center_y().child(
                        text_input(&s.cfg_token, rune::tok::type_::BODY)
                            .key("ps-tok")
                            .single_line()
                            .label("Bearer token")
                            .placeholder("Required for TCP daemon", muted())
                            .color(text_col())
                            .grow(1.0)
                            .on_edit(|st: &mut DesktopState| &mut st.cfg_token),
                    ),
                ),
        );
    }

    if !s.overlays.pair_error.is_empty() {
        fields = fields.child(
            row().w_full().px(11.0).py(8.0).radius(8.0).fill(red().alpha(0.14)).border(1.0, red().alpha(0.45)).gap(8.0).center_y()
                .child(icon(&IC_SHIELD, 14.0).color(red()))
                .child(lbl(s.overlays.pair_error.clone(), 12.0, red()).grow(1.0).wrap()),
        );
    }

    let cta_label = if busy {
        "Verifying…"
    } else if is_code {
        "Pair & Verify"
    } else {
        "Connect & Verify"
    };

    let card = col()
        .w_full()
        .max_w(420.0)
        .padding(20.0)
        .gap(16.0)
        .radius(18.0)
        .fill(surface())
        .border(1.0, divider())
        .child(
            row().w_full().center_y().gap(8.0)
                .child(icon(&IC_KEY, 16.0).color(accent()))
                .child(lbl_b(title, 16.5, white()).grow(1.0))
                .child(
                    el().key("ps-close").role("button").w(32.0).h(32.0).radius(16.0).fill(surface_alt()).center()
                        .child(icon(&IC_CLOSE, 14.0).color(muted()))
                        .on_press(|st: &mut DesktopState| {
                            st.overlays.pair_sheet = 0;
                            st.overlays.pair_error.clear();
                            st.overlays.pair_busy = false;
                        }),
                ),
        )
        .child(fields)
        .child(
            el().key("ps-submit")
                .role("button")
                .w_full()
                .h(48.0)
                .radius(12.0)
                .fill(white())
                .center()
                .child(lbl_b(cta_label, 14.0, ink()))
                .on_press(move |st: &mut DesktopState| {
                    if st.overlays.pair_busy {
                        return;
                    }
                    let ep = st.cfg_endpoint.text.trim().to_string();
                    if ep.is_empty() {
                        st.overlays.pair_error = "Enter a daemon endpoint (e.g. 127.0.0.1:7878)".into();
                        return;
                    }
                    st.prefs.endpoint = ep;
                    st.overlays.pair_error.clear();
                    if is_code {
                        let code = st.overlays.pair_code_in.text.trim().to_string();
                        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
                            st.overlays.pair_error = "Enter the 6-digit numeric code printed by `vayu pair`".into();
                            return;
                        }
                        st.overlays.pair_busy = true;
                        st.send_rpc(RpcCmd::PairExchange { code });
                    } else {
                        let tok = st.cfg_token.text.trim().to_string();
                        if tok.is_empty() {
                            st.overlays.pair_error = "Bearer token is required for authenticated TCP pairing".into();
                            return;
                        }
                        st.prefs.token = tok;
                        st.overlays.pair_busy = true;
                        st.send_rpc(RpcCmd::VerifyManualServer);
                    }
                }),
        )
        .child(
            row().w_full().center().child(
                lbl("Bearer auth enforced · Tailscale Funnel rejected · 5-attempt rate limit", 10.6, muted()).wrap(),
            ),
        );

    col()
        .key("ps-backdrop")
        .w_full()
        .h_full()
        .fill(Color::BLACK.alpha(0.62))
        .child(el().grow(1.0).w_full().on_press(|st: &mut DesktopState| {
            st.overlays.pair_sheet = 0;
            st.overlays.pair_error.clear();
            st.overlays.pair_busy = false;
        }))
        .child(el().w_full().px(14.0).pb(16.0).center().child(card))
}

pub fn render_onboarding(s: &DesktopState, ctx: UiContext) -> El {
    let pad = ctx.metrics.outer_pad;
    let step = s.overlays.onboarding_step;

    if step == 1 {
        return render_curated_setup(s, pad);
    }

    let is_cli = s.overlays.pair_mode == 0;
    let mode_toggle = row()
        .padding(3.0)
        .radius(10.0)
        .fill(surface())
        .border(1.0, divider())
        .gap(2.0)
        .child(
            el().key("ob-m-desk").role("button").px(18.0).py(7.0).radius(7.0)
                .fill(if !is_cli { surface_alt() } else { surface() })
                .child(lbl_b("Desktop", 12.6, if !is_cli { white() } else { muted() }))
                .on_press(|st: &mut DesktopState| st.overlays.pair_mode = 1),
        )
        .child(
            el().key("ob-m-cli").role("button").px(20.0).py(7.0).radius(7.0)
                .fill(if is_cli { surface_alt() } else { surface() })
                .child(lbl_b("CLI", 12.6, if is_cli { white() } else { muted() }))
                .on_press(|st: &mut DesktopState| st.overlays.pair_mode = 0),
        );

    let steps = if is_cli {
        col().w_full().max_w(360.0).gap(16.0)
            .child(step_row("1", col().w_full().gap(8.0)
                .child(lbl("Run in your terminal", 13.5, muted()))
                .child(copy_cmd_pill("vayu pair --remote"))))
            .child(step_row("2", lbl("Scan the QR code it prints, or enter the 6-digit code", 13.5, muted()).wrap()))
    } else {
        col().w_full().max_w(360.0).gap(16.0)
            .child(step_row("1", lbl("Open Vayu Desktop → Settings → Device", 13.5, muted()).wrap()))
            .child(step_row("2", lbl("Scan the pairing QR or enter the 6-digit PIN below", 13.5, muted()).wrap()))
    };

    let base = col()
        .key("onboarding-hero")
        .w_full()
        .h_full()
        .fill(bg())
        .px(pad.max(20.0))
        .pb(26.0)
        .child(
            col().w_full().grow(1.0).center().gap(22.0)
                .child(render_chakra_aura(s))
                .child(lbl_b("Pair with your computer", 25.0, white()))
                .child(mode_toggle)
                .child(steps),
        )
        .child(
            col().w_full().max_w(420.0).self_center().gap(14.0).center()
                .child(
                    el().key("ob-scan-btn")
                        .role("button")
                        .w_full()
                        .h(52.0)
                        .radius(13.0)
                        .fill(white())
                        .center()
                        .child(
                            row().center_y().gap(9.0)
                                .child(icon(&IC_QR, 18.0).color(ink()))
                                .child(lbl_b("Scan Code", 14.8, ink())),
                        )
                        .on_press(|st: &mut DesktopState| {
                            st.overlays.pair_error.clear();
                            #[cfg(target_os = "android")]
                            {
                                if crate::android_jni::dispatch_android_cmd("scan_qr", "{}") {
                                    return;
                                }
                            }
                            st.overlays.pair_sheet = 1;
                        }),
                )
                .child(
                    row().center_y().gap(10.0)
                        .child(
                            el().key("ob-code-btn")
                                .role("button")
                                .px(8.0)
                                .py(6.0)
                                .center()
                                .child(lbl("Enter 6-digit code", 13.0, muted()))
                                .on_press(|st: &mut DesktopState| {
                                    st.overlays.pair_error.clear();
                                    st.overlays.pair_sheet = 1;
                                }),
                        )
                        .child(lbl("·", 13.0, muted()))
                        .child(
                            el().key("ob-manual-btn")
                                .role("button")
                                .px(8.0)
                                .py(6.0)
                                .center()
                                .child(lbl("Add Server Manually", 13.0, muted()))
                                .on_press(|st: &mut DesktopState| {
                                    st.overlays.pair_error.clear();
                                    st.overlays.pair_sheet = 2;
                                }),
                        ),
                ),
        );

    if s.overlays.pair_sheet != 0 {
        el().w_full().h_full().child(base).child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).child(render_pair_sheet(s)),
        )
    } else {
        base
    }
}

fn info_tile(label: &str, value: String) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .padding(12.0)
        .radius(12.0)
        .fill(surface_alt())
        .gap(4.0)
        .child(lbl(label, 11.0, muted()))
        .child(lbl_b(value, 13.5, white()).wrap())
}

fn stat_tile(label: &str, installed: usize, total: usize) -> El {
    col()
        .grow(1.0)
        .min_w(0.0)
        .padding(12.0)
        .radius(12.0)
        .fill(surface_alt())
        .gap(2.0)
        .child(lbl(label, 11.5, muted()))
        .child(
            row().gap(4.0).center_y()
                .child(lbl_b(installed.to_string(), 22.0, white()))
                .child(lbl(format!("/ {total}"), 14.0, muted())),
        )
}

fn setup_nav_row(key: &'static str, ic: &'static rune::Icon, title: &'static str, meta: String, page: u8) -> El {
    row()
        .key(key)
        .role("button")
        .w_full()
        .min_h(58.0)
        .px(16.0)
        .py(12.0)
        .gap(14.0)
        .center_y()
        .child(el().w(24.0).center().child(icon(ic, 19.0).color(white())))
        .child(
            col().grow(1.0).min_w(0.0).gap(2.0)
                .child(lbl_b(title, 15.0, white()))
                .child(lbl(meta, 12.2, muted())),
        )
        .child(icon(&IC_CHEVRON, 16.0).color(muted()))
        .on_press(move |st: &mut DesktopState| {
            st.overlays.setup_page = page;
        })
}

fn render_setup_item_action(id: &str, installed: bool, has_cmd: bool, busy: bool) -> El {
    if installed {
        status_badge("Installed", green(), tone_ok())
    } else if busy {
        status_badge("Installing…", accent(), tone_warn())
    } else if has_cmd {
        let item_id = id.to_string();
        primary_pill(format!("ob-inst-{id}"), "Install").on_press(move |st: &mut DesktopState| {
            st.send_rpc(RpcCmd::InstallCatalogItem(item_id.clone()));
            st.show_toast(format!("Installing {item_id}…"));
        })
    } else {
        status_badge("Manual", muted(), surface_alt())
    }
}

pub(crate) fn render_curated_setup_body(s: &DesktopState, in_settings: bool) -> El {
    let page = s.overlays.setup_page;
    if page == 4 {
        return crate::settings_setup::render_perception_setup(s);
    }
    if page != 0 {
        let title = match page {
            1 => "Inferences",
            2 => "Models",
            _ => "Agents",
        };
        let rows: Vec<El> = match page {
            1 | 3 => {
                let target_group = if page == 1 { "Inferences" } else { "Agents" };
                s.catalog
                    .runtimes
                    .iter()
                    .filter(|r| r.group.eq_ignore_ascii_case(target_group))
                    .map(|r| {
                        let busy = s.active_job.as_ref().is_some_and(|j| {
                            j.artifact_id == "catalog" && j.action_id == r.id && j.status == "running"
                        });
                        let action = if r.installed && r.auth_supported {
                            crate::settings_setup::render_agent_auth_action(s, &r.id, r.logged_in, true, "ob-login")
                        } else {
                            render_setup_item_action(&r.id, r.installed, r.install_cmd.is_some(), busy)
                        };
                        let act = if r.recommended {
                            row().center_y().gap(6.0)
                                .child(status_badge("Rec", accent(), tone_warn()))
                                .child(action)
                        } else {
                            action
                        };
                        settings_row(None, None, r.title.clone(), format!("{} · {}", r.badge, r.size), muted(), act)
                    })
                    .collect()
            }
            _ => s
                .catalog
                .models
                .iter()
                .map(|m| {
                    let busy = s.active_job.as_ref().is_some_and(|j| {
                        j.artifact_id == "catalog" && j.action_id == m.id && j.status == "running"
                    });
                    let act = if m.recommended {
                        row().center_y().gap(6.0)
                            .child(status_badge("Rec", accent(), tone_warn()))
                            .child(render_setup_item_action(&m.id, m.installed, m.install_cmd.is_some(), busy))
                    } else {
                        render_setup_item_action(&m.id, m.installed, m.install_cmd.is_some(), busy)
                    };
                    settings_row(None, None, m.label.clone(), format!("{} · {} · {}", m.runtime, m.kind, m.size), muted(), act)
                })
                .collect(),
        };

        let list = if rows.is_empty() {
            settings_group(vec![settings_row(
                None,
                Some(&IC_SETUP),
                "Nothing loaded yet",
                "Check daemon connection and try again.",
                muted(),
                el(),
            )])
        } else {
            settings_group(rows)
        };

        return col()
            .w_full()
            .gap(14.0)
            .child(
                row().w_full().gap(10.0).center_y()
                    .child(
                        el().key("ob-sub-back").role("button").w(34.0).h(34.0).radius(17.0)
                            .fill(surface_alt()).center()
                            .child(icon(&IC_BACK, 16.0).color(white()))
                            .on_press(|st: &mut DesktopState| st.overlays.setup_page = 0),
                    )
                    .child(lbl_b(title, 20.0, white()).grow(1.0)),
            )
            .child(list);
    }

    let os_raw = s.system_info.get("os").and_then(serde_json::Value::as_str)
        .filter(|x| !x.is_empty())
        .or_else(|| (!s.catalog.platform.is_empty()).then_some(s.catalog.platform.as_str()))
        .unwrap_or(std::env::consts::OS);
    let arch = s.system_info.get("arch").and_then(serde_json::Value::as_str)
        .filter(|x| !x.is_empty())
        .unwrap_or("—");
    let cpu = s.system_info.get("cpu").and_then(serde_json::Value::as_str)
        .filter(|x| !x.is_empty())
        .unwrap_or("Detecting…");
    let cores = s.system_info.get("cpu_cores").and_then(serde_json::Value::as_u64).unwrap_or(0);
    let cpu_display = if cores > 0 { format!("{cpu} ({cores}c)") } else { cpu.to_string() };
    let gpu = s.system_info.get("gpu").and_then(serde_json::Value::as_str)
        .filter(|x| !x.is_empty())
        .unwrap_or("Integrated / Auto");

    let inf_total = s.catalog.runtimes.iter().filter(|r| r.group.eq_ignore_ascii_case("Inferences")).count();
    let inf_inst = s.catalog.runtimes.iter().filter(|r| r.group.eq_ignore_ascii_case("Inferences") && r.installed).count();
    let ag_total = s.catalog.runtimes.iter().filter(|r| r.group.eq_ignore_ascii_case("Agents")).count();
    let ag_inst = s.catalog.runtimes.iter().filter(|r| r.group.eq_ignore_ascii_case("Agents") && r.installed).count();
    let mod_total = s.catalog.models.len();
    let mod_inst = s.catalog.models.iter().filter(|m| m.installed).count();

    let sys_card = col()
        .w_full()
        .padding(16.0)
        .radius(16.0)
        .fill(surface())
        .border(1.0, divider())
        .gap(12.0)
        .child(
            row().w_full().center_y().gap(10.0)
                .child(el().w(34.0).h(34.0).radius(10.0).fill(surface_alt()).center().child(icon(&IC_DEVICE, 18.0).color(white())))
                .child(
                    col().grow(1.0).min_w(0.0).gap(1.0)
                        .child(lbl_b(format!("{} · {arch}", os_raw.to_ascii_uppercase()), 15.0, white()))
                        .child(lbl("Host", 11.5, muted())),
                ),
        )
        .child(
            row().w_full().gap(10.0)
                .child(info_tile("CPU", cpu_display))
                .child(info_tile("GPU", gpu.to_string())),
        )
        .child(
            row().w_full().gap(10.0)
                .child(stat_tile("Inferences", inf_inst, inf_total))
                .child(stat_tile("Models", mod_inst, mod_total)),
        );

    let mut nav_rows = vec![
        setup_nav_row("ob-nav-inf", &IC_SETUP, "Inferences", format!("{inf_inst} of {inf_total} installed"), 1),
        setup_nav_row("ob-nav-mod", &IC_DEVICE, "Models", format!("{mod_inst} of {mod_total} installed"), 2),
        setup_nav_row("ob-nav-ag", &IC_AGENTS, "Agents", format!("{ag_inst} of {ag_total} installed"), 3),
    ];
    if crate::settings_setup::backend_is_android(s) {
        nav_rows.push(setup_nav_row(
            "ob-nav-perc",
            &IC_SHIELD,
            "Perception",
            crate::settings_setup::perception_summary(s),
            4,
        ));
        nav_rows.push(crate::settings_setup::termux_api_row("ob-termux-api"));
    }
    let nav_list = settings_group(nav_rows);

    let title_row = if in_settings {
        crate::components::page_header(
            "Setup",
            None,
            vec![crate::theme::secondary_pill("setup-sync", "Refresh", text_col()).on_press(|st: &mut DesktopState| {
                st.send_rpc(RpcCmd::GetSystemInfo);
                st.send_rpc(RpcCmd::GetCatalog);
                st.show_toast("Refreshing setup");
            })],
        )
    } else {
        row().w_full().center().pb(4.0).child(lbl_b("Setup", 24.0, white()))
    };

    col().w_full().gap(18.0).child(title_row).child(sys_card).child(nav_list)
}

fn render_curated_setup(s: &DesktopState, pad: f32) -> El {
    let p_side = pad.max(18.0);
    let inner = render_curated_setup_body(s, false);
    if s.overlays.setup_page != 0 {
        return col()
            .key("onboarding-setup-sub")
            .w_full()
            .h_full()
            .fill(bg())
            .child(
                col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
                    .child(el().w_full().max_w(680.0).self_center().px(p_side).pt(14.0).pb(24.0).child(inner)),
            );
    }
    col()
        .key("onboarding-setup")
        .w_full()
        .h_full()
        .fill(bg())
        .child(
            col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
                .child(el().w_full().max_w(680.0).self_center().px(p_side).pt(20.0).pb(20.0).child(inner)),
        )
        .child(
            el().w_full().px(p_side).pt(10.0).pb(22.0).child(
                el().key("ob-next-btn")
                    .role("button")
                    .w_full()
                    .max_w(680.0)
                    .self_center()
                    .h(52.0)
                    .radius(13.0)
                    .fill(white())
                    .center()
                    .child(lbl_b("Next", 15.0, ink()))
                    .on_press(|st: &mut DesktopState| {
                        st.prefs.onboarded = true;
                        st.prefs.save();
                        st.send_rpc(RpcCmd::SyncAll);
                    }),
            ),
        )
}
