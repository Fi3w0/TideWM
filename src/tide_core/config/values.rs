/// Levenshtein distance over `char`s (insert, delete, substitute). Config
/// names are short ASCII strings, so the plain two-row dynamic program
/// is plenty and no dependency is needed.
fn levenshtein(a: &str, b: &str) -> usize {
    let b_len = b.chars().count();
    let mut previous: Vec<usize> = (0..=b_len).collect();
    let mut current = vec![0; b_len + 1];
    for (i, a_char) in a.chars().enumerate() {
        current[0] = i + 1;
        for (j, b_char) in b.chars().enumerate() {
            let substitute = previous[j] + usize::from(a_char != b_char);
            current[j + 1] = (previous[j + 1] + 1).min(current[j] + 1).min(substitute);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b_len]
}

/// The candidate `unknown` most plausibly is a typo of, or `None` when
/// nothing is close enough to guess. Comparison is case-insensitive; a
/// candidate is close enough when its edit distance is at most 2 or a
/// third of the input length and strictly shorter than `unknown` (so a
/// short name sharing nothing with the input never wins). A case-only
/// correction has distance zero. Ties keep the first candidate in slice
/// order.
pub(super) fn closest_match<'a>(unknown: &str, candidates: &[&'a str]) -> Option<&'a str> {
    let length = unknown.chars().count();
    if length == 0 {
        return None;
    }
    let limit = 2.max(length / 3);
    let mut best: Option<(usize, &'a str)> = None;
    for candidate in candidates {
        if unknown == *candidate {
            return None;
        }
        if length.abs_diff(candidate.chars().count()) > limit {
            continue;
        }
        let distance = levenshtein(
            &unknown.to_ascii_lowercase(),
            &candidate.to_ascii_lowercase(),
        );
        if distance > limit || distance >= length {
            continue;
        }
        if best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, candidate));
        }
    }
    best.map(|(_, candidate)| candidate)
}

/// Parses the Wave engine's serialized list form (`["a", "b"]`) into
/// items; returns `None` for anything that is not a list.
pub(super) fn parse_list_value(value: &str) -> Option<Vec<String>> {
    let value = value.trim();
    if !value.starts_with('[') || !value.ends_with(']') {
        return None;
    }
    let inner = &value[1..value.len() - 1];
    let mut items = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                items.push(current.trim().to_string());
                current.clear();
            }
            '\\' if in_quotes => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            _ => current.push(c),
        }
    }
    items.push(current.trim().to_string());
    let items: Vec<String> = items.into_iter().filter(|s| !s.is_empty()).collect();
    if items.is_empty() {
        None
    } else {
        Some(items)
    }
}

/// Parses a duration value into milliseconds: a bare number of
/// milliseconds (the `_ms` keys) or a unit-suffixed literal (`600ms`, `1.5s`,
/// `90m`) as the Wave engine's duration values serialize to. Returns
/// `None` for zero/negative or unparseable values.
pub(super) fn parse_duration_ms(value: &str) -> Option<u32> {
    parse_duration_ms_including_zero(value).filter(|ms| *ms > 0)
}

/// The non-negative duration parser used by fields where zero has an
/// explicit meaning. Keep this separate from [`parse_duration_ms`] so the
/// many animation lifetimes that require progress cannot silently become
/// zero-length while values such as `workspace_motion_delay = 0ms` remain
/// valid.
pub(super) fn parse_duration_ms_including_zero(value: &str) -> Option<u32> {
    let value = value.trim();
    let (num, scale) = if let Some(num) = value.strip_suffix("ms") {
        (num, 1.0)
    } else if let Some(num) = value.strip_suffix('s') {
        (num, 1000.0)
    } else if let Some(num) = value.strip_suffix('m') {
        (num, 60_000.0)
    } else {
        (value, 1.0)
    };
    let n = num.trim().parse::<f64>().ok()?;
    if !n.is_finite() || n < 0.0 {
        return None;
    }
    let ms = (n * scale).round();
    if !ms.is_finite() || ms > f64::from(u32::MAX) {
        return None;
    }
    Some(ms as u32)
}

