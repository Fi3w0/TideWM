//! Long-press (`:hold` / `:hold=<ms>`) suffix parsing and `input.hold_delay` validation.

/// Default global long-press threshold in milliseconds.
pub(super) const DEFAULT_HOLD_DELAY_MS: u32 = 400;
/// Shortest allowed hold delay in milliseconds.
pub(super) const MIN_HOLD_DELAY_MS: u32 = 100;
/// Longest allowed hold delay in milliseconds.
pub(super) const MAX_HOLD_DELAY_MS: u32 = 5000;

/// Hold metadata for a keybind declared with `:hold` or `:hold=<ms>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindHold {
    /// Per-bind threshold override in milliseconds, or `None` to use `input.hold_delay`.
    pub delay_ms: Option<u32>,
}

/// Splits an optional `:hold` or `:hold=<ms>` suffix from a keybind combo string.
///
/// Returns `(base_combo, hold)`. A `:` followed by anything other than `hold`
/// or `hold=<100..=5000>` (case-insensitive keyword, no spaces) returns a
/// warning message for the caller to push and skip the bind.
pub(super) fn split_hold_suffix(combo: &str) -> Result<(&str, Option<BindHold>), String> {
    let Some((base, suffix)) = combo.split_once(':') else {
        return Ok((combo, None));
    };
    if suffix.eq_ignore_ascii_case("hold") {
        return Ok((base, Some(BindHold { delay_ms: None })));
    }
    if let Some((keyword, raw_ms)) = suffix.split_once('=') {
        if keyword.eq_ignore_ascii_case("hold") {
            if !raw_ms.is_empty() && raw_ms.bytes().all(|b| b.is_ascii_digit()) {
                if let Ok(ms) = raw_ms.parse::<u32>() {
                    if (MIN_HOLD_DELAY_MS..=MAX_HOLD_DELAY_MS).contains(&ms) {
                        return Ok((base, Some(BindHold { delay_ms: Some(ms) })));
                    }
                    return Err(format!(
                        "Hold delay {ms}ms in keybind \"{combo}\" must be {MIN_HOLD_DELAY_MS}..={MAX_HOLD_DELAY_MS}ms, skipped"
                    ));
                }
            }
            return Err(format!(
                "Invalid hold delay \"{raw_ms}\" in keybind \"{combo}\" (expected {MIN_HOLD_DELAY_MS}..={MAX_HOLD_DELAY_MS}ms), skipped"
            ));
        }
    }
    Err(format!(
        "Unknown keybind suffix \":{suffix}\" in keybind \"{combo}\", skipped"
    ))
}

/// Applies `input { hold_delay = <ms> }`, keeping the previous value and
/// warning on invalid or out-of-range input.
pub(super) fn set_hold_delay(field: &mut u32, key: &str, value: &str) {
    match value.parse::<u32>() {
        Ok(ms) if (MIN_HOLD_DELAY_MS..=MAX_HOLD_DELAY_MS).contains(&ms) => *field = ms,
        _ => tracing::warn!(
            key,
            value,
            "Expected hold_delay in {MIN_HOLD_DELAY_MS}..={MAX_HOLD_DELAY_MS} ms, ignoring"
        ),
    }
}

#[cfg(test)]
#[path = "hold_tests.rs"]
mod tests;
