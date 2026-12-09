//! Modifier and single-chord parsing for compositor mouse bindings and hold
//! chords such as `minimap.key`. Keybinds with helper keys go through
//! `actions::parse_keybind` instead.

use super::*;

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
