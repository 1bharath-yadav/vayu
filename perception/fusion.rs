//! Hybrid Accessibility + Vision fusion engine (Android `uiautomator` XML & Windows UIA JSON).
//!
//! Uses a two-metric asymmetric merge (UFO² / Zylos grounding pattern):
//! - Containment (`IoMin >= 0.75`): suppress duplicate vision box inside an AX node,
//!   enriching empty AX labels with OCR/VLM text while keeping exact AX bounds.
//! - Comparable overlap (`IoU >= 0.50`): keep deterministic AX bounds, merge missing label.
//! - Vision-only promotion (`IoU < 0.20` && `IoMin < 0.40`): append vision element so
//!   WebViews, canvases, games, and unlabeled icons remain clickable.

use serde_json::Value;

use crate::layout::UiElement;

fn xml_attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(unescape_xml(&rest[..end]))
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#10;", " ")
        .replace("&#13;", "")
}

/// Parse Android bounds string `"[x1,y1][x2,y2]"` into `(x, y, w, h)`.
pub fn parse_android_bounds(raw: &str) -> Option<(i32, i32, u32, u32)> {
    let rest = raw.trim().strip_prefix('[')?;
    let (p1, p2) = rest.split_once("][")?;
    let p2 = p2.strip_suffix(']')?;
    let (x1s, y1s) = p1.split_once(',')?;
    let (x2s, y2s) = p2.split_once(',')?;
    let (x1, y1): (i32, i32) = (x1s.trim().parse().ok()?, y1s.trim().parse().ok()?);
    let (x2, y2): (i32, i32) = (x2s.trim().parse().ok()?, y2s.trim().parse().ok()?);
    let w = (x2 - x1).max(0) as u32;
    let h = (y2 - y1).max(0) as u32;
    if w == 0 || h == 0 {
        return None;
    }
    Some((x1, y1, w, h))
}

/// Parse Android `uiautomator dump` XML into grounded `UiElement`s (`source = "ax-android"`).
pub fn parse_android_uiautomator_xml(xml: &str) -> Vec<UiElement> {
    let mut out = Vec::new();
    let mut cursor = xml;
    while let Some(pos) = cursor.find("<node ") {
        let after = &cursor[pos..];
        let Some(end) = after.find('>') else {
            break;
        };
        let tag = &after[..=end];
        cursor = &after[end + 1..];

        let enabled = xml_attr(tag, "enabled").as_deref() != Some("false");
        if !enabled {
            continue;
        }
        let Some((x, y, w, h)) = xml_attr(tag, "bounds").and_then(|b| parse_android_bounds(&b))
        else {
            continue;
        };
        let text = xml_attr(tag, "text").unwrap_or_default().trim().to_string();
        let desc = xml_attr(tag, "content-desc").unwrap_or_default().trim().to_string();
        let clickable = xml_attr(tag, "clickable").as_deref() == Some("true");
        let editable = xml_attr(tag, "editable").as_deref() == Some("true");
        let checkable = xml_attr(tag, "checkable").as_deref() == Some("true");
        let scrollable = xml_attr(tag, "scrollable").as_deref() == Some("true");
        let interactive = clickable || editable || checkable || scrollable;
        let label = if !text.is_empty() { text } else { desc };
        if label.is_empty() && !interactive {
            continue;
        }
        // Skip full-screen invisible layout wrappers with no label.
        if label.is_empty() && !clickable && !editable {
            continue;
        }
        out.push(UiElement {
            id: out.len(),
            label,
            x,
            y,
            w,
            h,
            source: "ax-android".into(),
        });
    }
    // Recover labels on empty clickable containers from a contained text node or identical-bounds overlay
    // without altering bounds or emitting duplicate nodes.
    let texts: Vec<(i32, i32, u32, u32, String)> = out
        .iter()
        .filter(|e| !e.label.is_empty())
        .map(|e| (e.x, e.y, e.w, e.h, e.label.clone()))
        .collect();
    for el in &mut out {
        if !el.label.is_empty() {
            continue;
        }
        let ex2 = el.x + el.w as i32;
        let ey2 = el.y + el.h as i32;
        if let Some((_, _, _, _, exact)) = texts
            .iter()
            .find(|(tx, ty, tw, th, _)| *tx == el.x && *ty == el.y && *tw == el.w && *th == el.h)
        {
            el.label = exact.clone();
            continue;
        }
        let mut contained = texts.iter().filter(|(tx, ty, tw, th, _)| {
            let tx2 = *tx + *tw as i32;
            let ty2 = *ty + *th as i32;
            *tx >= el.x && *ty >= el.y && tx2 <= ex2 && ty2 <= ey2
        });
        if let Some((_, _, _, _, only)) = contained.next()
            && contained.next().is_none()
        {
            el.label = only.clone();
        }
    }
    out
}

