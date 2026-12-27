//! Adaptive cross-platform UI abstractions: `WindowSizeClass`, `PlatformCapabilities`,
//! and `UiMetrics` computed once per frame so views never scatter `#[cfg(target_os = "android")]`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSizeClass {
    /// Phones in portrait (`< 600 dp`).
    Compact,
    /// Foldables / small tablets (`600..840 dp`).
    Medium,
    /// Desktop / landscape tablet (`>= 840 dp`).
    Expanded,
}

impl WindowSizeClass {
    pub fn from_width(width: f32) -> Self {
        if width <= 0.0 || width >= 840.0 {
            Self::Expanded
        } else if width >= 600.0 {
            Self::Medium
        } else {
            Self::Compact
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformCapabilities {
    pub system_tray: bool,
    pub keyboard_shortcuts: bool,
    pub desktop_overlay_hud: bool,
    pub android_floating_bubble: bool,
    pub touch_primary: bool,
}

impl PlatformCapabilities {
    pub const fn current() -> Self {
        #[cfg(target_os = "android")]
        {
            Self {
                system_tray: false,
                keyboard_shortcuts: false,
                desktop_overlay_hud: false,
                android_floating_bubble: true,
                touch_primary: true,
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            Self {
                system_tray: true,
                keyboard_shortcuts: true,
                desktop_overlay_hud: true,
                android_floating_bubble: false,
                touch_primary: false,
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiMetrics {
    pub min_tap_height: f32,
    pub outer_pad: f32,
    pub segmented_full_width: bool,
    pub use_single_pane_settings: bool,
    pub show_shortcut_hints: bool,
}

impl UiMetrics {
    pub fn for_context(size_class: WindowSizeClass, caps: PlatformCapabilities) -> Self {
        let compact = size_class == WindowSizeClass::Compact;
        let touch = caps.touch_primary || compact;
        Self {
            min_tap_height: if touch { 48.0 } else { 34.0 },
            outer_pad: if compact { 16.0 } else { 28.0 },
            segmented_full_width: compact,
            use_single_pane_settings: compact,
            show_shortcut_hints: caps.keyboard_shortcuts && !caps.touch_primary,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiContext {
    pub size_class: WindowSizeClass,
    pub caps: PlatformCapabilities,
    pub metrics: UiMetrics,
}

impl UiContext {
    pub fn from_width(width: f32) -> Self {
        let size_class = WindowSizeClass::from_width(width);
        let caps = PlatformCapabilities::current();
        let metrics = UiMetrics::for_context(size_class, caps);
        Self { size_class, caps, metrics }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_class_thresholds_match_m3_breakpoints() {
        assert_eq!(WindowSizeClass::from_width(390.0), WindowSizeClass::Compact);
        assert_eq!(WindowSizeClass::from_width(599.9), WindowSizeClass::Compact);
        assert_eq!(WindowSizeClass::from_width(600.0), WindowSizeClass::Medium);
        assert_eq!(WindowSizeClass::from_width(839.9), WindowSizeClass::Medium);
        assert_eq!(WindowSizeClass::from_width(840.0), WindowSizeClass::Expanded);
        assert_eq!(WindowSizeClass::from_width(0.0), WindowSizeClass::Expanded);
    }

    #[test]
    fn compact_touch_metrics_use_single_pane_and_48dp_targets() {
        let caps = PlatformCapabilities {
            system_tray: false,
            keyboard_shortcuts: false,
            desktop_overlay_hud: false,
            android_floating_bubble: true,
            touch_primary: true,
        };
        let m = UiMetrics::for_context(WindowSizeClass::Compact, caps);
        assert_eq!(m.min_tap_height, 48.0);
        assert_eq!(m.outer_pad, 16.0);
        assert!(m.use_single_pane_settings);
        assert!(m.segmented_full_width);
        assert!(!m.show_shortcut_hints);
    }

    #[test]
    fn expanded_desktop_metrics_keep_two_pane_and_shortcuts() {
        let caps = PlatformCapabilities {
            system_tray: true,
            keyboard_shortcuts: true,
            desktop_overlay_hud: true,
            android_floating_bubble: false,
            touch_primary: false,
        };
        let m = UiMetrics::for_context(WindowSizeClass::Expanded, caps);
        assert_eq!(m.min_tap_height, 34.0);
        assert!(!m.use_single_pane_settings);
        assert!(!m.segmented_full_width);
        assert!(m.show_shortcut_hints);
    }
}
