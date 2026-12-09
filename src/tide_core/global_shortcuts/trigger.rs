//! Shortcut triggers: parsing an app's `preferred_trigger` and naming a
//! trigger back for `trigger_description`.
//!
//! The portal hands triggers over in the XDG shortcuts-spec form
//! (`CTRL+SHIFT+a`, `LOGO+F9`): modifiers `CTRL`, `ALT`, `SHIFT`, `NUM` and
//! `LOGO` joined to one xkbcommon keysym name with `+`. Wave's own spellings
//! (`Super`, `Ctrl`, `Control`, `Mod4`) are accepted as well, matched
//! case-insensitively, so a description TideWM produced parses back.

use std::fmt;

use smithay::input::keyboard::{xkb, Keysym};

use crate::config::Mods;

use super::MAX_TRIGGER_BYTES;

/// One chord: exact modifiers plus the unshifted key, compared the same way
/// Wave keybinds are (`Mods::matches`, raw keysym or its Latin alias).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Trigger {
    pub(crate) mods: Mods,
    pub(crate) keysym: Keysym,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TriggerError {
    TooLong,
    Empty,
    /// `NUM` or `CAPS`: lock state is ignored when matching, so a trigger
    /// that requires it could never be told apart from the plain chord.
    LockModifier(String),
    UnknownKey(String),
    /// More than one non-modifier key, or a key before a modifier.
    NotOneKey,
    /// The key itself is a modifier (`Shift_L`): grabbing it would take the
    /// modifier away from every client.
    ModifierKey,
}

impl fmt::Display for TriggerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "trigger longer than {MAX_TRIGGER_BYTES} bytes"),
            Self::Empty => f.write_str("empty trigger"),
            Self::LockModifier(name) => write!(f, "lock modifier {name} is not supported"),
            Self::UnknownKey(name) => write!(f, "unknown key {name}"),
            Self::NotOneKey => f.write_str("trigger needs exactly one key after its modifiers"),
            Self::ModifierKey => f.write_str("a modifier key cannot be the trigger key"),
        }
    }
}

impl Trigger {
    pub(crate) fn parse(text: &str) -> Result<Self, TriggerError> {
        if text.len() > MAX_TRIGGER_BYTES {
            return Err(TriggerError::TooLong);
        }
        let text = text.trim();
        if text.is_empty() {
            return Err(TriggerError::Empty);
        }
        let mut mods = Mods::default();
        let mut key = None;
        for part in text.split('+').map(str::trim) {
            if key.is_some() || part.is_empty() {
                return Err(TriggerError::NotOneKey);
            }
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mods.ctrl = true,
                "alt" => mods.alt = true,
                "shift" => mods.shift = true,
                "logo" | "super" | "mod4" => mods.logo = true,
                "num" | "caps" => return Err(TriggerError::LockModifier(part.to_string())),
                _ => key = Some(part),
            }
        }
        let name = key.ok_or(TriggerError::NotOneKey)?;
        let keysym = xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE);
        if keysym.raw() == 0 {
            return Err(TriggerError::UnknownKey(name.to_string()));
        }
        if keysym.is_modifier_key() {
            return Err(TriggerError::ModifierKey);
        }
        Ok(Self { mods, keysym })
    }

    /// Whether an app may claim this chord without the user naming it in
    /// Wave. A chord with no Ctrl, Alt or Logo would take a typing key (or
    /// Shift plus one) away from every window, so only keys that never type
    /// text (F-keys, media and other XF86 keys, Pause, Scroll Lock, Print)
    /// may go without one.
    pub(crate) fn safe_to_auto_bind(&self) -> bool {
        if self.mods.ctrl || self.mods.alt || self.mods.logo {
            return true;
        }
        let raw = self.keysym.raw();
        self.keysym.is_function_key()
            || (0x1008_0000..=0x1008_ffff).contains(&raw)
            || matches!(
                self.keysym,
                Keysym::Pause | Keysym::Scroll_Lock | Keysym::Print
            )
    }

    /// Exact chord match against a key press, using the raw keysym first and
    /// the Latin alias from another layout second, like Wave binds.
    pub(crate) fn matches(&self, held: Mods, keysym: Keysym, latin: Option<Keysym>) -> bool {
        self.mods == held && (self.keysym == keysym || latin == Some(self.keysym))
    }
}

/// Wave's spelling, which also parses back: `Super+Shift+F9`, `Ctrl+Alt+P`.
impl fmt::Display for Trigger {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [
            (self.mods.logo, "Super+"),
            (self.mods.ctrl, "Ctrl+"),
            (self.mods.alt, "Alt+"),
            (self.mods.shift, "Shift+"),
        ] {
            if held {
                f.write_str(name)?;
            }
        }
        let name = xkb::keysym_get_name(self.keysym);
        let mut chars = name.chars();
        match (chars.next(), chars.next()) {
            (Some(letter), None) => write!(f, "{}", letter.to_ascii_uppercase()),
            _ => f.write_str(&name),
        }
    }
}
