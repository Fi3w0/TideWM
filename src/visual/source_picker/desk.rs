//! The Screens tab's desk: every offered monitor drawn at its real size
//! and place in the output layout, scaled into one area, with its label
//! underneath.
//!
//! Monitors that touch in the layout would touch on the desk too, so a gap
//! opens after every column and a label row after every row of monitors.
//! Columns and rows come from the layout's own edges: a monitor starts a
//! new column for each monitor that ends at or before its left edge, and
//! likewise for rows. Sizes and positions stay proportional otherwise.

use super::geometry::Rect;

/// Space above the monitors and at each side of the area.
const TOP: i32 = 22;
const SIDE: i32 = 22;
const BOTTOM: i32 = 6;
/// Gap between monitors that touch side by side.
const GAP_X: i32 = 18;
/// Label under a monitor: its offset and height.
pub(crate) const LABEL_GAP: i32 = 8;
pub(crate) const LABEL_H: i32 = 16;
/// Extra gap between a label and a monitor stacked below it.
const ROW_GAP: i32 = 10;

/// Each monitor's rect and the label rect under it, inside `area`.
/// `monitors` are layout rects in any shared coordinate space.
pub(crate) fn arrange(area: Rect, monitors: &[Rect]) -> Vec<(Rect, Rect)> {
    if monitors.is_empty() {
        return Vec::new();
    }
    let min_x = monitors.iter().map(|m| m.x).min().unwrap_or(0);
    let min_y = monitors.iter().map(|m| m.y).min().unwrap_or(0);
    let max_x = monitors.iter().map(|m| m.x + m.w.max(1)).max().unwrap_or(1);
    let max_y = monitors.iter().map(|m| m.y + m.h.max(1)).max().unwrap_or(1);
    let (bw, bh) = ((max_x - min_x).max(1) as f64, (max_y - min_y).max(1) as f64);

    let before = |edges: &[i32], at: i32| edges.iter().filter(|edge| **edge <= at).count() as i32;
    let mut rights: Vec<i32> = monitors.iter().map(|m| m.x + m.w).collect();
    let mut bottoms: Vec<i32> = monitors.iter().map(|m| m.y + m.h).collect();
    for edges in [&mut rights, &mut bottoms] {
        edges.sort_unstable();
        edges.dedup();
    }
    let cells: Vec<(i32, i32)> = monitors
        .iter()
        .map(|m| (before(&rights, m.x), before(&bottoms, m.y)))
        .collect();
    let columns = cells.iter().map(|cell| cell.0).max().unwrap_or(0) + 1;
    let rows = cells.iter().map(|cell| cell.1).max().unwrap_or(0) + 1;

    let row_room = LABEL_GAP + LABEL_H;
    let room_w = area.w - SIDE * 2 - (columns - 1) * GAP_X;
    let room_h = area.h - TOP - BOTTOM - rows * row_room - (rows - 1) * ROW_GAP;
    let scale = (room_w as f64 / bw).min(room_h as f64 / bh).max(0.0);
    let used_w = (bw * scale).round() as i32 + (columns - 1) * GAP_X;
    let used_h = (bh * scale).round() as i32 + rows * row_room + (rows - 1) * ROW_GAP;
    let origin_x = area.x + (area.w - used_w) / 2;
    let origin_y = area.y + TOP + (area.h - TOP - BOTTOM - used_h).max(0) / 2;

    monitors
        .iter()
        .zip(cells)
        .map(|(m, (column, row))| {
            let x0 = ((m.x - min_x) as f64 * scale).round() as i32;
            let y0 = ((m.y - min_y) as f64 * scale).round() as i32;
            let x1 = ((m.x + m.w - min_x) as f64 * scale).round() as i32;
            let y1 = ((m.y + m.h - min_y) as f64 * scale).round() as i32;
            let x = origin_x + x0 + column * GAP_X;
            let y = origin_y + y0 + row * (row_room + ROW_GAP);
            let screen = Rect::new(x, y, (x1 - x0).max(1), (y1 - y0).max(1));
            let label = Rect::new(x, screen.bottom() + LABEL_GAP, screen.w, LABEL_H);
            (screen, label)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(24, 0, 872, 250);

    #[test]
    fn two_side_by_side_monitors_keep_their_sizes_and_a_gap() {
        let placed = arrange(
            AREA,
            &[
                Rect::new(0, 0, 2560, 1440),
                Rect::new(2560, 200, 1920, 1080),
            ],
        );
        let (a, b) = (placed[0].0, placed[1].0);
        assert_eq!(b.x - (a.x + a.w), GAP_X);
        // Proportional: 2560 / 1920 wide, 1440 / 1080 tall.
        assert!((a.w as f64 / b.w as f64 - 2560.0 / 1920.0).abs() < 0.02);
        assert!((a.h as f64 / b.h as f64 - 1440.0 / 1080.0).abs() < 0.02);
        // The second monitor sits lower, as in the layout.
        assert!(b.y > a.y);
        for (screen, label) in &placed {
            assert!(screen.x >= AREA.x + SIDE && screen.x + screen.w <= AREA.x + AREA.w - SIDE);
            assert!(screen.y >= AREA.y + TOP);
            assert_eq!(label.y, screen.bottom() + LABEL_GAP);
            assert!(label.bottom() <= AREA.bottom());
        }
    }

    #[test]
    fn stacked_monitors_leave_room_for_the_upper_label() {
        let placed = arrange(
            AREA,
            &[Rect::new(0, 0, 1920, 1080), Rect::new(0, 1080, 1920, 1080)],
        );
        let (upper_label, lower) = (placed[0].1, placed[1].0);
        assert!(lower.y >= upper_label.bottom() + ROW_GAP);
        assert!(placed[1].1.bottom() <= AREA.bottom());
    }

    #[test]
    fn one_monitor_is_centered() {
        let placed = arrange(AREA, &[Rect::new(0, 0, 1920, 1080)]);
        let screen = placed[0].0;
        let left = screen.x - AREA.x;
        let right = AREA.x + AREA.w - (screen.x + screen.w);
        assert!((left - right).abs() <= 1);
    }

    #[test]
    fn a_tiny_area_never_yields_negative_sizes() {
        let placed = arrange(Rect::new(0, 0, 30, 20), &[Rect::new(0, 0, 1920, 1080)]);
        assert!(placed[0].0.w >= 1 && placed[0].0.h >= 1);
    }
}
