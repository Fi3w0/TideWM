//! `toggle-output-shader` and `toggle-output-shader:<name>`: turn the
//! `scope = output` effects on and off for the session. Keybinds and IPC
//! parse the string the same way.

use super::Action;

/// Parses `toggle-output-shader` (every output effect) and
/// `toggle-output-shader:<name>` or `toggle-output-shader <name>` (one
/// definition). The name is lowercased like the definitions are; a name that
/// no definition could carry is not an action.
pub(super) fn parse(action: &str) -> Option<Action> {
    if action == "toggle-output-shader" {
        return Some(Action::ToggleOutputShader(None));
    }
    let name = action
        .strip_prefix("toggle-output-shader:")
        .or_else(|| action.strip_prefix("toggle-output-shader "))?
        .trim()
        .to_lowercase();
    (name != "none" && super::super::animation::valid_ripple_preset_name(&name))
        .then_some(Action::ToggleOutputShader(Some(name)))
}
