//! Persistent `allow_always` wildcard rule store and typed live approval/elicitation contract.
//! Zero extra dependencies; persisted atomically at `<state_dir>/permission_rules.json`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use vayu_core::config::state_dir;
use vayu_core::{Result, VayuError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionDecision {
    AllowOnce,
    AllowAlways,
    Deny,
    Answer(String),
}

impl PermissionDecision {
    pub fn as_str(&self) -> &str {
        match self {
            PermissionDecision::AllowOnce => "allow_once",
            PermissionDecision::AllowAlways => "allow_always",
            PermissionDecision::Deny => "deny",
            PermissionDecision::Answer(_) => "answer",
        }
    }

    pub fn is_allowed(&self) -> bool {
        matches!(
            self,
            PermissionDecision::AllowOnce
                | PermissionDecision::AllowAlways
                | PermissionDecision::Answer(_)
        )
    }

    pub fn from_wire(decision: Option<&str>, approved: bool, answer: Option<&str>) -> Self {
        if let Some(ans) = answer.map(str::trim).filter(|s| !s.is_empty()) {
            return PermissionDecision::Answer(ans.to_string());
        }
        match decision.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("allow_always") => PermissionDecision::AllowAlways,
            Some("allow_once") | Some("allow") | Some("accept") => PermissionDecision::AllowOnce,
            Some("deny") | Some("reject") | Some("decline") | Some("cancel") => {
                PermissionDecision::Deny
            }
            _ => {
                if approved {
                    PermissionDecision::AllowOnce
                } else {
                    PermissionDecision::Deny
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ApprovalRequest {
    pub tool: String,
    pub target: String,
    pub summary: String,
    pub reason: String,
    pub kind: &'static str, // "permission" | "question"
    pub options: Vec<String>,
}

pub type ApprovalHandler = Arc<dyn Fn(&ApprovalRequest) -> PermissionDecision + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PermissionRule {
    pub tool: String,
    pub target: String,
    #[serde(default = "default_allow")]
    pub allow: bool,
}

fn default_allow() -> bool {
    true
}

pub fn rules_path() -> PathBuf {
    state_dir().join("permission_rules.json")
}

/// Simple glob matcher supporting `*` (any run of chars) and `?` (single char) with `\` escapes.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_p: Option<usize> = None;
    let mut star_t: usize = 0;

    while ti < t.len() {
        if pi < p.len() {
            if p[pi] == '*' {
                star_p = Some(pi);
                pi += 1;
                star_t = ti;
                continue;
            }
            if p[pi] == '?' {
                pi += 1;
                ti += 1;
                continue;
            }
            if p[pi] == '\\' && pi + 1 < p.len() {
                if p[pi + 1] == t[ti] {
                    pi += 2;
                    ti += 1;
                    continue;
                }
            } else if p[pi] == t[ti] {
                pi += 1;
                ti += 1;
                continue;
            }
        }
        if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn escape_glob_literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if matches!(ch, '*' | '?' | '\\') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

pub fn load_rules_at(path: &Path) -> Vec<PermissionRule> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<PermissionRule>>(&s).ok())
        .unwrap_or_default()
}

pub fn save_rules_at(path: &Path, rules: &[PermissionRule]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| VayuError::Runtime(format!("create rules dir failed: {e}")))?;
    }
    let tmp = path.with_extension("json.tmp");
    let body = serde_json::to_vec_pretty(rules)
        .map_err(|e| VayuError::Runtime(format!("encode rules failed: {e}")))?;
    std::fs::write(&tmp, body)
        .map_err(|e| VayuError::Runtime(format!("write rules failed: {e}")))?;
    std::fs::rename(&tmp, path)
        .map_err(|e| VayuError::Runtime(format!("commit rules failed: {e}")))?;
    Ok(())
}

/// Checks persistent rules (last matching rule wins).
pub fn check_rule_at(path: &Path, tool: &str, target: &str) -> Option<bool> {
    let rules = load_rules_at(path);
    rules
        .iter()
        .rev()
        .find(|r| glob_match(&r.tool, tool) && glob_match(&r.target, target))
        .map(|r| r.allow)
}

pub fn check_rule(tool: &str, target: &str) -> Option<bool> {
    check_rule_at(&rules_path(), tool, target)
}

pub fn record_rule_at(path: &Path, tool: &str, target: &str, allow: bool) -> Result<()> {
    let mut rules = load_rules_at(path);
    let rule = PermissionRule {
        tool: tool.trim().to_string(),
        target: escape_glob_literal(target.trim()),
        allow,
    };
    if !rules.iter().any(|r| r.tool == rule.tool && r.target == rule.target && r.allow == rule.allow) {
        rules.push(rule);
        save_rules_at(path, &rules)?;
    }
    Ok(())
}

pub fn record_allow_always(tool: &str, target: &str) -> Result<()> {
    record_rule_at(&rules_path(), tool, target, true)
}

pub fn list_rules() -> Vec<PermissionRule> {
    load_rules_at(&rules_path())
}

pub fn delete_rule_at(path: &Path, index: usize) -> Result<bool> {
    let mut rules = load_rules_at(path);
    if index >= rules.len() {
        return Ok(false);
    }
    rules.remove(index);
    save_rules_at(path, &rules)?;
    Ok(true)
}

pub fn delete_rule(index: usize) -> Result<bool> {
    delete_rule_at(&rules_path(), index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches_wildcards_and_escapes() {
        assert!(glob_match("cargo test*", "cargo test --lib"));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("rm ?a", "rm -a"));
        assert!(!glob_match("cargo test*", "cargo build"));
        assert!(glob_match(&escape_glob_literal("echo *?"), "echo *?"));
        assert!(!glob_match(&escape_glob_literal("echo *?"), "echo ab"));
    }

    #[test]
    fn rule_store_persists_last_match_wins_and_deletes() {
        let dir = std::env::temp_dir().join(format!("vayu-perm-test-{}", std::process::id()));
        let path = dir.join("permission_rules.json");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(check_rule_at(&path, "bash", "cargo test"), None);
        record_rule_at(&path, "bash", "cargo test", true).unwrap();
        assert_eq!(check_rule_at(&path, "bash", "cargo test"), Some(true));
        save_rules_at(
            &path,
            &[
                PermissionRule { tool: "bash".into(), target: "*".into(), allow: true },
                PermissionRule { tool: "bash".into(), target: "rm *".into(), allow: false },
            ],
        )
        .unwrap();
        assert_eq!(check_rule_at(&path, "bash", "ls"), Some(true));
        assert_eq!(check_rule_at(&path, "bash", "rm -rf /tmp/x"), Some(false));
        assert!(delete_rule_at(&path, 1).unwrap());
        assert_eq!(check_rule_at(&path, "bash", "rm -rf /tmp/x"), Some(true));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decision_parses_wire_variants() {
        assert_eq!(PermissionDecision::from_wire(Some("allow_always"), true, None), PermissionDecision::AllowAlways);
        assert_eq!(PermissionDecision::from_wire(Some("deny"), true, None), PermissionDecision::Deny);
        assert_eq!(PermissionDecision::from_wire(None, true, None), PermissionDecision::AllowOnce);
        assert_eq!(
            PermissionDecision::from_wire(Some("answer"), true, Some("Option B")),
            PermissionDecision::Answer("Option B".into())
        );
    }
}
