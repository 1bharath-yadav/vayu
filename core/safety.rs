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

        if matches!(cmd_l.as_str(), "press_key" | "press" | "combo")
            && let Some(reason) = risky_key_chord_reason(&text_l)
        {
            return GateDecision {
                action: GateAction::Ask,
                reason: format!("high-risk shortcut: {reason}"),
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

/// Returns a reason for OS/session-disrupting key chords (order- and alias-insensitive).
/// Checked even in `autonomous` mode for `press_key`, `press`, and `combo`.
pub fn risky_key_chord_reason(chord: &str) -> Option<&'static str> {
    let mut parts = chord
        .split('+')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let key_raw = parts.pop()?;
    if parts.is_empty() {
        return None;
    }
    let key_lower = key_raw.to_ascii_lowercase();
    let key = match key_lower.as_str() {
        "del" | "delete" => "delete",
        "bs" | "backspace" => "backspace",
        "esc" | "escape" => "escape",
        other => other,
    };
    let (mut ctrl, mut alt, mut shift, mut sup) = (false, false, false, false);
    for m in parts {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "ctl" => ctrl = true,
            "alt" | "option" | "mod1" => alt = true,
            "shift" => shift = true,
            "super" | "meta" | "win" | "logo" | "cmd" | "command" | "mod4" => sup = true,
            _ => {}
        }
    }
    let is_vt_key = key
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n));

    if (ctrl || sup) && alt && key == "delete" {
        Some("close all windows / system interrupt")
    } else if ctrl && alt && key == "backspace" {
        Some("terminate graphical session")
    } else if ctrl && alt && is_vt_key {
        Some("switch virtual terminal")
    } else if sup && ctrl && !alt && !shift && key == "l" {
        Some("lock screen (double-bound)")
    } else if sup && shift && !alt && !ctrl && key == "escape" {
        Some("panic abort")
    } else {
        None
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

    #[test]
    fn gates_risky_key_chords_even_in_autonomous_mode() {
        let mut cfg = GateConfig::default();
        cfg.mode = "autonomous".into();
        let pol = SafetyPolicy::new(cfg);

        for chord in [
            "ctrl+alt+del",
            "alt + control + Delete",
            "meta+alt+delete",
            "ctrl+alt+bs",
            "ctrl+alt+f3",
            "logo+ctrl+l",
            "super+shift+esc",
        ] {
            let d = pol.evaluate("Foot", "Shell", "press_key", chord);
            assert_eq!(d.action, GateAction::Ask, "expected Ask for {chord}, got {d:?}");
        }
        assert_eq!(pol.evaluate("Foot", "Shell", "combo", "ctrl+alt+del").action, GateAction::Ask);
        assert_eq!(pol.evaluate("Foot", "Shell", "press", "ctrl+alt+f2").action, GateAction::Ask);

        // Normal shortcuts and bare keys stay unblocked.
        for safe in ["ctrl+l", "ctrl+w", "super+l", "super+x", "super+shift+q", "ctrl+alt+tab", "delete", "ctrl+alt+v"] {
            let d = pol.evaluate("Foot", "Shell", "press_key", safe);
            assert_eq!(d.action, GateAction::Allow, "expected Allow for {safe}, got {d:?}");
        }
        assert_eq!(pol.evaluate("Foot", "Shell", "type_text", "ctrl+alt+del").action, GateAction::Allow);
    }
}
