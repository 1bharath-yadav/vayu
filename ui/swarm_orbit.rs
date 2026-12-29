//! Lightweight static, zoomable, auto-fitting Swarm pipeline board.
//! - Centered `MAIN GOAL` box with straight pixel-exact pipeline connectors above and below.
//! - Agent brand icons (no agent name text, no yellow dot).
//! - Strictly scoped to the active session; never shows background workers from other sessions.

use std::collections::HashMap;

use rune::{Color, El, ScrollSpec, col, el, icon, row};

use crate::icons::agent_icon;
use crate::rpc::RpcCmd;
use crate::state::DesktopState;
use crate::swarm_view::WorkerNode;
use crate::theme::{
    accent, border, green, lbl, lbl_b, muted, red, section_label, surface, surface_alt, text_col,
    white,
};

pub const PULSE_LIFE_SEC: f64 = 1.6;

fn srgb(r: u8, g: u8, b: u8) -> Color {
    let ch = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    Color { r: ch(r), g: ch(g), b: ch(b), a: 1.0 }
}

fn is_hub_id(id: &str) -> bool {
    matches!(id.trim().to_ascii_lowercase().as_str(), "" | "firstmate" | "parent" | "main" | "orchestrator")
}

fn is_live_worker(w: &WorkerNode) -> bool {
    !w.stalled && matches!(w.status.as_str(), "working" | "running")
}

fn pulse_color(from: &str, to: &str) -> Color {
    let fh = is_hub_id(from);
    let th = is_hub_id(to);
    if fh && !th {
        srgb(94, 200, 248) // Cyan: orchestrator -> subagent
    } else if th && !fh {
        srgb(76, 175, 130) // Emerald: subagent -> orchestrator
    } else {
        srgb(229, 169, 76) // Gold: peer <-> peer
    }
}

/// Maps active worker IDs (and `"__hub__"` for MAIN GOAL) to `(color, jump_progress_0_to_1, to_hub)`.
fn active_pulse_map(s: &DesktopState) -> HashMap<String, (Color, f32, bool)> {
    let live_ids: HashMap<&str, bool> = s.workers.iter().map(|w| (w.id.as_str(), is_live_worker(w))).collect();
    let ok = |id: &str| is_hub_id(id) || live_ids.get(id).copied().unwrap_or(false);
    let mut map = HashMap::new();
    for p in &s.pulses {
        let age = (s.now - p.started_at).max(0.0);
        if age >= PULSE_LIFE_SEC || !ok(&p.from) || !ok(&p.to) {
            continue;
        }
        let col = pulse_color(&p.from, &p.to);
        let t = ((age * 2.1) % 1.0) as f32;
        let to_hub = is_hub_id(&p.to);
        if !is_hub_id(&p.from) {
            map.insert(p.from.clone(), (col, t, to_hub));
        }
        if !is_hub_id(&p.to) {
            map.insert(p.to.clone(), (col, t, to_hub));
        }
        if is_hub_id(&p.from) || is_hub_id(&p.to) {
            map.insert("__hub__".into(), (col, t, to_hub));
        }
    }
    map
}

pub fn has_live_pulse(s: &DesktopState) -> bool {
    !active_pulse_map(s).is_empty()
}

fn worker_status_label(w: &WorkerNode) -> &str {
    if w.stalled {
        "stalled"
    } else if w.status.trim().is_empty() {
        "idle"
    } else {
        w.status.as_str()
    }
}

fn worker_border_color(status: &str) -> rune::Color {
    match status {
        "working" | "running" => green().alpha(0.65),
        "error" => red().alpha(0.65),
        _ => border(),
    }
}

fn worker_status_text_color(status: &str) -> rune::Color {
    match status {
        "working" | "running" => green(),
        "error" => red(),
        _ => muted(),
    }
}

fn pipeline_cols(count: usize, win_w: f32) -> usize {
    if win_w >= 960.0 {
        if count > 9 { 4 } else if count > 4 { 3 } else { 2 }
    } else if count > 6 {
        3
    } else {
        2
    }
}

