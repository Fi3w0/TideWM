use crate::tidectl_binds::format_bind_line;
use serde_json::json;

#[test]
fn format_bind_line_formats_tap_hold_and_mode_entries() {
    assert_eq!(
        format_bind_line(&json!({
            "mode": null,
            "combo": "Super+Q",
            "action": "close-window",
            "hold": false,
            "hold_ms": null,
        })),
        "Super+Q -> close-window"
    );
    assert_eq!(
        format_bind_line(&json!({
            "mode": null,
            "combo": "Super+Q",
            "action": "quit",
            "hold": true,
            "hold_ms": 400,
        })),
        "Super+Q (hold 400ms) -> quit"
    );
    assert_eq!(
        format_bind_line(&json!({
            "mode": "nav",
            "combo": "Escape",
            "action": "exit-mode",
            "hold": false,
            "hold_ms": null,
        })),
        "[nav] Escape -> exit-mode"
    );
    assert_eq!(
        format_bind_line(&json!({
            "mode": "nav",
            "combo": "Q",
            "action": "exit-mode",
            "hold": true,
            "hold_ms": 800,
        })),
        "[nav] Q (hold 800ms) -> exit-mode"
    );
}

#[test]
fn format_bind_line_appends_the_pointer_trigger_to_the_combo() {
    assert_eq!(
        format_bind_line(&json!({
            "mode": null,
            "combo": "Super+BTN_MIDDLE",
            "action": "begin-move",
            "hold": false,
            "hold_ms": null,
            "button": "BTN_MIDDLE",
            "trigger": "drag",
        })),
        "Super+BTN_MIDDLE:drag -> begin-move"
    );
}

#[test]
fn format_bind_line_spells_key_and_wheel_flags_like_the_config() {
    assert_eq!(
        format_bind_line(&json!({
            "mode": null,
            "combo": "XF86AudioMute",
            "action": "spawn:true",
            "hold": false,
            "hold_ms": null,
            "release": false,
            "locked": true,
            "repeat": false,
            "cooldown_ms": 250,
        })),
        "XF86AudioMute:locked:cooldown=250 -> spawn:true"
    );
    assert_eq!(
        format_bind_line(&json!({
            "mode": null,
            "combo": "Alt_L",
            "action": "close-window",
            "release": true,
            "repeat": false,
        })),
        "Alt_L:release -> close-window"
    );
    assert_eq!(
        format_bind_line(&json!({
            "mode": null,
            "combo": "Super+WheelUp",
            "action": "workspace-up",
            "release": false,
            "locked": false,
            "cooldown_ms": 100,
            "trigger": "wheel",
            "wheel": "up",
        })),
        "Super+WheelUp:cooldown=100 -> workspace-up"
    );
    // A pointer bind's release flag is its trigger, shown once.
    assert_eq!(
        format_bind_line(&json!({
            "mode": null,
            "combo": "Super+BTN_SIDE",
            "action": "close-window",
            "release": true,
            "trigger": "release",
        })),
        "Super+BTN_SIDE:release -> close-window"
    );
}
