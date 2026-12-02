//! Picks the `input { trackpoint { } }` or `input { trackball { } }` block
//! for a non-touchpad pointer. Both layer on top of `input { mouse { } }`,
//! which keeps applying to every such pointer, so a config that only has a
//! `mouse` block behaves as it did before the split.

use smithay::reexports::input::Device as InputDevice;
use smithay::reexports::input::DeviceCapability as LibinputDeviceCapability;

use super::input_device_config::apply_mouse_config;
use crate::config::{InputConfig, MouseConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PointerFlavour {
    Mouse,
    Trackpoint,
    Trackball,
}

/// A pointing stick wins over a trackball for the odd device that carries
/// both properties: its stick is the part the user configures.
fn flavour_from_properties(pointing_stick: bool, trackball: bool) -> PointerFlavour {
    if pointing_stick {
        PointerFlavour::Trackpoint
    } else if trackball {
        PointerFlavour::Trackball
    } else {
        PointerFlavour::Mouse
    }
}

fn flavour_config(input: &InputConfig, flavour: PointerFlavour) -> Option<&MouseConfig> {
    match flavour {
        PointerFlavour::Mouse => None,
        PointerFlavour::Trackpoint => Some(&input.trackpoint),
        PointerFlavour::Trackball => Some(&input.trackball),
    }
}

fn is_unset(config: &MouseConfig) -> bool {
    config.natural_scroll.is_none()
        && config.left_handed.is_none()
        && config.middle_emulation.is_none()
        && config.accel_speed.is_none()
        && config.accel_profile.is_none()
        && config.scroll_method.is_none()
}

/// Reads the `ID_INPUT_POINTINGSTICK` and `ID_INPUT_TRACKBALL` properties
/// that udev's input rules set (the same source niri and libinput's own
/// tools use). A device without a udev handle counts as a plain mouse.
fn device_flavour(device: &InputDevice) -> PointerFlavour {
    // SAFETY: `udev_device` is unsafe only because its result is undefined
    // when the caller mixes udev contexts. The handle returned here comes
    // from the libinput context's own udev context, is read once for two
    // property strings, and is dropped before returning.
    let Some(udev) = (unsafe { device.udev_device() }) else {
        return PointerFlavour::Mouse;
    };
    let has = |property: &str| udev.property_value(property).is_some_and(|v| v == "1");
    flavour_from_properties(has("ID_INPUT_POINTINGSTICK"), has("ID_INPUT_TRACKBALL"))
}

/// Applies `mouse`, then the `trackpoint` or `trackball` block when the
/// device is one and that block sets anything. Touchpads, keyboards and
/// other devices are left alone, like `apply_mouse_config` alone does.
pub(crate) fn apply_pointer_class_config(input: &InputConfig, device: &mut InputDevice) {
    apply_mouse_config(&input.mouse, device);
    if !device.has_capability(LibinputDeviceCapability::Pointer)
        || device.config_tap_finger_count() > 0
        || (is_unset(&input.trackpoint) && is_unset(&input.trackball))
    {
        return;
    }
    if let Some(config) = flavour_config(input, device_flavour(device)) {
        apply_mouse_config(config, device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointing_stick_beats_trackball_beats_mouse() {
        assert_eq!(
            flavour_from_properties(true, true),
            PointerFlavour::Trackpoint
        );
        assert_eq!(
            flavour_from_properties(false, true),
            PointerFlavour::Trackball
        );
        assert_eq!(flavour_from_properties(false, false), PointerFlavour::Mouse);
    }

    #[test]
    fn flavour_picks_its_own_block() {
        let mut input = InputConfig::default();
        input.trackpoint.accel_speed = Some(0.5);
        input.trackball.left_handed = Some(true);
        let stick = flavour_config(&input, PointerFlavour::Trackpoint).unwrap();
        assert_eq!(stick.accel_speed, Some(0.5));
        let ball = flavour_config(&input, PointerFlavour::Trackball).unwrap();
        assert_eq!(ball.left_handed, Some(true));
        assert!(flavour_config(&input, PointerFlavour::Mouse).is_none());
    }

    #[test]
    fn default_blocks_are_unset() {
        let input = InputConfig::default();
        assert!(is_unset(&input.trackpoint) && is_unset(&input.trackball));
    }
}