fn compute_board_scale(count: usize, cols: usize, win_h: f32, user_zoom: f32) -> f32 {
    if count == 0 {
        return user_zoom.clamp(0.7, 1.5);
    }
    let top = count / 2;
    let bot = count - top;
    let top_rows = top.div_ceil(cols);
    let bot_rows = bot.div_ceil(cols);
    let total_rows = top_rows + bot_rows;
    // Estimate unscaled board height (cards + stems + center MAIN GOAL box + margins).
    let est_h = 84.0 + total_rows as f32 * 58.0 + (top_rows.saturating_sub(1) + bot_rows.saturating_sub(1)) as f32 * 8.0 + 36.0;
    let avail_h = if win_h > 0.0 {
        (win_h - 290.0).max(220.0)
    } else {
        460.0
    };
    let fit = (avail_h / est_h).clamp(0.58, 1.0);
    (fit * user_zoom).clamp(0.50, 1.65)
}

fn main_goal_text(s: &DesktopState) -> String {
    let title = s.active_session_title.trim();
    if !title.is_empty() && title != "New chat" {
        return title.to_string();
    }
    if s.focused_worker.is_none()
        && let Some(first_user) = s.messages.iter().find(|m| m.from_user && !m.text.trim().is_empty())
    {
        let single = first_user.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let count = single.chars().count();
        if count <= 72 {
            return single;
        }
        let head: String = single.chars().take(69).collect();
        return format!("{head}…");
    }
    "Main goal".into()
}

fn truncate_id(id: &str, max_chars: usize) -> String {
    let count = id.chars().count();
    if count <= max_chars {
        id.to_string()
    } else {
        let head: String = id.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}…")
    }
}

fn render_stem(stem_h: f32, line_col: Color, pulse: Option<(Color, f32, bool)>, toward_hub_down: bool) -> El {
    let Some((pc, t, to_hub)) = pulse else {
        return el().w(1.5).h(stem_h).fill(line_col);
    };
    let moving_down = if toward_hub_down { to_hub } else { !to_hub };
    let y = if moving_down { t * (stem_h - 4.0).max(0.0) } else { (1.0 - t) * (stem_h - 4.0).max(0.0) };
    el().w(10.0)
        .h(stem_h)
        .child(el().pin(Some(4.25), Some(0.0), None, None).w(1.5).h(stem_h).fill(pc.alpha(0.75)))
        .child(el().pin(Some(2.0), Some(y), None, None).size(6.0, 6.0).radius(999.0).fill(pc))
}

fn render_worker_rect(
    w: &WorkerNode,
    is_selected: bool,
    scale: f32,
    cols: usize,
    pulse: Option<(Color, f32, bool)>,
) -> El {
    let st_lbl = worker_status_label(w);
    let bcol = if let Some((pc, _, _)) = pulse {
        pc
    } else if is_selected {
        accent()
    } else {
        worker_border_color(st_lbl)
    };
    let tcol = if let Some((pc, _, _)) = pulse { pc } else { worker_status_text_color(st_lbl) };
    let px = (8.0 * scale).clamp(5.0, 12.0);
    let py = (6.0 * scale).clamp(4.0, 10.0);
    let icon_sz = (14.0 * scale).clamp(11.0, 18.0);
    let title_sz = (11.5 * scale).clamp(8.5, 13.5);
    let sub_sz = (10.0 * scale).clamp(7.5, 11.5);
    let max_chars = if cols >= 3 && scale < 0.85 { 9 } else if cols >= 3 { 12 } else { 18 };
    let w_click = w.clone();

    col()
        .key(format!("board-worker-{}", w.id))
        .role("button")
        .w_full()
        .min_w(0.0)
        .px(px)
        .py(py)
        .gap((2.0 * scale).max(1.0))
        .radius((8.0 * scale).clamp(5.0, 10.0))
        .fill(surface())
        .border(if is_selected || pulse.is_some() { 1.6 } else { 1.0 }, bcol)
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .center_y()
                .gap((5.0 * scale).max(3.0))
                .child(icon(agent_icon(&w.agent), icon_sz))
                .child(lbl_b(truncate_id(&w.id, max_chars), title_sz, white()).grow(1.0).min_w(0.0))
                .child(if let Some((pc, _, _)) = pulse {
                    lbl_b("⚡", (10.5 * scale).clamp(8.5, 12.5), pc)
                } else {
                    el()
                }),
        )
        .child(lbl(st_lbl.to_string(), sub_sz, tcol))
        .on_press(move |st: &mut DesktopState| {
            st.focused_worker = Some(w_click.clone());
            st.worker_peek_text.clear();
            st.worker_peek_loading = true;
            st.messages.clear();
            st.chat_mode = "chat".into();
            st.send_rpc(RpcCmd::OpenSwarmWorker { id: w_click.id.clone() });
        })
}

