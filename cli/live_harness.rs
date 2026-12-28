//! Deterministic Live-agent harness:
//! - Serializes mutating/navigation tool calls so parallel model tool bursts never race.
//! - Tracks repeated actions, stale-frame streaks, and consecutive failures.
//! - Emits crisp, bounded recovery hints instead of looping silently.

use std::collections::VecDeque;
use serde_json::Value;

const MAX_RECENT_ACTIONS: usize = 6;
pub const MAX_STALE_BEFORE_RELAX: u32 = 2;
pub const MAX_REPEAT_NO_CHANGE: u32 = 2;
pub const MAX_ERROR_STREAK: u32 = 2;

/// Tools that mutate focus, navigation, or input state and must execute strictly in order.
/// Visual overlays (`point_at`, `draw_annotation`, `clear_overlay`), reads (`inspect_*`,
/// `zoom_region`), and async `delegate_task` remain non-blocking.
pub fn is_serial_tool(name: &str) -> bool {
    matches!(
        name,
        "open_app"
            | "focus_window"
            | "switch_workspace"
            | "click"
            | "click_text"
            | "drag"
            | "draw_canvas"
            | "scroll"
            | "type_text"
            | "press_key"
    )
}

fn bucket_norm(v: Option<f64>) -> i32 {
    ((v.unwrap_or(500.0) / 20.0).round() as i32) * 20
}

/// Stable action signature used to detect repeated ineffective actions
/// (buckets coordinates to `20` norm units so jittered identical clicks still match).
pub fn action_signature(name: &str, args: &Value) -> String {
    match name {
        "click" => format!(
            "click:{}:{}",
            bucket_norm(args.get("x").or_else(|| args.get("xmin")).and_then(Value::as_f64)),
            bucket_norm(args.get("y").or_else(|| args.get("ymin")).and_then(Value::as_f64)),
        ),
        "drag" => format!(
            "drag:{},{}:{},{}",
            bucket_norm(args.get("x1").and_then(Value::as_f64)),
            bucket_norm(args.get("y1").and_then(Value::as_f64)),
            bucket_norm(args.get("x2").and_then(Value::as_f64)),
            bucket_norm(args.get("y2").and_then(Value::as_f64)),
        ),
        "click_text" => format!(
            "click_text:{}",
            args.get("label").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase()
        ),
        "type_text" => {
            let t: String = args.get("text").and_then(Value::as_str).unwrap_or("").trim().chars().take(48).collect();
            format!("type_text:{t}")
        }
        "press_key" => format!(
            "press_key:{}",
            args.get("key").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase()
        ),
        "scroll" => format!(
            "scroll:{}:{}",
            args.get("dx").and_then(Value::as_i64).unwrap_or(0),
            args.get("dy").and_then(Value::as_i64).unwrap_or(0),
        ),
        "open_app" | "focus_window" | "switch_workspace" => format!(
            "{name}:{}",
            args.get("target").and_then(Value::as_str).unwrap_or("").trim().to_ascii_lowercase()
        ),
        "run_command" => {
            let c: String = args.get("cmd").and_then(Value::as_str).unwrap_or("").trim().chars().take(64).collect();
            format!("run_command:{c}")
        }
        _ => name.to_string(),
    }
}

#[derive(Debug, Default)]
pub struct HarnessTracker {
    last_sig: String,
    repeat_count: u32,
    stale_streak: u32,
    error_streak: u32,
    recent: VecDeque<String>,
}

impl HarnessTracker {
    /// Record a stale-frame abort. Returns `(streak, should_relax)` where `should_relax`
    /// prevents permanent deadlock on animated/video surfaces after repeated aborts.
    pub fn record_stale(&mut self, sig: &str) -> (u32, bool) {
        if self.last_sig == sig {
            self.stale_streak = self.stale_streak.saturating_add(1);
        } else {
            self.last_sig = sig.to_string();
            self.stale_streak = 1;
        }
        (self.stale_streak, self.stale_streak > MAX_STALE_BEFORE_RELAX)
    }

    /// Record a completed tool execution and return an optional bounded recovery hint.
    pub fn record_outcome(&mut self, sig: String, ok: bool, screen_changed: Option<bool>) -> Option<String> {
        self.stale_streak = 0;
        if self.recent.len() >= MAX_RECENT_ACTIONS {
            self.recent.pop_front();
        }
        self.recent.push_back(sig.clone());

        if !ok {
            self.error_streak = self.error_streak.saturating_add(1);
            if self.error_streak >= MAX_ERROR_STREAK {
                return Some("Repeated error — switch approach or tell user in 1 short sentence.".into());
            }
            return None;
        }
        self.error_streak = 0;

        if self.last_sig == sig && screen_changed == Some(false) {
            self.repeat_count = self.repeat_count.saturating_add(1);
        } else {
            self.last_sig = sig;
            self.repeat_count = 1;
        }

        if self.repeat_count >= MAX_REPEAT_NO_CHANGE {
            return Some("No screen change after repeated action — try click_text, zoom_region, drag/scroll, or ask the user.".into());
        }
        None
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn serializes_mutating_tools_only() {
        for t in ["open_app", "click", "click_text", "drag", "scroll", "type_text", "press_key"] {
            assert!(is_serial_tool(t), "expected serial: {t}");
        }
        for t in ["point_at", "draw_annotation", "clear_overlay", "inspect_screen", "delegate_task"] {
            assert!(!is_serial_tool(t), "expected parallel: {t}");
        }
    }

    #[test]
    fn detects_jittered_repeat_and_relaxes_stale_deadlock() {
        let mut h = HarnessTracker::default();
        let s1 = action_signature("click", &json!({ "x": 502, "y": 401 }));
        let s2 = action_signature("click", &json!({ "x": 508, "y": 399 }));
        assert_eq!(s1, s2);

        assert!(h.record_outcome(s1.clone(), true, Some(false)).is_none());
        let hint = h.record_outcome(s2.clone(), true, Some(false));
        assert!(hint.as_deref().is_some_and(|x| x.contains("No screen change")));

        assert_eq!(h.record_stale(&s1), (1, false));
        assert_eq!(h.record_stale(&s1), (2, false));
        assert_eq!(h.record_stale(&s1), (3, true));
    }

    #[test]
    fn flags_error_streak_and_resets_on_success() {
        let mut h = HarnessTracker::default();
        assert!(h.record_outcome("open_app:foo".into(), false, None).is_none());
        let hint = h.record_outcome("open_app:foo".into(), false, None);
        assert!(hint.as_deref().is_some_and(|x| x.contains("Repeated error")));
        assert!(h.record_outcome("open_app:bar".into(), true, Some(true)).is_none());
    }
}
