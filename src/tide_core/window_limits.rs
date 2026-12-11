//! Upper bound on the minimum size any client or rule may impose on a
//! floating window.

/// No client or rule minimum is honoured past this side. A client asking for
/// `i32::MAX` would otherwise size a floating window past the integer world.
pub(crate) const MAX_MIN_SIDE: i32 = 16_384;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::WindowRule, window_size::FloatingSizeConstraints};
    use smithay::utils::{Logical, Size};

    #[test]
    fn an_absurd_minimum_is_capped_instead_of_sizing_a_window_past_the_world() {
        let huge: Size<i32, Logical> = (i32::MAX, i32::MAX).into();
        let bounds = FloatingSizeConstraints::from_hints(
            huge,
            (0, 0).into(),
            &WindowRule {
                min_width: Some(i32::MAX),
                ..Default::default()
            },
        );
        assert_eq!(
            bounds.clamp((10, 10).into()),
            (MAX_MIN_SIDE, MAX_MIN_SIDE).into()
        );
    }
}
