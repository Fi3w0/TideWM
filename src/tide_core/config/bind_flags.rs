//! Flags after the `:` of a bind combo: `release`, `locked`, `repeat`,
//! `cooldown=<ms>` and (keys only) `hold`. They stack, one per `:`, in any
//! order: `bind XF86AudioRaiseVolume:locked:repeat:cooldown=50 { ... }`.

use super::hold_suffix::parse_hold_flag;
use super::{warnings, BindHold, Keybind, Keysym, Mods};

/// Shortest allowed `cooldown=<ms>`.
pub(super) const MIN_COOLDOWN_MS: u32 = 1;
/// Longest allowed `cooldown=<ms>`.
pub(super) const MAX_COOLDOWN_MS: u32 = 10_000;

/// Behaviour flags of one key or wheel bind. The default is an ordinary press
/// bind that is off while the session is locked, does not repeat and has no
/// cooldown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct BindFlags {
    /// Fires when the key is released instead of when it is pressed.
    pub release: bool,
    /// Also fires while the session is locked. Off unless asked for.
    pub locked: bool,
    /// While the key stays held, fires again at the keyboard repeat rate.
    pub repeat: bool,
    /// Minimum milliseconds between two firings of this bind.
    pub cooldown_ms: Option<u32>,
}

/// Parses `cooldown=<ms>`. `None` means the flag is not a cooldown flag.
pub(super) fn parse_cooldown_flag(flag: &str, combo: &str) -> Option<Result<u32, String>> {
    let (keyword, raw) = flag.split_once('=')?;
    if !keyword.eq_ignore_ascii_case("cooldown") {
        return None;
    }
    if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(ms) = raw.parse::<u32>() {
            if (MIN_COOLDOWN_MS..=MAX_COOLDOWN_MS).contains(&ms) {
                return Some(Ok(ms));
            }
        }
    }
    Some(Err(format!(
        "Invalid cooldown \"{raw}\" in keybind \"{combo}\" (expected {MIN_COOLDOWN_MS}..={MAX_COOLDOWN_MS}ms), skipped"
    )))
}

/// A combo split into its key part and flags.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct KeyCombo<'a> {
    pub base: &'a str,
    pub hold: Option<BindHold>,
    pub flags: BindFlags,
}

/// Splits `Super+Q:hold:cooldown=300` style key combos. Any flag that is
/// unknown, repeated, or that cannot combine with another returns the warning
/// text for the caller to push (the bind is then skipped).
pub(super) fn split_key_flags(combo: &str) -> Result<KeyCombo<'_>, String> {
    let Some((base, rest)) = combo.split_once(':') else {
        return Ok(KeyCombo {
            base: combo,
            hold: None,
            flags: BindFlags::default(),
        });
    };
    let mut hold = None;
    let mut flags = BindFlags::default();
    let dup = |name: &str| format!("Flag \":{name}\" given twice in keybind \"{combo}\", skipped");
    for flag in rest.split(':') {
        if let Some(parsed) = parse_hold_flag(flag, combo) {
            if hold.replace(parsed?).is_some() {
                return Err(dup("hold"));
            }
        } else if let Some(parsed) = parse_cooldown_flag(flag, combo) {
            if flags.cooldown_ms.replace(parsed?).is_some() {
                return Err(dup("cooldown"));
            }
        } else if flag.eq_ignore_ascii_case("release") {
            if std::mem::replace(&mut flags.release, true) {
                return Err(dup("release"));
            }
        } else if flag.eq_ignore_ascii_case("locked") {
            if std::mem::replace(&mut flags.locked, true) {
                return Err(dup("locked"));
            }
        } else if flag.eq_ignore_ascii_case("repeat") {
            if std::mem::replace(&mut flags.repeat, true) {
                return Err(dup("repeat"));
            }
        } else {
            return Err(format!(
                "Unknown keybind suffix \":{flag}\" in keybind \"{combo}\", skipped"
            ));
        }
    }
    let clash = |a: &str, b: &str| {
        Err(format!(
            "Flags \":{a}\" and \":{b}\" cannot combine in keybind \"{combo}\", skipped"
        ))
    };
    if hold.is_some() && flags.release {
        return clash("hold", "release");
    }
    if hold.is_some() && flags.repeat {
        return clash("hold", "repeat");
    }
    if hold.is_some() && flags.locked {
        return clash("hold", "locked");
    }
    if hold.is_some() && flags.cooldown_ms.is_some() {
        return clash("hold", "cooldown");
    }
    if flags.release && flags.repeat {
        return clash("release", "repeat");
    }
    Ok(KeyCombo { base, hold, flags })
}

/// Splits `Super+WheelUp:locked:cooldown=150` style wheel combos. Wheel binds
/// take `locked` and `cooldown=<ms>` only.
pub(super) fn split_wheel_flags(combo: &str) -> Result<(&str, BindFlags), String> {
    let Some((base, rest)) = combo.split_once(':') else {
        return Ok((combo, BindFlags::default()));
    };
    let mut flags = BindFlags::default();
    for flag in rest.split(':') {
        if let Some(parsed) = parse_cooldown_flag(flag, combo) {
            if flags.cooldown_ms.replace(parsed?).is_some() {
                return Err(format!(
                    "Flag \":cooldown\" given twice in wheel bind \"{combo}\", skipped"
                ));
            }
        } else if flag.eq_ignore_ascii_case("locked") {
            if std::mem::replace(&mut flags.locked, true) {
                return Err(format!(
                    "Flag \":locked\" given twice in wheel bind \"{combo}\", skipped"
                ));
            }
        } else {
            return Err(format!(
                "Unknown wheel bind suffix \":{flag}\" in keybind \"{combo}\" (expected :locked or :cooldown=<ms>), skipped"
            ));
        }
    }
    Ok((base, flags))
}

/// A press bind that shares its chord with a `:hold` bind is deferred until
/// the key comes up, so it cannot repeat. Drops `:repeat` from such a bind and
/// says so, instead of leaving a flag that silently does nothing.
pub(super) fn drop_repeat_beside_hold(
    mut table: Vec<Keybind>,
    mode: Option<&str>,
    warnings: &mut Vec<String>,
) -> Vec<Keybind> {
    let holds: Vec<(Keysym, Mods, Vec<Keysym>)> = table
        .iter()
        .filter(|bind| bind.hold.is_some())
        .map(|bind| (bind.keysym, bind.mods, bind.held_keysyms.clone()))
        .collect();
    for bind in table.iter_mut().filter(|bind| bind.flags.repeat) {
        let chord = (bind.keysym, bind.mods, bind.held_keysyms.clone());
        if holds.contains(&chord) {
            bind.flags.repeat = false;
            let place = mode.map_or(String::new(), |mode| format!(" in mode \"{mode}\""));
            warnings::push(
                warnings,
                format!(
                    "Keybind \"{}:repeat\"{place} shares its chord with a :hold bind, which defers the press, so :repeat is ignored",
                    bind.combo
                ),
            );
        }
    }
    table
}

#[cfg(test)]
#[path = "bind_flags_tests.rs"]
mod tests;
