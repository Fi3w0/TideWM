//! Shared floating-window limits in logical coordinates.
//!
//! Client hints and live rules intersect. Zero client maxima mean unbounded;
//! conflicting limits favor the minimum, as in the existing resize path and
//! niri's floating size policy. No output dimensions enter this policy.

use smithay::utils::{Logical, Rectangle, Size};

use crate::config::WindowRule;

/// Correct stale pending sizes while leaving a valid natural size alone.
pub(crate) fn needs_size_configure(
    current: Size<i32, Logical>,
    requested: Size<i32, Logical>,
    pending: Option<Size<i32, Logical>>,
) -> bool {
    requested != current || pending.is_some_and(|pending| pending != requested)
}

#[derive(Clone, Copy)]
pub(crate) enum SizeAnchor {
    Start,
    Center,
    End,
}

/// Keep the opposite resize edge stationary, using wide arithmetic before
/// limiting the final logical coordinate to its representable range.
pub(crate) fn anchored_rect(
    rect: Rectangle<i32, Logical>,
    size: Size<i32, Logical>,
    horizontal: SizeAnchor,
    vertical: SizeAnchor,
) -> Rectangle<i32, Logical> {
    let coordinate = |loc: i32, old: i32, new: i32, anchor| {
        let offset = match anchor {
            SizeAnchor::Start => 0,
            SizeAnchor::Center => (i64::from(old) - i64::from(new)) / 2,
            SizeAnchor::End => i64::from(old) - i64::from(new),
        };
        (i64::from(loc) + offset).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    };
    Rectangle::new(
        (
            coordinate(rect.loc.x, rect.size.w, size.w, horizontal),
            coordinate(rect.loc.y, rect.size.h, size.h, vertical),
        )
            .into(),
        size,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FloatingSizeConstraints {
    min: Size<i32, Logical>,
    max: Size<i32, Logical>,
}

impl FloatingSizeConstraints {
    pub(crate) fn from_hints(
        min: Size<i32, Logical>,
        max: Size<i32, Logical>,
        rule: &WindowRule,
    ) -> Self {
        let axis = |min: i32, max: i32, rule_min: Option<i32>, rule_max: Option<i32>| {
            let min = min.max(rule_min.unwrap_or(0)).max(1);
            let max = if max > 0 { max } else { i32::MAX };
            let max = max.min(rule_max.filter(|max| *max > 0).unwrap_or(i32::MAX));
            (min, max.max(min))
        };
        let width = axis(min.w, max.w, rule.min_width, rule.max_width);
        let height = axis(min.h, max.h, rule.min_height, rule.max_height);
        Self {
            min: (width.0, height.0).into(),
            max: (width.1, height.1).into(),
        }
    }

    pub(crate) fn clamp(self, size: Size<i32, Logical>) -> Size<i32, Logical> {
        self.clamp_dimensions(size.w, size.h)
    }

    /// Clamp raw drag deltas before constructing a Size, whose constructor
    /// rejects negative dimensions in debug builds.
    pub(crate) fn clamp_dimensions(self, width: i32, height: i32) -> Size<i32, Logical> {
        (
            width.clamp(self.min.w, self.max.w),
            height.clamp(self.min.h, self.max.h),
        )
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_limits_cancel_a_stale_request_without_reconfiguring_natural_size() {
        let current = (400, 300).into();
        assert!(!needs_size_configure(current, current, None));
        assert!(!needs_size_configure(current, current, Some(current)));
        assert!(needs_size_configure(
            current,
            current,
            Some((900, 700).into())
        ));
        assert!(needs_size_configure(current, (500, 300).into(), None));
    }

    #[test]
    fn resize_constraints_preserve_the_opposite_edges() {
        let bounds = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (0, 0).into(),
            &WindowRule {
                min_width: Some(200),
                max_height: Some(400),
                ..Default::default()
            },
        );
        let rect = Rectangle::new((-600, 250).into(), (500, 300).into());
        let size = bounds.clamp_dimensions(-50, 600);
        let resized = anchored_rect(rect, size, SizeAnchor::End, SizeAnchor::End);
        assert_eq!(
            resized,
            Rectangle::new((-300, 150).into(), (200, 400).into())
        );
        assert_eq!(resized.loc.x + resized.size.w, rect.loc.x + rect.size.w);
        assert_eq!(resized.loc.y + resized.size.h, rect.loc.y + rect.size.h);
        assert_eq!(
            anchored_rect(rect, size, SizeAnchor::Start, SizeAnchor::Start).loc,
            rect.loc
        );
    }

    #[test]
    fn extreme_resize_coordinates_saturate_without_intermediate_overflow() {
        let rect = Rectangle::new((i32::MIN + 5, i32::MAX - 5).into(), (2, 2).into());
        let resized = anchored_rect(rect, (10, 10).into(), SizeAnchor::End, SizeAnchor::End);
        assert_eq!(resized.loc, (i32::MIN, i32::MAX - 13).into());
    }

    #[test]
    fn natural_explicit_and_remembered_sizes_share_intersected_limits() {
        let rule = WindowRule {
            min_width: Some(400),
            max_width: Some(900),
            min_height: Some(200),
            max_height: Some(800),
            ..Default::default()
        };
        let bounds =
            FloatingSizeConstraints::from_hints((300, 250).into(), (1000, 600).into(), &rule);
        assert_eq!(bounds.clamp((200, 100).into()), (400, 250).into());
        assert_eq!(bounds.clamp((1200, 1000).into()), (900, 600).into());
        assert_eq!(bounds.clamp((700, 400).into()), (700, 400).into());
    }

    #[test]
    fn loose_rules_do_not_relax_client_limits() {
        let rule = WindowRule {
            min_width: Some(10),
            max_width: Some(2000),
            min_height: Some(10),
            max_height: Some(2000),
            ..Default::default()
        };
        let bounds =
            FloatingSizeConstraints::from_hints((300, 200).into(), (800, 600).into(), &rule);
        assert_eq!(bounds.clamp((1, 1).into()), (300, 200).into());
        assert_eq!(bounds.clamp((1000, 1000).into()), (800, 600).into());
    }

    #[test]
    fn unbounded_hints_preserve_sizes_without_output_assumptions() {
        let bounds = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (0, 0).into(),
            &WindowRule::default(),
        );
        assert_eq!(bounds.clamp((37, 23).into()), (37, 23).into());
        assert_eq!(
            bounds.clamp((i32::MAX, i32::MAX).into()),
            (i32::MAX, i32::MAX).into()
        );
        assert_eq!(bounds.clamp_dimensions(0, -5), (1, 1).into());
    }

    #[test]
    fn conflicting_bounds_favor_minimum_without_panicking() {
        let rule = WindowRule {
            min_width: Some(400),
            max_width: Some(100),
            max_height: Some(50),
            ..Default::default()
        };
        let bounds =
            FloatingSizeConstraints::from_hints((300, 250).into(), (200, 600).into(), &rule);
        assert_eq!(bounds.clamp((1000, 1000).into()), (400, 250).into());
        assert_eq!(bounds.clamp_dimensions(-10, -10), (400, 250).into());
    }

    #[test]
    fn removing_rule_limits_does_not_restore_an_old_size() {
        let bounded = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (0, 0).into(),
            &WindowRule {
                max_width: Some(500),
                ..Default::default()
            },
        );
        let current = bounded.clamp((900, 400).into());
        let unbounded = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (0, 0).into(),
            &WindowRule::default(),
        );
        assert_eq!(unbounded.clamp(current), current);
    }

    #[test]
    fn needs_size_configure_checks_the_request_even_when_pending_matches_current() {
        let current = (400, 300).into();
        assert!(needs_size_configure(
            current,
            (500, 300).into(),
            Some(current)
        ));
        assert!(needs_size_configure(
            current,
            (500, 300).into(),
            Some((450, 300).into())
        ));
    }

    #[test]
    fn anchored_rect_pins_every_anchor_pair_for_growth_and_shrink() {
        let rect = Rectangle::new((100, 200).into(), (80, 60).into());
        use SizeAnchor::{Center, End, Start};
        let cases = [
            (Start, Start, (100, 90), (100, 200)),
            (Start, Center, (100, 90), (100, 185)),
            (Start, End, (100, 90), (100, 170)),
            (Center, Start, (100, 90), (90, 200)),
            (Center, Center, (100, 90), (90, 185)),
            (Center, End, (100, 90), (90, 170)),
            (End, Start, (100, 90), (80, 200)),
            (End, Center, (100, 90), (80, 185)),
            (End, End, (100, 90), (80, 170)),
            (Start, Start, (50, 40), (100, 200)),
            (Start, Center, (50, 40), (100, 210)),
            (Start, End, (50, 40), (100, 220)),
            (Center, Start, (50, 40), (115, 200)),
            (Center, Center, (50, 40), (115, 210)),
            (Center, End, (50, 40), (115, 220)),
            (End, Start, (50, 40), (130, 200)),
            (End, Center, (50, 40), (130, 210)),
            (End, End, (50, 40), (130, 220)),
        ];
        for (horizontal, vertical, size, expected_loc) in cases {
            let resized = anchored_rect(rect, size.into(), horizontal, vertical);
            assert_eq!(resized.loc, expected_loc.into());
            assert_eq!(resized.size, size.into());
        }
    }

    #[test]
    fn anchored_rect_center_rounds_an_odd_difference_toward_zero() {
        // (81 - 80) / 2 = 0 and (80 - 81) / 2 = 0 in integer division.
        let growing = Rectangle::new((10, 10).into(), (80, 80).into());
        assert_eq!(
            anchored_rect(
                growing,
                (81, 81).into(),
                SizeAnchor::Center,
                SizeAnchor::Center
            )
            .loc,
            (10, 10).into()
        );

        let shrinking = Rectangle::new((10, 10).into(), (81, 81).into());
        assert_eq!(
            anchored_rect(
                shrinking,
                (80, 80).into(),
                SizeAnchor::Center,
                SizeAnchor::Center
            )
            .loc,
            (10, 10).into()
        );
        assert_eq!(
            anchored_rect(
                shrinking,
                (80, 80).into(),
                SizeAnchor::End,
                SizeAnchor::End
            )
            .loc,
            (11, 11).into()
        );
    }

    #[test]
    fn anchored_rect_saturates_near_both_coordinate_limits() {
        let near_max = Rectangle::new((i32::MAX, i32::MAX).into(), (100, 100).into());
        assert_eq!(
            anchored_rect(
                near_max,
                (10, 10).into(),
                SizeAnchor::Center,
                SizeAnchor::End
            )
            .loc,
            (i32::MAX, i32::MAX).into()
        );

        let near_min = Rectangle::new((i32::MIN, i32::MIN).into(), (10, 10).into());
        assert_eq!(
            anchored_rect(
                near_min,
                (100, 100).into(),
                SizeAnchor::Center,
                SizeAnchor::End
            )
            .loc,
            (i32::MIN, i32::MIN).into()
        );
    }

    #[test]
    fn anchored_rect_handles_zero_sizes() {
        let rect = Rectangle::new((5, 6).into(), (0, 0).into());
        for horizontal in [SizeAnchor::Start, SizeAnchor::Center, SizeAnchor::End] {
            for vertical in [SizeAnchor::Start, SizeAnchor::Center, SizeAnchor::End] {
                let resized = anchored_rect(rect, (0, 0).into(), horizontal, vertical);
                assert_eq!(resized.loc, rect.loc);
                assert_eq!(resized.size, rect.size);
            }
        }
        assert_eq!(
            anchored_rect(
                rect,
                (10, 10).into(),
                SizeAnchor::Center,
                SizeAnchor::Center
            )
            .loc,
            (0, 1).into()
        );
    }

    #[test]
    fn client_minimum_zero_becomes_one_and_zero_maximum_is_unbounded() {
        let bounds = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (0, 0).into(),
            &WindowRule::default(),
        );
        assert_eq!(bounds.min, (1, 1).into());
        assert_eq!(bounds.max, (i32::MAX, i32::MAX).into());
        assert_eq!(bounds.clamp((0, 0).into()), (1, 1).into());
        assert_eq!(
            bounds.clamp((i32::MAX, i32::MAX).into()),
            (i32::MAX, i32::MAX).into()
        );
    }

    #[test]
    fn a_rule_minimum_above_the_client_maximum_wins_on_each_axis() {
        let bounds = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (200, 150).into(),
            &WindowRule {
                min_width: Some(400),
                min_height: Some(300),
                ..Default::default()
            },
        );
        assert_eq!(bounds.min, (400, 300).into());
        assert_eq!(bounds.max, (400, 300).into());
        assert_eq!(bounds.clamp((1_000, 1_000).into()), (400, 300).into());
    }

    #[test]
    fn non_positive_rule_maximums_are_ignored() {
        let bounds = FloatingSizeConstraints::from_hints(
            (100, 80).into(),
            (800, 600).into(),
            &WindowRule {
                max_width: Some(0),
                max_height: Some(-5),
                ..Default::default()
            },
        );
        assert_eq!(bounds.max, (800, 600).into());
        assert_eq!(bounds.clamp((1_000, 1_000).into()), (800, 600).into());

        let unbounded = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (0, 0).into(),
            &WindowRule {
                max_width: Some(-1),
                max_height: Some(0),
                ..Default::default()
            },
        );
        assert_eq!(unbounded.max, (i32::MAX, i32::MAX).into());
    }

    #[test]
    fn a_positive_rule_maximum_below_the_client_maximum_wins() {
        let bounds = FloatingSizeConstraints::from_hints(
            (10, 20).into(),
            (800, 600).into(),
            &WindowRule {
                max_width: Some(500),
                max_height: Some(400),
                ..Default::default()
            },
        );
        assert_eq!(bounds.clamp((1_000, 1_000).into()), (500, 400).into());
    }

    #[test]
    fn width_and_height_limits_are_independent() {
        let width_only = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (800, 600).into(),
            &WindowRule {
                min_width: Some(300),
                ..Default::default()
            },
        );
        assert_eq!(width_only.min, (300, 1).into());
        assert_eq!(width_only.max, (800, 600).into());

        let height_only = FloatingSizeConstraints::from_hints(
            (0, 0).into(),
            (800, 600).into(),
            &WindowRule {
                max_height: Some(250),
                ..Default::default()
            },
        );
        assert_eq!(height_only.min, (1, 1).into());
        assert_eq!(height_only.max, (800, 250).into());
    }

    #[test]
    fn clamp_pins_sizes_below_above_and_inside_the_client_limits() {
        let bounds = FloatingSizeConstraints::from_hints(
            (100, 80).into(),
            (500, 400).into(),
            &WindowRule::default(),
        );
        assert_eq!(bounds.clamp((50, 50).into()), (100, 80).into());
        assert_eq!(bounds.clamp((900, 900).into()), (500, 400).into());
        assert_eq!(bounds.clamp((250, 200).into()), (250, 200).into());
        assert_eq!(bounds.clamp_dimensions(-10, -20), (100, 80).into());
        assert_eq!(
            bounds.clamp((i32::MAX, i32::MAX).into()),
            (500, 400).into()
        );
    }
}
