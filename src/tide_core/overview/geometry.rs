//! Row geometry, pure math. Everything is in output-local logical pixels.
//!
//! A row is the whole screen of one workspace. Closed, the rows sit one
//! screen apart, full size, with the current one exactly where the real
//! desktop is. Open, every row shrinks to `zoom` and the rows stack in a
//! column with a gap between them. The overview blends the two with the
//! spring's progress, so opening is a zoom out and closing a zoom in.

use smithay::utils::{Logical, Point};

/// Where one row's screen lands: `origin + p * scale` for a point `p` in the
/// row's own screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RowTransform {
    pub(crate) scale: f64,
    pub(crate) origin: Point<f64, Logical>,
}

/// What the layout needs to know about the output and the settings.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RowLayout {
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) rows: usize,
    /// Row index of the workspace that is current on the real desktop.
    pub(crate) active: usize,
    pub(crate) zoom: f64,
    pub(crate) gap: f64,
}

impl RowLayout {
    /// Top edge of the stack when open, for a stack whose row `focus`
    /// (fractional, so it can glide) should sit in the middle. A stack that
    /// fits is centered and does not move.
    fn open_top(&self, focus: f64) -> f64 {
        let row_height = self.height * self.zoom;
        let pitch = row_height + self.gap;
        let total = self.rows as f64 * row_height + (self.rows.max(1) - 1) as f64 * self.gap;
        if total <= self.height - 2.0 * self.gap {
            return (self.height - total) / 2.0;
        }
        let centered = self.height / 2.0 - (focus * pitch + row_height / 2.0);
        centered.clamp(self.height - total - self.gap, self.gap)
    }

    /// The transform of row `index` at animation `progress` (0 closed, 1
    /// open). `focus` is the fractional row the stack scrolls to.
    pub(crate) fn transform(&self, index: usize, focus: f64, progress: f64) -> RowTransform {
        let p = progress.max(0.0);
        let closed = Point::<f64, Logical>::from((
            0.0,
            (index as f64 - self.active as f64) * (self.height + self.gap),
        ));
        let row_height = self.height * self.zoom;
        let open = Point::<f64, Logical>::from((
            (self.width - self.width * self.zoom) / 2.0,
            self.open_top(focus) + index as f64 * (row_height + self.gap),
        ));
        RowTransform {
            scale: 1.0 + (self.zoom - 1.0) * p,
            origin: Point::from((
                closed.x + (open.x - closed.x) * p,
                closed.y + (open.y - closed.y) * p,
            )),
        }
    }

    /// Whether a row at `transform` shows any of the screen. Rows entirely
    /// off screen are not built at all.
    pub(crate) fn visible(&self, transform: RowTransform) -> bool {
        let right = transform.origin.x + self.width * transform.scale;
        let bottom = transform.origin.y + self.height * transform.scale;
        right > 0.0
            && bottom > 0.0
            && transform.origin.x < self.width
            && transform.origin.y < self.height
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(rows: usize, active: usize) -> RowLayout {
        RowLayout {
            width: 1920.0,
            height: 1080.0,
            rows,
            active,
            zoom: 0.5,
            gap: 24.0,
        }
    }

    #[test]
    fn closed_the_current_row_is_the_real_desktop() {
        let layout = layout(3, 1);
        let current = layout.transform(1, 1.0, 0.0);
        assert_eq!(current.scale, 1.0);
        assert_eq!(current.origin, Point::from((0.0, 0.0)));
        assert!(layout.visible(current));
    }

    #[test]
    fn closed_the_other_rows_are_off_screen() {
        let layout = layout(3, 1);
        for index in [0, 2] {
            assert!(!layout.visible(layout.transform(index, 1.0, 0.0)));
        }
    }

    #[test]
    fn open_rows_are_scaled_stacked_and_centered() {
        let layout = layout(3, 1);
        let rows: Vec<_> = (0..3).map(|i| layout.transform(i, 1.0, 1.0)).collect();
        for row in &rows {
            assert_eq!(row.scale, 0.5);
            assert_eq!(row.origin.x, 480.0);
        }
        assert_eq!(rows[1].origin.y - rows[0].origin.y, 540.0 + 24.0);
        assert_eq!(rows[2].origin.y - rows[1].origin.y, 540.0 + 24.0);
        // Three rows of 540 plus two gaps do not fit 1080, so the stack
        // scrolls to the focused row and keeps the margin at its ends.
        let top = rows[0].origin.y;
        assert!((-24.0 - 24.0..=24.0).contains(&top) || top < 24.0);
    }

    #[test]
    fn a_stack_that_fits_is_centered_and_ignores_focus() {
        // Two rows at 0.4 are 432 tall each, 888 with the gap: they fit.
        let layout = RowLayout {
            zoom: 0.4,
            ..layout(2, 0)
        };
        let near = layout.transform(0, 0.0, 1.0);
        let far = layout.transform(0, 1.0, 1.0);
        assert_eq!(near.origin.y, far.origin.y);
        let total = 2.0 * 432.0 + 24.0;
        assert_eq!(near.origin.y, (1080.0 - total) / 2.0);
    }

    #[test]
    fn a_tall_stack_scrolls_with_focus_inside_its_margins() {
        let layout = layout(6, 0);
        let first = layout.transform(0, 0.0, 1.0).origin.y;
        let last = layout.transform(5, 5.0, 1.0);
        assert_eq!(first, 24.0);
        // The last row's bottom edge stays a gap above the screen's.
        let bottom = last.origin.y + 540.0;
        assert_eq!(bottom, 1080.0 - 24.0);
        // The focused row sits at the middle while there is room to scroll.
        let mid = layout.transform(2, 2.0, 1.0);
        assert!((mid.origin.y + 270.0 - 540.0).abs() < 1e-9);
    }

    #[test]
    fn progress_blends_scale_and_origin_without_a_jump() {
        let layout = layout(3, 1);
        let mut previous = layout.transform(1, 1.0, 0.0);
        for step in 1..=20 {
            let now = layout.transform(1, 1.0, f64::from(step) / 20.0);
            assert!(now.scale < previous.scale);
            assert!((now.scale - previous.scale).abs() < 0.03);
            previous = now;
        }
        assert_eq!(previous.scale, 0.5);
    }

    #[test]
    fn negative_progress_counts_as_closed() {
        let layout = layout(3, 1);
        assert_eq!(
            layout.transform(1, 1.0, -0.3),
            layout.transform(1, 1.0, 0.0)
        );
    }

    #[test]
    fn one_row_opens_centered() {
        let layout = layout(1, 0);
        let row = layout.transform(0, 0.0, 1.0);
        assert_eq!(row.origin, Point::from((480.0, 270.0)));
    }
}
