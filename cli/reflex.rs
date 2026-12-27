//! Zero-LLM deterministic reflex matcher evaluated before hitting any live WebSocket or agent CLI.

use vayu_core::config::Config;

/// Local action executed in `< 20 ms` without an LLM round-trip (wired into Slice 3 live runner).
#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReflexAction {
    Stop,
    ClearOverlay,
    HideHud,
    ShowHud,
    Scroll { dy: i32 },
    ClickId { id: u32 },
}

/// Resolve annotation TTL in milliseconds (`0` persists until `vayu draw --clear`).
pub fn resolve_overlay_ttl_ms(cfg: &Config, explicit: Option<u64>) -> u64 {
    explicit.unwrap_or(cfg.live.default_ttl_ms)
}

/// Match an unambiguous short voice/text command. Ambiguous phrasing returns `None`
/// so it falls straight through to the live model or agent CLI.
#[allow(dead_code)]
pub fn match_reflex(raw: &str) -> Option<ReflexAction> {
    let cleaned = raw
        .trim()
        .trim_end_matches(|c: char| matches!(c, '.' | '!' | '?' | ','))
        .trim()
        .to_ascii_lowercase();
    if cleaned.is_empty() {
        return None;
    }
    let normalized = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");

    match normalized.as_str() {
        "stop" | "cancel" | "abort" | "be quiet" | "shut up" => Some(ReflexAction::Stop),
        "clear" | "clear drawings" | "clear drawing" | "clear overlay" | "clear screen" => {
            Some(ReflexAction::ClearOverlay)
        }
        "hide hud" | "hide overlay" | "hide bubble" => Some(ReflexAction::HideHud),
        "show hud" | "show overlay" | "show bubble" => Some(ReflexAction::ShowHud),
        "scroll down" => Some(ReflexAction::Scroll { dy: -5 }),
        "scroll up" => Some(ReflexAction::Scroll { dy: 5 }),
        _ => {
            let rest = normalized.strip_prefix("click ")?;
            let digits = rest.strip_prefix('#').unwrap_or(rest);
            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                let id = digits.parse::<u32>().ok()?;
                Some(ReflexAction::ClickId { id })
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_deterministic_reflex_commands() {
        assert_eq!(match_reflex("Stop!"), Some(ReflexAction::Stop));
        assert_eq!(match_reflex("  cancel  "), Some(ReflexAction::Stop));
        assert_eq!(match_reflex("abort."), Some(ReflexAction::Stop));
        assert_eq!(match_reflex("clear drawings"), Some(ReflexAction::ClearOverlay));
        assert_eq!(match_reflex("Clear Screen!"), Some(ReflexAction::ClearOverlay));
        assert_eq!(match_reflex("hide   hud"), Some(ReflexAction::HideHud));
        assert_eq!(match_reflex("show overlay"), Some(ReflexAction::ShowHud));
        assert_eq!(match_reflex("scroll down"), Some(ReflexAction::Scroll { dy: -5 }));
        assert_eq!(match_reflex("scroll up"), Some(ReflexAction::Scroll { dy: 5 }));
        assert_eq!(match_reflex("click 4"), Some(ReflexAction::ClickId { id: 4 }));
        assert_eq!(match_reflex("Click #12."), Some(ReflexAction::ClickId { id: 12 }));
    }

    #[test]
    fn ambiguous_phrases_fall_through() {
        assert_eq!(match_reflex("click the submit button"), None);
        assert_eq!(match_reflex("stop the build server"), None);
        assert_eq!(match_reflex("clear my inbox"), None);
        assert_eq!(match_reflex("scroll down slowly and read the error"), None);
        assert_eq!(match_reflex("click "), None);
        assert_eq!(match_reflex(""), None);
    }

    #[test]
    fn ttl_defaults_and_preserves_persistent_zero() {
        let cfg = Config::default();
        assert_eq!(resolve_overlay_ttl_ms(&cfg, None), 5000);
        assert_eq!(resolve_overlay_ttl_ms(&cfg, Some(0)), 0);
        assert_eq!(resolve_overlay_ttl_ms(&cfg, Some(2500)), 2500);
    }
}
