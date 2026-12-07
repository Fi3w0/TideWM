use smithay::{
    backend::input::{
        ButtonState, Device, Event, InputBackend, InputEvent, KeyState, KeyboardKeyEvent,
        PointerButtonEvent,
    },
    output::Output,
    wayland::{virtual_keyboard::VirtualKeyboardBackend, virtual_pointer::VirtualPointerBackend},
};

use super::Tide;

enum WakeInput {
    Key(KeyState),
    PointerButton(ButtonState),
    PointerMotionOrTouch,
    Other,
}

#[derive(Debug, PartialEq, Eq)]
enum WakeDecision {
    Ignore,
    Wake,
    WakeAndConsumeKey,
}

fn wake_decision(enabled: bool, action_powered_off: bool, input: WakeInput) -> WakeDecision {
    if !enabled || !action_powered_off {
        return WakeDecision::Ignore;
    }
    match input {
        WakeInput::Key(KeyState::Pressed) => WakeDecision::WakeAndConsumeKey,
        WakeInput::PointerButton(ButtonState::Pressed) | WakeInput::PointerMotionOrTouch => {
            WakeDecision::Wake
        }
        WakeInput::Key(KeyState::Released)
        | WakeInput::PointerButton(ButtonState::Released)
        | WakeInput::Other => WakeDecision::Ignore,
    }
}

/// Virtual keyboards and pointers are client-injected, not user presence.
fn is_synthetic_backend<I: InputBackend>() -> bool {
    use std::any::type_name;
    // `TypeId` would need `I: 'static`, which `process_input_event` does not require.
    let name = type_name::<I>();
    name == type_name::<VirtualKeyboardBackend>() || name == type_name::<VirtualPointerBackend>()
}

impl Tide {
    /// Runs the udev backend's real DRM power hook (if any -- `None` under
    /// winit, logical-only there) for `output`, then updates
    /// `wlr_output_power_management_state`'s own tracking/broadcast on
    /// success. Unlike the protocol's own `SetMode` handler, this records
    /// an off as a monitor action so input can wake it again. Shared by
    /// `toggle_dpms`, `set_all_outputs_power` and the wake path.
    fn set_action_output_power(&mut self, output: &Output, on: bool) -> bool {
        let applied = self.is_virtual_output(output)
            || self
                .set_output_power
                .as_mut()
                .is_none_or(|hook| hook(output, on));
        if applied {
            if on {
                self.wlr_output_power_management_state.set(output, true);
                self.request_output_redraw(output);
            } else {
                let name = output.name();
                self.remove_workspace_transition_output(&name);
                self.remove_backdrop_output(&name);
                self.wlr_output_power_management_state
                    .set_action_off(output);
            }
        }
        applied
    }

    /// `toggle-dpms` (Phase N tier 2): both niri (`power-off-monitors`) and
    /// Hyprland (`dpms`) treat this as an ordinary bindable WM action, not
    /// external-tool-only, even though `wlr-output-power-management-v1`
    /// already exposes the same control to a client like `wlopm`. Toggles
    /// every output together rather than just one -- if any output is
    /// currently on, this turns all of them off, otherwise turns all back
    /// on, so a multi-monitor setup doesn't end up in a mixed on/off state
    /// from one bind press.
    pub fn toggle_dpms(&mut self) {
        let any_on = self
            .space
            .outputs()
            .any(|output| self.wlr_output_power_management_state.is_on(output));
        self.set_all_outputs_power(!any_on);
    }

    /// Sets every output's power to the same explicit target, backing both
    /// `power-on-monitors` and `power-off-monitors`. Unlike `toggle_dpms`
    /// this is idempotent, so an idle daemon or script can say what it wants
    /// instead of inspecting the current state first. An output already at
    /// the target is skipped, so a repeat reaches neither the backend hook
    /// nor the protocol broadcast; a failed transition leaves the tracked
    /// state alone and is retried by the next request.
    pub fn set_all_outputs_power(&mut self, on: bool) {
        let outputs: Vec<_> = self.space.outputs().cloned().collect();
        for output in &outputs {
            if self.wlr_output_power_management_state.is_on(output) != on {
                self.set_action_output_power(output, on);
            }
        }
    }