/// The items of a Wave list value (`[a, b]`), or a lone scalar as a
/// one-item list.
pub(super) fn list_items(value: &str) -> Vec<String> {
    parse_list_value(value).unwrap_or_else(|| vec![value.trim().to_string()])
}

/// Parses a list of non-negative integers. `None` when any item fails to
/// parse. Used by the caustics idle-decay tiers.
pub(super) fn parse_u32_list(value: &str) -> Option<Vec<u32>> {
    let items = list_items(value);
    let list: Vec<u32> = items
        .iter()
        .map(|token| token.parse::<u32>().ok())
        .collect::<Option<Vec<_>>>()?;
    (!list.is_empty()).then_some(list)
}

/// A list of duration values (`[600ms, 1s]`). Each item goes through
/// [`parse_duration_ms`].
pub(super) fn parse_duration_list(value: &str) -> Option<Vec<u64>> {
    let items = list_items(value);
    let list: Vec<u64> = items
        .iter()
        .map(|item| parse_duration_ms(item).map(u64::from))
        .collect::<Option<Vec<_>>>()?;
    (!list.is_empty()).then_some(list)
}

pub(super) fn parse_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

pub(super) fn decode_hex_rgb(hex: &str) -> Option<[f32; 3]> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let hex = match hex.len() {
        6 => hex,
        8 => &hex[..6],
        _ => return None,
    };
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0])
}

/// Shadow colors keep their alpha channel, unlike ripple/frost colors which
/// have a separate dedicated alpha knob. Accepts bare or `#` hex
/// (`RRGGBB` or `RRGGBBAA`).
pub(super) fn parse_rgba_color(value: &str) -> Option<[f32; 4]> {
    let value = value
        .trim()
        .strip_prefix('#')
        .unwrap_or_else(|| value.trim());
    decode_hex_rgba(value)
}

fn decode_hex_rgba(hex: &str) -> Option<[f32; 4]> {
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let (rgb, alpha) = match hex.len() {
        6 => (hex, 255),
        8 => (&hex[..6], u8::from_str_radix(&hex[6..8], 16).ok()?),
        _ => return None,
    };
    let color = decode_hex_rgb(rgb)?;
    Some([color[0], color[1], color[2], alpha as f32 / 255.0])
}

pub(super) fn parse_f32_clamped(value: &str, min: f32, max: f32, key: &str) -> Option<f32> {
    match value.trim().parse::<f32>() {
        Ok(parsed) if parsed.is_finite() => Some(clamp_f32_warn(parsed, min, max, key)),
        _ => {
            tracing::warn!(
                value,
                key,
                "Expected a finite number from {min} to {max}, ignoring"
            );
            None
        }
    }
}

/// Clamps `value` into `min..=max` and says so, so an out-of-range number
/// is a visible config warning and not a silent rewrite. The warning names
/// the key, the given value and the value used. `value` must be finite;
/// callers reject NaN and infinity first.
pub(super) fn clamp_warn<T>(value: T, min: T, max: T, key: &str) -> T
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
    tracing::warn!(
        key,
        value = %value,
        min = %min,
        max = %max,
        "Value is outside the supported range, using {clamped}"
    );
    clamped
}

pub(super) fn clamp_f32_warn(value: f32, min: f32, max: f32, key: &str) -> f32 {
    clamp_warn(value, min, max, key)
}

/// [`clamp_f32_warn`] for whole numbers (pixel gaps, counts).
pub(super) fn clamp_i32_warn(value: i32, min: i32, max: i32, key: &str) -> i32 {
    clamp_warn(value, min, max, key)
}

/// Parses an integer and clamps it into `min..=max`, warning when it had
/// to. A non-number warns and returns `None`.
pub(super) fn parse_i32_clamped(value: &str, min: i32, max: i32, key: &str) -> Option<i32> {
    match value.trim().parse::<i32>() {
        Ok(parsed) => Some(clamp_i32_warn(parsed, min, max, key)),
        Err(_) => {
            tracing::warn!(value, key, "Expected an integer, ignoring");
            None
        }
    }
}

