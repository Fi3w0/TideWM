//! The `Mods` modifier set, plus modifier and single-chord parsing for
//! compositor mouse bindings and hold chords such as `minimap.key`. Keybinds
//! with helper keys go through `actions::parse_keybind` instead.

use super::*;

/// Modifier state a keybind requires. Matched against `ModifiersState` ignoring
/// caps lock / num lock, so those don't break matching.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub logo: bool,
}

impl Mods {
    pub fn matches(&self, state: &ModifiersState) -> bool {
        self.ctrl == state.ctrl
            && self.alt == state.alt
            && self.shift == state.shift
            && self.logo == state.logo
    }

    /// Whether every configured modifier is present in a physically-held
    /// modifier set. Extra held modifiers are deliberately allowed so, for
    /// example, Alt+Shift+drag still behaves like Alt+drag.
    pub fn is_held_by(&self, held: Self) -> bool {
        (!self.ctrl || held.ctrl)
            && (!self.alt || held.alt)
            && (!self.shift || held.shift)
            && (!self.logo || held.logo)
    }
}

/// Parses the modifier-only side of compositor mouse bindings. An empty
/// modifier is rejected deliberately: otherwise an ordinary click would
/// unexpectedly start moving or resizing a window.
pub(super) fn parse_modifiers(value: &str) -> Option<Mods> {
    let mut mods = Mods::default();
    let mut saw_modifier = false;

    for part in value.split('+') {
        match part.trim().to_lowercase().as_str() {
            "super" | "logo" | "mod4" => mods.logo = true,
            "ctrl" | "control" => mods.ctrl = true,
            "alt" | "mod1" => mods.alt = true,
            "shift" => mods.shift = true,
            _ => return None,
        }
        saw_modifier = true;
    }

    saw_modifier.then_some(mods)
}

/// Parses a `minimap.key`-style hold chord: modifiers plus exactly one
/// ordinary trigger key, no multi-key helper support (unlike
/// `parse_keybind`'s `held_keysyms`) -- a hold gesture only needs to know
/// its own single terminal key, not a chain of helper modifiers.
pub(super) fn parse_simple_chord(combo: &str) -> Option<(Mods, Keysym)> {
    let mut mods = Mods::default();
    let mut key_name = None;

    for part in combo.split('+') {
        match part.trim().to_lowercase().as_str() {
            "super" | "logo" | "mod4" => mods.logo = true,
            "ctrl" | "control" => mods.ctrl = true,
            "alt" | "mod1" => mods.alt = true,
            "shift" => mods.shift = true,
            other if key_name.is_none() => key_name = Some(other.to_string()),
            _ => return None,
        }
    }

    let keysym = xkb::keysym_from_name(&key_name?, xkb::KEYSYM_CASE_INSENSITIVE);
    (keysym.raw() != 0).then_some((mods, keysym))
}

/// Keys almost never meant to be bound bare (no modifier) in the base
/// keybind table: doing so steals that key from every focused client,
/// including plain typing. Single ASCII letters/digits plus the common
/// editing keys. Deliberately excludes F-keys, media keys, and arrows,
/// which are commonly and safely bound bare.
pub(super) fn is_typing_key(key_name: &str) -> bool {
    match key_name.to_lowercase().as_str() {
        "return" | "enter" | "kp_enter" | "tab" | "space" | "backspace" | "escape" => true,
        name => name.chars().count() == 1 && name.chars().next().unwrap().is_ascii_alphanumeric(),
    }
}
