//! JSON serialization for the IPC `binds` query.

use serde_json::json;

use crate::config::{Config, Keybind};

/// Every keybind currently in effect, top-level (`mode: null`) and from
/// every named mode. Sorted because both sources come from hash maps;
/// `None` sorts before any mode name, so the base table comes first, and a
/// tap bind sorts before a hold bind on the same combo.
/// `rescue_keybinds` are deliberately absent: they are not active binds.
/// `combo` omits the `:hold` suffix; `hold` and `hold_ms` (the effective
/// threshold, `null` for a tap bind) carry it. Pointer-button binds come
/// next, with `button` (the evdev name) and `trigger` (`click`, `drag` or
/// `release`) added and `combo` omitting the flag. Wheel binds come last with
/// `trigger` `wheel` and `wheel` (`up`, `down`, `left` or `right`). Every entry
/// carries `release`, `locked`, `repeat` and `cooldown_ms` (`null` for none);
/// a pointer bind's `release` is true for the `release` trigger.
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
            bind.flags.release,
            bind.hold.is_some(),
            bind.effective_hold_ms(default_hold_ms),
            bind.action_text.as_str(),
        )
    });
    // Pointer-button binds follow the keybinds, already sorted by the config.
    // They carry `button` and `trigger` and no hold; `combo` omits the flag.
    let pointer = config.pointer_binds.iter().map(|bind| {
        json!({
            "mode": null,
            "combo": bind.combo,
            "action": bind.action_text,
            "hold": false,
            "hold_ms": null,
            "release": bind.trigger == crate::config::PointerTrigger::Release,
            "locked": false,
            "repeat": false,
            "cooldown_ms": null,
            "button": crate::config::pointer_button_name(bind.button),
            "trigger": bind.trigger.as_str(),
        })
    });
    let wheel = config.wheel_binds.iter().map(|bind| {
        json!({
            "mode": null,
            "combo": bind.combo,
            "action": bind.action_text,
            "hold": false,
            "hold_ms": null,
            "release": false,
            "locked": bind.flags.locked,
            "repeat": false,
            "cooldown_ms": bind.flags.cooldown_ms,
            "trigger": "wheel",
            "wheel": bind.direction.as_str(),
        })
    });
    json!(binds
        .into_iter()
        .map(|(mode, bind)| json!({
            "mode": mode,
            "combo": bind.combo,
            "action": bind.action_text,
            "hold": bind.hold.is_some(),
            "hold_ms": bind.effective_hold_ms(default_hold_ms),
            "release": bind.flags.release,
            "locked": bind.flags.locked,
            "repeat": bind.flags.repeat,
            "cooldown_ms": bind.flags.cooldown_ms,
        }))
        .chain(pointer)
        .chain(wheel)
        .collect::<Vec<_>>())
}
