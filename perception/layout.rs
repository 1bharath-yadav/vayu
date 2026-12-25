//! Spatial UI layout helpers: A1..H8 grid mapping, ASCII map rendering, and model lookup.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vayu_core::{Result, VayuError};

const GRID_DIM: u64 = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiElement {
    pub id: usize,
    pub label: String,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub source: String,
}

/// Convert an `A1..H8` chess-grid cell (A1 top-left, case-insensitive) to `(x, y, w, h)`.
pub fn cell_to_bounds(cell: &str, screen_w: u32, screen_h: u32) -> Result<(i32, i32, u32, u32)> {
    if screen_w == 0 || screen_h == 0 {
        return Err(VayuError::InvalidArgs("screen dimensions must be > 0".into()));
    }
    let trimmed = cell.trim();
    let bytes = trimmed.as_bytes();
    if bytes.len() != 2 {
        return Err(VayuError::InvalidArgs(format!(
            "invalid grid cell '{cell}': expected A1..H8"
        )));
    }
    let col = match bytes[0].to_ascii_uppercase() {
        c @ b'A'..=b'H' => (c - b'A') as u64,
        _ => {
            return Err(VayuError::InvalidArgs(format!(
                "invalid grid column in '{cell}': expected A..H"
            )));
        }
    };
    let row = match bytes[1] {
        r @ b'1'..=b'8' => (r - b'1') as u64,
        _ => {
            return Err(VayuError::InvalidArgs(format!(
                "invalid grid row in '{cell}': expected 1..8"
            )));
        }
    };

    let sw = screen_w as u64;
    let sh = screen_h as u64;
    let x0 = (col * sw) / GRID_DIM;
    let x1 = ((col + 1) * sw) / GRID_DIM;
    let y0 = (row * sh) / GRID_DIM;
    let y1 = ((row + 1) * sh) / GRID_DIM;

    Ok((x0 as i32, y0 as i32, (x1 - x0) as u32, (y1 - y0) as u32))
}

/// Map a screen coordinate `(x, y)` to its containing `A1..H8` cell (clamped to bounds).
pub fn bounds_to_cell(x: i32, y: i32, screen_w: u32, screen_h: u32) -> String {
    if screen_w == 0 || screen_h == 0 {
        return "A1".into();
    }
    let cx = x.clamp(0, screen_w.saturating_sub(1) as i32) as u64;
    let cy = y.clamp(0, screen_h.saturating_sub(1) as i32) as u64;
    let col = ((cx * GRID_DIM) / (screen_w as u64)).min(GRID_DIM - 1) as u8;
    let row = ((cy * GRID_DIM) / (screen_h as u64)).min(GRID_DIM - 1) as u8;
    format!("{}{}", (b'A' + col) as char, row + 1)
}

/// Render a compact ASCII box/label map of UI elements with `A..H` column headers.
pub fn render_ascii_map(
    elements: &[UiElement],
    screen_w: u32,
    screen_h: u32,
    cols: usize,
    rows: usize,
) -> String {
    if cols == 0 || rows == 0 || screen_w == 0 || screen_h == 0 {
        return "  A B C D E F G H\n(empty)".into();
    }

    let mut grid = vec![vec!['.'; cols]; rows];
    let sw = screen_w as f64;
    let sh = screen_h as f64;

    for el in elements {
        let x0 = ((el.x.max(0) as f64) / sw * cols as f64).floor() as usize;
        let y0 = ((el.y.max(0) as f64) / sh * rows as f64).floor() as usize;
        let x_end = (el.x as i64 + el.w as i64).max(0) as f64 / sw * cols as f64;
        let y_end = (el.y as i64 + el.h as i64).max(0) as f64 / sh * rows as f64;
        let x1 = (x_end.ceil() as usize).saturating_sub(1).max(x0).min(cols - 1);
        let y1 = (y_end.ceil() as usize).saturating_sub(1).max(y0).min(rows - 1);
        if x0 >= cols || y0 >= rows {
            continue;
        }

        if x0 == x1 && y0 == y1 {
            grid[y0][x0] = '#';
        } else {
            for c in x0..=x1 {
                grid[y0][c] = '-';
                grid[y1][c] = '-';
            }
            for r in y0..=y1 {
                grid[r][x0] = '|';
                grid[r][x1] = '|';
            }
            grid[y0][x0] = '+';
            grid[y0][x1] = '+';
            grid[y1][x0] = '+';
            grid[y1][x1] = '+';
        }

        let tag = if el.label.trim().is_empty() {
            format!("[{}]", el.id)
        } else {
            format!("[{}] {}", el.id, el.label.trim())
        };
        let label_start = if x1 > x0 { x0 + 1 } else { x0 };
        let label_end = if x1 > x0 { x1 } else { x1 + 1 };
        let mut cx = label_start;
        for ch in tag.chars() {
            if cx >= label_end || cx >= cols {
                break;
            }
            grid[y0][cx] = ch;
            cx += 1;
        }
    }

    let mut header = vec![' '; cols];
    for c in 0..8usize {
        let pos = ((c * cols) + cols / 2) / 8;
        if pos < cols {
            header[pos] = (b'A' + c as u8) as char;
        }
    }

    let mut out = String::new();
    out.push_str("  ");
    for ch in header {
        out.push(ch);
    }
    out.push('\n');

    let mut last_row_label = 0usize;
    for (r, line) in grid.iter().enumerate() {
        let row_num = ((r * 8) / rows) + 1;
        if row_num != last_row_label {
            out.push_str(&format!("{row_num} "));
            last_row_label = row_num;
        } else {
            out.push_str("  ");
        }
        for &ch in line {
            out.push(ch);
        }
        out.push('\n');
    }

    if elements.is_empty() {
        out.push_str("(empty)");
    } else {
        for (i, el) in elements.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            let cx = el.x.saturating_add((el.w / 2) as i32);
            let cy = el.y.saturating_add((el.h / 2) as i32);
            let cell = bounds_to_cell(cx, cy, screen_w, screen_h);
            out.push_str(&format!(
                "[{}] {} @{cell} ({},{} {}x{})",
                el.id,
                el.label.trim(),
                el.x,
                el.y,
                el.w,
                el.h
            ));
        }
    }
    out
}

