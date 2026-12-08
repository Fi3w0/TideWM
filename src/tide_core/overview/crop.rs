//! Which sides of a card a row's clip cuts off, and what that means for its
//! corners.
//!
//! A clipped Scroll row is a window onto the strip, so a column that runs
//! past the row's edge is cut there. The renderer draws the whole card with
//! the usual rounding, border and shadow shaders and crops the result to the
//! row. Doing it that way keeps the corners the card really has: the ones on
//! an uncut side stay round, and the cut itself is a straight edge. The one
//! thing the shaders must not do is round a corner on a cut side, because a
//! cut that lands just inside the arc would bite a notch into the straight
//! edge. Those corners are squared before the shader runs.

use smithay::utils::{Logical, Rectangle};

/// The sides of a rectangle that lie outside a clip region.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cut {
    pub(crate) left: bool,
    pub(crate) top: bool,
    pub(crate) right: bool,
    pub(crate) bottom: bool,
}

impl Cut {
    /// The sides of `rect` that stick out of `region`.
    pub(crate) fn of(rect: Rectangle<i32, Logical>, region: Rectangle<i32, Logical>) -> Self {
        Self {
            left: rect.loc.x < region.loc.x,
            top: rect.loc.y < region.loc.y,
            right: rect.loc.x + rect.size.w > region.loc.x + region.size.w,
            bottom: rect.loc.y + rect.size.h > region.loc.y + region.size.h,
        }
    }

    /// Which corners keep their rounding, in the order the shaders take
    /// radii: top-left, top-right, bottom-right, bottom-left. A corner is
    /// kept only when neither side that meets there is cut.
    pub(crate) fn rounded_corners(self) -> [bool; 4] {
        [
            !(self.left || self.top),
            !(self.right || self.top),
            !(self.right || self.bottom),
            !(self.left || self.bottom),
        ]
    }

    /// `radii` with the corners on a cut side squared off.
    pub(crate) fn square_cut_corners(self, radii: [f32; 4]) -> [f32; 4] {
        let kept = self.rounded_corners();
        std::array::from_fn(|corner| if kept[corner] { radii[corner] } else { 0.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::utils::{Point, Size};

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new(Point::from((x, y)), Size::from((w, h)))
    }

    const ROW: fn() -> Rectangle<i32, Logical> = || rect(100, 50, 300, 200);
    const ALL: [bool; 4] = [true; 4];

    #[test]
    fn a_card_inside_the_row_is_not_cut_and_keeps_every_corner() {
        let cut = Cut::of(rect(120, 60, 100, 100), ROW());
        assert_eq!(cut, Cut::default());
        assert_eq!(cut.rounded_corners(), ALL);
    }

    #[test]
    fn a_card_touching_the_edge_exactly_is_not_cut() {
        let cut = Cut::of(rect(100, 50, 300, 200), ROW());
        assert_eq!(cut, Cut::default());
    }

    #[test]
    fn a_card_cut_on_the_left_loses_its_left_corners_only() {
        let cut = Cut::of(rect(60, 60, 200, 100), ROW());
        assert_eq!(
            cut,
            Cut {
                left: true,
                ..Cut::default()
            }
        );
        assert_eq!(cut.rounded_corners(), [false, true, true, false]);
    }

    #[test]
    fn a_card_cut_on_the_right_loses_its_right_corners_only() {
        let cut = Cut::of(rect(300, 60, 200, 100), ROW());
        assert!(cut.right && !cut.left && !cut.top && !cut.bottom);
        assert_eq!(cut.rounded_corners(), [true, false, false, true]);
    }

    #[test]
    fn a_card_cut_on_the_top_or_bottom_loses_that_pair() {
        let top = Cut::of(rect(120, 20, 100, 100), ROW());
        assert_eq!(top.rounded_corners(), [false, false, true, true]);
        let bottom = Cut::of(rect(120, 200, 100, 100), ROW());
        assert_eq!(bottom.rounded_corners(), [true, true, false, false]);
    }

    #[test]
    fn a_card_cut_at_a_corner_keeps_only_the_opposite_one() {
        let cut = Cut::of(rect(60, 20, 150, 100), ROW());
        assert_eq!(cut.rounded_corners(), [false, false, true, false]);
        let cut = Cut::of(rect(350, 200, 150, 100), ROW());
        assert_eq!(cut.rounded_corners(), [true, false, false, false]);
    }

    #[test]
    fn a_card_larger_than_the_row_keeps_no_corner() {
        let cut = Cut::of(rect(0, 0, 1000, 1000), ROW());
        assert_eq!(cut.rounded_corners(), [false; 4]);
    }

    #[test]
    fn squaring_zeroes_only_the_radii_of_cut_corners() {
        let cut = Cut::of(rect(60, 60, 200, 100), ROW());
        assert_eq!(
            cut.square_cut_corners([12.0, 8.0, 6.0, 4.0]),
            [0.0, 8.0, 6.0, 0.0]
        );
        assert_eq!(
            Cut::default().square_cut_corners([12.0, 8.0, 6.0, 4.0]),
            [12.0, 8.0, 6.0, 4.0]
        );
    }
}
