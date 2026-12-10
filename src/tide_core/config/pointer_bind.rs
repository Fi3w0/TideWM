//! Pointer-button binds: `bind $mod+BTN_MIDDLE:drag { begin-move }`.
//!
//! The combo is modifiers plus a button name with an optional `:click`
//! (default), `:drag` or `:release` flag, in the same suffix style as `:hold`
//! keybinds. They share the `bind` syntax and the action path of keybinds.

use super::*;

/// Default pointer travel in logical pixels before a held bound button counts as a drag.
pub(super) const DEFAULT_BIND_DRAG_THRESHOLD: u32 = 8;
/// Smallest allowed `input.bind_drag_threshold` in logical pixels.
pub(super) const MIN_BIND_DRAG_THRESHOLD: u32 = 1;
/// Largest allowed `input.bind_drag_threshold` in logical pixels.
pub(super) const MAX_BIND_DRAG_THRESHOLD: u32 = 200;

/// Linux evdev pointer button codes a bind can name.
pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;
pub const BTN_SIDE: u32 = 0x113;
pub const BTN_EXTRA: u32 = 0x114;
pub const BTN_FORWARD: u32 = 0x115;
pub const BTN_BACK: u32 = 0x116;
pub const BTN_TASK: u32 = 0x117;

const BUTTONS: [(&str, u32); 8] = [
    ("BTN_LEFT", BTN_LEFT),
    ("BTN_RIGHT", BTN_RIGHT),
    ("BTN_MIDDLE", BTN_MIDDLE),
    ("BTN_SIDE", BTN_SIDE),
    ("BTN_EXTRA", BTN_EXTRA),
    ("BTN_FORWARD", BTN_FORWARD),
    ("BTN_BACK", BTN_BACK),
    ("BTN_TASK", BTN_TASK),
];

/// When a pointer bind fires, chosen by the combo's suffix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PointerTrigger {
    /// Press and release without moving past the drag threshold (no suffix, or `:click`).
    Click,
    /// Once, when the pointer passes the threshold while the button is held (`:drag`).
    Drag,
    /// On release, whether or not the pointer moved (`:release`).
    Release,
}

impl PointerTrigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::Drag => "drag",
            Self::Release => "release",
        }
    }
}

/// What a pointer bind runs. `BeginMove` and `BeginResize` start the same
/// interactive grabs `drag_modifier` does, and exist only for `:drag`.
#[derive(Debug, Clone)]
pub enum PointerAction {
    Run(Action),
    BeginMove,
    BeginResize,
}

/// A parsed pointer-button bind.
#[derive(Debug, Clone)]
pub struct PointerBind {
    pub mods: Mods,
    pub button: u32,
    pub trigger: PointerTrigger,
    pub action: PointerAction,
    /// The combo as written in the config, without the flag suffix.
    pub combo: String,
    /// The action text exactly as written, for the IPC `binds` query.
    pub action_text: String,
}

/// The evdev name of a bindable button code.
pub fn button_name(code: u32) -> Option<&'static str> {
    BUTTONS
        .iter()
        .find(|(_, button)| *button == code)
        .map(|(name, _)| *name)
}

fn button_from_name(name: &str) -> Option<u32> {
    BUTTONS
        .iter()
        .find(|(candidate, _)| candidate.eq_ignore_ascii_case(name))
        .map(|(_, button)| *button)
}

/// True when the combo's last `+` part (before any `:` flag) names a button.
pub(super) fn is_pointer_combo(combo: &str) -> bool {
    let base = combo.split(':').next().unwrap_or(combo);
    base.rsplit('+')
        .next()
        .is_some_and(|key| key.trim().to_ascii_lowercase().starts_with("btn_"))
}

