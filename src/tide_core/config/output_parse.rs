//! Small parsers for `output { }` values.

use super::{AdaptiveSync, OutputTransformConfig};

/// `"1920x0"` -> `(1920, 0)`, the same `WxH` shorthand `parse_mode_str`
/// already uses for resolution, reused here for position.
pub(crate) fn parse_position(s: &str) -> Option<(i32, i32)> {
    let (x, y) = s.split_once('x')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

pub(super) fn parse_transform(s: &str) -> Option<OutputTransformConfig> {
    match s {
        "normal" => Some(OutputTransformConfig::Normal),
        "90" => Some(OutputTransformConfig::Rotate90),
        "180" => Some(OutputTransformConfig::Rotate180),
        "270" => Some(OutputTransformConfig::Rotate270),
        "flipped" => Some(OutputTransformConfig::Flipped),
        "flipped-90" => Some(OutputTransformConfig::Flipped90),
        "flipped-180" => Some(OutputTransformConfig::Flipped180),
        "flipped-270" => Some(OutputTransformConfig::Flipped270),
        _ => None,
    }
}

pub(crate) fn parse_adaptive_sync(s: &str) -> Option<AdaptiveSync> {
    match s {
        "off" | "false" => Some(AdaptiveSync::Off),
        "on" | "true" => Some(AdaptiveSync::On),
        "on-demand" | "on_demand" | "ondemand" => Some(AdaptiveSync::OnDemand),
        _ => None,
    }
}

/// Longest output selector accepted from config, actions and IPC.
const MAX_OUTPUT_SELECTOR_LEN: usize = 128;

/// A trimmed output selector, or `None` when it is empty, too long or holds
/// control characters.
pub(crate) fn valid_output_selector(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()
        && value.len() <= MAX_OUTPUT_SELECTOR_LEN
        && !value.chars().any(char::is_control))
    .then(|| value.to_string())
}