/// Parse Windows UI Automation JSON array (`[{"name","x","y","w","h","interactive"}]`).
pub fn parse_windows_uia_json(raw: &str) -> Vec<UiElement> {
    let trimmed = raw.trim();
    let slice = match (trimmed.find('['), trimmed.rfind(']')) {
        (Some(s), Some(e)) if e >= s => &trimmed[s..=e],
        _ => return Vec::new(),
    };
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(slice) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let x = obj.get("x").and_then(Value::as_f64).unwrap_or(0.0).round() as i32;
        let y = obj.get("y").and_then(Value::as_f64).unwrap_or(0.0).round() as i32;
        let w = obj.get("w").and_then(Value::as_f64).unwrap_or(0.0).round().max(0.0) as u32;
        let h = obj.get("h").and_then(Value::as_f64).unwrap_or(0.0).round().max(0.0) as u32;
        if w == 0 || h == 0 {
            continue;
        }
        let label = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let interactive = obj.get("interactive").and_then(Value::as_bool).unwrap_or(false);
        if label.is_empty() && !interactive {
            continue;
        }
        out.push(UiElement {
            id: out.len(),
            label,
            x,
            y,
            w,
            h,
            source: "ax-win-uia".into(),
        });
    }
    out
}

/// Dispatch raw OS accessibility dump `(format, payload)` into `UiElement`s.
pub fn parse_accessibility_payload(format: &str, payload: &str) -> Vec<UiElement> {
    match format {
        "android-xml" => parse_android_uiautomator_xml(payload),
        "windows-uia-json" => parse_windows_uia_json(payload),
        _ => Vec::new(),
    }
}

/// Return true when an AX tree looks blind/sparse (e.g. WebView, game canvas, Electron without tree).
pub fn is_ax_sparse(ax: &[UiElement], screen_w: u32, screen_h: u32) -> bool {
    if ax.len() < 3 {
        return true;
    }
    let total_area = (screen_w as f64) * (screen_h as f64);
    if total_area <= 0.0 {
        return false;
    }
    let labeled_count = ax.iter().filter(|e| !e.label.trim().is_empty()).count();
    if labeled_count < 2 {
        return true;
    }
    let covered: f64 = ax
        .iter()
        .filter(|e| (e.w as f64) * (e.h as f64) < total_area * 0.9)
        .map(|e| (e.w as f64) * (e.h as f64))
        .sum();
    covered / total_area < 0.05
}

fn intersection_area(a: &UiElement, b: &UiElement) -> f64 {
    let x1 = a.x.max(b.x);
    let y1 = a.y.max(b.y);
    let x2 = (a.x + a.w as i32).min(b.x + b.w as i32);
    let y2 = (a.y + a.h as i32).min(b.y + b.h as i32);
    if x2 <= x1 || y2 <= y1 {
        return 0.0;
    }
    ((x2 - x1) as f64) * ((y2 - y1) as f64)
}

fn iou_and_iomin(a: &UiElement, b: &UiElement) -> (f64, f64) {
    let inter = intersection_area(a, b);
    if inter <= 0.0 {
        return (0.0, 0.0);
    }
    let area_a = (a.w as f64) * (a.h as f64);
    let area_b = (b.w as f64) * (b.h as f64);
    let union = area_a + area_b - inter;
    let min_area = area_a.min(area_b).max(1.0);
    (inter / union.max(1.0), inter / min_area)
}

