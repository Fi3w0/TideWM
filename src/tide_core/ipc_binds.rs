//! JSON serialization for the IPC `binds` query.

use serde_json::json;

use crate::config::{Config, Keybind};

/// Every keybind currently in effect, top-level (`mode: null`) and from
/// every named mode. Sorted because both sources come from hash maps;
/// `None` sorts before any mode name, so the base table comes first, and a
/// tap bind sorts before a hold bind on the same combo.
/// `rescue_keybinds` are deliberately absent: they are not active binds.
/// `combo` omits the `:hold` suffix; `hold` and `hold_ms` (the effective
/// threshold, `null` for a tap bind) carry it.
pub(crate) fn binds_json(config: &Config) -> serde_json::Value {
    let mut binds: Vec<(Option<&str>, &Keybind)> =
        config
            .keybinds
            .iter()
            .map(|bind| (None, bind))
            .chain(config.modes.iter().flat_map(|(mode, binds)| {
                binds.iter().map(move |bind| (Some(mode.as_str()), bind))
            }))
            .collect();
    let default_hold_ms = config.input.hold_delay;
    binds.sort_by_key(|(mode, bind)| {
        (
            *mode,
            bind.combo.as_str(),
            bind.hold.is_some(),
            bind.effective_hold_ms(default_hold_ms),
            bind.action_text.as_str(),
        )
    });
    json!(binds
        .into_iter()
        .map(|(mode, bind)| json!({
            "mode": mode,
            "combo": bind.combo,
            "action": bind.action_text,
            "hold": bind.hold.is_some(),
            "hold_ms": bind.effective_hold_ms(default_hold_ms),
        }))
        .collect::<Vec<_>>())
}
