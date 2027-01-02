//! Spatial grounding enrichment (`A1..H8` cell + nearest neighbor) for AX and VLM elements.

use serde::{Deserialize, Serialize};

use crate::layout::{UiElement, bounds_to_cell};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroundedElement {
    pub id: usize,
    pub kind: String,
    pub label: String,
    pub cell: String,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub neighbor: String,
}

/// Enrich `UiElement` records with `A1..H8` cell and nearest horizontal/vertical neighbor context.
pub fn enrich_elements(elements: &[UiElement], screen_w: u32, screen_h: u32) -> Vec<GroundedElement> {
    elements
        .iter()
        .map(|el| {
            let cx = el.x + (el.w as i32) / 2;
            let cy = el.y + (el.h as i32) / 2;
            let cell = bounds_to_cell(cx, cy, screen_w, screen_h);
            let mut best: Option<(i64, String)> = None;
            for other in elements {
                if other.id == el.id || other.label.is_empty() {
                    continue;
                }
                let ocx = other.x + (other.w as i32) / 2;
                let ocy = other.y + (other.h as i32) / 2;
                let dx = ocx - cx;
                let dy = ocy - cy;
                let dist_sq = (dx as i64) * (dx as i64) + (dy as i64) * (dy as i64);
                if dist_sq == 0 || dist_sq > 260 * 260 {
                    continue;
                }
                let rel = if dx.abs() >= dy.abs() {
                    if dx > 0 { "left of" } else { "right of" }
                } else if dy > 0 {
                    "above"
                } else {
                    "below"
                };
                if best.as_ref().is_none_or(|(d, _)| dist_sq < *d) {
                    let short: String = other.label.chars().take(28).collect();
                    best = Some((dist_sq, format!("{rel} \"{short}\"")));
                }
            }
            GroundedElement {
                id: el.id,
                kind: el.source.clone(),
                label: el.label.clone(),
                cell,
                x: el.x,
                y: el.y,
                w: el.w,
                h: el.h,
                neighbor: best.map(|(_, s)| s).unwrap_or_default(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enriches_cells_and_nearest_neighbors() {
        let elems = vec![
            UiElement { id: 1, label: "Submit Form".into(), x: 10, y: 20, w: 84, h: 16, source: "ax-win-uia".into() },
            UiElement { id: 2, label: "Cancel".into(), x: 140, y: 20, w: 50, h: 16, source: "ax-win-uia".into() },
        ];
        let enriched = enrich_elements(&elems, 1920, 1080);
        assert_eq!(enriched[0].cell, "A1");
        assert!(enriched[0].neighbor.contains("left of \"Cancel\""));
        assert!(enriched[1].neighbor.contains("right of \"Submit Form\""));
    }
}