/// Parses a pointer combo and its action, pushing a warning and returning
/// `None` when the bind must be skipped. A bare button (no modifier) is
/// refused so a bind cannot take ordinary clicks from every client.
pub(super) fn parse_pointer_bind(
    combo: &str,
    action: &str,
    warnings: &mut Vec<String>,
) -> Option<PointerBind> {
    let mut skip = |msg| {
        warnings::push(warnings, msg);
        None
    };
    let (base, trigger) = match combo.split_once(':') {
        None => (combo, PointerTrigger::Click),
        Some((base, suffix)) => {
            let trigger = match suffix.to_ascii_lowercase().as_str() {
                "click" => PointerTrigger::Click,
                "drag" => PointerTrigger::Drag,
                "release" => PointerTrigger::Release,
                _ => {
                    return skip(format!(
                        "Unknown pointer bind suffix \":{suffix}\" in keybind \"{combo}\", skipped"
                    ))
                }
            };
            (base, trigger)
        }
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
            "Pointer bind \"{combo}\" must be modifiers plus one button, skipped"
        ));
    };
    let Some(button) = button_from_name(name) else {
        return skip(format!(
            "Unknown pointer button \"{name}\" in keybind \"{combo}\" (expected BTN_LEFT, BTN_RIGHT, BTN_MIDDLE, BTN_SIDE, BTN_EXTRA, BTN_FORWARD, BTN_BACK or BTN_TASK), skipped"
        ));
    };
    if !(mods.ctrl || mods.alt || mods.shift || mods.logo) {
        return skip(format!(
            "Pointer bind \"{combo}\" needs at least one modifier (Super, Ctrl, Alt or Shift), skipped"
        ));
    }

    let parsed = match action {
        "begin-move" | "begin-resize" if trigger != PointerTrigger::Drag => {
            return skip(format!(
                "Action \"{action}\" in pointer bind \"{combo}\" needs the :drag flag, skipped"
            ));
        }
        "begin-move" => PointerAction::BeginMove,
        "begin-resize" => PointerAction::BeginResize,
        other => match parse_action(other) {
            Some(parsed) => PointerAction::Run(parsed),
            None => {
                return skip(super::window_scope::unparsed_bind_warning(
                    "pointer bind",
                    action,
                    combo,
                ))
            }
        },
    };

    Some(PointerBind {
        mods,
        button,
        trigger,
        action: parsed,
        combo: base.to_string(),
        action_text: action.to_string(),
    })
}

/// Parses every pointer combo among the raw top-level binds, drops actions a
/// disabled feature gates (`action_enabled`), and sorts by combo then flag so
/// the matching order never depends on hash-map iteration.
pub(super) fn lower_pointer_binds(
    raw: &HashMap<String, String>,
    sources: &warnings::LateSources,
    action_enabled: impl Fn(&Action) -> bool,
    warnings: &mut Vec<String>,
) -> Vec<PointerBind> {
    let mut binds: Vec<PointerBind> = raw
        .iter()
        .filter(|(combo, _)| is_pointer_combo(combo))
        .filter_map(|(combo, action)| {
            let _source = warnings::at(sources.bind(None, combo));
            parse_pointer_bind(combo, action, warnings)
        })
        .filter(|bind| match &bind.action {
            PointerAction::Run(action) => action_enabled(action),
            _ => true,
        })
        .collect();
    binds.sort_by(|a, b| {
        (&a.combo, a.trigger, &a.action_text).cmp(&(&b.combo, b.trigger, &b.action_text))
    });
    binds
}

/// Warns when a `mode <name> { }` table holds a pointer bind (they are top
/// level only). Returns `true` when `combo` is one and must be skipped.
pub(super) fn reject_pointer_bind_in_mode(
    combo: &str,
    mode: &str,
    warnings: &mut Vec<String>,
) -> bool {
    let pointer = is_pointer_combo(combo);
    if pointer {
        warnings::push(
            warnings,
            format!(
                "Pointer bind \"{combo}\" in mode \"{mode}\" is not supported (pointer binds are top level only), skipped"
            ),
        );
    }
    pointer
}

impl Config {
    /// A pointer-button bind built through the real parser.
    #[cfg(test)]
    pub(crate) fn test_pointer_bind(combo: &str, action: &str) -> PointerBind {
        let mut warnings = Vec::new();
        parse_pointer_bind(combo, action, &mut warnings).expect("test pointer bind must parse")
    }
}

/// Applies `input { bind_drag_threshold = <px> }`, keeping the previous value
/// and warning on invalid or out-of-range input.
pub(super) fn set_bind_drag_threshold(field: &mut u32, key: &str, value: &str) {
    match value.parse::<u32>() {
        Ok(px) if (MIN_BIND_DRAG_THRESHOLD..=MAX_BIND_DRAG_THRESHOLD).contains(&px) => *field = px,
        _ => tracing::warn!(
            key,
            value,
            "Expected bind_drag_threshold in {MIN_BIND_DRAG_THRESHOLD}..={MAX_BIND_DRAG_THRESHOLD} px, ignoring"
        ),
    }
}

#[cfg(test)]
#[path = "pointer_bind_tests.rs"]
mod tests;
