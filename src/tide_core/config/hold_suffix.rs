//! Long-press (`:hold` / `:hold=<ms>`) flag parsing and `input.hold_delay` validation.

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

/// Parses one flag as a long-press flag. `None` means the flag is not a hold
/// flag at all (`hold` or `hold=<ms>`, keyword case-insensitive, no spaces);
/// `Some(Err)` carries the warning for a hold flag with a bad delay.
pub(super) fn parse_hold_flag(flag: &str, combo: &str) -> Option<Result<BindHold, String>> {
    if flag.eq_ignore_ascii_case("hold") {
        return Some(Ok(BindHold { delay_ms: None }));
    }
    let (keyword, raw_ms) = flag.split_once('=')?;
    if !keyword.eq_ignore_ascii_case("hold") {
        return None;
    }
    if !raw_ms.is_empty() && raw_ms.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(ms) = raw_ms.parse::<u32>() {
            if (MIN_HOLD_DELAY_MS..=MAX_HOLD_DELAY_MS).contains(&ms) {
                return Some(Ok(BindHold { delay_ms: Some(ms) }));
            }
            return Some(Err(format!(
                "Hold delay {ms}ms in keybind \"{combo}\" must be {MIN_HOLD_DELAY_MS}..={MAX_HOLD_DELAY_MS}ms, skipped"
            )));
        }
    }
    Some(Err(format!(
        "Invalid hold delay \"{raw_ms}\" in keybind \"{combo}\" (expected {MIN_HOLD_DELAY_MS}..={MAX_HOLD_DELAY_MS}ms), skipped"
    )))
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