/// Pixel gap range shared by `gaps`, `workspace_gaps` and `output { gaps }`.
/// A small negative gap (tiles overlapping by a few pixels) stays valid, and
/// `parse_workspace_gaps` has a test for it; far larger ones invert tile
/// rectangles. The upper bound matches the snap and Ocean gap clamps.
pub(super) const GAP_RANGE: (i32, i32) = (-64, 256);

/// Validates the platform-independent subset accepted by Unix `setenv`.
/// Keeping this beside config lowering turns malformed Wave entries into a
/// visible diagnostic instead of letting `std::env::set_var` panic during
/// compositor startup. Values are deliberately not included in diagnostics:
/// environment variables can carry secrets.
pub(crate) fn validate_env_entry(key: &str, value: &str) -> Result<(), &'static str> {
    if key.is_empty() {
        return Err("name must not be empty");
    }
    if key.contains('=') {
        return Err("name must not contain '='");
    }
    if key.contains('\0') {
        return Err("name must not contain NUL");
    }
    if value.contains('\0') {
        return Err("value must not contain NUL");
    }
    Ok(())
}

/// Mutates `field` only on a successful parse -- a bad value logs a
/// warning and leaves whatever was already there (the default, or an
/// earlier include's value) rather than silently resetting it.
pub(super) fn set_bool(field: &mut bool, key: &str, value: &str) {
    match value {
        "true" => *field = true,
        "false" => *field = false,
        _ => tracing::warn!(key, value, "Expected `true` or `false`, ignoring"),
    }
}

pub(super) fn set_opt_bool(field: &mut Option<bool>, key: &str, value: &str) {
    match value {
        "true" => *field = Some(true),
        "false" => *field = Some(false),
        _ => tracing::warn!(key, value, "Expected `true` or `false`, ignoring"),
    }
}

pub(super) fn set_i32(field: &mut i32, key: &str, value: &str) {
    match value.parse() {
        Ok(n) => *field = n,
        Err(_) => tracing::warn!(key, value, "Expected an integer, ignoring"),
    }
}

/// [`set_i32`] that clamps into `min..=max` and warns when it had to.
pub(super) fn set_i32_clamped(field: &mut i32, key: &str, value: &str, min: i32, max: i32) {
    if let Some(n) = parse_i32_clamped(value, min, max, key) {
        *field = n;
    }
}

#[cfg(test)]
pub(super) fn set_f64(field: &mut f64, key: &str, value: &str) {
    match value.parse::<f64>() {
        Ok(n) if n.is_finite() => *field = n,
        _ => tracing::warn!(key, value, "Expected a finite number, ignoring"),
    }
}

/// [`set_f32_clamped`] for `f64` fields.
pub(super) fn set_f64_clamped(field: &mut f64, key: &str, value: &str, min: f64, max: f64) {
    match value.trim().parse::<f64>() {
        Ok(n) if n.is_finite() => *field = clamp_warn(n, min, max, key),
        _ => tracing::warn!(
            key,
            value,
            "Expected a finite number from {min} to {max}, ignoring"
        ),
    }
}

/// [`set_i32_clamped`] for `f32` fields: a finite number clamped into
/// `min..=max` with a warning when it had to move; anything else warns and
/// leaves the field alone.
pub(super) fn set_f32_clamped(field: &mut f32, key: &str, value: &str, min: f32, max: f32) {
    if let Some(n) = parse_f32_clamped(value, min, max, key) {
        *field = n;
    }
}

/// [`set_f32_clamped`] for an optional override field.
pub(super) fn set_opt_f32_clamped(
    field: &mut Option<f32>,
    key: &str,
    value: &str,
    min: f32,
    max: f32,
) {
    if let Some(n) = parse_f32_clamped(value, min, max, key) {
        *field = Some(n);
    }
}
