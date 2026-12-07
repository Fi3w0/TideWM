//! Validation for `rule { max_fps = N }`, the opt-in cap on how often an
//! unfocused window gets frame callbacks. The pacing lives in
//! `state/frame_cap.rs`; this file only decides what a valid value is.

use std::ops::RangeInclusive;

/// Callbacks per second a rule may ask for. Below 1 would mean "never",
/// which would stall the client; above 1000 no output could tell the
/// difference from no cap at all.
pub(super) const MAX_FPS_RANGE: RangeInclusive<u32> = 1..=1000;

/// A whole number inside [`MAX_FPS_RANGE`], or `None`.
pub(super) fn parse_max_fps(value: &str) -> Option<u32> {
    value
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|fps| MAX_FPS_RANGE.contains(fps))
}

/// The message for a value [`parse_max_fps`] refused.
pub(super) fn max_fps_warning(value: &str) -> String {
    format!(
        "max_fps {value:?} is not a whole number from {} to {}; ignored",
        MAX_FPS_RANGE.start(),
        MAX_FPS_RANGE.end()
    )
}
