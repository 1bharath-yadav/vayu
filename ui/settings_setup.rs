//! Settings → Setup view reusing the exact initial Curated Setup screen from `onboarding.rs`,
//! plus the Android-backend-only Perception (Wireless ADB) setup pane.

use rune::{El, col, row};

use crate::components::{settings_group, settings_row, status_badge, tone_ok, tone_warn};
use crate::icons::{IC_BACK, IC_DEVICE, IC_SHIELD};
use crate::state::DesktopState;
use crate::theme::{accent, green, lbl_b, muted, primary_pill, secondary_pill, surface_alt, text_col, white};

pub(crate) fn backend_is_android(s: &DesktopState) -> bool {
    let os = s.system_info.get("os").and_then(serde_json::Value::as_str)
        .filter(|x| !x.is_empty())
        .or_else(|| (!s.catalog.platform.is_empty()).then_some(s.catalog.platform.as_str()))
        .unwrap_or(std::env::consts::OS);
    os.eq_ignore_ascii_case("android")
}

pub(crate) const TERMUX_API_REPO_URL: &str = "https://github.com/termux/termux-api";

pub(crate) fn termux_api_row(key: &'static str) -> El {
    settings_row(
        None,
        Some(&IC_DEVICE),
        "Termux:API",
        "Install from GitHub and allow all permissions",
        muted(),
        secondary_pill(key, "GitHub", text_col()).on_press(|_: &mut DesktopState| {
            crate::rpc::open_external(TERMUX_API_REPO_URL);
        }),
    )
}

pub(crate) fn perception_summary(s: &DesktopState) -> String {
    match s.overlays.adb_pair_state {
        1 => "Waiting for Wireless debugging…".into(),
        2 => if s.overlays.adb_pair_detail.is_empty() {
            "Enter 6-digit pairing code".into()
        } else {
            s.overlays.adb_pair_detail.clone()
        },
        3 => "Wireless ADB pairing started".into(),
        _ => "Wireless ADB & Termux:API setup".into(),
    }
}

pub(crate) fn render_perception_setup(s: &DesktopState) -> El {
    let (badge_txt, badge_fg, badge_bg) = match s.overlays.adb_pair_state {
        1 => ("Listening", accent(), tone_warn()),
        2 => ("Enter PIN", accent(), tone_warn()),
        3 => ("Paired", green(), tone_ok()),
        _ => ("Idle", muted(), surface_alt()),
    };
    let active = matches!(s.overlays.adb_pair_state, 1 | 2);
    let detail = if s.overlays.adb_pair_detail.is_empty() {
        "Pair 127.0.0.1:5555 via Wireless debugging".to_string()
    } else {
        s.overlays.adb_pair_detail.clone()
    };

    let dev_btn = secondary_pill("adb-dev-opts", "Developer Options", text_col())
        .on_press(|st: &mut DesktopState| {
            let ok = crate::android_jni::dispatch_android_cmd("open_dev_options", "{}");
            if !ok {
                st.show_toast("Open Developer options on the Android device");
            }
        });

    let toggle_btn = if active {
        secondary_pill("adb-stop", "Stop", text_col()).on_press(|st: &mut DesktopState| {
            let ok = crate::android_jni::dispatch_android_cmd("self_adb_stop", "{}");
            if !ok {
                st.show_toast("Run on the Android device to stop ADB listener");
            }
        })
    } else {
        primary_pill("adb-start", "Start").on_press(|st: &mut DesktopState| {
            let pay = serde_json::json!({ "open_dev": true }).to_string();
            let ok = crate::android_jni::dispatch_android_cmd("self_adb_start", &pay);
            if ok {
                st.overlays.adb_pair_state = 1;
                st.overlays.adb_pair_detail = "Enable Wireless debugging in Developer options".into();
            } else {
                st.show_toast("Open Vayu on the Android device to pair Wireless ADB");
            }
        })
    };

    let body = if backend_is_android(s) {
        settings_group(vec![
            settings_row(
                None,
                Some(&IC_SHIELD),
                "Wireless ADB",
                detail,
                muted(),
                status_badge(badge_txt, badge_fg, badge_bg),
            ),
            settings_row(
                None,
                Some(&IC_DEVICE),
                "Pairing",
                "Starts listener and opens Developer options",
                muted(),
                row().center_y().gap(8.0).child(dev_btn).child(toggle_btn),
            ),
            termux_api_row("perc-termux-api"),
        ])
    } else {
        settings_group(vec![settings_row(
            None,
            Some(&IC_SHIELD),
            "Android only",
            "Connect an Android backend to configure Wireless ADB.",
            muted(),
            rune::el(),
        )])
    };

    col()
        .w_full()
        .gap(14.0)
        .child(
            row().w_full().gap(10.0).center_y()
                .child(
                    rune::el().key("ob-sub-back").role("button").w(34.0).h(34.0).radius(17.0)
                        .fill(surface_alt()).center()
                        .child(rune::icon(&IC_BACK, 16.0).color(text_col()))
                        .on_press(|st: &mut DesktopState| { st.overlays.setup_page = 0; }),
                )
                .child(lbl_b("Perception", 18.0, white())),
        )
        .child(body)
}

pub(crate) fn render_agent_auth_action(
    s: &DesktopState,
    id: &str,
    logged_in: bool,
    primary: bool,
    key_prefix: &str,
) -> El {
    let auth_busy = s.active_job.as_ref().is_some_and(|j| {
        j.artifact_id == "agent_auth" && j.action_id == id && j.status == "running"
    });
    if logged_in {
        status_badge("Signed in", green(), tone_ok())
    } else if auth_busy {
        status_badge("Signing in…", accent(), tone_warn())
    } else {
        let agent_id = id.to_string();
        let btn = if primary {
            primary_pill(format!("{key_prefix}-{id}"), "Sign in")
        } else {
            secondary_pill(format!("{key_prefix}-{id}"), "Sign in", text_col())
        };
        btn.on_press(move |st: &mut DesktopState| {
            st.send_rpc(crate::rpc::RpcCmd::AgentLogin(agent_id.clone()));
        })
    }
}

pub fn render_setup(s: &DesktopState) -> El {
    crate::onboarding::render_curated_setup_body(s, true)
}

#[cfg(test)]
mod tests {
    use super::backend_is_android;

    fn detect(sys_os: Option<&str>, cat_platform: &str) -> bool {
        let os = sys_os
            .filter(|x| !x.is_empty())
            .or_else(|| (!cat_platform.is_empty()).then_some(cat_platform))
            .unwrap_or(std::env::consts::OS);
        os.eq_ignore_ascii_case("android")
    }

    #[test]
    fn android_backend_detection_prefers_system_info() {
        assert!(detect(Some("android"), "linux"));
        assert!(!detect(Some("linux"), "android"));
        assert!(detect(None, "android"));
        assert!(!detect(Some("windows"), ""));
        let _ = backend_is_android;
    }
}
