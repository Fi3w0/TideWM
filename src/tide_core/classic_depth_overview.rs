//! Where the live overview draws Depth Deck windows.
//!
//! A parked window has no tile: it left the layout and the `Space`. The
//! overview still shows it in its workspace's row, as a small card in a tray
//! along the bottom of the row, newest first. This is pure geometry, in the
//! row's own (unscaled) coordinates; the overview scales it with the row.

use smithay::utils::{Logical, Point, Rectangle, Size};

/// How tall a tray card is, as a fraction of the row's height.
const TRAY_HEIGHT: f64 = 0.22;
/// Space between tray cards and from the row's left and bottom edges.
const TRAY_GAP: i32 = 16;

/// One rectangle per parked window, in `natural` order, inside `area`.
///
/// Cards keep their window's aspect ratio (16:9 when the window has no size
/// yet). When the tray would run past the row it shrinks as a whole, so the
/// cards stay in proportion.
pub(crate) fn tray_rects(
    area: Rectangle<i32, Logical>,
    natural: &[Size<i32, Logical>],
) -> Vec<Rectangle<i32, Logical>> {
    if natural.is_empty() {
        return Vec::new();
    }
    let height = (f64::from(area.size.h) * TRAY_HEIGHT).max(1.0);
    let widths: Vec<f64> = natural
        .iter()
        .map(|size| {
            let (w, h) = if size.w > 0 && size.h > 0 {
                (f64::from(size.w), f64::from(size.h))
            } else {
                (16.0, 9.0)
            };
            height * w / h
        })
        .collect();
    let gaps = f64::from(TRAY_GAP) * (natural.len() + 1) as f64;
    let room = (f64::from(area.size.w) - gaps).max(1.0);
    let fit = (room / widths.iter().sum::<f64>()).min(1.0);
    let height = height * fit;
    let top = f64::from(area.loc.y + area.size.h - TRAY_GAP) - height;
    let mut left = f64::from(area.loc.x + TRAY_GAP);
    widths
        .into_iter()
        .map(|width| {
            let width = width * fit;
            let rect = Rectangle::new(
                Point::from((left.round() as i32, top.round() as i32)),
                Size::from((
                    (width.round() as i32).max(1),
                    (height.round() as i32).max(1),
                )),
            );
            left += width + f64::from(TRAY_GAP);
            rect
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rectangle<i32, Logical> {
        Rectangle::new(Point::from((0, 30)), Size::from((1000, 570)))
    }

    #[test]
    fn no_parked_windows_make_no_tray() {
        assert!(tray_rects(area(), &[]).is_empty());
    }

    #[test]
    fn cards_sit_on_the_bottom_edge_inside_the_row() {
        let rects = tray_rects(area(), &[Size::from((800, 600)), Size::from((400, 600))]);
        assert_eq!(rects.len(), 2);
        for rect in &rects {
            assert!(area().contains_rect(*rect), "{rect:?}");
            assert_eq!(rect.loc.y + rect.size.h, 30 + 570 - TRAY_GAP);
        }
        // Newest first, left to right, never overlapping.
        assert!(rects[0].loc.x + rects[0].size.w < rects[1].loc.x);
    }

    #[test]
    fn cards_keep_their_windows_aspect_ratio() {
        let rects = tray_rects(area(), &[Size::from((800, 400))]);
        let ratio = f64::from(rects[0].size.w) / f64::from(rects[0].size.h);
        assert!((ratio - 2.0).abs() < 0.05, "{ratio}");
    }

    #[test]
    fn a_window_with_no_size_yet_gets_a_sixteen_by_nine_card() {
        let rects = tray_rects(area(), &[Size::from((0, 0))]);
        let ratio = f64::from(rects[0].size.w) / f64::from(rects[0].size.h);
        assert!((ratio - 16.0 / 9.0).abs() < 0.05, "{ratio}");
    }

    #[test]
    fn a_long_tray_shrinks_to_fit_the_row_in_proportion() {
        let wide = vec![Size::from((1600, 900)); 12];
        let rects = tray_rects(area(), &wide);
        assert_eq!(rects.len(), 12);
        for rect in &rects {
            assert!(area().contains_rect(*rect), "{rect:?}");
            let ratio = f64::from(rect.size.w) / f64::from(rect.size.h);
            assert!((ratio - 16.0 / 9.0).abs() < 0.2, "{ratio}");
        }
        let last = rects.last().unwrap();
        assert!(last.loc.x + last.size.w <= 1000 - TRAY_GAP + 1);
    }
}