fn render_branch_row(
    chunk: &[WorkerNode],
    cols: usize,
    stem_top: bool,
    focused_id: Option<&str>,
    scale: f32,
    pulse_map: &HashMap<String, (Color, f32, bool)>,
) -> El {
    let line_col = border();
    let count = chunk.len();
    let stem_h = (10.0 * scale).clamp(6.0, 14.0);
    let gap_x = (3.0 * scale).clamp(2.0, 5.0);
    let max_card_w = if cols >= 4 { 210.0 } else if cols == 3 { 240.0 } else { 260.0 } * scale.max(0.85);
    if count == 0 {
        return el();
    }
    if count == 1 {
        let w = &chunk[0];
        let p = pulse_map.get(&w.id).copied();
        return row()
            .w_full()
            .center()
            .child(
                col()
                    .w(max_card_w.min(220.0))
                    .center()
                    .child(if stem_top { render_stem(stem_h, line_col, p, false) } else { el() })
                    .child(render_worker_rect(w, focused_id == Some(w.id.as_str()), scale, cols, p))
                    .child(if !stem_top { render_stem(stem_h, line_col, p, true) } else { el() }),
            );
    }

    let mut r = row().w_full().center().gap(0.0);
    for (i, w) in chunk.iter().enumerate() {
        let selected = focused_id == Some(w.id.as_str());
        let p = pulse_map.get(&w.id).copied();
        let show_left = i > 0;
        let show_right = i + 1 < count;
        let bar_col = p.map(|(c, _, _)| c.alpha(0.75)).unwrap_or(line_col);
        let h_bar = row()
            .w_full()
            .h(1.5)
            .child(el().grow(1.0).h(1.5).fill(if show_left { bar_col } else { line_col.alpha(0.0) }))
            .child(el().w(1.5).h(1.5).fill(bar_col))
            .child(el().grow(1.0).h(1.5).fill(if show_right { bar_col } else { line_col.alpha(0.0) }));
        let stem = render_stem(stem_h, line_col, p, !stem_top);
        let card = el().w_full().px(gap_x).child(render_worker_rect(w, selected, scale, cols, p));

        let cell = if stem_top {
            col().grow(1.0).min_w(0.0).max_w(max_card_w).center().child(h_bar).child(stem).child(card)
        } else {
            col().grow(1.0).min_w(0.0).max_w(max_card_w).center().child(card).child(stem).child(h_bar)
        };
        r = r.child(cell);
    }
    r
}

fn split_balanced(workers: &[WorkerNode]) -> (&[WorkerNode], &[WorkerNode]) {
    workers.split_at(workers.len() / 2)
}

