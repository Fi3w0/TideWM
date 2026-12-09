//! Input device registration, per-device config reapplication and the touchpad toggle.

use std::collections::HashMap;

use smithay::reexports::input::Device as InputDevice;

use super::device_config::{
    apply_device_calibration, apply_device_overrides, apply_touchpad_config, apply_touchpad_power,
    toggle_touchpad_applies,
};
use super::pointer_class::apply_pointer_class_config;
use crate::{config::InputDeviceConfig, state::Tide};

impl Tide {
    pub(crate) fn register_input_device(&mut self, device: &mut InputDevice) {
        apply_touchpad_config(&self.config.input.touchpad, device);
        apply_pointer_class_config(&self.config.input, device);
        if self.input.touchpads_disabled {
            apply_touchpad_power(device, true);
        }
        let device_config = self.config.input.resolve_device(device.name().as_ref());
        apply_device_calibration(&device_config, device, false);
        apply_device_overrides(&device_config, device);
        self.track_input_device(device);
    }

    /// Disables or re-enables every touchpad (`toggle-touchpad`). The choice
    /// outlives hotplug and config reloads, and resets on restart.
    pub(crate) fn toggle_touchpad(&mut self) {
        self.input.touchpads_disabled = !self.input.touchpads_disabled;
        let disabled = self.input.touchpads_disabled;
        for device in &mut self.input.known_input_devices {
            let configured = self.config.input.resolve_device(device.name().as_ref());
            if toggle_touchpad_applies(configured.enabled) {
                apply_touchpad_power(device, disabled);
            }
        }
        tracing::info!(disabled, "Touchpads toggled");
    }

    pub(crate) fn unregister_input_device(&mut self, device: &InputDevice) {
        self.untrack_input_device(device);
    }

    pub(crate) fn reapply_input_device_config(&mut self, previous_rules: &[InputDeviceConfig]) {
        let current_rules = &self.config.input.devices;
        let touchpad = &self.config.input.touchpad;
        for device in &mut self.input.known_input_devices {
            apply_touchpad_config(touchpad, device);
            apply_pointer_class_config(&self.config.input, device);
            if self.input.touchpads_disabled {
                apply_touchpad_power(device, true);
            }
            let name = device.name().into_owned();
            let previous = InputDeviceConfig::resolve(previous_rules, &name);
            let current = InputDeviceConfig::resolve(current_rules, &name);
            let reset =
                previous.calibration_matrix.is_some() && current.calibration_matrix.is_none();
            apply_device_calibration(&current, device, reset);
            apply_device_overrides(&current, device);
        }
        self.refresh_input_device_outputs();
    }

    pub(crate) fn refresh_input_device_outputs(&mut self) {
        let mut mappings = HashMap::new();
        for device in &self.input.known_input_devices {
            let name = device.name();
            let config = self.config.input.resolve_device(name.as_ref());
            let Some(output_name) = config.map_to_output.as_deref() else {
                continue;
            };
            if let Some(output) = self.output_by_name(output_name) {
                mappings.insert(device.clone(), output);
            } else {
                tracing::debug!(
                    device = %name,
                    output = output_name,
                    "Configured input output is not connected; using the ordinary fallback"
                );
            }
        }
        self.input.input_device_outputs = mappings;
    }
}
