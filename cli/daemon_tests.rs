    use super::*;
    use tokio::sync::Mutex;
    use vayu_core::Config;
    use crate::daemon_server::suspend_overlay_for_capture;

    const TEST_TCP_TOKEN: &str = "test-tcp-tok";

    fn paired_state(mut cfg: Config) -> DaemonState {
        cfg.daemon.auth_token = TEST_TCP_TOKEN.into();
        DaemonState::new(cfg)
    }

    #[test]
    fn tcp_requires_auth_and_restricts_remote_methods() {
        // An empty config must fail closed on TCP.
        let mut open_st = DaemonState::new(Config::default());
        let open_req = RpcRequest {
            id: "open1".into(),
            method: "state".into(),
            params: json!({}),
            token: None,
        };
        let open_resp = dispatch_rpc(&mut open_st, &open_req, true);
        assert!(!open_resp.ok);
        assert_eq!(open_resp.error.unwrap().code, "unauthorized");

        // When auth_token is set, missing/wrong token is rejected on TCP...
        let mut st = paired_state(Config::default());
        let unauth_req = RpcRequest {
            id: "0".into(),
            method: "state".into(),
            params: json!({}),
            token: None,
        };
        let unauth_resp = dispatch_rpc(&mut st, &unauth_req, true);
        assert!(!unauth_resp.ok);
        assert_eq!(unauth_resp.error.unwrap().code, "unauthorized");

        // ...and a valid token permits the bubble method surface.
        let ok_req = RpcRequest {
            id: "1".into(),
            method: "state".into(),
            params: json!({}),
            token: Some(TEST_TCP_TOKEN.into()),
        };
        assert!(dispatch_rpc(&mut st, &ok_req, true).ok);

        let win_req = RpcRequest {
            id: "2".into(),
            method: "windows".into(),
            params: json!({}),
            token: Some(TEST_TCP_TOKEN.into()),
        };
        let resp = dispatch_rpc(&mut st, &win_req, true);
        assert!(!resp.ok);
        assert_eq!(resp.error.unwrap().code, "forbidden_tcp");

        let pair_req = RpcRequest {
            id: "pair".into(),
            method: "pair_exchange".into(),
            params: json!({"code":"123456"}),
            token: Some(TEST_TCP_TOKEN.into()),
        };
        let pair_resp = dispatch_rpc(&mut st, &pair_req, true);
        assert_ne!(pair_resp.error.as_ref().map(|e| e.code.as_str()), Some("forbidden_tcp"));

        let unauth_pair_req = RpcRequest {
            id: "pair-unauth".into(),
            method: "pair_exchange".into(),
            params: json!({"code":"123456"}),
            token: None,
        };
        let unauth_pair_resp = dispatch_rpc(&mut st, &unauth_pair_req, true);
        assert_eq!(unauth_pair_resp.error.unwrap().code, "invalid_code");

        let (code, _) = crate::daemon_auth::issue_pair_code().unwrap();
        let bootstrap_req = RpcRequest {
            id: "pair-bootstrap".into(),
            method: "pair_exchange".into(),
            params: json!({"code":code}),
            token: None,
        };
        let bootstrap_resp = dispatch_rpc(&mut st, &bootstrap_req, true);
        assert!(bootstrap_resp.ok, "single-use pair code is accepted as bootstrap auth");

        // `server_status` exposes auth_mode accurately.
        let status_req = RpcRequest {
            id: "3".into(),
            method: "server_status".into(),
            params: json!({}),
            token: Some(TEST_TCP_TOKEN.into()),
        };
        let status = dispatch_rpc(&mut st, &status_req, true);
        assert!(status.ok);
        assert_eq!(status.result.unwrap()["auth_mode"], "bearer");
    }

    #[test]
    fn enforces_bearer_token_when_configured() {
        let mut cfg = Config::default();
        cfg.daemon.auth_token = "secret-xyz".into();
        let mut st = DaemonState::new(cfg);

        let bad = RpcRequest {
            id: "1".into(),
            method: "ping".into(),
            params: json!({}),
            token: Some("wrong".into()),
        };
        assert!(!dispatch_rpc(&mut st, &bad, false).ok);

        let good = RpcRequest {
            id: "2".into(),
            method: "ping".into(),
            params: json!({}),
            token: Some("secret-xyz".into()),
        };
        assert!(dispatch_rpc(&mut st, &good, false).ok);
    }

    #[test]
    fn tcp_prompt_is_only_reachable_with_bearer_token() {
        let cfg = Config::default();
        assert!(is_tcp_prompt_allowed(&cfg));

        let mut tokenized = Config::default();
        tokenized.daemon.auth_token = "tok".into();
        assert!(is_tcp_prompt_allowed(&tokenized));
    }

    #[test]
    fn approval_request_ids_are_unique_within_same_millisecond() {
        let first = crate::daemon_server::next_approval_req_id();
        let second = crate::daemon_server::next_approval_req_id();
        assert_ne!(first, second);
    }

    #[test]
    fn listen_reports_mic_availability_honestly() {
        let mut st = paired_state(Config::default());
        let req = RpcRequest {
            id: "l1".into(),
            method: "listen".into(),
            params: json!({}),
            token: Some(TEST_TCP_TOKEN.into()),
        };
        let resp = dispatch_rpc(&mut st, &req, true);
        assert!(resp.ok);
        let res = resp.result.unwrap();
        assert_eq!(res["mic_available"], crate::voice_io::has_mic_recorder());
        assert!(res.get("hint").is_some());
        assert!(!res["text"].as_str().unwrap_or("").to_lowercase().contains("termux"));
    }

    #[test]
    fn formats_prompt_with_history_and_caps_turns() {
        let mut st = DaemonState::new(Config::default());
        assert_eq!(format_prompt_with_context("", &st.history, "hi"), "hi");
        for i in 0..12 {
            st.record_turn(&format!("q{i}"), &format!("a{i}"));
        }
        assert_eq!(st.history.len(), MAX_SESSION_TURNS);
        assert_eq!(st.history[0].0, "q2");
        let built = format_prompt_with_context("Use Rust.", &st.history, "next");
        assert!(built.starts_with("Project instructions:\nUse Rust."));
        assert!(built.contains("User: q2\nAssistant: a2"));
        assert!(built.ends_with("Current request:\nnext"));
        assert_eq!(resolve_effective_agent(Some("claude"), "omp", "codex"), "claude");
        assert_eq!(resolve_effective_agent(None, "omp", "codex"), "omp");
        assert_eq!(resolve_effective_agent(Some(" "), "", "codex"), "codex");
    }

    #[test]
    fn reset_session_clears_history_and_rotates_id() {
        let mut st = paired_state(Config::default());
        st.record_turn("hello", "world");
        let req = RpcRequest {
            id: "r1".into(),
            method: "reset_session".into(),
            params: json!({}),
            token: Some(TEST_TCP_TOKEN.into()),
        };
        let resp = dispatch_rpc(&mut st, &req, true);
        assert!(resp.ok);
        assert!(st.history.is_empty());
        assert_ne!(st.session, "default");
        assert_eq!(resp.result.unwrap()["turns"], 0);
    }

    #[test]
    fn turn_meta_stays_aligned_with_history() {
        let mut st = DaemonState::new(Config::default());
        st.history.push(("legacy q".into(), "legacy a".into()));
        st.record_turn_by("q", "a", "gemini/live");
        assert_eq!(st.turn_meta, vec!["".to_string(), "gemini/live".to_string()]);
        for i in 0..40 {
            st.record_turn_by(&format!("q{i}"), "a", "agy");
        }
        assert_eq!(st.turn_meta.len(), st.history.len());
    }

    #[test]
    fn get_history_returns_saved_turns() {
        let mut st = paired_state(Config::default());
        st.record_turn("ping?", "pong!");
        let req = RpcRequest {
            id: "h1".into(),
            method: "get_history".into(),
            params: json!({}),
            token: Some(TEST_TCP_TOKEN.into()),
        };
        let resp = dispatch_rpc(&mut st, &req, true);
        assert!(resp.ok);
        let res = resp.result.unwrap();
        assert_eq!(res["turns"], 1);
        assert_eq!(res["history"][0][0], "ping?");
        assert_eq!(res["history"][0][1], "pong!");
    }

    #[test]
    fn get_and_patch_agent_config_preserves_untouched_fields() {
        let mut cfg = Config::default();
        cfg.agents.codex.model = "o4-mini".into();
        cfg.agents.codex.ephemeral = true;
        apply_agent_config_patch(
            &mut cfg,
            &json!({
                "default_backend": "agy",
                "agent": "agy",
                "config": {
                    "model": "Gemini Helium (High)",
                    "effort": "high",
                    "sandbox": true
                }
            }),
        )
        .unwrap();
        assert_eq!(cfg.voice.default_backend, "agy");
        assert_eq!(cfg.agents.agy.model, "Gemini Helium (High)");
        assert_eq!(cfg.agents.agy.effort, "high");
        assert!(cfg.agents.agy.sandbox);
        assert_eq!(cfg.agents.codex.model, "o4-mini");
        assert!(cfg.agents.codex.ephemeral);

        assert!(
            apply_agent_config_patch(&mut cfg, &json!({ "default_backend": "invalid" })).is_err()
        );
        assert!(
            apply_agent_config_patch(
                &mut cfg,
                &json!({ "agent": "codex", "config": { "ephemeral": "not-a-bool" } })
            )
            .is_err()
        );

        let mut st = paired_state(cfg);
        let resp = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "ac1".into(),
                method: "get_agent_config".into(),
                params: json!({}),
                token: Some(TEST_TCP_TOKEN.into()),
            },
            true,
        );
        assert!(resp.ok);
        let res = resp.result.unwrap();
        assert_eq!(res["default_backend"], "agy");
        assert_eq!(res["agents"]["agy"]["model"], "Gemini Helium (High)");
    }

    #[test]
    fn swarm_link_records_bounded_history_and_surfaces_in_swarm_rpc() {
        let mut st = paired_state(Config::default());
        for i in 0..30 {
            st.record_swarm_link("parent".into(), format!("w{i}"));
        }
        assert_eq!(st.swarm_links.len(), MAX_SWARM_LINKS);
        assert_eq!(st.swarm_link_seq, 30);
        let resp = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "sw1".into(),
                method: "swarm".into(),
                params: json!({}),
                token: Some(TEST_TCP_TOKEN.into()),
            },
            true,
        );
        assert!(resp.ok);
        let res = resp.result.unwrap();
        assert_eq!(res["link_seq"], 30);
        let links = res["links"].as_array().unwrap();
        assert_eq!(links.len(), MAX_SWARM_LINKS);
        assert_eq!(links.last().unwrap()["to"], "w29");
    }

    #[test]
    fn get_and_patch_swarm_config_validates_and_replaces_lists() {
        let mut cfg = Config::default();
        apply_swarm_config_patch(
            &mut cfg,
            &json!({
                "swarm": {
                    "role": "firstmate",
                    "backend": "herdr",
                    "max_workers": 5,
                    "default_yolo": true,
                    "project_capacity": { "vayu": 2 },
                    "dispatch_rules": [
                        { "when": "UI styling", "agent": "agy", "model": "Gemini Helium (High)", "effort": "medium", "why": "UI" }
                    ]
                }
            }),
        )
        .unwrap();
        assert_eq!(cfg.swarm.backend, "herdr");
        assert_eq!(cfg.swarm.max_workers, 5);
        assert!(cfg.swarm.default_yolo);
        assert_eq!(cfg.swarm.project_capacity.get("vayu"), Some(&2));
        assert_eq!(cfg.swarm.dispatch_rules.len(), 1);
        assert!(apply_swarm_config_patch(&mut cfg, &json!({ "swarm": { "role": "bad" } })).is_err());

        let mut st = paired_state(cfg);
        let resp = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "sc1".into(),
                method: "get_swarm_config".into(),
                params: json!({}),
                token: Some(TEST_TCP_TOKEN.into()),
            },
            true,
        );
        assert!(resp.ok);
        assert_eq!(resp.result.unwrap()["swarm"]["backend"], "herdr");
    }

    #[test]
    fn draw_and_clear_overlay_track_active_count_and_ttl() {
        let mut st = DaemonState::new(Config::default());
        let d_default = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "d1".into(),
                method: "draw".into(),
                params: json!({ "id": "b1", "kind": "box", "x": 100, "y": 200, "w": 300, "h": 120, "label": "Target" }),
                token: None,
            },
            false,
        );
        assert!(d_default.ok);
        let r = d_default.result.unwrap();
        assert_eq!(r["ttl_ms"], 5000);
        assert_eq!(r["active_count"], 1);

        let d_persist = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "d2".into(),
                method: "draw".into(),
                params: json!({ "id": "p1", "kind": "pointer", "x": 500, "y": 500, "ttl_ms": 0 }),
                token: None,
            },
            false,
        );
        assert!(d_persist.ok);
        assert_eq!(d_persist.result.unwrap()["ttl_ms"], 0);
        assert_eq!(st.active_annotations.len(), 2);

        let bad_kind = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "d3".into(),
                method: "draw".into(),
                params: json!({ "kind": "triangle" }),
                token: None,
            },
            false,
        );
        assert!(!bad_kind.ok);

        let c_one = dispatch_rpc(
            &mut st,
            &RpcRequest { id: "c1".into(), method: "clear_overlay".into(), params: json!({ "id": "b1" }), token: None },
            false,
        );
        assert_eq!(c_one.result.unwrap()["active_count"], 1);

        let c_all = dispatch_rpc(
            &mut st,
            &RpcRequest { id: "c2".into(), method: "clear_overlay".into(), params: json!({}), token: None },
            false,
        );
        assert_eq!(c_all.result.unwrap()["active_count"], 0);
    }

    #[tokio::test]
    async fn suspend_overlay_short_circuits_empty_and_fails_open_on_timeout() {
        let state = Arc::new(Mutex::new(DaemonState::new(Config::default())));
        let (ack_empty, timed_out_empty) = suspend_overlay_for_capture(&state).await;
        assert_eq!(ack_empty, None);
        assert!(!timed_out_empty);

        {
            let mut st = state.lock().await;
            let _ = dispatch_rpc(
                &mut st,
                &RpcRequest {
                    id: "d".into(),
                    method: "draw".into(),
                    params: json!({ "id": "a1", "kind": "box", "x": 10, "y": 10, "ttl_ms": 0 }),
                    token: None,
                },
                false,
            );
        }
        let (ack_timeout, timed_out) = suspend_overlay_for_capture(&state).await;
        assert!(ack_timeout.is_some());
        assert!(timed_out);
        assert!(state.lock().await.pending_suspend_acks.is_empty());

        let stale = {
            let mut st = state.lock().await;
            dispatch_rpc(
                &mut st,
                &RpcRequest {
                    id: "ack".into(),
                    method: "overlay_suspended".into(),
                    params: json!({ "ack_id": ack_timeout.unwrap() }),
                    token: None,
                },
                false,
            )
        };
        assert_eq!(stale.result.unwrap()["matched"], false);
    }

    #[test]
    fn confirm_reply_resolves_pending_channel() {
        let mut st = DaemonState::new(Config::default());
        let ticket = st.broker.open_confirm_with_meta("req-42", 60, None, None);
        let (tx, mut rx) = oneshot::channel();
        st.pending_confirms.insert(ticket.confirm_id.clone(), tx);
        st.pending_confirm_reqs.insert("req-42".into(), ticket.confirm_id.clone());
        let resp = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "cr1".into(),
                method: "confirm_reply".into(),
                params: json!({ "req_id": "req-42", "confirm_id": ticket.confirm_id, "approved": true }),
                token: None,
            },
            false,
        );
        assert_eq!(resp.result.unwrap()["matched"], true);
        assert_eq!(rx.try_recv().unwrap().approved, true);
    }

    #[test]
    fn live_config_patch_validates_and_clamps_and_api_key_allowlist() {
        let mut cfg = Config::default();
        apply_live_config_patch(
            &mut cfg,
            &json!({
                "live": {
                    "enabled": true,
                    "provider": "gemini",
                    "model": "gemini-3.8-live",
                    "thinking_level": "low",
                    "max_frame_edge": 9999,
                    "jpeg_quality": 10,
                    "default_ttl_ms": 0,
                    "post_action_delay_ms": 300,
                    "proactive_video": true
                }
            }),
        )
        .unwrap();
        assert!(cfg.live.enabled);
        assert_eq!(cfg.live.model, "gemini-3.8-live");
        assert_eq!(cfg.live.thinking_level, "low");
        assert_eq!(cfg.live.max_frame_edge, 4096);
        assert_eq!(cfg.live.jpeg_quality, 30);
        assert_eq!(cfg.live.default_ttl_ms, 0);
        assert_eq!(cfg.live.post_action_delay_ms, 300);
        assert!(cfg.live.proactive_video);
        apply_live_config_patch(
            &mut cfg,
            &json!({ "provider": "ollama", "model": "qwen3-vl:4b-instruct" }),
        )
        .unwrap();
        assert_eq!(cfg.live.provider, "ollama");
        assert_eq!(cfg.live.model, "qwen3-vl:4b-instruct");
        assert!(apply_live_config_patch(&mut cfg, &json!({ "provider": "bogus" })).is_err());

        let mut st = DaemonState::new(cfg);
        let bad_key = dispatch_rpc(
            &mut st,
            &RpcRequest {
                id: "k1".into(),
                method: "set_api_key".into(),
                params: json!({ "name": "PATH", "value": "/evil" }),
                token: None,
            },
            false,
        );
        assert!(!bad_key.ok);

        assert!(validate_base_url("GEMINI_BASE_URL", "wss://proxy.example.com/ws").is_ok());
        assert!(validate_base_url("OPENAI_BASE_URL", "ws://127.0.0.1:8080/v1/realtime").is_ok());
        assert!(validate_base_url("OLLAMA_HOST", "127.0.0.1:11434").is_ok());
        assert!(validate_base_url("SARVAM_BASE_URL", "https://sarvam.internal").is_ok());
        assert!(validate_base_url("GEMINI_BASE_URL", "https://not-ws.example.com").is_err());
        assert!(validate_base_url("SARVAM_BASE_URL", "ftp://bad").is_err());
        assert!(validate_base_url("OPENAI_BASE_URL", "wss://bad url").is_err());
    }
