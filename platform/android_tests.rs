    use super::*;

    #[test]
    fn parses_android_raw_screencap_12_and_16_byte_headers() {
        let px = [10u8, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255];
        let mut h12 = Vec::new();
        h12.extend_from_slice(&2u32.to_le_bytes());
        h12.extend_from_slice(&2u32.to_le_bytes());
        h12.extend_from_slice(&1u32.to_le_bytes());
        h12.extend_from_slice(&px);
        let (w, h, out12) = AndroidBackend::parse_raw_screencap(&h12).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(out12, px);

        let mut h16 = Vec::new();
        h16.extend_from_slice(&2u32.to_le_bytes());
        h16.extend_from_slice(&2u32.to_le_bytes());
        h16.extend_from_slice(&1u32.to_le_bytes());
        h16.extend_from_slice(&0u32.to_le_bytes()); // colorspace
        h16.extend_from_slice(&px);
        let (_, _, out16) = AndroidBackend::parse_raw_screencap(&h16).unwrap();
        assert_eq!(out16, px);

        // Wrong format rejected.
        let mut bad_fmt = h16.clone();
        bad_fmt[8] = 2;
        assert!(AndroidBackend::parse_raw_screencap(&bad_fmt).is_err());
        // Truncated payload rejected.
        assert!(AndroidBackend::parse_raw_screencap(&h16[..h16.len() - 1]).is_err());
        assert!(AndroidBackend::parse_raw_screencap(&h12[..h12.len() - 4]).is_err());
        // Unexpected header length (e.g. 20 bytes) rejected.
        let mut h20 = vec![0u8; 4];
        h20.extend_from_slice(&h16);
        assert!(AndroidBackend::parse_raw_screencap(&h20).is_err());
    }

    #[test]
    fn bubble_allowlist_accepts_only_expected_methods() {
        for m in [
            "state",
            "swarm",
            "listen",
            "stop",
            "hide",
            "show",
            "ping",
            "reset_session",
            "get_history",
            "list_sessions",
            "switch_session",
            "delete_session",
            "list_projects",
            "get_project",
            "create_project",
            "update_project",
            "delete_project",
            "list_skills",
            "toggle_skill",
            "install_skill",
            "delete_skill",
            "get_agent_config",
            "set_agent_config",
            "get_swarm_config",
            "set_swarm_config",
            "list_artifacts",
            "get_artifact",
            "install_artifact",
            "delete_artifact",
            "preview_artifact_job",
            "run_artifact_job",
            "install_artifact_dep",
            "save_artifact_preset",
            "delete_artifact_preset",
            "artifact_storage",
            "clean_artifact_storage",
            "list_jobs",
            "get_job",
            "cancel_job",
            "live_status",
            "live_start",
            "live_stop",
            "get_live_config",
            "set_live_config",
            "set_api_key",
        ] {
            assert!(is_bubble_method_allowed(m), "expected `{m}` allowed");
        }
        for m in ["", "exec", "click", "type_text", "State", " listen", "shutdown"] {
            assert!(!is_bubble_method_allowed(m), "expected `{m}` denied");
        }
    }

    #[test]
    fn parses_android_wm_size() {
        let sample = "Physical size: 1220x2712\nOverride size: 1080x2400\n";
        assert_eq!(AndroidBackend::parse_wm_size(sample), Some((1080, 2400)));
        assert_eq!(AndroidBackend::parse_wm_size("Physical size: 1220x2712\n"), Some((1220, 2712)));
        assert_eq!(AndroidBackend::parse_wm_size("garbage"), None);
    }

    #[test]
    fn android_backend_reports_unsupported_for_window_ops() {
        let backend = AndroidBackend::new();
        assert_eq!(backend.name(), "android");
        assert!(matches!(backend.list_windows(), Err(VayuError::Unsupported(_))));
    }

    #[test]
    fn maps_android_keycodes_and_combos() {
        assert_eq!(AndroidBackend::android_keycode("enter").as_deref(), Some("66"));
        assert_eq!(AndroidBackend::android_keycode("recents").as_deref(), Some("187"));
        assert_eq!(AndroidBackend::android_keycode("a").as_deref(), Some("29"));
        assert_eq!(AndroidBackend::android_keycode("z").as_deref(), Some("54"));
        assert_eq!(AndroidBackend::android_keycode("0").as_deref(), Some("7"));
        assert_eq!(AndroidBackend::android_keycode("f5").as_deref(), Some("135"));
        assert_eq!(AndroidBackend::android_keycode("279").as_deref(), Some("279"));
        assert_eq!(AndroidBackend::android_keycode("unknownkey"), None);

        assert_eq!(AndroidBackend::build_key_combo_cmd(&["ctrl"], "v").unwrap(), "input keyevent 279");
        assert_eq!(AndroidBackend::build_key_combo_cmd(&["ctrl"], "c").unwrap(), "input keyevent 278");
        assert_eq!(AndroidBackend::build_key_combo_cmd(&["ctrl"], "x").unwrap(), "input keyevent 277");
        assert_eq!(AndroidBackend::build_key_combo_cmd(&["ctrl"], "l").unwrap(), "input keycombination 113 40");
        assert_eq!(AndroidBackend::build_key_combo_cmd(&["alt"], "tab").unwrap(), "input keycombination 57 61");
    }

    #[test]
    fn builds_click_scroll_and_multiline_type_cmds() {
        assert_eq!(AndroidBackend::build_click_cmd(100, 200, MouseButton::Left), "input tap 100 200");
        assert_eq!(AndroidBackend::build_click_cmd(100, 200, MouseButton::Right), "input swipe 100 200 100 200 600");
        assert_eq!(AndroidBackend::build_scroll_cmd(500, 900, 3, -5), "input swipe 500 900 620 700 200");
        assert_eq!(
            AndroidBackend::build_type_cmds("hi there\nworld"),
            vec!["input text 'hi%sthere'", "input keyevent 66", "input text 'world'"]
        );
        // Long ASCII lines split cleanly into <= 12-char chunks.
        assert_eq!(
            AndroidBackend::build_type_cmds("abcdefghijklmnopqr"),
            vec!["input text 'abcdefghijkl'", "input text 'mnopqr'"]
        );
        // Media/TV/DPAD keys mapped cleanly.
        assert_eq!(AndroidBackend::android_keycode("dpad_center").as_deref(), Some("23"));
        assert_eq!(AndroidBackend::android_keycode("media_next").as_deref(), Some("87"));
        assert_eq!(AndroidBackend::android_keycode("channel_up").as_deref(), Some("166"));
        assert_eq!(AndroidBackend::android_keycode("sleep").as_deref(), Some("223"));
        // Binder/clipboard errors detected cleanly.
        assert!(AndroidBackend::has_android_shell_error("cmd: Failure calling service clipboard: Broken pipe (-32)"));
        assert!(AndroidBackend::has_android_shell_error("No shell command implementation."));
        assert!(!AndroidBackend::has_android_shell_error("OK"));
        // Horizontal tab refused upfront.
        assert!(matches!(AndroidBackend::new().type_text("a\tb"), Err(VayuError::InvalidArgs(_))));
    }

    #[test]
    fn detects_unicode_text_for_clipboard_paste() {
        assert!(!AndroidBackend::is_unicode_text("hello world 123!"));
        assert!(AndroidBackend::is_unicode_text("నమస్కారం అమ్మ"));
        assert!(AndroidBackend::is_unicode_text("नमस्ते"));
        assert!(AndroidBackend::is_unicode_text("ok 👍"));
    }

    #[test]
    fn parses_fast_ax_http_ok_body() {
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n<hierarchy";
        assert_eq!(AndroidBackend::parse_http_ok_body(ok).as_deref(), Some("<hierarchy"));
        let err = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\n\r\nnot found";
        assert_eq!(AndroidBackend::parse_http_ok_body(err), None);
    }

    #[test]
    fn builds_gesture_payload_and_downsampled_motionevent_cmd() {
        let pts: Vec<(i32, i32, u64)> = (0..10).map(|i| (i * 10, 100 + i * 5, 12)).collect();
        let body = AndroidBackend::build_gesture_payload(&pts);
        assert!(body.contains("\"points\":[[0,100],[10,105]"));
        assert!(body.contains("\"duration_ms\":120"));

        let cmd = AndroidBackend::build_motionevent_cmd(&pts, 4).expect("cmd");
        assert!(cmd.starts_with("input motionevent DOWN 0 100"));
        assert!(cmd.contains("input motionevent MOVE 90 145"));
        assert!(cmd.ends_with("input motionevent UP 90 145"));
        assert_eq!(cmd.matches("input motionevent ").count(), 5);
        assert!(AndroidBackend::build_motionevent_cmd(&[(1, 2, 0)], 4).is_none());
    }