/// Fuse OS accessibility nodes with vision/OCR detections using asymmetric containment + IoU rules.
pub fn merge_ax_and_vision(mut ax: Vec<UiElement>, vision: Vec<UiElement>) -> Vec<UiElement> {
    if ax.is_empty() {
        return vision;
    }
    if vision.is_empty() {
        for (i, el) in ax.iter_mut().enumerate() {
            el.id = i;
        }
        return ax;
    }

    for v in vision {
        let mut suppressed = false;
        for a in &mut ax {
            let (iou, iomin) = iou_and_iomin(a, &v);
            if iomin >= 0.75 || iou >= 0.50 {
                if a.label.trim().is_empty() && !v.label.trim().is_empty() {
                    a.label = v.label.clone();
                }
                suppressed = true;
                break;
            }
            if iou >= 0.20 || iomin >= 0.40 {
                suppressed = true;
            }
        }
        if !suppressed {
            ax.push(v);
        }
    }

    for (i, el) in ax.iter_mut().enumerate() {
        el.id = i;
    }
    ax
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_android_uiautomator_xml_nodes() {
        let xml = r#"<hierarchy rotation="0">
          <node index="0" text="" content-desc="" clickable="false" enabled="true" bounds="[0,0][1220,2712]">
            <node index="1" text="Search" content-desc="" clickable="true" enabled="true" bounds="[40,120][1180,240]" />
            <node index="2" text="" content-desc="Settings" clickable="true" enabled="true" bounds="[1040,120][1160,240]" />
            <node index="3" text="" content-desc="" clickable="true" enabled="true" bounds="[100,400][220,520]" />
            <node index="4" text="Disabled" clickable="true" enabled="false" bounds="[100,600][300,700]" />
          </node>
        </hierarchy>"#;
        let els = parse_android_uiautomator_xml(xml);
        assert_eq!(els.len(), 3);
        assert_eq!(els[0].label, "Search");
        assert_eq!((els[0].x, els[0].y, els[0].w, els[0].h), (40, 120, 1140, 120));
        assert_eq!(els[1].label, "Settings");
        assert_eq!(els[2].label, "");
        assert_eq!(els[0].source, "ax-android");
    }

    #[test]
    fn recovers_wrapped_child_label_on_empty_android_container() {
        let xml = r#"
<hierarchy>
  <node text="" content-desc="" clickable="true" enabled="true" bounds="[0,100][500,200]" />
  <node text="Wi-Fi" content-desc="" clickable="false" enabled="true" bounds="[40,120][200,180]" />
</hierarchy>"#;
        let els = parse_android_uiautomator_xml(xml);
        assert_eq!(els.len(), 2);
        assert_eq!(els[0].label, "Wi-Fi");
        assert_eq!((els[0].x, els[0].y, els[0].w, els[0].h), (0, 100, 500, 100));
    }

    #[test]
    fn parses_windows_uia_json() {
        let raw = r#"[{"name":"File","x":10,"y":20,"w":60,"h":24,"interactive":true},{"name":"","x":0,"y":0,"w":0,"h":0}]"#;
        let els = parse_windows_uia_json(raw);
        assert_eq!(els.len(), 1);
        assert_eq!(els[0].label, "File");
        assert_eq!(els[0].source, "ax-win-uia");
    }

    #[test]
    fn merges_ax_and_vision_with_asymmetric_containment_and_promotion() {
        let ax = vec![
            UiElement { id: 0, label: "".into(), x: 100, y: 100, w: 300, h: 100, source: "ax-android".into() },
            UiElement { id: 1, label: "Save".into(), x: 100, y: 300, w: 120, h: 60, source: "ax-android".into() },
        ];
        let vision = vec![
            // Contained inside AX[0]: suppresses duplicate and fills missing label.
            UiElement { id: 0, label: "Submit".into(), x: 150, y: 125, w: 120, h: 40, source: "llama-mtmd-vlm".into() },
            // High IoU duplicate of AX[1]: keeps AX box and label.
            UiElement { id: 1, label: "Sav".into(), x: 102, y: 302, w: 118, h: 58, source: "llama-mtmd-vlm".into() },
            // Disjoint canvas element: promoted.
            UiElement { id: 2, label: "Play".into(), x: 600, y: 800, w: 100, h: 100, source: "llama-mtmd-vlm".into() },
        ];
        let merged = merge_ax_and_vision(ax, vision);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0].label, "Submit");
        assert_eq!((merged[0].x, merged[0].w), (100, 300));
        assert_eq!(merged[1].label, "Save");
        assert_eq!(merged[2].label, "Play");
        assert_eq!(merged[2].source, "llama-mtmd-vlm");
    }

    #[test]
    fn detects_sparse_ax_trees() {
        let sparse = vec![UiElement { id: 0, label: "Only".into(), x: 0, y: 0, w: 10, h: 10, source: "ax-android".into() }];
        assert!(is_ax_sparse(&sparse, 1080, 2400));
        let dense = vec![
            UiElement { id: 0, label: "A".into(), x: 0, y: 0, w: 500, h: 200, source: "ax-android".into() },
            UiElement { id: 1, label: "B".into(), x: 0, y: 220, w: 500, h: 200, source: "ax-android".into() },
            UiElement { id: 2, label: "C".into(), x: 0, y: 440, w: 500, h: 200, source: "ax-android".into() },
        ];
        assert!(!is_ax_sparse(&dense, 1080, 2400));
    }
}
