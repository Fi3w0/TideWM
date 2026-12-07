/// Default `border.animation_fps`.
pub(super) const BORDER_ANIMATION_FPS: u32 = 60;
/// Largest accepted `border.animation_fps`.
const BORDER_ANIMATION_FPS_MAX: u32 = 1000;

/// Parses `border.animation_fps`: `0` follows the output refresh rate,
/// `1` to [`BORDER_ANIMATION_FPS_MAX`] caps it. Anything else warns and
/// leaves the value unset, so the default (or the outer scope) applies.
pub(super) fn parse_border_animation_fps(value: &str) -> Option<u32> {
    match value.parse::<u32>() {
        Ok(fps) if fps <= BORDER_ANIMATION_FPS_MAX => Some(fps),
        _ => {
            tracing::warn!(
                value,
                "Expected border.animation_fps from 0 (follow the refresh rate) to {BORDER_ANIMATION_FPS_MAX}, using the default"
            );
            None
        }
    }
}