/// Resolve a model directory/file name from Vayu or Omarchy Automation local share dirs.
pub fn resolve_model_path(name: &str) -> Option<PathBuf> {
    let mut roots = Vec::with_capacity(2);
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
        let base = PathBuf::from(xdg);
        roots.push(base.join("vayu").join("models"));
        roots.push(base.join("omarchy-automation").join("models"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let base = PathBuf::from(home).join(".local").join("share");
        let vayu_dir = base.join("vayu").join("models");
        let oa_dir = base.join("omarchy-automation").join("models");
        if !roots.contains(&vayu_dir) {
            roots.push(vayu_dir);
        }
        if !roots.contains(&oa_dir) {
            roots.push(oa_dir);
        }
    }
    resolve_model_path_in(name, &roots)
}

fn resolve_model_path_in(name: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed == "."
        || trimmed == ".."
    {
        return None;
    }
    let rel = Path::new(trimmed);
    for root in roots {
        let candidate = root.join(rel);
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_bounds_a1_h8_and_case_insensitive() {
        assert_eq!(cell_to_bounds("A1", 1920, 1080).unwrap(), (0, 0, 240, 135));
        assert_eq!(cell_to_bounds("h8", 1920, 1080).unwrap(), (1680, 945, 240, 135));
        assert_eq!(cell_to_bounds(" d4 ", 1600, 800).unwrap(), (600, 300, 200, 100));

        // Non-multiple dimensions partition cleanly without gaps.
        let mut total_w = 0u32;
        for c in b'A'..=b'H' {
            let cell = format!("{}1", c as char);
            let (x, _, w, _) = cell_to_bounds(&cell, 1366, 768).unwrap();
            assert_eq!(x as u32, total_w);
            total_w += w;
        }
        assert_eq!(total_w, 1366);
    }

    #[test]
    fn invalid_cell_rejection() {
        for bad in ["", "A", "A0", "A9", "I1", "Z5", "AA1", "1A"] {
            assert!(cell_to_bounds(bad, 1920, 1080).is_err(), "expected err for {bad}");
        }
        assert!(cell_to_bounds("A1", 0, 1080).is_err());
        assert!(cell_to_bounds("A1", 1920, 0).is_err());
    }

    #[test]
    fn bounds_to_cell_roundtrip_and_clamping() {
        assert_eq!(bounds_to_cell(-50, -10, 1920, 1080), "A1");
        assert_eq!(bounds_to_cell(9999, 9999, 1920, 1080), "H8");
        assert_eq!(bounds_to_cell(0, 0, 0, 0), "A1");
        for row in 1..=8 {
            for col in b'A'..=b'H' {
                let cell = format!("{}{row}", col as char);
                let (x, y, w, h) = cell_to_bounds(&cell, 1920, 1080).unwrap();
                assert_eq!(bounds_to_cell(x + (w / 2) as i32, y + (h / 2) as i32, 1920, 1080), cell);
            }
        }
    }

    #[test]
    fn ascii_map_renders_headers_and_elements() {
        let els = vec![
            UiElement {
                id: 1,
                label: "Save".into(),
                x: 100,
                y: 100,
                w: 300,
                h: 200,
                source: "ocr".into(),
            },
            UiElement {
                id: 2,
                label: "OK".into(),
                x: 1500,
                y: 800,
                w: 200,
                h: 150,
                source: "a11y".into(),
            },
        ];
        let map = render_ascii_map(&els, 1920, 1080, 40, 12);
        let first_line = map.lines().next().unwrap();
        assert!(first_line.contains('A') && first_line.contains('H'));
        assert!(map.contains("[1] Save"));
        assert!(map.contains("[2] OK"));
        assert!(map.contains('@'));

        let empty = render_ascii_map(&[], 1920, 1080, 16, 8);
        assert!(empty.contains('A') && empty.contains("(empty)"));
    }

    #[test]
    fn resolve_model_path_prefers_vayu_then_fallback() {
        let base = std::env::temp_dir().join(format!("vayu-model-test-{}", std::process::id()));
        let vayu_dir = base.join("vayu");
        let oa_dir = base.join("oa");
        std::fs::create_dir_all(vayu_dir.join("m1")).unwrap();
        std::fs::create_dir_all(oa_dir.join("m1")).unwrap();
        std::fs::create_dir_all(oa_dir.join("m2")).unwrap();

        let roots = vec![vayu_dir.clone(), oa_dir.clone()];
        assert_eq!(resolve_model_path_in("m1", &roots), Some(vayu_dir.join("m1")));
        assert_eq!(resolve_model_path_in("m2", &roots), Some(oa_dir.join("m2")));
        assert_eq!(resolve_model_path_in("missing", &roots), None);
        assert_eq!(resolve_model_path_in("../etc", &roots), None);
        assert_eq!(resolve_model_path_in("a/b", &roots), None);

        let _ = std::fs::remove_dir_all(&base);
    }
}
