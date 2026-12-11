//! Wheel binds: `bind $mod+WheelUp { ... }`, `bind $mod+WheelRight:cooldown=150 { ... }`.
//!
//! The combo is modifiers plus one of `WheelUp`, `WheelDown`, `WheelLeft` or
//! `WheelRight` (niri's `WheelScroll*` spelling is accepted too), with the
//! optional `:locked` and `:cooldown=<ms>` flags. Like pointer-button binds
//! they share the `bind` syntax and the action path of keybinds, are top level
//! only, and need a modifier so a bind cannot take every ordinary scroll.

use super::*;

/// The direction of one wheel step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum WheelDirection {
    Up,
    Down,
    Left,
    Right,
}

impl WheelDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        let name = name.strip_prefix("wheel")?;
        match name.strip_prefix("scroll").unwrap_or(name) {
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}

/// A parsed wheel bind.
#[derive(Debug, Clone)]
pub struct WheelBind {
    pub mods: Mods,
    pub direction: WheelDirection,
    pub action: Action,
    pub flags: BindFlags,
    /// The combo as written in the config, without the flag suffix.
    pub combo: String,
    /// The action text exactly as written, for the IPC `binds` query.
    pub action_text: String,
}

/// True when the combo's last `+` part (before any `:` flag) names a wheel.
pub(super) fn is_wheel_combo(combo: &str) -> bool {
    let base = combo.split(':').next().unwrap_or(combo);
    base.rsplit('+')
        .next()
        .is_some_and(|key| key.trim().to_ascii_lowercase().starts_with("wheel"))
}

/// Parses a wheel combo and its action, pushing a warning and returning
/// `None` when the bind must be skipped.
pub(super) fn parse_wheel_bind(
    combo: &str,
    action: &str,
    warnings: &mut Vec<String>,
) -> Option<WheelBind> {
    let mut skip = |msg| {
        warnings::push(warnings, msg);
        None
    };
    let (base, flags) = match split_wheel_flags(combo) {
        Ok(parsed) => parsed,
        Err(msg) => return skip(msg),
    };
    let mut mods = Mods::default();
    let mut others = Vec::new();
    for part in base.split('+') {
        match part.trim().to_ascii_lowercase().as_str() {
            "super" | "logo" | "mod4" => mods.logo = true,
            "ctrl" | "control" => mods.ctrl = true,
            "alt" | "mod1" => mods.alt = true,
            "shift" => mods.shift = true,
            _ => others.push(part.trim()),
        }
    }
    let [name] = others.as_slice() else {
        return skip(format!(
            "Wheel bind \"{combo}\" must be modifiers plus one wheel direction, skipped"
        ));
    };
    let Some(direction) = WheelDirection::from_name(name) else {
        return skip(format!(
            "Unknown wheel direction \"{name}\" in keybind \"{combo}\" (expected WheelUp, WheelDown, WheelLeft or WheelRight), skipped"
        ));
    };
    if !(mods.ctrl || mods.alt || mods.shift || mods.logo) {
        return skip(format!(
            "Wheel bind \"{combo}\" needs at least one modifier (Super, Ctrl, Alt or Shift), skipped"
        ));
    }
    let Some(parsed) = parse_action(action) else {
        return skip(super::window_scope::unparsed_bind_warning(
            "wheel bind",
            action,
            combo,
        ));
    };
    Some(WheelBind {
        mods,
        direction,
        action: parsed,
        flags,
        combo: base.to_string(),
        action_text: action.to_string(),
    })
}

/// Parses every wheel combo among the raw top-level binds, drops actions a
/// disabled feature gates (`action_enabled`), and sorts by combo, direction
/// and action so the matching order never depends on hash-map iteration.
pub(super) fn lower_wheel_binds(
    raw: &HashMap<String, String>,
    sources: &warnings::LateSources,
    action_enabled: impl Fn(&Action) -> bool,
    warnings: &mut Vec<String>,
) -> Vec<WheelBind> {
    let mut binds: Vec<WheelBind> = raw
        .iter()
        .filter(|(combo, _)| is_wheel_combo(combo))
        .filter_map(|(combo, action)| {
            let _source = warnings::at(sources.bind(None, combo));
            parse_wheel_bind(combo, action, warnings)
        })
        .filter(|bind| action_enabled(&bind.action))
        .collect();
    binds.sort_by(|a, b| {
        (&a.combo, a.direction, &a.action_text).cmp(&(&b.combo, b.direction, &b.action_text))
    });
    binds
}

/// Warns when a `mode <name> { }` table holds a wheel bind (they are top level
/// only). Returns `true` when `combo` is one and must be skipped.
pub(super) fn reject_wheel_bind_in_mode(
    combo: &str,
    mode: &str,
    warnings: &mut Vec<String>,
) -> bool {
    let wheel = is_wheel_combo(combo);
    if wheel {
        warnings::push(
            warnings,
            format!(
                "Wheel bind \"{combo}\" in mode \"{mode}\" is not supported (wheel binds are top level only), skipped"
            ),
        );
    }
    wheel
}

impl Config {
    /// A wheel bind built through the real parser.
    #[cfg(test)]
    pub(crate) fn test_wheel_bind(combo: &str, action: &str) -> WheelBind {
        let mut warnings = Vec::new();
        parse_wheel_bind(combo, action, &mut warnings).expect("test wheel bind must parse")
    }
}

#[cfg(test)]
#[path = "wheel_bind_tests.rs"]
mod tests;
