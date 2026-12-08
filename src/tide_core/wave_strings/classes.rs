//! The character-level helpers of the pattern matcher: plain search, the
//! special-character test and the `%a`-style classes.

use super::budget::{Budget, Outcome};

/// `memchr`-and-compare search used for plain finds (`lmemfind`), charging
/// one step per byte compared so an adversarial subject is still bounded.
pub(super) fn plain_find(
    src: &[u8],
    init: usize,
    pat: &[u8],
    budget: &mut Budget,
) -> Outcome<Option<usize>> {
    if pat.is_empty() {
        return Ok(Some(init));
    }
    if pat.len() > src.len() - init {
        return Ok(None);
    }
    for start in init..=src.len() - pat.len() {
        let matched = src[start..]
            .iter()
            .zip(pat)
            .take_while(|(a, b)| a == b)
            .count();
        budget.charge(matched as u64 + 1)?;
        if matched == pat.len() {
            return Ok(Some(start));
        }
    }
    Ok(None)
}

/// `nospecials`: whether the pattern has no pattern-matching characters.
pub(super) fn no_specials(pat: &[u8]) -> bool {
    !pat.iter().any(|c| b"^$*+?.([%-".contains(c))
}

/// The C-locale character classes (`match_class`).
pub(super) fn match_class(c: u8, class: u8) -> bool {
    let result = match class.to_ascii_lowercase() {
        b'a' => c.is_ascii_alphabetic(),
        b'c' => c < 32 || c == 127,
        b'd' => c.is_ascii_digit(),
        b'g' => (33..=126).contains(&c),
        b'l' => c.is_ascii_lowercase(),
        b'p' => c.is_ascii_punctuation(),
        b's' => c == b' ' || (9..=13).contains(&c),
        b'u' => c.is_ascii_uppercase(),
        b'w' => c.is_ascii_alphanumeric(),
        b'x' => c.is_ascii_hexdigit(),
        b'z' => c == 0,
        _ => return class == c,
    };
    if class.is_ascii_lowercase() {
        result
    } else {
        !result
    }
}
