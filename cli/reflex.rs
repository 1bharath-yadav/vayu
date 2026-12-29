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
    OpenApp { target: String },
    SwitchWorkspace { target: String },
}

fn is_explicit_linux_platform(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    low.starts_with("linux")
        || low.contains("hyprland")
        || low.contains("wayland")
        || low.contains("x11")
}

fn is_safe_workspace_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 24
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// Platform-aware zero-LLM reflex matcher. Extends `match_reflex` with unambiguous
/// `open`/`launch <app>` (all platforms) and `switch workspace <n>` (explicit Linux only,
/// strict token validation to block compositor dispatch injection).
pub fn match_reflex_for_platform(raw: &str, platform: &str) -> Option<ReflexAction> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(act) = match_reflex(trimmed) {
        return Some(act);
    }
    // Reject questions before stripping trailing punctuation (e.g. "open firefox?").
    if trimmed.ends_with('?') {
        return None;
    }
    let cleaned = trimmed
        .trim_end_matches(|c: char| matches!(c, '.' | '!' | ','))
        .trim()
        .to_ascii_lowercase();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    if words.is_empty() || words.len() > 4 {
        return None;
    }
    if words.iter().any(|w| matches!(*w, "and" | "then")) {
        return None;
    }
    let joined = words.join(" ");
    if let Some(ws) = joined
        .strip_prefix("switch workspace ")
        .or_else(|| joined.strip_prefix("go to workspace "))
    {
        if !is_explicit_linux_platform(platform) {
            return None;
        }
        let target = ws.trim();
        return is_safe_workspace_token(target).then(|| ReflexAction::SwitchWorkspace {
            target: target.to_string(),
        });
    }
    if words.contains(&"to") {
        return None;
    }
    if let Some(app) = joined
        .strip_prefix("open ")
        .or_else(|| joined.strip_prefix("launch "))
    {
        let target = app.trim();
        let first = target.split_whitespace().next().unwrap_or("");
        if !target.is_empty()
            && !matches!(first, "this" | "that" | "the" | "a" | "an" | "it" | "my")
        {
            return Some(ReflexAction::OpenApp {
                target: target.to_string(),
            });
        }
    }
    None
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

    #[test]
    fn platform_gated_reflex_blocks_linux_workspace_on_other_os_and_injections() {
        assert_eq!(
            match_reflex_for_platform("switch workspace 3", "linux-hyprland"),
            Some(ReflexAction::SwitchWorkspace { target: "3".into() })
        );
        assert_eq!(
            match_reflex_for_platform("go to workspace 2", "linux"),
            Some(ReflexAction::SwitchWorkspace { target: "2".into() })
        );
        assert_eq!(match_reflex_for_platform("switch workspace 3", "windows"), None);
        assert_eq!(match_reflex_for_platform("switch workspace 3", "android"), None);
        assert_eq!(match_reflex_for_platform("switch workspace 3", "macos"), None);
        assert_eq!(match_reflex_for_platform("switch workspace 3", ""), None);
        assert_eq!(match_reflex_for_platform("switch workspace 2, exec foo", "linux-hyprland"), None);

        for plat in ["linux-hyprland", "windows", "android"] {
            assert_eq!(
                match_reflex_for_platform("open firefox", plat),
                Some(ReflexAction::OpenApp { target: "firefox".into() })
            );
        }
        assert_eq!(match_reflex_for_platform("open firefox?", "linux-hyprland"), None);
        assert_eq!(match_reflex_for_platform("open ", "linux-hyprland"), None);
        assert_eq!(match_reflex_for_platform("open this file", "linux-hyprland"), None);
        assert_eq!(match_reflex_for_platform("open the menu", "linux-hyprland"), None);
        assert_eq!(match_reflex_for_platform("open a new tab", "linux-hyprland"), None);
        assert_eq!(match_reflex_for_platform("open firefox and search rust", "linux-hyprland"), None);
    }
}
