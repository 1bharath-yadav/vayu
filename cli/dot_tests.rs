//! Unit tests for Dots, mandatory `firstmate`, supersession `memory.jsonl`, and secret scrubbing.

use crate::dot_memory::{
    active_records_at, append_memory_at, forget_memory_at, rebuild_summary_at, search_memory_at,
};
use crate::dots::{
    FIRSTMATE_ID, bind_project_at, create_dot_at, delete_dot_at, ensure_firstmate_dot_at,
    list_dots_at, unbind_project_at,
};

fn tmp_dots_dir(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("vayu-dots-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn provisions_firstmate_idempotently_and_protects_from_delete() {
    let base = tmp_dots_dir("fm");
    let fm1 = ensure_firstmate_dot_at(&base, "codex").unwrap();
    let fm2 = ensure_firstmate_dot_at(&base, "claude").unwrap();
    assert_eq!(fm1.id, FIRSTMATE_ID);
    assert_eq!(fm2.default_agent, "codex");
    assert!(delete_dot_at(&base, FIRSTMATE_ID).is_err());

    let (spec, created) = create_dot_at(&base, "code-steward", Some("Code Steward"), None, "omp", &["p1".into()], &[]).unwrap();
    assert!(created);
    let (_, created_again) = create_dot_at(&base, "code-steward", None, None, "claude", &[], &[]).unwrap();
    assert!(!created_again);

    bind_project_at(&base, &spec.id, "p2").unwrap();
    let bound = bind_project_at(&base, &spec.id, "p2").unwrap();
    assert_eq!(bound.projects, vec!["p1", "p2"]);
    let unbound = unbind_project_at(&base, &spec.id, "p1").unwrap();
    assert_eq!(unbound.projects, vec!["p2"]);

    let rows = list_dots_at(&base);
    assert_eq!(rows.len(), 2);
    assert!(rows[0].builtin);
    assert_eq!(rows[0].id, FIRSTMATE_ID);
    let patched = crate::dots::update_dot_at(
        &base,
        "code-steward",
        &crate::dots::DotPatch {
            model: Some("o4-mini".into()),
            effort: Some("high".into()),
            instructions: Some("Keep diffs tiny.".into()),
            allowed_skills: Some(vec!["rust".into(), "  ".into(), "git".into()]),
            schedule: Some("0 */6 * * *".into()),
            ..Default::default()
        },
    ).unwrap();
    assert_eq!(patched.model, "o4-mini");
    assert_eq!(patched.effort, "high");
    assert_eq!(patched.allowed_skills, vec!["rust", "git"]);
    assert_eq!(patched.schedule, "0 */6 * * *");
    assert!(delete_dot_at(&base, "code-steward").unwrap());
    assert!(!delete_dot_at(&base, "code-steward").unwrap());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn memory_append_supersession_forget_scrub_and_summary() {
    let base = tmp_dots_dir("mem");
    ensure_firstmate_dot_at(&base, "codex").unwrap();

    // Hard denylist blocks sensitive source.
    assert!(append_memory_at(&base, FIRSTMATE_ID, "note", "fact", "/tmp/.env", false, None).is_err());

    let first = append_memory_at(&base, FIRSTMATE_ID, "Prefer uv over pip", "pref", "manual", true, None).unwrap();
    assert!(!first.redacted);
    let second = append_memory_at(&base, FIRSTMATE_ID, "key sk-secret1234567890", "fact", "chat", false, None).unwrap();
    assert!(second.redacted);
    assert!(!second.record.text.contains("sk-secret"));

    // Supersede first record.
    let updated = append_memory_at(
        &base,
        FIRSTMATE_ID,
        "Prefer uv with Python 3.12",
        "pref",
        "manual",
        true,
        Some(first.record.id.clone()),
    ).unwrap();
    let active = active_records_at(&base, FIRSTMATE_ID);
    assert_eq!(active.len(), 2);
    assert!(active.iter().any(|r| r.id == updated.record.id));
    assert!(!active.iter().any(|r| r.id == first.record.id));

    let hits = search_memory_at(&base, FIRSTMATE_ID, "uv", true, 5);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].text, "Prefer uv with Python 3.12");

    let sum_path = rebuild_summary_at(&base, FIRSTMATE_ID).unwrap();
    let sum = std::fs::read_to_string(sum_path).unwrap();
    assert!(sum.contains("## Pinned"));
    assert!(sum.contains("Prefer uv with Python 3.12"));

    assert!(forget_memory_at(&base, FIRSTMATE_ID, &second.record.id).unwrap());
    assert!(!forget_memory_at(&base, FIRSTMATE_ID, &second.record.id).unwrap());
    assert_eq!(active_records_at(&base, FIRSTMATE_ID).len(), 1);
    let _ = std::fs::remove_dir_all(&base);
}
