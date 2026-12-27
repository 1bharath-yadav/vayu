    use super::*;
    use std::collections::HashMap;
    use crate::artifact_exec::{resolve_action_argv, resolve_action_argv_for_concept};

    #[test]
    fn resolves_parameterized_argv_without_shell_and_validates_bounds() {
        let ff = builtin_artifacts().into_iter().find(|a| a.id == "ffmpeg-studio").unwrap();
        assert!(ff.concepts.len() >= 6);
        let mut params = HashMap::new();
        params.insert("input".into(), "/tmp/a;rm -rf /.mp4".into());
        params.insert("crf".into(), "24".into());
        params.insert("extra_flags".into(), "-metadata title=\"Demo Clip\"".into());
        let (act, argv) = resolve_action_argv_for_concept(&ff, "encode-mp4", Some("transcode"), &params, "/tmp/out.mp4").unwrap();
        assert_eq!(act.bin, "ffmpeg");
        assert!(argv.contains(&"/tmp/a;rm -rf /.mp4".to_string()));
        assert!(argv.windows(2).any(|w| w == ["-crf", "24"]));
        assert!(argv.windows(2).any(|w| w == ["-metadata", "title=Demo Clip"]));
        assert!(argv.contains(&"/tmp/out.mp4".to_string()));

        // Concept scoping prevents stale video flags leaking into audio extraction
        let mut ap = HashMap::new();
        ap.insert("input".into(), "/tmp/in.mp4".into());
        ap.insert("crf".into(), "18".into());
        ap.insert("vn".into(), "true".into());
        ap.insert("c_a".into(), "pcm_s16le".into());
        ap.insert("ar".into(), "16000".into());
        ap.insert("ac".into(), "1".into());
        let (_, aargv) = resolve_action_argv_for_concept(&ff, "encode-wav", Some("audio"), &ap, "/tmp/out.wav").unwrap();
        assert!(!aargv.contains(&"-crf".to_string()));
        assert!(aargv.contains(&"-vn".to_string()));
        assert!(aargv.windows(2).any(|w| w == ["-ar", "16000"]));

        // Out-of-bounds CRF rejected
        params.insert("crf".into(), "99".into());
        assert!(resolve_action_argv_for_concept(&ff, "encode-mp4", Some("transcode"), &params, "/tmp/out.mp4").is_err());

        // Path traversal rejected
        params.insert("crf".into(), "24".into());
        params.insert("input".into(), "/tmp/../etc/passwd".into());
        assert!(resolve_action_argv_for_concept(&ff, "encode-mp4", Some("transcode"), &params, "/tmp/out.mp4").is_err());

        // GIF preset must not inherit video codec libx264 default
        let mut gp = HashMap::new();
        gp.insert("input".into(), "/tmp/in.mp4".into());
        gp.insert("vf".into(), "fps=12,scale=480:-1:flags=lanczos".into());
        gp.insert("t".into(), "5".into());
        let (_, g_argv) = resolve_action_argv_for_concept(&ff, "make-gif", Some("frames"), &gp, "/tmp/out.gif").unwrap();
        assert!(!g_argv.contains(&"-c:v".to_string()));
        assert!(!g_argv.contains(&"-c:a".to_string()));

        // Unclosed quote in extra_flags rejected
        assert!(split_args_safe("-metadata title=\"oops").is_err());

        // Rename template expands safely without path traversal
        assert_eq!(
            format_rename_template("{stem}_{preset}_{index}.{ext}", "/sdcard/Download/clip.mp4", "H.264 Fast", 2, "mp4"),
            "clip_h-264-fast_003.mp4"
        );
        assert!(!format_rename_template("../../{stem}.{ext}", "/tmp/a.wav", "", 0, "mp3").contains('/'));

        // Save, reload, replace, and delete custom presets
        let pdir = std::env::temp_dir().join(format!("vayu-preset-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pdir);
        let sp = SavedPreset {
            concept_id: "transcode".into(),
            label: "My Web Crisp".into(),
            action: "encode-mp4".into(),
            values: BTreeMap::from([("crf".into(), "21".into())]),
            ..Default::default()
        };
        let saved = save_preset_at(&pdir, "ffmpeg-studio", sp).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(load_saved_presets_at(&pdir, "ffmpeg-studio")[0].values["crf"], "21");
        assert!(delete_preset_at(&pdir, "ffmpeg-studio", "transcode", "my-web-crisp").unwrap());
        assert!(load_saved_presets_at(&pdir, "ffmpeg-studio").is_empty());
        let _ = std::fs::remove_dir_all(&pdir);

        // GTCRN denoiser replaces DeepFilterNet and expands default model path
        let ac = builtin_artifacts().into_iter().find(|a| a.id == "audio-cleaner").unwrap();
        assert!(!ac.requires.bins.iter().any(|b| b.eq_ignore_ascii_case("deepfilter")));
        let mut ac_params = HashMap::new();
        ac_params.insert("input".into(), "/tmp/voice.wav".into());
        let (gact, gargv) = resolve_action_argv(&ac, "gtcrn", &ac_params, "/tmp/clean.wav").unwrap();
        assert_eq!(gact.bin, "sherpa-onnx-offline-denoiser");
        assert!(gargv.iter().any(|a| a.starts_with("--speech-denoiser-gtcrn-model=") && a.ends_with("gtcrn_simple.onnx")));
        assert!(gargv.contains(&"--input-wav=/tmp/voice.wav".to_string()));
        assert!(gargv.contains(&"--output-wav=/tmp/clean.wav".to_string()));

        let dir = std::env::temp_dir().join("vayu-test-outdir-check");
        let dir_s = dir.to_string_lossy().into_owned();
        let yt = build_artifact_output_path(&dir_s, "mp4", "yt-dlp", "{stem}_{preset}.{ext}", "", "best", 0, false, "j-1");
        assert!(yt.ends_with("%(title).80s.%(ext)s"), "got {yt}");
        assert!(yt.starts_with(&dir_s));
        let ff = build_artifact_output_path(&dir_s, "mp4", "ffmpeg", "{stem}_{preset}.{ext}", "/tmp/clip.mov", "web", 0, false, "j-1");
        assert!(ff.ends_with("clip_web.mp4"), "got {ff}");
        let _ = std::fs::remove_dir_all(&dir);

        // Install scripts live strictly inside the artifact manifest
        let (lbl, sc) = resolve_install_script(&ac, Some("sherpa-onnx-offline-denoiser")).unwrap();
        assert!(lbl.contains("sherpa-onnx-offline-denoiser"));
        assert!(sc.contains("gtcrn_simple.onnx"));
        assert!(resolve_install_script(&ac, None).unwrap().1.contains("ffmpeg"));
        assert!(resolve_install_script(&ac, Some("unknown-bin")).is_err());

        // Invariant: every builtin preset's action and values must stay inside its concept scope.
        for art in builtin_artifacts() {
            for c in &art.concepts {
                for p in &c.presets {
                    if !p.action.is_empty() {
                        assert!(c.actions.contains(&p.action), "{}.{}.{}: action '{}' missing from concept.actions", art.id, c.id, p.id, p.action);
                        assert!(art.actions.iter().any(|a| a.id == p.action), "{}.{}.{}: action '{}' missing from manifest.actions", art.id, c.id, p.id, p.action);
                    }
                    for k in p.values.keys() {
                        assert!(c.fields.contains(k), "{}.{}.{}: preset field '{}' missing from concept.fields", art.id, c.id, p.id, k);
                    }
                }
            }
        }
    }

    #[test]
    fn installs_reads_and_deletes_custom_artifact_with_html() {
        let dir = std::env::temp_dir().join(format!("vayu-art-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let manifest = r#"{
            "id": "demo-echo",
            "name": "Demo Echo",
            "description": "Echo test",
            "requires": { "bins": ["echo"] },
            "fields": [{ "id": "msg", "label": "Message", "kind": "text", "required": true }],
            "actions": [{ "id": "say", "label": "Say", "bin": "echo", "args": ["{msg}"], "progress": "lines" }]
        }"#;
        let saved = install_artifact_at(&dir, manifest, Some("<h1>Hi</h1>"), "local", "test").unwrap();
        assert!(saved.has_html);
        let (loaded, html) = get_artifact_at(&dir, "demo-echo").unwrap();
        assert_eq!(loaded.name, "Demo Echo");
        assert_eq!(html.as_deref(), Some("<h1>Hi</h1>"));
        assert!(delete_artifact_at(&dir, "demo-echo").unwrap());
        assert!(delete_artifact_at(&dir, "ffmpeg-studio").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn filters_artifacts_by_supported_platforms() {
        let th = builtin_artifacts().into_iter().find(|a| a.id == "termux-home").unwrap();
        assert_eq!(th.platforms, vec!["android".to_string()]);
        assert!(artifact_supports_platform(&th, "android"));
        assert!(!artifact_supports_platform(&th, "linux"));
        assert!(!artifact_supports_platform(&th, "windows"));

        let ff = builtin_artifacts().into_iter().find(|a| a.id == "ffmpeg-studio").unwrap();
        for p in ["linux", "windows", "android"] {
            assert!(artifact_supports_platform(&ff, p));
        }

        let dir = std::env::temp_dir().join(format!("vayu-art-plat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let linux_only = r#"{
            "id": "linux-only-tool",
            "name": "Linux Only",
            "description": "Linux test",
            "platforms": ["Linux"],
            "requires": { "bins": ["echo"] },
            "actions": [{ "id": "say", "label": "Say", "bin": "echo", "args": ["hi"] }]
        }"#;
        let m = install_artifact_at(&dir, linux_only, None, "local", "test").unwrap();
        assert_eq!(m.platforms, vec!["linux".to_string()]);
        assert!(artifact_supports_platform(&m, "linux"));
        assert!(!artifact_supports_platform(&m, "android"));

        let bad_plat = linux_only.replace("\"Linux\"", "\"templeos\"");
        assert!(install_artifact_at(&dir, &bad_plat, None, "local", "test").is_err());

        // Empty platforms defaults to universal support
        let universal = linux_only.replace("\"platforms\": [\"Linux\"],", "");
        let um = install_artifact_at(&dir, &universal, None, "local", "test").unwrap();
        assert!(um.platforms.is_empty());
        assert!(artifact_supports_platform(&um, "windows"));
        let _ = std::fs::remove_dir_all(&dir);

        // Platform gate blocks termux-home on non-android hosts and shared_files_dir avoids Android path
        assert!(get_artifact_for_platform("termux-home", "linux").is_err());
        assert!(get_artifact_for_platform("termux-home", "android").is_ok());
        #[cfg(not(target_os = "android"))]
        assert!(!shared_files_dir().to_string_lossy().starts_with("/storage/emulated"));

        // Shared invocation helper rejects path traversal and resolves single + batch actions
        let ff = builtin_artifacts().into_iter().find(|a| a.id == "ffmpeg-studio").unwrap();
        let bad = json!({ "action_id": "encode-mp4", "output_dir": "/tmp/../etc", "params": { "input": "/tmp/a.mp4" } });
        assert!(resolve_invocation(&ff, &bad, "j-1").is_err());
        let batch = json!({ "action_id": "encode-mp4", "concept_id": "transcode", "inputs": ["/tmp/a.mp4", "/tmp/b.mp4"], "params": { "crf": "24" } });
        match resolve_invocation(&ff, &batch, "j-2").unwrap() {
            ResolvedInvocation::Batch { steps, .. } => assert_eq!(steps.len(), 2),
            ResolvedInvocation::Single { .. } => panic!("expected batch"),
        }
    }
