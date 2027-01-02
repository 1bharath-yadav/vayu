    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vayu-sess-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn roundtrips_sessions_and_projects_safely() {
        let dir = temp_dir("rt");
        assert!(sanitize_id("../etc").is_none());

        let proj = create_project_at(&dir, "Vayu App", &dir.to_string_lossy(), "Be concise.", "codex").unwrap();
        let proj2 = create_project_at(&dir, "Vayu App", "", "", "").unwrap();
        assert_ne!(proj.id, proj2.id);
        assert!(create_project_at(&dir, "Bad", "", "", "unknown-bot").is_err());

        let s1 = SavedSession {
            id: "s-1".into(),
            title: title_from_prompt("Fix button overlap\nmore details"),
            project_id: proj.id.clone(),
            pinned: false,
            summary: String::new(),
            notes: Vec::new(),
            updated_at: 99_999_999_999_999,
            history: vec![("q".into(), "a".into())], turn_meta: vec![],
        };
        let s2 = SavedSession {
            id: "s-2".into(),
            title: "Other".into(),
            project_id: "".into(),
            pinned: false,
            summary: String::new(),
            notes: Vec::new(),
            updated_at: 20,
            history: vec![], turn_meta: vec![],
        };
        save_session_at(&dir, &s1).unwrap();
        save_session_at(&dir, &s2).unwrap();

        let summaries = list_project_summaries_at(&dir);
        assert_eq!(summaries[0].project.id, proj.id);
        assert_eq!(summaries[0].session_count, 1);
        assert!(summaries[0].cwd_exists);
        assert_eq!(summaries[1].session_count, 0);

        let updated = update_project_at(
            &dir,
            &proj.id,
            ProjectPatch {
                name: Some("Vayu Core".into()),
                default_agent: Some("omp".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.name, "Vayu Core");
        assert_eq!(updated.default_agent, "omp");
        assert_eq!(updated.instructions, "Be concise.");

        let (detail, sess) = get_project_detail_at(&dir, &proj.id).unwrap();
        assert_eq!(detail.project.name, "Vayu Core");
        assert_eq!(sess.len(), 1);

        let del = delete_project_at(&dir, &proj.id).unwrap();
        assert!(del.deleted);
        assert_eq!(del.detached_sessions, 1);
        assert_eq!(load_session_at(&dir, "s-1").unwrap().project_id, "");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loads_legacy_projects_json_without_new_fields() {
        let dir = temp_dir("legacy");
        let raw = r#"[{"id":"old-1","name":"Legacy","cwd":"","created_at":42}]"#;
        std::fs::write(projects_path_at(&dir), raw).unwrap();
        let rows = list_projects_at(&dir);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].instructions, "");
        assert_eq!(rows[0].default_agent, "");
        assert_eq!(rows[0].updated_at, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pins_memory_search_export_and_attachments_work() {
        let dir = temp_dir("mem");
        save_session_at(&dir, &SavedSession {
            id: "a1".into(), title: "First".into(), project_id: String::new(),
            pinned: false, summary: String::new(), notes: Vec::new(),
            updated_at: 100, history: vec![("vulkan question".into(), "use mesa anv".into())], turn_meta: vec![],
        }).unwrap();
        save_session_at(&dir, &SavedSession {
            id: "a2".into(), title: "Second".into(), project_id: String::new(),
            pinned: false, summary: String::new(), notes: Vec::new(),
            updated_at: 200, history: vec![("hello".into(), "hi".into())], turn_meta: vec![],
        }).unwrap();

        pin_session_at(&dir, "a1", true).unwrap();
        rename_session_at(&dir, "a1", "Iris Xe Vulkan").unwrap();
        update_session_memory_at(&dir, "a1", Some("Switched LLM to Vulkan"), Some("Cap ctx at 8k"), None).unwrap();

        let listed = list_sessions_at(&dir, None);
        assert_eq!(listed[0].id, "a1");
        assert!(listed[0].pinned && listed[0].has_memory);

        let hits = search_sessions_at(&dir, "mesa anv");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "a1");

        let md = export_session_markdown_at(&dir, "a1").unwrap();
        assert!(md.contains("# Iris Xe Vulkan") && md.contains("Cap ctx at 8k"));

        let att = vec![AttachmentRef { name: "ui.png".into(), path: "/tmp/ui.png".into(), mime: "image/png".into(), bytes: 42 }];
        assert!(format_attachments_block("claude", &att).contains("@/tmp/ui.png"));
        assert!(format_attachments_block("codex", &att).contains("<attached_files>"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_sessions_without_turn_meta_still_load() {
        let legacy = r#"{"id":"s-1","title":"t","updated_at":1,"history":[["q","a"]]}"#;
        let mut rec: SavedSession = serde_json::from_str(legacy).expect("legacy session");
        assert_eq!(rec.history, vec![("q".to_string(), "a".to_string())]);
        assert!(rec.turn_meta.is_empty());
        assert!(!serde_json::to_string(&rec).expect("json").contains("turn_meta"));
        rec.turn_meta = vec!["gemini/live".into()];
        let back: SavedSession = serde_json::from_str(&serde_json::to_string(&rec).expect("json")).expect("roundtrip");
        assert_eq!(back, rec);
    }
