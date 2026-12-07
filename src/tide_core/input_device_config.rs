//! Applies `[input]` device settings (touchpad, mouse, per-device overrides
//! and calibration) to libinput devices. Split out of `input.rs`, which
//! keeps event dispatch.

use smithay::reexports::input::{
    AccelProfile, ClickMethod, Device as InputDevice, DeviceCapability as LibinputDeviceCapability,
    DeviceConfigResult, DragLockState, ScrollMethod, SendEventsMode,
};

use crate::config::{InputDeviceConfig, MouseConfig, TouchpadConfig};

/// Applies `[input.touchpad]` to a libinput device libinput just reported
/// (device-add at startup enumeration, or hotplug), if it's touchpad-class
/// (`config_tap_finger_count() > 0` -- the same check sway/Hyprland use; a
/// device with none, like a plain mouse, doesn't have most of these knobs
/// to begin with). Tapping, tap-and-drag and disable-while-typing default
/// to on; every other field is opt-in: unset means "don't touch this
/// setting." Only called from the udev backend (see `backend/udev.rs`) --
/// winit's simulated devices never carry real libinput config.
pub fn apply_touchpad_config(cfg: &TouchpadConfig, device: &mut InputDevice) {
    if device.config_tap_finger_count() == 0 {
        return;
    }

    // On by default, like KWin, GNOME, niri and Hyprland (see
    // `TouchpadConfig`); the config can still turn each off.
    warn_on_config_err(
        device.config_tap_set_enabled(cfg.tap_to_click()),
        "tap_to_click",
    );
    warn_on_config_err(
        device.config_tap_set_drag_enabled(cfg.tap_and_drag()),
        "tap_and_drag",
    );
    if let Some(enabled) = cfg.drag_lock {
        let state = if enabled {
            DragLockState::EnabledTimeout
        } else {
            DragLockState::Disabled
        };
        warn_on_config_err(device.config_tap_set_drag_lock_enabled(state), "drag_lock");
    }
    if device.config_dwt_is_available() {
        warn_on_config_err(
            device.config_dwt_set_enabled(cfg.disable_while_typing()),
            "disable_while_typing",
        );
    }
    if let Some(enabled) = cfg.natural_scroll {
        warn_on_config_err(
            device.config_scroll_set_natural_scroll_enabled(enabled),
            "natural_scroll",
        );
    }
    if let Some(enabled) = cfg.left_handed {
        warn_on_config_err(device.config_left_handed_set(enabled), "left_handed");
    }
    if let Some(enabled) = cfg.middle_emulation {
        warn_on_config_err(
            device.config_middle_emulation_set_enabled(enabled),
            "middle_emulation",
        );
    }
    if let Some(speed) = cfg.accel_speed {
        warn_on_config_err(device.config_accel_set_speed(speed), "accel_speed");
    }
    if let Some(profile) = &cfg.accel_profile {
        match profile.as_str() {
            "flat" => warn_on_config_err(
                device.config_accel_set_profile(AccelProfile::Flat),
                "accel_profile",
            ),
            "adaptive" => warn_on_config_err(
                device.config_accel_set_profile(AccelProfile::Adaptive),
                "accel_profile",
            ),
            other => tracing::warn!(value = other, "Unknown accel_profile, ignoring"),
        }
    }
    if let Some(method) = &cfg.click_method {
        match method.as_str() {
            "button-areas" => warn_on_config_err(
                device.config_click_set_method(ClickMethod::ButtonAreas),
                "click_method",
            ),
            "clickfinger" => warn_on_config_err(
                device.config_click_set_method(ClickMethod::Clickfinger),
                "click_method",
            ),
            other => tracing::warn!(value = other, "Unknown click_method, ignoring"),
        }
    }
    if let Some(method) = &cfg.scroll_method {
        match method.as_str() {
            "none" => warn_on_config_err(
                device.config_scroll_set_method(ScrollMethod::NoScroll),
                "scroll_method",
            ),
            "two-finger" => warn_on_config_err(
                device.config_scroll_set_method(ScrollMethod::TwoFinger),
                "scroll_method",
            ),
            "edge" => warn_on_config_err(
                device.config_scroll_set_method(ScrollMethod::Edge),
                "scroll_method",
            ),
            "on-button-down" => warn_on_config_err(
                device.config_scroll_set_method(ScrollMethod::OnButtonDown),
                "scroll_method",
            ),
            other => tracing::warn!(value = other, "Unknown scroll_method, ignoring"),
        }
    }
}