/// Static, zoomable, auto-fitting center-out pipeline board scoped strictly to the active session.
pub fn render_swarm_orbit(s: &DesktopState, win_w: f32, win_h: f32) -> El {
    let side_pad = if win_w > 0.0 && win_w < 600.0 { 10.0 } else { 20.0 };
    let line_col = border();
    let focused_id = s.focused_worker.as_ref().map(|w| w.id.as_str());

    if s.workers.is_empty() {
        let goal_box = col()
            .key("swarm-goal-box")
            .role("button")
            .w_full()
            .max_w(if win_w > 0.0 && win_w < 600.0 { 260.0 } else { 360.0 })
            .px(14.0)
            .py(11.0)
            .gap(3.0)
            .radius(10.0)
            .fill(surface_alt())
            .border(1.4, accent().alpha(0.8))
            .center()
            .child(section_label("MAIN GOAL"))
            .child(lbl_b(main_goal_text(s), 13.0, white()).wrap())
            .on_press(|st: &mut DesktopState| {
                st.focused_worker = None;
                st.chat_mode = "chat".into();
            });
        return col()
            .w_full()
            .grow(1.0)
            .px(side_pad)
            .center()
            .gap(12.0)
            .child(goal_box)
            .child(lbl("No swarm in this session.", 12.5, muted()));
    }

    let cols = pipeline_cols(s.workers.len(), win_w);
    let scale = compute_board_scale(s.workers.len(), cols, win_h, s.swarm_zoom);
    let pulse_map = active_pulse_map(s);
    let hub_pulse = pulse_map.get("__hub__").copied();
    let active_cnt = s.workers.iter().filter(|w| !w.stalled && matches!(w.status.as_str(), "working" | "running")).count();
    let stalled_cnt = s.workers.iter().filter(|w| w.stalled || w.status == "stalled" || w.status == "blocked").count();
    let summary_txt = if active_cnt > 0 && stalled_cnt > 0 {
        format!("{} agents · {} active · {} stalled", s.workers.len(), active_cnt, stalled_cnt)
    } else if active_cnt > 0 {
        format!("{} agents · {} active", s.workers.len(), active_cnt)
    } else if stalled_cnt > 0 {
        format!("{} agents · {} stalled", s.workers.len(), stalled_cnt)
    } else {
        format!("{} agents", s.workers.len())
    };
    let zoom_lbl = if (s.swarm_zoom - 1.0).abs() < 0.01 {
        "Fit".to_string()
    } else {
        format!("{}%", (s.swarm_zoom * 100.0).round() as i32)
    };

    let header_strip = row()
        .w_full()
        .max_w(860.0)
        .px(side_pad)
        .py(6.0)
        .center_y()
        .gap(8.0)
        .child(lbl_b(summary_txt, 11.8, text_col()).grow(1.0).min_w(0.0))
        .child(
            row()
                .center_y()
                .gap(2.0)
                .padding(2.0)
                .radius(999.0)
                .fill(surface())
                .border(1.0, border())
                .child(
                    el().key("swarm-zoom-out").role("button").px(8.0).py(2.0).radius(999.0)
                        .child(lbl_b("−", 12.0, text_col()))
                        .on_press(|st: &mut DesktopState| {
                            st.swarm_zoom = (st.swarm_zoom - 0.2).clamp(0.6, 1.8);
                        }),
                )
                .child(
                    el().key("swarm-zoom-fit").role("button").px(7.0).py(2.0).radius(999.0).fill(surface_alt())
                        .child(lbl_b(zoom_lbl, 10.6, muted()))
                        .on_press(|st: &mut DesktopState| {
                            st.swarm_zoom = 1.0;
                        }),
                )
                .child(
                    el().key("swarm-zoom-in").role("button").px(8.0).py(2.0).radius(999.0)
                        .child(lbl_b("+", 12.0, text_col()))
                        .on_press(|st: &mut DesktopState| {
                            st.swarm_zoom = (st.swarm_zoom + 0.2).clamp(0.6, 1.8);
                        }),
                ),
        );

    let goal_box = col()
        .key("swarm-goal-box")
        .role("button")
        .w_full()
        .max_w((if win_w > 0.0 && win_w < 600.0 { 250.0 } else { 360.0 } * scale).clamp(170.0, 420.0))
        .px((14.0 * scale).clamp(9.0, 18.0))
        .py((10.0 * scale).clamp(6.0, 13.0))
        .gap(2.0)
        .radius((10.0 * scale).clamp(7.0, 12.0))
        .fill(surface_alt())
        .border(if hub_pulse.is_some() { 1.8 } else { 1.4 }, hub_pulse.map(|(c, _, _)| c).unwrap_or_else(|| accent().alpha(0.85)))
        .center()
        .child(
            row().gap(5.0).center_y()
                .child(section_label("MAIN GOAL"))
                .child(if let Some((pc, _, _)) = hub_pulse {
                    lbl_b("⚡", 10.5, pc)
                } else {
                    el()
                }),
        )
        .child(lbl_b(main_goal_text(s), (12.8 * scale).clamp(10.0, 14.5), white()).wrap())
        .on_press(|st: &mut DesktopState| {
            st.focused_worker = None;
            st.chat_mode = "chat".into();
        });

    let trunk_h = (12.0 * scale).clamp(7.0, 16.0);
    let row_gap = (8.0 * scale).clamp(4.0, 12.0);
    let (top_workers, bot_workers) = split_balanced(&s.workers);
    let mut board = col().w_full().max_w(860.0).center();

    if !top_workers.is_empty() {
        let top_chunks: Vec<&[WorkerNode]> = top_workers.chunks(cols).collect();
        for (ri, chunk) in top_chunks.iter().enumerate() {
            board = board.child(render_branch_row(chunk, cols, false, focused_id, scale, &pulse_map));
            if ri + 1 < top_chunks.len() {
                board = board.child(el().w(1.5).h(row_gap).fill(line_col));
            }
        }
        board = board.child(render_stem(trunk_h, line_col, hub_pulse, true));
    }

    board = board.child(goal_box);

    if !bot_workers.is_empty() {
        board = board.child(render_stem(trunk_h, line_col, hub_pulse, false));
        let bot_chunks: Vec<&[WorkerNode]> = bot_workers.chunks(cols).collect();
        for (ri, chunk) in bot_chunks.iter().enumerate() {
            board = board.child(render_branch_row(chunk, cols, true, focused_id, scale, &pulse_map));
            if ri + 1 < bot_chunks.len() {
                board = board.child(el().w(1.5).h(row_gap).fill(line_col));
            }
        }
    }

    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(row().w_full().center().child(header_strip))
        .child(
            col()
                .key("swarm-board-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    col()
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .px(side_pad)
                        .py(6.0)
                        .center()
                        .gap(6.0)
                        .child(board)
                        .child(lbl("Tap any box to open its chat", 10.6, muted())),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, stalled: bool) -> WorkerNode {
        WorkerNode {
            id: id.into(),
            agent: "opencode".into(),
            status: if stalled { "stalled".into() } else { "working".into() },
            session_id: String::new(),
            parent_id: String::new(),
            task: String::new(),
            stalled,
        }
    }

    #[test]
    fn board_auto_fits_dense_swarms_and_splits_around_center() {
        let ws: Vec<_> = (0..15).map(|i| mk(&format!("w{i}"), i % 2 == 0)).collect();
        let (top, bot) = split_balanced(&ws);
        assert_eq!(top.len(), 7);
        assert_eq!(bot.len(), 8);
        assert_eq!(pipeline_cols(15, 400.0), 3);
        assert_eq!(pipeline_cols(15, 1280.0), 4);
        let fit = compute_board_scale(15, 3, 760.0, 1.0);
        let zoomed_in = compute_board_scale(15, 3, 760.0, 1.4);
        assert!(fit <= 1.0 && fit >= 0.58);
        assert!(zoomed_in > fit);
        assert_eq!(truncate_id("hyperfine", 8), "hyperfi…");
    }
}
