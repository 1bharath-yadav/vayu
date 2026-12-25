//! 3-tier safety & privacy gate policy (`allow` | `ask` | `deny`).

use serde::{Deserialize, Serialize};

use crate::config::GateConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GateAction {
    Allow,
    Ask,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateDecision {
    pub action: GateAction,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct SafetyPolicy {
    pub cfg: GateConfig,
}

impl SafetyPolicy {
    pub fn new(cfg: GateConfig) -> Self {
        Self { cfg }
    }

    pub fn evaluate(&self, app: &str, title: &str, command: &str, text: &str) -> GateDecision {
        let app_l = app.to_lowercase();
        let title_l = title.to_lowercase();
        let cmd_l = command.to_lowercase();
        let text_l = text.to_lowercase();

        if !self.cfg.allow_apps.is_empty()
            && !self.cfg.allow_apps.iter().any(|a| app_l.contains(&a.to_lowercase()))
        {
            return GateDecision {
                action: GateAction::Deny,
                reason: format!("app '{app}' not in allow_apps"),
            };
        }

        if let Some(hit) = self.cfg.deny_apps.iter().find(|a| app_l.contains(&a.to_lowercase())) {
            return GateDecision {
                action: GateAction::Deny,
                reason: format!("denied privacy app '{hit}'"),
            };
        }

        if let Some(hit) = self
            .cfg
            .deny_titles
            .iter()
            .chain(self.cfg.deny_titles_browser.iter())
            .find(|t| title_l.contains(&t.to_lowercase()))
        {
            return GateDecision {
                action: GateAction::Deny,
                reason: format!("denied privacy title matching '{hit}'"),
            };
        }

        if self.cfg.mode.eq_ignore_ascii_case("autonomous") {
            return GateDecision {
                action: GateAction::Allow,
                reason: "autonomous mode".into(),
            };
        }

        if self.cfg.mode.eq_ignore_ascii_case("manual") {
            return GateDecision {
                action: GateAction::Ask,
                reason: "manual confirmation mode".into(),
            };
        }

        if let Some(pat) = self
            .cfg
            .patterns
            .iter()
            .find(|p| cmd_l.contains(&p.to_lowercase()) || text_l.contains(&p.to_lowercase()))
        {
            return GateDecision {
                action: GateAction::Ask,
                reason: format!("matched risk pattern '{pat}'"),
            };
        }

        GateDecision {
            action: GateAction::Allow,
            reason: "clean".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denies_privacy_apps_and_asks_on_destructive_patterns() {
        let pol = SafetyPolicy::new(GateConfig::default());
        assert_eq!(pol.evaluate("1Password", "Vault", "", "").action, GateAction::Deny);
        assert_eq!(pol.evaluate("Chrome", "Sign in to GitHub", "", "").action, GateAction::Deny);
        assert_eq!(pol.evaluate("Foot", "Shell", "rm -rf /tmp/x", "").action, GateAction::Ask);
        assert_eq!(pol.evaluate("Foot", "Editor", "cargo test", "").action, GateAction::Allow);
    }
}