/// A pointer device that is not a touchpad: mice, trackpoints and
/// trackballs all report the pointer capability and zero tap fingers,
/// while touchpads report at least one.
fn is_mouse_class(has_pointer: bool, tap_fingers: u32) -> bool {
    has_pointer && tap_fingers == 0
}

/// Scroll methods a mouse or trackpoint can use. Two-finger and edge scroll
/// need a touchpad's fingers, so the mouse block does not offer them.
fn mouse_scroll_method(value: &str) -> Option<ScrollMethod> {
    match value {
        "none" => Some(ScrollMethod::NoScroll),
        "on-button-down" => Some(ScrollMethod::OnButtonDown),
        _ => None,
    }
}

/// Applies `input { mouse { } }` to a libinput device that is a pointer and
/// not a touchpad. Touchpads keep their own block, so this returns before
/// changing anything for them. Unset fields leave libinput alone.
pub fn apply_mouse_config(cfg: &MouseConfig, device: &mut InputDevice) {
    if !is_mouse_class(
        device.has_capability(LibinputDeviceCapability::Pointer),
        device.config_tap_finger_count(),
    ) {
        return;
    }

    if let Some(enabled) = cfg.natural_scroll {
        warn_on_config_err(
            device.config_scroll_set_natural_scroll_enabled(enabled),
            "natural_scroll",
        );
    }
    if let Some(enabled) = cfg.left_handed {
        warn_on_config_err(device.config_left_handed_set(enabled), "left_handed");
    }
    if let Some(enabled) = cfg.middle_emulation {
        warn_on_config_err(
            device.config_middle_emulation_set_enabled(enabled),
            "middle_emulation",
        );
    }
    if let Some(speed) = cfg.accel_speed {
        warn_on_config_err(device.config_accel_set_speed(speed), "accel_speed");
    }
    if let Some(profile) = &cfg.accel_profile {
        apply_accel_profile(device, profile);
    }
    if let Some(method) = &cfg.scroll_method {
        match mouse_scroll_method(method) {
            Some(method) => {
                warn_on_config_err(device.config_scroll_set_method(method), "scroll_method")
            }
            None => tracing::warn!(
                value = %method,
                "Unknown scroll_method for a mouse, ignoring"
            ),
        }
    }
}

/// Every scroll method a per-device override may ask for. A device that
/// cannot do one (a mouse has no two-finger scroll) makes libinput refuse
/// it, and `warn_on_config_err` reports that.
fn device_scroll_method(value: &str) -> Option<ScrollMethod> {
    match value {
        "none" => Some(ScrollMethod::NoScroll),
        "two-finger" => Some(ScrollMethod::TwoFinger),
        "edge" => Some(ScrollMethod::Edge),
        "on-button-down" => Some(ScrollMethod::OnButtonDown),
        _ => None,
    }
}

fn apply_accel_profile(device: &mut InputDevice, profile: &str) {
    match profile {
        "flat" => warn_on_config_err(
            device.config_accel_set_profile(AccelProfile::Flat),
            "accel_profile",
        ),
        "adaptive" => warn_on_config_err(
            device.config_accel_set_profile(AccelProfile::Adaptive),
            "accel_profile",
        ),
        other => tracing::warn!(value = other, "Unknown accel_profile, ignoring"),
    }
}

/// Disables or re-enables a touchpad-class device without touching the rest
/// of `[input.touchpad]` (`toggle-touchpad`).
pub(crate) fn apply_touchpad_power(device: &mut InputDevice, disabled: bool) {
    if device.config_tap_finger_count() == 0 {
        return;
    }
    let mode = if disabled {
        SendEventsMode::DISABLED
    } else {
        SendEventsMode::ENABLED
    };
    warn_on_config_err(device.config_send_events_set_mode(mode), "toggle_touchpad");
}

