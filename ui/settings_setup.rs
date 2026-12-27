//! Settings → Setup view reusing the exact initial Curated Setup screen from `onboarding.rs`.

use rune::El;

use crate::state::DesktopState;

pub fn render_setup(s: &DesktopState) -> El {
    crate::onboarding::render_curated_setup_body(s, true)
}
