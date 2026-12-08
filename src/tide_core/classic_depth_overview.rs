//! Where the live overview draws Depth Deck windows, and how dark.
//!
//! A parked window has no tile: it left the layout and the `Space`. The
//! overview still shows it in its workspace's row, as a trailing slot after
//! the row's last tile: small cards side by side, newest first, in the same
//! row. This is pure geometry, in the row's own (unscaled) coordinates; the
//! overview scales it with the row.

use smithay::utils::{Logical, Point, Rectangle, Size};

/// How tall a slot card is, as a fraction of the row's height.
const CARD_HEIGHT: f64 = 0.3;
/// Space between the last tile and the slot.
pub(crate) const SLOT_GAP: i32 = 24;
/// Space between slot cards.
const CARD_GAP: i32 = 12;
/// Smallest side a slot card shrinks to, so a crowded slot stays pickable.
const MIN_SIDE: f64 = 16.0;

/// One rectangle per parked window, in `natural` order, left to right.
///
/// The slot starts `SLOT_GAP` after `tiles_right`, the right edge of the
/// row's last tile, so it never overlaps a tile, and is centred on the row's
/// height. Cards keep their window's aspect ratio (16:9 when the window has
/// no size yet). With `max_right` set, the slot shrinks as a whole to end
/// there, so the cards stay in proportion; `None` lets it run on (a clipped
/// row crops it like any other card).
pub(crate) fn slot_rects(
    area: Rectangle<i32, Logical>,
    tiles_right: i32,
    natural: &[Size<i32, Logical>],
    max_right: Option<i32>,
) -> Vec<Rectangle<i32, Logical>> {
    if natural.is_empty() {
        return Vec::new();
    }
    let height = (f64::from(area.size.h) * CARD_HEIGHT).max(MIN_SIDE);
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
    let left = tiles_right + SLOT_GAP;
    let gaps = f64::from(CARD_GAP) * (natural.len() - 1) as f64;
    let total = widths.iter().sum::<f64>() + gaps;
    let fit = max_right
        .map(|right| ((f64::from(right - left) - gaps) / (total - gaps)).clamp(0.0, 1.0))
        .unwrap_or(1.0);
    let floor = MIN_SIDE / height;
    let fit = fit.max(floor.min(1.0));
    let height = height * fit;
    let top = f64::from(area.loc.y) + (f64::from(area.size.h) - height) / 2.0;
    let mut x = f64::from(left);
    widths
        .into_iter()
        .map(|width| {
            let width = width * fit;
            let rect = Rectangle::new(
                Point::from((x.round() as i32, top.round() as i32)),
                Size::from((
                    (width.round() as i32).max(1),
                    (height.round() as i32).max(1),
                )),
            );
            x += width + f64::from(CARD_GAP);
            rect
        })
        .collect()
}

/// How dark a parked card is, `0` to `1`: the overview's own `dim` and a
/// quarter more, capped at `0.9`, faded in with the zoom. With `dim = 0` a
/// parked card is not dimmed at all.
pub(crate) fn parked_dim(overview_dim: f32, progress: f64) -> f32 {
    (overview_dim * 1.25).clamp(0.0, 0.9) * progress.clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area() -> Rectangle<i32, Logical> {
        Rectangle::new(Point::from((0, 30)), Size::from((1000, 570)))
    }

    fn size(w: i32, h: i32) -> Size<i32, Logical> {
        Size::from((w, h))
    }

    #[test]
    fn no_parked_windows_make_no_slot() {
        assert!(slot_rects(area(), 900, &[], None).is_empty());
    }

    #[test]
    fn the_slot_starts_after_the_last_tile_and_is_centred_on_the_row() {
        let rects = slot_rects(area(), 900, &[size(800, 600), size(400, 600)], None);
        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].loc.x, 900 + SLOT_GAP);
        for rect in &rects {
            let middle = rect.loc.y + rect.size.h / 2;
            assert!((middle - (30 + 285)).abs() <= 1, "{rect:?}");
            assert!(rect.size.h < area().size.h);
        }
        // Newest first, left to right, never touching.
        assert!(rects[0].loc.x + rects[0].size.w < rects[1].loc.x);
    }

    #[test]
    fn the_slot_never_overlaps_the_tiles_at_any_zoom() {
        // Whatever the zoom, the gap survives the scaled rounding of each edge.
        let tiles_right = 937;
        let rects = slot_rects(area(), tiles_right, &[size(900, 700); 3], None);
        for zoom in [0.1, 0.13, 0.25, 0.375, 0.5, 0.6, 0.75] {
            let origin = 123.4;
            let edge = |x: i32| (origin + f64::from(x) * zoom).round();
            assert!(
                edge(rects[0].loc.x) > edge(tiles_right),
                "zoom {zoom}: the slot touches the tiles"
            );
        }
    }

    #[test]
    fn cards_keep_their_windows_aspect_ratio() {
        let rects = slot_rects(area(), 900, &[size(800, 400)], None);
        let ratio = f64::from(rects[0].size.w) / f64::from(rects[0].size.h);
        assert!((ratio - 2.0).abs() < 0.05, "{ratio}");
    }

    #[test]
    fn a_window_with_no_size_yet_gets_a_sixteen_by_nine_card() {
        let rects = slot_rects(area(), 900, &[size(0, 0)], None);
        let ratio = f64::from(rects[0].size.w) / f64::from(rects[0].size.h);
        assert!((ratio - 16.0 / 9.0).abs() < 0.05, "{ratio}");
    }

    #[test]
    fn a_long_slot_shrinks_to_end_at_the_limit_in_proportion() {
        let wide = vec![size(1600, 900); 8];
        let rects = slot_rects(area(), 900, &wide, Some(1400));
        assert_eq!(rects.len(), 8);
        let last = rects.last().unwrap();
        assert!(last.loc.x + last.size.w <= 1400 + 1, "{last:?}");
        let full = slot_rects(area(), 900, &wide, None);
        assert!(rects[0].size.h < full[0].size.h);
        for rect in &rects {
            let ratio = f64::from(rect.size.w) / f64::from(rect.size.h);
            assert!((ratio - 16.0 / 9.0).abs() < 0.2, "{ratio}");
        }
    }

    #[test]
    fn a_slot_without_room_keeps_cards_big_enough_to_pick() {
        let rects = slot_rects(area(), 900, &[size(1600, 900); 4], Some(900));
        assert!(rects.iter().all(|r| r.size.h >= 16 && r.size.w >= 16));
    }

    #[test]
    fn the_dim_is_the_overviews_dim_plus_a_quarter_scaled_by_the_zoom() {
        assert_eq!(parked_dim(0.0, 1.0), 0.0);
        assert!((parked_dim(0.4, 1.0) - 0.5).abs() < 1e-6);
        assert!((parked_dim(0.45, 1.0) - 0.5625).abs() < 1e-6);
        assert!((parked_dim(0.4, 0.5) - 0.25).abs() < 1e-6);
        assert_eq!(parked_dim(0.4, 0.0), 0.0);
        // Capped, and the zoom may overshoot a little without going past it.
        assert!((parked_dim(1.0, 1.0) - 0.9).abs() < 1e-6);
        assert!((parked_dim(1.0, 1.2) - 0.9).abs() < 1e-6);
    }
}