/// `toggle-touchpad` leaves a device alone when its `device` block sets
/// `enabled`: registration and config reload apply that value after the
/// toggle, so letting the toggle override it would only last until the next
/// reload.
pub(crate) fn toggle_touchpad_applies(device_enabled: Option<bool>) -> bool {
    device_enabled.is_none()
}

fn warn_on_config_err(result: DeviceConfigResult, setting: &str) {
    if let Err(e) = result {
        tracing::warn!(setting, error = ?e, "Failed to apply libinput setting");
    }
}

pub(crate) fn apply_device_calibration(
    config: &InputDeviceConfig,
    device: &mut InputDevice,
    reset_if_unset: bool,
) {
    let matrix = config.calibration_matrix.or_else(|| {
        reset_if_unset.then(|| {
            device
                .config_calibration_default_matrix()
                .unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0])
        })
    });
    if let Some(matrix) = matrix {
        warn_on_config_err(
            device.config_calibration_set_matrix(matrix),
            "calibration_matrix",
        );
    }
}

/// Applies a matching `input { device "<name>" { } }` block. Class blocks
/// (`touchpad`, `mouse`) run first, so these fields win. `toggle-touchpad`
/// also runs before this, so an `enabled = false` device block still wins;
/// an unset `enabled` leaves send-events mode alone and cannot re-enable a
/// touchpad the user toggled off.
pub(crate) fn apply_device_overrides(config: &InputDeviceConfig, device: &mut InputDevice) {
    if let Some(enabled) = config.enabled {
        let mode = if enabled {
            SendEventsMode::ENABLED
        } else {
            SendEventsMode::DISABLED
        };
        warn_on_config_err(device.config_send_events_set_mode(mode), "enabled");
    }
    if let Some(speed) = config.accel_speed {
        warn_on_config_err(device.config_accel_set_speed(speed), "accel_speed");
    }
    if let Some(profile) = &config.accel_profile {
        apply_accel_profile(device, profile);
    }
    if let Some(method) = &config.scroll_method {
        match device_scroll_method(method) {
            Some(method) => {
                warn_on_config_err(device.config_scroll_set_method(method), "scroll_method")
            }
            None => tracing::warn!(value = %method, "Unknown scroll_method, ignoring"),
        }
    }
    if let Some(enabled) = config.natural_scroll {
        warn_on_config_err(
            device.config_scroll_set_natural_scroll_enabled(enabled),
            "natural_scroll",
        );
    }
    if let Some(enabled) = config.left_handed {
        warn_on_config_err(device.config_left_handed_set(enabled), "left_handed");
    }
    if let Some(enabled) = config.middle_emulation {
        warn_on_config_err(
            device.config_middle_emulation_set_enabled(enabled),
            "middle_emulation",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_class_needs_a_pointer_and_no_tap_fingers() {
        assert!(is_mouse_class(true, 0));
        assert!(!is_mouse_class(true, 3));
        assert!(!is_mouse_class(false, 0));
        assert!(!is_mouse_class(false, 3));
    }

    #[test]
    fn toggle_touchpad_skips_devices_with_an_explicit_enabled() {
        assert!(toggle_touchpad_applies(None));
        assert!(!toggle_touchpad_applies(Some(true)));
        assert!(!toggle_touchpad_applies(Some(false)));
    }

    #[test]
    fn device_scroll_method_accepts_all_four_and_nothing_else() {
        assert_eq!(device_scroll_method("none"), Some(ScrollMethod::NoScroll));
        assert_eq!(
            device_scroll_method("two-finger"),
            Some(ScrollMethod::TwoFinger)
        );
        assert_eq!(device_scroll_method("edge"), Some(ScrollMethod::Edge));
        assert_eq!(
            device_scroll_method("on-button-down"),
            Some(ScrollMethod::OnButtonDown)
        );
        assert_eq!(device_scroll_method("middle"), None);
    }

    #[test]
    fn mouse_scroll_method_only_accepts_methods_a_mouse_has() {
        assert_eq!(mouse_scroll_method("none"), Some(ScrollMethod::NoScroll));
        assert_eq!(
            mouse_scroll_method("on-button-down"),
            Some(ScrollMethod::OnButtonDown)
        );
        assert_eq!(mouse_scroll_method("two-finger"), None);
        assert_eq!(mouse_scroll_method("edge"), None);
    }
}