    pub(crate) fn clear_dpms_wake_keys(&mut self) {
        self.input.dpms_wake_keys.clear();
    }

    /// Returns true for the wake key and its matching release. Consume them
    /// before XKB or bindings see the press, including modifier and lock keys.
    pub(crate) fn handle_dpms_input<I: InputBackend>(&mut self, event: &InputEvent<I>) -> bool {
        let keys = &mut self.input.dpms_wake_keys;
        if !keys.is_empty() {
            match event {
                InputEvent::Keyboard { event } => {
                    let key = (event.device().id(), event.key_code());
                    let suppressed = match event.state() {
                        KeyState::Pressed => keys.contains(&key),
                        KeyState::Released => keys.remove(&key),
                    };
                    if suppressed {
                        return true;
                    }
                }
                InputEvent::DeviceRemoved { device } => {
                    let id = device.id();
                    keys.retain(|(device, _)| device != &id);
                }
                _ => {}
            }
        }

        let mut off = self
            .wlr_output_power_management_state
            .action_powered_off_outputs()
            .peekable();
        // Events a client injects (virtual keyboard or pointer) never wake.
        let input = match event {
            _ if is_synthetic_backend::<I>() => WakeInput::Other,
            InputEvent::Keyboard { event } => WakeInput::Key(event.state()),
            InputEvent::PointerButton { event } => WakeInput::PointerButton(event.state()),
            InputEvent::PointerMotion { .. }
            | InputEvent::PointerMotionAbsolute { .. }
            | InputEvent::TouchDown { .. }
            | InputEvent::TouchMotion { .. } => WakeInput::PointerMotionOrTouch,
            _ => WakeInput::Other,
        };
        let decision = wake_decision(self.config.dpms_wake_on_input, off.peek().is_some(), input);
        if decision == WakeDecision::Ignore {
            return false;
        }

        let outputs: Vec<_> = off.cloned().collect();
        let mut woke_output = false;
        for output in outputs {
            if self.set_action_output_power(&output, true) {
                woke_output = true;
            }
        }
        if woke_output && decision == WakeDecision::WakeAndConsumeKey {
            if let InputEvent::Keyboard { event } = event {
                self.input
                    .dpms_wake_keys
                    .insert((event.device().id(), event.key_code()));
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_injected_input_is_synthetic() {
        assert!(is_synthetic_backend::<VirtualKeyboardBackend>());
        assert!(is_synthetic_backend::<VirtualPointerBackend>());
    }

    #[test]
    fn wake_input_consumes_only_key_presses() {
        assert_eq!(
            wake_decision(true, true, WakeInput::Key(KeyState::Pressed)),
            WakeDecision::WakeAndConsumeKey
        );
        assert_eq!(
            wake_decision(true, true, WakeInput::Key(KeyState::Released)),
            WakeDecision::Ignore
        );
        assert_eq!(
            wake_decision(true, true, WakeInput::PointerButton(ButtonState::Pressed)),
            WakeDecision::Wake
        );
        assert_eq!(
            wake_decision(true, true, WakeInput::PointerButton(ButtonState::Released)),
            WakeDecision::Ignore
        );
        assert_eq!(
            wake_decision(true, true, WakeInput::PointerMotionOrTouch),
            WakeDecision::Wake
        );
        assert_eq!(
            wake_decision(true, true, WakeInput::Other),
            WakeDecision::Ignore
        );
    }

    #[test]
    fn wake_requires_an_enabled_option_and_an_action_blank() {
        for (enabled, action_powered_off) in [(false, true), (true, false), (false, false)] {
            assert_eq!(
                wake_decision(
                    enabled,
                    action_powered_off,
                    WakeInput::Key(KeyState::Pressed)
                ),
                WakeDecision::Ignore
            );
            assert_eq!(
                wake_decision(
                    enabled,
                    action_powered_off,
                    WakeInput::PointerButton(ButtonState::Pressed)
                ),
                WakeDecision::Ignore
            );
            assert_eq!(
                wake_decision(enabled, action_powered_off, WakeInput::PointerMotionOrTouch),
                WakeDecision::Ignore
            );
        }
    }
}
