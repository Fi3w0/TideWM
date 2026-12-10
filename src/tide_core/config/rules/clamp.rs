//! Range handling for numeric window and layer rule values. Out-of-range
//! numbers are clamped, and the warning lands in the same list as
//! [`rule_warn`] so the panel and `tidectl` show it.

use super::rule_warn;

/// Clamps a rule's numeric value into `min..=max` and, when it had to
/// move, records a warning naming the key, the value given and the value
/// used.
pub(in crate::tide_core::config) fn rule_clamp<T>(
    warnings: &mut Vec<String>,
    block: &str,
    key: &str,
    value: T,
    (min, max): (T, T),
) -> T
where
    T: PartialOrd + Copy + std::fmt::Display,
{
    let clamped = if value < min {
        min
    } else if value > max {
        max
    } else {
        return value;
    };
    rule_warn(
        warnings,
        block,
        format!("{key} {value} is outside the supported range {min} to {max}, using {clamped}"),
    );
    clamped
}

/// Parses a rule value that must be a finite number from 0 to 1, clamping
/// with a warning when it is outside. A non-number is warned about and
/// ignored (`None`).
pub(in crate::tide_core::config) fn rule_unit(
    warnings: &mut Vec<String>,
    block: &str,
    key: &str,
    value: &str,
) -> Option<f32> {
    match value.parse::<f32>() {
        Ok(number) if number.is_finite() => {
            Some(rule_clamp(warnings, block, key, number, (0.0, 1.0)))
        }
        _ => {
            rule_warn(
                warnings,
                block,
                format!("{key} {value:?} is not a number from 0.0 to 1.0; ignored"),
            );
            None
        }
    }
}
