//! Redacted read-only Context Engineering snapshot served at `GET /api/context/snapshot`.
//! Aggregates agents, Dots (including `firstmate`), memory (`memory.jsonl` + `summary.md`),
//! managed Skills (`SKILL.md`), active session notes, project instructions, and Live context
//! with strict field allowlisting and `scrub_memory_text` redaction.

use serde_json::{Value, json};
use vayu_core::config::{Config, dots_dir, state_dir};
use vayu_core::env::find_binary;
use vayu_core::scrub::scrub_memory_text;

use crate::daemon::DaemonState;

const MAX_SKILL_PREVIEW_BYTES: usize = 64 * 1024;
const MAX_MEMORY_ITEMS: usize = 120;

fn est_tokens(chars: usize) -> usize {
    chars.div_ceil(4)
}

fn scrub_str(raw: &str) -> String {
    scrub_memory_text(raw).text
}

fn clip_utf8(raw: &str, max_bytes: usize) -> (String, bool) {
    if raw.len() <= max_bytes {
        return (raw.to_string(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !raw.is_char_boundary(end) {
        end -= 1;
    }
    (raw[..end].to_string(), true)
}

fn layer_json(id: &str, label: &str, source: &str, tier: &str, markdown: &str, truncated: bool) -> Value {
    let chars = markdown.chars().count();
    json!({
        "id": id,
        "label": label,
        "source": source,
        "tier": tier,
        "chars": chars,
        "est_tokens": est_tokens(chars),
        "truncated": truncated,
        "markdown": markdown,
    })
}

fn safe_agents_summary(cfg: &Config) -> Vec<Value> {
    let entries: [(&str, String, String, String); 5] = [
        (
            "codex",
            cfg.agents.codex.model.clone(),
            cfg.agents.codex.effort.clone(),
            cfg.agents.codex.sandbox.clone(),
        ),
        (
            "claude",
            cfg.agents.claude.model.clone(),
            cfg.agents.claude.effort.clone(),
            cfg.agents.claude.permission_mode.clone(),
        ),
        (
            "opencode",
            cfg.agents.opencode.model.clone(),
            cfg.agents.opencode.effort.clone(),
            cfg.agents.opencode.agent.clone(),
        ),
        (
            "omp",
            cfg.agents.omp.model.clone(),
            cfg.agents.omp.thinking.clone(),
            cfg.agents.omp.approval_mode.clone(),
        ),
        (
            "agy",
            cfg.agents.agy.model.clone(),
            cfg.agents.agy.effort.clone(),
            cfg.agents.agy.mode.clone(),
        ),
    ];
    entries
        .into_iter()
        .map(|(id, model, effort, mode)| {
            json!({
                "id": id,
                "installed": find_binary(id).is_some(),
                "is_default": cfg.voice.default_backend.eq_ignore_ascii_case(id),
                "model": scrub_str(&model),
                "effort": scrub_str(&effort),
                "mode": scrub_str(&mode),
            })
        })
        .collect()
}

fn read_skill_markdown(path: &str) -> (String, bool) {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return (String::new(), false);
    }
    let Ok(raw) = std::fs::read_to_string(trimmed) else {
        return (String::new(), false);
    };
    let (clipped, truncated) = clip_utf8(&raw, MAX_SKILL_PREVIEW_BYTES);
    (scrub_str(&clipped), truncated)
}

/// Build a redacted, token-budgeted context snapshot for `dot_id` / `session_id` / `agent_id`.
pub fn build_context_snapshot(
    state: &DaemonState,
    dot_req: Option<&str>,
    session_req: Option<&str>,
    agent_req: Option<&str>,
) -> Value {
    let base_dots = dots_dir();
    let _ = crate::dots::ensure_firstmate_dot(&state.cfg.swarm.default_agent);

    let active_dot = dot_req
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(crate::dots::sanitize_dot_id)
        .unwrap_or_else(|| crate::dots::FIRSTMATE_ID.to_string());
    let active_session = session_req
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&state.session)
        .to_string();
    let active_agent = agent_req
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&state.cfg.voice.default_backend)
        .to_string();
    let platform = state.platform.name().to_string();

    let agents = safe_agents_summary(&state.cfg);
    let dot_summaries = crate::dots::list_dots_at(&base_dots);
    let mut dots_detail: Vec<Value> = Vec::with_capacity(dot_summaries.len());
    for ds in &dot_summaries {
        let prof = crate::dots::get_dot_at(&base_dots, &ds.id).unwrap_or_default();
        dots_detail.push(json!({
            "id": ds.id,
            "name": ds.name,
            "role": ds.role,
            "builtin": ds.builtin,
            "default_agent": prof.default_agent,
            "model": scrub_str(&prof.model),
            "effort": scrub_str(&prof.effort),
            "projects": prof.projects,
            "allowed_skills": prof.allowed_skills,
            "allowed_actuators": prof.allowed_actuators,
            "schedule": prof.schedule,
            "mem_count": ds.mem_count,
            "instructions": scrub_str(&prof.instructions),
        }));
    }

    let selected_dot_prof = crate::dots::get_dot_at(&base_dots, &active_dot);
    let mem_raw = crate::dot_memory::search_memory_at(&base_dots, &active_dot, "", false, MAX_MEMORY_ITEMS);
    let mem_entries: Vec<Value> = mem_raw
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "kind": r.kind,
                "pinned": r.pinned,
                "source": r.source,
                "ts": r.ts,
                "text": scrub_str(&r.text),
            })
        })
        .collect();
    let summary_md = crate::dots::dot_dir_at(&base_dots, &active_dot)
        .and_then(|d| std::fs::read_to_string(d.join("summary.md")).ok())
        .map(|s| {
            let (c, _) = clip_utf8(&s, MAX_SKILL_PREVIEW_BYTES);
            scrub_str(&c)
        })
        .unwrap_or_default();

    let skills_raw = crate::skills::list_skills(&platform);
    let skills: Vec<Value> = skills_raw
        .iter()
        .map(|sk| {
            let (body, trunc) = if !sk.path.is_empty() {
                read_skill_markdown(&sk.path)
            } else {
                (scrub_str(&sk.prompt_rule), false)
            };
            let chars = body.chars().count();
            json!({
                "id": sk.id,
                "name": sk.name,
                "description": scrub_str(&sk.description),
                "tier": sk.tier,
                "source": sk.source,
                "tags": sk.tags,
                "enabled": sk.enabled,
                "chars": chars,
                "est_tokens": est_tokens(chars),
                "truncated": trunc,
                "markdown": body,
            })
        })
        .collect();

    let sess_rec = crate::sessions::load_session(&active_session);
    let sess_summary = sess_rec.as_ref().map(|r| scrub_str(&r.summary)).unwrap_or_default();
    let sess_notes: Vec<String> = sess_rec
        .as_ref()
        .map(|r| r.notes.iter().map(|n| scrub_str(n)).collect())
        .unwrap_or_default();
    let proj_id = sess_rec
        .as_ref()
        .map(|r| r.project_id.clone())
        .unwrap_or_else(|| state.project_id.clone());

    let projects_raw = crate::sessions::list_projects_at(&state_dir());
    let projects: Vec<Value> = projects_raw
        .iter()
        .map(|p| {
            json!({
                "id": p.id,
                "name": p.name,
                "cwd": p.cwd,
                "default_agent": p.default_agent,
                "instructions": scrub_str(&p.instructions),
            })
        })
        .collect();
    let active_proj = projects_raw.iter().find(|p| p.id == proj_id);

    let live_pv = crate::live_context_store::preview_payload(&platform, &[], (0, 0));
    let live_prompt = live_pv.get("prompt").and_then(Value::as_str).map(scrub_str).unwrap_or_default();
    let live_chars = live_prompt.chars().count();

    // Assemble effective prompt-injection layers in real daemon order.
    let mut layers: Vec<Value> = Vec::new();
    let skills_preamble = scrub_str(&crate::skills::build_skills_context(&platform, ""));
    if !skills_preamble.trim().is_empty() {
        layers.push(layer_json("skills-preamble", "Skills Preamble (Primary)", "skills.json", "primary", &skills_preamble, false));
    }
    if state.cfg.swarm.role.eq_ignore_ascii_case("firstmate") {
        let fm_note = vayu_swarm::SwarmManager::new(state.cfg.swarm.clone())
            .ok()
            .map(|mut m| scrub_str(&m.render_firstmate_context()))
            .unwrap_or_default();
        if !fm_note.trim().is_empty() {
            layers.push(layer_json("firstmate-swarm", "Firstmate Swarm Context", "swarm.json", "coordinator", &fm_note, false));
        }
    }
    if let Some(d) = &selected_dot_prof
        && !d.instructions.trim().is_empty()
    {
        let inst = scrub_str(&d.instructions);
        layers.push(layer_json("dot-instructions", &format!("Dot '{}' Instructions", d.id), "profile.toml", "dot", &inst, false));
    }
    if !summary_md.trim().is_empty() {
        layers.push(layer_json("dot-memory-summary", &format!("Dot '{}' Memory Summary", active_dot), "summary.md", "memory", &summary_md, false));
    }
    if let Some(p) = active_proj
        && !p.instructions.trim().is_empty()
    {
        let pi = scrub_str(&p.instructions);
        layers.push(layer_json("project-instructions", &format!("Project '{}' Instructions", p.name), "projects.json", "project", &pi, false));
    }
    if !sess_summary.trim().is_empty() {
        layers.push(layer_json("session-summary", "Session Memory Summary", "sessions/", "session", &sess_summary, false));
    }
    if !sess_notes.is_empty() {
        let md = sess_notes.iter().map(|n| format!("- {n}")).collect::<Vec<_>>().join("\n");
        layers.push(layer_json("session-notes", "Pinned Session Notes", "sessions/", "session", &md, false));
    }
    if !live_prompt.trim().is_empty() {
        layers.push(layer_json("live-context", "Live-Only Context (Isolated)", "live_context", "live", &live_prompt, false));
    }

    let total_chars: usize = layers
        .iter()
        .filter(|l| l.get("tier").and_then(Value::as_str) != Some("live"))
        .filter_map(|l| l.get("chars").and_then(Value::as_u64))
        .map(|n| n as usize)
        .sum();

    json!({
        "platform": platform,
        "active_agent": active_agent,
        "active_dot": active_dot,
        "active_session": active_session,
        "total_chars": total_chars,
        "total_est_tokens": est_tokens(total_chars),
        "layers": layers,
        "agents": agents,
        "dots": dots_detail,
        "memory": {
            "dot": active_dot,
            "count": mem_entries.len(),
            "entries": mem_entries,
            "summary": summary_md,
        },
        "skills": skills,
        "session": {
            "id": active_session,
            "title": sess_rec.as_ref().map(|r| r.title.clone()).unwrap_or_else(|| state.session_title.clone()),
            "pinned": sess_rec.as_ref().is_some_and(|r| r.pinned),
            "project_id": proj_id,
            "turns": sess_rec.as_ref().map(|r| r.history.len()).unwrap_or(state.history.len()),
            "summary": sess_summary,
            "notes": sess_notes,
        },
        "projects": projects,
        "live": {
            "running": state.live_running,
            "chars": live_chars,
            "est_tokens": est_tokens(live_chars),
            "prompt": live_prompt,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets_and_never_exposes_auth_token_or_keys() {
        let mut cfg = Config::default();
        cfg.daemon.auth_token = "super-secret-daemon-token-123456".into();
        let st = DaemonState::new(cfg);
        let snap = build_context_snapshot(&st, Some("firstmate"), None, None);
        let raw = serde_json::to_string(&snap).unwrap();
        assert!(!raw.contains("super-secret-daemon-token-123456"));
        assert!(snap.get("agents").and_then(Value::as_array).is_some_and(|a| a.len() == 5));
        assert!(snap.get("dots").and_then(Value::as_array).is_some_and(|d| d.iter().any(|x| x["id"] == "firstmate")));
        assert!(snap.get("total_est_tokens").and_then(Value::as_u64).is_some());
    }

    #[test]
    fn clip_utf8_respects_char_boundaries_and_scrubs_secrets() {
        let (c, tr) = clip_utf8("hello 🌍 world", 9);
        assert!(tr);
        assert!(std::str::from_utf8(c.as_bytes()).is_ok());
        assert!(!scrub_str("OPENAI_API_KEY=sk-1234567890abcdefghijklmnop").contains("sk-1234567890"));
    }
}
