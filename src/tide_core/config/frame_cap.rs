//! Validation for `rule { max_fps = N | off }`, the opt-in cap on how often
//! an unfocused window gets frame callbacks. The pacing lives in
//! `state/frame_cap.rs`; this file only decides what a valid value is.

use std::ops::RangeInclusive;

/// Callbacks per second a rule may ask for. Below 1 would mean "never",
/// which would stall the client; above 1000 no output could tell the
/// difference from no cap at all.
pub(super) const MAX_FPS_RANGE: RangeInclusive<u32> = 1..=1000;

/// What one `rule { max_fps }` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaxFps {
    /// Cap the window at this many callbacks per second while unfocused.
    Fps(u32),
    /// Lift a cap an earlier matching rule set.
    Off,
}

/// `off` (any case), a whole number inside [`MAX_FPS_RANGE`], or `None`.
pub(super) fn parse_max_fps(value: &str) -> Option<MaxFps> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("off") {
        return Some(MaxFps::Off);
    }
    value
        .parse::<u32>()
        .ok()
        .filter(|fps| MAX_FPS_RANGE.contains(fps))
        .map(MaxFps::Fps)
}

/// The message for a value [`parse_max_fps`] refused. A word close to `off`
/// gets a did-you-mean hint, like an unknown key does.
pub(super) fn max_fps_warning(value: &str) -> String {
    let hint = super::warnings::suggestion(value.trim(), &["off"]);
    format!(
        "max_fps {value:?} is not a whole number from {} to {} or \"off\"{hint}; ignored",
        MAX_FPS_RANGE.start(),
        MAX_FPS_RANGE.end()
    )
}
