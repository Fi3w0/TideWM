//! Input device registration, per-device config reapplication and the touchpad toggle.

use std::collections::HashMap;

use smithay::{
    backend::input::{
        Device as SmithayInputDevice, DeviceCapability, InputBackend, Switch, SwitchState,
        SwitchToggleEvent,
    },
    input::tablet::{TabletDescriptor, TabletSeatTrait},
    reexports::input::Device as InputDevice,
};

use super::device_config::{
    apply_device_calibration, apply_device_overrides, apply_touchpad_config, apply_touchpad_power,
    toggle_touchpad_applies,
};
use super::pointer_class::apply_pointer_class_config;
use super::MappedInputDevice;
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

    pub(super) fn handle_device_added<I: InputBackend>(&mut self, device: I::Device)
    where
        I::Device: MappedInputDevice,
    {
        if device.has_capability(DeviceCapability::TabletTool) {
            let dh = self.display_handle.clone();
            self.seat
                .tablet_seat()
                .add_wp_tablet(&dh, &TabletDescriptor::from(&device));
        }
    }

    pub(super) fn handle_device_removed<I: InputBackend>(&mut self, device: I::Device)
    where
        I::Device: MappedInputDevice,
    {
        if device.has_capability(DeviceCapability::TabletTool) {
            let tablet_seat = self.seat.tablet_seat();
            tablet_seat.remove_tablet(&TabletDescriptor::from(&device));
            // Tools are shared across every tablet on the seat, not
            // owned by one specific tablet -- only safe to drop them
            // once no tablet is left to have generated them from.
            if tablet_seat.count_tablets() == 0 {
                tablet_seat.clear_tools();
            }
        }
    }

    pub(super) fn handle_switch_toggle<I: InputBackend>(&mut self, event: I::SwitchToggleEvent)
    where
        I::Device: MappedInputDevice,
    {
        // libinput's switch capability (laptop lid, tablet-mode
        // hinge) -- udev backend only, winit can't surface it. The
        // `notify_activity` call above already ran for this event,
        // which is correct for lid-open (user came back) and a
        // harmless no-op for lid-close: on a system running
        // systemd-logind, its own `HandleLidSwitch=` policy decides
        // suspend/lock/ignore independently, so we're not racing it
        // either way -- and on a system without logind, nothing else
        // is racing this either. A
        // `switch()` of `None` would mean libinput introduced a
        // switch type Smithay doesn't name -- log and ignore
        // rather than panic on a future enum extension.
        let Some(switch) = event.switch() else {
            tracing::debug!("Switch toggle for an unknown switch type, ignoring");
            return;
        };
        let state = event.state();
        match switch {
            Switch::Lid => {
                let closed = state == SwitchState::On;
                if std::mem::replace(&mut self.input.is_lid_closed, closed) == closed {
                    tracing::trace!(closed, "Lid switch event with no state change, ignoring");
                    return;
                }
                tracing::info!(closed, "Lid {}", if closed { "closed" } else { "opened" });
                self.refresh_lid_outputs();
                let action = if closed {
                    self.config.switch_events.lid_close.clone()
                } else {
                    self.config.switch_events.lid_open.clone()
                };
                if let Some(action) = action {
                    self.run_action(action);
                }
            }
            Switch::TabletMode => {
                let tablet = state == SwitchState::On;
                if std::mem::replace(&mut self.input.is_tablet_mode, tablet) == tablet {
                    tracing::trace!(
                        tablet,
                        "Tablet-mode switch event with no state change, ignoring"
                    );
                    return;
                }
                tracing::info!(
                    tablet,
                    "Tablet mode {}",
                    if tablet { "entered" } else { "left" }
                );
                let action = if tablet {
                    self.config.switch_events.tablet_mode_on.clone()
                } else {
                    self.config.switch_events.tablet_mode_off.clone()
                };
                if let Some(action) = action {
                    self.run_action(action);
                }
            }
            // `Switch` is `#[non_exhaustive]` so Smithay can add
            // new switch kinds without a downstream type error.
            // We have no semantics or config binding for any
            // unknown kind, just log it.
            _ => tracing::debug!(?switch, "Unhandled switch type, ignoring"),
        }
    }
}
