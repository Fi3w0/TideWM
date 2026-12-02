//! Input dispatch and compositor action handling.

use smithay::{
    backend::{
        input::{
            AbsolutePositionEvent, Axis, AxisSource, ButtonState, Device as SmithayInputDevice,
            DeviceCapability, Event, GestureBeginEvent, GestureEndEvent,
            GesturePinchUpdateEvent as BackendGesturePinchUpdateEvent,
            GestureSwipeUpdateEvent as BackendGestureSwipeUpdateEvent, InputBackend, InputEvent,
            InputTime, KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent,
            PointerMotionEvent, ProximityState, Switch, SwitchState, SwitchToggleEvent,
            TabletToolButtonEvent, TabletToolEvent, TabletToolProximityEvent, TabletToolTipEvent,
            TabletToolTipState, TouchEvent,
        },
        session::Session,
        winit::WinitVirtualDevice,
    },
    desktop::layer_map_for_output,
    input::tablet::{self, TabletDescriptor, TabletSeatTrait},
    input::{
        keyboard::{
            keysyms, FilterResult, KeyboardSource, Keysym, KeysymHandle, Layout, ModifiersState,
        },
        pointer::{
            AxisFrame, ButtonEvent, Focus, GestureHoldBeginEvent, GestureHoldEndEvent,
            GesturePinchBeginEvent, GesturePinchEndEvent, GesturePinchUpdateEvent,
            GestureSwipeBeginEvent, GestureSwipeEndEvent, GestureSwipeUpdateEvent,
            GrabStartData as PointerGrabStartData, MotionEvent, RelativeMotionEvent,
        },
        touch::{
            DownEvent as TouchDownData, MotionEvent as TouchMotionData, UpEvent as TouchUpData,
        },
    },
    output::Output,
    reexports::input::{
        AccelProfile, ClickMethod, Device as InputDevice,
        DeviceCapability as LibinputDeviceCapability, DeviceConfigResult, DragLockState,
        ScrollMethod, SendEventsMode,
    },
    utils::{Logical, Point, Rectangle, Size, SERIAL_COUNTER},
    wayland::{
        compositor::RegionAttributes,
        keyboard_shortcuts_inhibit::KeyboardShortcutsInhibitorSeat,
        pointer_constraints::{with_pointer_constraint, PointerConstraint},
        shell::wlr_layer::KeyboardInteractivity,
        virtual_keyboard::VirtualKeyboardDevice,
        virtual_pointer::VirtualPointerDevice,
    },
};

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use crate::{
    config::{
        Action, Direction, InputDeviceConfig, Keybind, LayoutSwitch, Mods, MouseConfig,
        TouchpadConfig,
    },
    grabs::{
        resize_grab::ResizeEdge, CascadeResizeGrab, GrabCompletion, MoveSurfaceGrab, OceanPanGrab,
        OceanTileMoveGrab, ResizeSurfaceGrab, TileMoveGrab, TileResizeGrab, TileWindowResizeGrab,
    },
    state::{CompositorGesture, SessionLock, Tide},
    toast::{Toast, ToastKind},
};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

/// Lets the shared input path query the udev-only mapping cache without
/// allocating a device id/name on every event. The nested backend has one
/// simulated output and deliberately keeps its existing behavior.
pub(crate) trait MappedInputDevice: SmithayInputDevice {
    fn configured_output(&self, mappings: &HashMap<InputDevice, Output>) -> Option<Output>;

    /// The device as a `zwp_virtual_keyboard_v1` keyboard, if it is one.
    fn virtual_keyboard(&self) -> Option<&VirtualKeyboardDevice> {
        None
    }
}

impl MappedInputDevice for InputDevice {
    fn configured_output(&self, mappings: &HashMap<InputDevice, Output>) -> Option<Output> {
        mappings.get(self).cloned()
    }
}

impl MappedInputDevice for VirtualKeyboardDevice {
    fn configured_output(&self, _mappings: &HashMap<InputDevice, Output>) -> Option<Output> {
        None
    }

    fn virtual_keyboard(&self) -> Option<&VirtualKeyboardDevice> {
        Some(self)
    }
}

impl MappedInputDevice for VirtualPointerDevice {
    fn configured_output(&self, _mappings: &HashMap<InputDevice, Output>) -> Option<Output> {
        // A `zwlr_virtual_pointer_v1` carries its own output choice; an
        // absolute position is relative to that output, not the layout.
        self.output()
    }
}

impl MappedInputDevice for WinitVirtualDevice {
    fn configured_output(&self, _mappings: &HashMap<InputDevice, Output>) -> Option<Output> {
        None
    }
}

/// Resolve one key press from an authoritative Waves table. When a user has
/// both `H` and `P+H`, holding P must pick the more specific chord regardless
/// of the HashMap iteration order the config was lowered from. Additional held
/// helpers therefore select the matching bind with the largest helper set.
///
/// The active layout's keysym is tried first, then the layout-agnostic Latin
/// fallback supplied by [`keybind_syms`]. Preferring the active layout keeps
/// an explicit non-Latin bind working when that layout is selected, while the
/// fallback lets ordinary Latin binds (`Super+V`) survive a switch to a
/// Cyrillic layout, where the same physical key reports `Cyrillic_em`.
fn matching_keybind_for_sym<'a>(
    table: &'a [Keybind],
    keysym: Keysym,
    modifiers: &ModifiersState,
    helpers: &HashSet<Keysym>,
    ocean_selected: bool,
) -> Option<&'a Keybind> {
    table
        .iter()
        .filter(|bind| {
            bind.keysym == keysym
                && bind.mods.matches(modifiers)
                && bind.held_keys_match(helpers)
                && (ocean_selected || !crate::config::is_ocean_action(&bind.action))
        })
        .max_by_key(|bind| bind.held_keysyms.len())
}

fn matching_keybind<'a>(
    table: &'a [Keybind],
    active: Keysym,
    latin: Option<Keysym>,
    modifiers: &ModifiersState,
    helpers: &HashSet<Keysym>,
    ocean_selected: bool,
) -> Option<&'a Keybind> {
    matching_keybind_for_sym(table, active, modifiers, helpers, ocean_selected).or_else(|| {
        latin.and_then(|latin| {
            matching_keybind_for_sym(table, latin, modifiers, helpers, ocean_selected)
        })
    })
}

/// The keysyms a key press can match a bind against: the active layout's raw
/// keysym plus, when different, the Latin keysym the same physical key
/// produces in another configured layout. Smithay's
/// `raw_latin_sym_or_raw_current_sym` is exactly this fallback: it returns the
/// active keysym when that is already ASCII/non-printable, and otherwise finds
/// the first ASCII keysym for the same keycode in the configured layouts.
fn keybind_syms(handle: &KeysymHandle<'_>) -> Option<(Keysym, Option<Keysym>)> {
    let active = *handle.raw_syms().first()?;
    let latin = handle
        .raw_latin_sym_or_raw_current_sym()
        .filter(|latin| *latin != active);
    Some((active, latin))
}

fn keybind_sym_matches(active: Keysym, latin: Option<Keysym>, expected: Keysym) -> bool {
    active == expected || latin == Some(expected)
}

/// Every raw keysym this physical key produces across the configured layouts.
/// Helper-key bookkeeping needs the whole set rather than just the active/Latin
/// pair: if a helper is pressed in Cyrillic, then the layout is switched before
/// its release, removing only the release event's current aliases would leave
/// the original Cyrillic keysym stuck down in `helper_keys_down`.
fn all_layout_syms(handle: &KeysymHandle<'_>) -> Vec<Keysym> {
    let mut syms = handle.raw_syms();
    let xkb = handle.xkb().lock().unwrap();
    for layout in xkb.layouts() {
        for &sym in xkb.raw_syms_for_key_in_layout(handle.raw_code(), layout) {
            if !syms.contains(&sym) {
                syms.push(sym);
            }
        }
    }
    syms
}

/// Applies the paired-release suppression used when compositor-owned UI
/// consumes a pointer press and then disappears before that button is
/// released. A new press clears a stale entry so a release lost during a
/// device/session transition cannot poison a later click.
fn suppress_consumed_pointer_release(
    suppressed: &mut HashSet<u32>,
    button: u32,
    state: ButtonState,
) -> bool {
    match state {
        ButtonState::Pressed => {
            suppressed.remove(&button);
            false
        }
        ButtonState::Released => suppressed.remove(&button),
    }
}

/// Pixel travel for one Mod+wheel stack step. A discrete mouse notch moves
/// a quarter of the visible column; touchpad deltas are continuous and use a
/// small pixel gain so they feel like the same camera.
fn stack_wheel_delta(amount: f64, discrete: Option<f64>, viewport: f64) -> f64 {
    discrete
        .map(|v120| v120 / 120.0 * viewport * 0.25)
        .unwrap_or(amount * 3.0)
}

fn modifier_move_completed(cancelled: bool, unlocked: bool) -> bool {
    !cancelled && unlocked
}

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
fn apply_touchpad_power(device: &mut InputDevice, disabled: bool) {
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
fn toggle_touchpad_applies(device_enabled: Option<bool>) -> bool {
    device_enabled.is_none()
}

fn warn_on_config_err(result: DeviceConfigResult, setting: &str) {
    if let Err(e) = result {
        tracing::warn!(setting, error = ?e, "Failed to apply libinput setting");
    }
}

fn apply_device_calibration(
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
fn apply_device_overrides(config: &InputDeviceConfig, device: &mut InputDevice) {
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

fn absolute_position_on_output(
    position: Point<f64, Logical>,
    geometry: Rectangle<i32, Logical>,
) -> Point<f64, Logical> {
    position + geometry.loc.to_f64()
}

/// Hit-tests `point` (already known to be inside `rect`, since callers only
/// reach this after `Space::element_under` matched the window) against
/// `rect`'s own edges for a no-modifier floating resize -- both niri and
/// Hyprland let a plain border-drag resize a floating window without a
/// modifier held, the tiled equivalent of which is `layout::hit_test_split`
/// (whose "how close counts as a hit" threshold convention this mirrors).
/// `None` means the point is in the interior, an ordinary focus click.
fn floating_resize_edge(
    rect: Rectangle<i32, Logical>,
    point: Point<f64, Logical>,
    threshold: f64,
) -> Option<ResizeEdge> {
    let left = point.x - rect.loc.x as f64;
    let right = (rect.loc.x + rect.size.w) as f64 - point.x;
    let top = point.y - rect.loc.y as f64;
    let bottom = (rect.loc.y + rect.size.h) as f64 - point.y;

    let mut edge = ResizeEdge::empty();
    if left <= threshold {
        edge |= ResizeEdge::LEFT;
    }
    if right <= threshold {
        edge |= ResizeEdge::RIGHT;
    }
    if top <= threshold {
        edge |= ResizeEdge::TOP;
    }
    if bottom <= threshold {
        edge |= ResizeEdge::BOTTOM;
    }
    (!edge.is_empty()).then_some(edge)
}

/// Resolves a completed horizontal workspace swipe. Vertical/diagonal
/// gestures are ignored even if their X component happens to cross the
/// threshold, and workspace numbering never wraps through the reserved
/// scratchpad workspace 0.
fn workspace_swipe_target(current: u32, delta_x: f64, delta_y: f64, threshold: f64) -> Option<u32> {
    if delta_x.abs() < threshold || delta_x.abs() <= delta_y.abs() {
        return None;
    }
    if delta_x < 0.0 {
        current.checked_add(1)
    } else if current > 1 {
        Some(current - 1)
    } else {
        None
    }
}

/// Resolves how many of a swim drag's requested whole-spot `advances` can
/// actually land, applying the same boundary guard `workspace_swipe_target`
/// above already established for the discrete switch: never step down into
/// the reserved scratchpad workspace 0, never overflow stepping up. Stops
/// at the first refused step rather than silently dropping the remainder,
/// so a fast fling against either edge lands exactly on it. Returns the
/// landing workspace and how many of the requested steps actually applied
/// (same sign as `advances`, shorter in magnitude when a boundary was hit)
/// so the caller can fold any refused remainder back into the camera.
fn swim_advance_target(current: u32, advances: i32) -> (u32, i32) {
    if advances > 0 {
        // Same boundary as the old per-step `checked_add(1)`: refuse only
        // at `u32::MAX`. `advances` is a positive `i32`, so `steps` is
        // always <= `i32::MAX` and the final cast back is lossless.
        let room = u32::MAX - current;
        let steps = (advances as u32).min(room);
        (current + steps, steps as i32)
    } else if advances < 0 {
        // Same boundary as the old `(workspace > 1).then(...)`: refuse at
        // 1, never step into the reserved scratchpad workspace 0. `room`
        // is capped at `i32::MAX` so `-(steps as i32)` can never overflow
        // even if `current` were implausibly close to `u32::MAX`.
        let room = current.saturating_sub(1).min(i32::MAX as u32);
        let steps = advances.unsigned_abs().min(room);
        (current - steps, -(steps as i32))
    } else {
        (current, 0)
    }
}

fn completed_swipe_direction(delta_x: f64, delta_y: f64, threshold: f64) -> Option<Direction> {
    if delta_x.abs().max(delta_y.abs()) < threshold {
        return None;
    }
    if delta_x.abs() > delta_y.abs() {
        Some(if delta_x < 0.0 {
            Direction::Left
        } else {
            Direction::Right
        })
    } else {
        Some(if delta_y < 0.0 {
            Direction::Up
        } else {
            Direction::Down
        })
    }
}

impl Tide {
    pub(crate) fn register_input_device(&mut self, device: &mut InputDevice) {
        apply_touchpad_config(&self.config.input.touchpad, device);
        apply_mouse_config(&self.config.input.mouse, device);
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
            apply_mouse_config(&self.config.input.mouse, device);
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

    fn run_workspace_swipe(&mut self, delta_x: f64, delta_y: f64, threshold: f64) {
        if let Some(output) = self.primary_output() {
            let current = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output.name());
            if let Some(target) = workspace_swipe_target(current, delta_x, delta_y, threshold) {
                self.switch_workspace(&output, target);
            }
        }
    }

    /// Drives the swim camera for one gesture-update tick: converts the raw
    /// pixel delta into spot-widths (`workspace_swipe_distance` is one full
    /// spot, `swim.response` the gain on top), drags the camera, and applies
    /// any whole-spot advances that fall out to the real discrete workspace
    /// axis via `switch_workspace_immediate` -- the wave-transition capture
    /// `switch_workspace` would otherwise queue is redundant here, the
    /// camera already owns the outgoing/incoming visual. A step the axis
    /// refuses (the scratchpad boundary) is folded back into the camera
    /// instead of vanishing, so pressing against the edge reads as
    /// resistance rather than the pan silently doing nothing.
    fn run_swim_update(&mut self, delta_x: f64) {
        let Some(output) = self.primary_output() else {
            return;
        };
        let output_name = output.name();
        let distance = self
            .config
            .input
            .touchpad
            .workspace_swipe_distance
            .unwrap_or(200.0)
            .max(1.0);
        let delta_spots = (-delta_x / distance) as f32 * self.config.swim.response;
        let camera = self
            .render
            .motion
            .swim_cameras
            .entry(output_name.clone())
            .or_default();
        let advances = camera.drag(delta_spots);
        if advances != 0 {
            let current = self
                .spatial
                .workspaces
                .layout
                .active_workspace(&output_name);
            let (target, applied) = swim_advance_target(current, advances);
            if applied != advances {
                if let Some(camera) = self.render.motion.swim_cameras.get_mut(&output_name) {
                    camera.cancel_advance(advances - applied);
                }
            }
            if target != current {
                self.switch_workspace_immediate(&output, target);
            }
        }
        self.request_redraw();
    }

    /// Ends a swim-driven gesture. `cancelled` (backend-cancelled, or a
    /// session lock racing in mid-drag) snaps the camera to rest
    /// immediately rather than running a multi-hundred-ms spring while
    /// locked; otherwise the residual offset springs back to rest over
    /// `swim.snap_duration_ms` -- a no-op if the drag already ended on
    /// (near) a spot boundary. The workspace crossing itself already
    /// happened live in `run_swim_update`; this only settles the visual.
    pub(crate) fn run_swim_release(&mut self, cancelled: bool) {
        let Some(output) = self.primary_output() else {
            return;
        };
        if let Some(camera) = self.render.motion.swim_cameras.get_mut(&output.name()) {
            if cancelled {
                camera.snap_to_rest();
            } else {
                let duration = Duration::from_millis(u64::from(self.config.swim.snap_duration_ms));
                camera.release(duration);
            }
        }
        self.request_redraw();
    }

    /// Physically-pressed Ctrl/Alt/Shift/Super, ignoring XKB's *effective*
    /// latched/locked state (which a nested host can also leave stale
    /// across keyboard-focus changes) -- see the modifier-drag button
    /// handling below for why a compositor drag/move must never trigger
    /// off anything but keys actually held down right now.
    fn held_modifiers(&self) -> crate::config::Mods {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return crate::config::Mods::default();
        };
        keyboard.with_pressed_keysyms(|keys| {
            let mut held = crate::config::Mods::default();
            for sym in keys.into_iter().flat_map(|key| key.raw_syms().into_iter()) {
                match sym {
                    Keysym::Control_L | Keysym::Control_R => held.ctrl = true,
                    Keysym::Alt_L | Keysym::Alt_R => held.alt = true,
                    Keysym::Shift_L | Keysym::Shift_R => held.shift = true,
                    Keysym::Super_L | Keysym::Super_R => held.logo = true,
                    _ => {}
                }
            }
            held
        })
    }

    /// `pointer_modifier` + a configured-finger-count touchpad swipe: the
    /// gesture counterpart of `pointer_modifier`+left-drag, needing no
    /// button press at all -- the two-finger touch itself is the "grab".
    /// Starts the exact same grab types the mouse path uses (so drag feel,
    /// tile-swap, and floating reattachment logic live in one place only),
    /// then `InputEvent::GestureSwipeUpdate`/`GestureSwipeEnd` drive it with
    /// synthetic `MotionEvent`s and a direct `unset_grab` instead of a real
    /// button release. Returns `None` when there's nothing to grab (a
    /// fullscreen/maximized window, or empty canvas outside Ocean), leaving
    /// the gesture free to forward to the focused client as usual.
    fn start_gesture_modifier_move(&mut self) -> Option<GrabCompletion> {
        let pointer = self.seat.get_pointer().unwrap();
        let location = pointer.current_location();
        let serial = SERIAL_COUNTER.next_serial();
        let completion = GrabCompletion::default();

        let Some((window, loc)) = self.window_under(location) else {
            if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
                return None;
            }
            let output = self.output_for_point(location)?;
            let start_data = PointerGrabStartData {
                focus: None,
                button: BTN_LEFT,
                location,
            };
            pointer.set_grab(
                self,
                OceanPanGrab::start(start_data, output.name()),
                serial,
                Focus::Clear,
            );
            return Some(completion);
        };

        let wl_surface = window.toplevel().unwrap().wl_surface().clone();
        if self.fullscreen.contains_key(&wl_surface) || self.maximized.contains_key(&wl_surface) {
            // Output-owned placements; same exclusion the mouse path uses.
            return None;
        }

        self.focus_window_from_pointer(Some(wl_surface.clone()), serial);
        let start_data = PointerGrabStartData {
            focus: Some((wl_surface.clone(), loc.to_f64())),
            button: BTN_LEFT,
            location,
        };

        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && self.config.ocean.smart_tiling
            && self.spatial.ocean.is_tiled(&wl_surface)
        {
            let output = self
                .output_for_point(location)
                .map(|output| output.name())?;
            let initial_rect = self.spatial.ocean.world_rect(
                &wl_surface,
                self.config.gaps,
                self.config.bsp_split_bias,
            )?;
            let view_scale = self.spatial.ocean.camera(&output).zoom;
            let grab = OceanTileMoveGrab::start(
                start_data,
                window,
                wl_surface,
                output,
                initial_rect.loc,
                view_scale,
            )
            .with_completion(completion.clone());
            pointer.set_grab(self, grab, serial, Focus::Clear);
            return Some(completion);
        }

        if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
            && self.config.ocean.freeform_windows
            && self.spatial.ocean.is_tiled(&wl_surface)
        {
            self.toggle_floating(&wl_surface);
            let model_rect = self.spatial.ocean.floating_rect(&wl_surface)?;
            self.spatial.ocean.raise_floating(&wl_surface);
            self.space.raise_element(&window, false);
            let view_scale = self
                .output_for_point(location)
                .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                .unwrap_or(1.0);
            let last_location = start_data.location;
            pointer.set_grab(
                self,
                MoveSurfaceGrab {
                    start_data,
                    window,
                    initial_window_location: model_rect.loc,
                    view_scale,
                    smart_attach_ocean: self.config.ocean.smart_tiling,
                    last_location,
                    completion: completion.clone(),
                },
                serial,
                Focus::Clear,
            );
            return Some(completion);
        }

        if !self.spatial.workspaces.layout.contains(&wl_surface)
            && !self.spatial.ocean.is_tiled(&wl_surface)
        {
            self.spatial.ocean.raise_floating(&wl_surface);
            self.space.raise_element(&window, false);
            let model_loc = self
                .spatial
                .ocean
                .floating_rect(&wl_surface)
                .map(|rect| rect.loc)
                .unwrap_or(loc);
            let view_scale = self
                .output_for_point(location)
                .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                .unwrap_or(1.0);
            let last_location = start_data.location;
            pointer.set_grab(
                self,
                MoveSurfaceGrab {
                    start_data,
                    window,
                    initial_window_location: model_loc,
                    view_scale,
                    smart_attach_ocean: self.spatial.engine.ownership()
                        == crate::config::SpatialOwnership::Ocean
                        && self.config.ocean.smart_tiling,
                    last_location,
                    completion: completion.clone(),
                },
                serial,
                Focus::Clear,
            );
            return Some(completion);
        }

        let output = self
            .spatial
            .workspaces
            .layout
            .output_of(&wl_surface)
            .map(str::to_string);
        let workspace = self.spatial.workspaces.layout.workspace_of(&wl_surface);
        let (Some(output), Some(workspace)) = (output, workspace) else {
            return None;
        };
        let grab = TileMoveGrab::start(start_data, window, wl_surface, output, workspace, loc)
            .with_completion(completion.clone());
        pointer.set_grab(self, grab, serial, Focus::Clear);
        Some(completion)
    }

    fn absolute_location<I: InputBackend, E: AbsolutePositionEvent<I>>(
        &self,
        event: &E,
    ) -> Option<Point<f64, Logical>>
    where
        I::Device: MappedInputDevice,
    {
        let output = event
            .device()
            .configured_output(&self.input.input_device_outputs)
            .filter(|output| self.space.output_geometry(output).is_some())
            .or_else(|| self.physical_outputs().next().cloned())
            .or_else(|| self.space.outputs().next().cloned())?;
        let geometry = self.space.output_geometry(&output)?;
        Some(absolute_position_on_output(
            event.position_transformed(geometry.size),
            geometry,
        ))
    }

    fn clamp_input_device_position<D: MappedInputDevice>(
        &self,
        device: &D,
        position: Point<f64, Logical>,
    ) -> Point<f64, Logical> {
        if let Some(geometry) = device
            .configured_output(&self.input.input_device_outputs)
            .and_then(|output| self.space.output_geometry(&output))
        {
            return crate::state::nearest_point_in_output_rects(position, [geometry])
                .unwrap_or(position);
        }
        self.clamp_to_outputs(position)
    }

    /// Maps a touch (or any other absolute-position) event onto the output
    /// cached for its libinput device. An unconfigured device, a disconnected
    /// target, and the nested winit device all retain the old first-output
    /// behavior.
    /// Ends every touch and tablet-tool sequence a client is in the middle
    /// of. Called when the session locks and when a compositor modal (the
    /// screencast picker, the minimap peek) starts consuming contacts, so no
    /// window behind it keeps a finger or a pen tip it never sees lift, and
    /// the next contact starts fresh on whatever is on top.
    pub(crate) fn end_input_sequences(&mut self) {
        self.cancel_touch_sequences();
        let time = InputTime::now();
        for tool in self.seat.tablet_seat().get_tools().into_values() {
            tool.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
            let Some(location) = tool.current_location() else {
                continue;
            };
            // A motion onto no surface sends the focused client the tip
            // and button releases and proximity_out; the next axis event
            // enters whatever is under the pen then.
            tool.motion(
                self,
                None,
                &tablet::tool::MotionEvent {
                    location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            tool.frame(self, time);
        }
    }

    /// Sends `wl_touch.cancel` to every client with a finger down. Smithay's
    /// own cancel only reaches slots with events since the last frame, so
    /// each live slot first gets a motion at its last location.
    fn cancel_touch_sequences(&mut self) {
        let slots: Vec<_> = self.input.touch_slots.drain().collect();
        let Some(touch) = self.seat.get_touch() else {
            return;
        };
        touch.unset_grab(self);
        if slots.is_empty() {
            return;
        }
        let time = InputTime::now();
        for (slot, location) in slots {
            touch.motion(
                self,
                None,
                &TouchMotionData {
                    slot,
                    location,
                    time,
                },
            );
        }
        touch.cancel(self);
    }

    fn touch_location<I: InputBackend, E: AbsolutePositionEvent<I>>(
        &self,
        event: &E,
    ) -> Option<Point<f64, Logical>>
    where
        I::Device: MappedInputDevice,
    {
        self.absolute_location(event)
    }

    /// Feeds this keystroke to the accessibility keyboard monitor (a
    /// screen reader's grab/watch registrations), if anything is
    /// listening. Must run *before* `keyboard.input()` is called for this
    /// event, not from inside its filter closure -- see the call site's
    /// own comment in `process_input_event` for why. Reads the seat's
    /// XKB state as it stands *before* this keystroke updates it (matches
    /// niri's own `a11y_process_key`), since a grab decision has to be
    /// made before Smithay's own `keyboard.input()` gets a chance to
    /// mutate that state at all.
    #[cfg(feature = "accessibility")]
    fn a11y_process_key(
        &mut self,
        time: Duration,
        keycode: smithay::backend::input::Keycode,
        key_state: KeyState,
    ) -> crate::accessibility::KbMonBlock {
        if self.accessibility.is_none() {
            return crate::accessibility::KbMonBlock::Pass;
        }

        let keyboard = self.seat.get_keyboard().unwrap();
        let (mods, keysym, unichar) = keyboard.with_xkb_state(self, |context| {
            let xkb = context.xkb().lock().unwrap();
            // SAFETY: not changing the ref count, only reading the
            // current state through it -- same justification niri's own
            // reference implementation gives for this identical call.
            let state = unsafe { xkb.state() };
            (
                state.serialize_mods(smithay::input::keyboard::xkb::STATE_MODS_EFFECTIVE),
                state.key_get_one_sym(keycode),
                state.key_get_utf32(keycode),
            )
        });

        self.accessibility.as_ref().unwrap().process_key_gated(
            &self.session_lock,
            Duration::from_millis(self.config.input.repeat_delay.max(0) as u64),
            time,
            key_state == KeyState::Released,
            mods,
            keysym,
            unichar,
            keycode.raw(),
        )
    }

    /// Synthesizes a key-release for every key the seat currently
    /// believes is pressed. Called when the *host* compositor takes
    /// keyboard focus away from a nested session's window: any release
    /// that happens while the host holds the keyboard is never delivered
    /// here (KDE's own `Super+L` lock mid-chord was the reproduced case),
    /// leaving xkb's modifier state -- and therefore the
    /// `wl_keyboard.modifiers` every client is told -- stuck with a
    /// phantom held modifier (kitty then decodes plain typing as CSI-u
    /// modifier sequences). Completes what `ad45af8` started: that fix
    /// stopped compositor-side drag decisions from trusting the stale
    /// state; this resets the state itself, clients included. Mirrors
    /// `wl_keyboard.leave` semantics, where a leave implies all keys
    /// released. Backend-agnostic on purpose -- a udev VT switch that
    /// eats a release mid-chord is the same shape of problem.
    pub(crate) fn release_stuck_keys(&mut self) {
        self.clear_dpms_wake_keys();
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let pressed: Vec<_> = keyboard.pressed_keys().into_iter().collect();
        if pressed.is_empty() {
            return;
        }
        tracing::debug!(
            count = pressed.len(),
            "Releasing keys stuck across host focus loss"
        );
        let time = smithay::backend::input::InputTime::now();
        for keycode in pressed {
            keyboard.input::<(), _>(
                self,
                keycode,
                KeyState::Released,
                SERIAL_COUNTER.next_serial(),
                time,
                |_, _, _| FilterResult::Forward,
            );
        }

        // This synthesizes releases through a no-op filter closure, not
        // the real one above -- so the minimap peek's own release-tracking
        // (which lives entirely inside that closure) never runs for these.
        // This is exactly the "stuck open" failure its state-checked
        // design exists to prevent: a lost real release is the whole
        // reason this function exists, so clear it explicitly here too.
        if self.input.minimap_trigger_down {
            self.input.minimap_trigger_down = false;
            self.close_minimap_peek();
        }
        // Helper-key presses have the same filter-closure-only bookkeeping,
        // and the synthesized releases above bypass that closure as well.
        self.input.helper_keys_down.clear();
    }

    pub(crate) fn process_input_event<I: InputBackend>(&mut self, event: InputEvent<I>)
    where
        I::Device: MappedInputDevice,
    {
        let motion = matches!(
            event,
            InputEvent::PointerMotion { .. } | InputEvent::PointerMotionAbsolute { .. }
        );
        self.dispatch_input_event(event);
        if motion {
            // `last_activity` was stamped as this event entered dispatch, so
            // Ebb's report-only pointer cost needs one more clock read.
            self.ebb
                .watch
                .pointer_motion(self.input.last_activity.elapsed());
        }
    }

    fn dispatch_input_event<I: InputBackend>(&mut self, event: InputEvent<I>)
    where
        I::Device: MappedInputDevice,
    {
        // Device topology changes aren't user activity; every other variant
        // reaching this function is a real keyboard/pointer/touch event.
        if !matches!(
            event,
            InputEvent::DeviceAdded { .. } | InputEvent::DeviceRemoved { .. }
        ) {
            self.idle_notifier_state.notify_activity(&self.seat);
            self.input.last_activity = std::time::Instant::now();
        }
        if self.handle_dpms_input(&event) {
            return;
        }

        match event {
            InputEvent::Keyboard { event, .. } => {
                let device = event.device();
                let virtual_keyboard = device.virtual_keyboard();
                // A virtual keyboard brings its own keymap; a physical key
                // needs the configured one back first.
                if virtual_keyboard.is_none() {
                    self.restore_configured_keymap();
                }
                // Virtual keys are tracked apart from physical ones, so an
                // input method forwarding a key that is also held on the
                // real keyboard does not release it early.
                let source =
                    virtual_keyboard.map_or(KeyboardSource::MAIN, |device| device.source());
                let serial = SERIAL_COUNTER.next_serial();
                let time = Event::time(&event);
                let key_state = event.state();
                tracing::trace!(keycode = ?event.key_code(), ?key_state, "Raw key event");
                if key_state == KeyState::Pressed {
                    if let Some(surface) = self.focused_window_surface() {
                        self.note_depth_attention(&surface);
                    }
                }

                // Accessibility keyboard grabs (a screen reader watching or
                // grabbing keys system-wide, `org.freedesktop.a11y.KeyboardMonitor`)
                // have to be decided *before* `keyboard.input()` runs at
                // all, not from inside its filter closure below: a grabbed
                // modifier's first press must not touch XKB state (e.g. a
                // Caps-Lock-shaped toggle), and `keyboard.input()` itself
                // is what updates that state, before the closure ever
                // runs. See `Tide::a11y_process_key`'s own doc for why
                // this mirrors niri's own `KeyboardMonitor` positioning
                // exactly. `a11y_block` (a plain `bool`, not the 3-way
                // enum) is what the closure below actually branches on, so
                // its body compiles identically regardless of whether the
                // `accessibility` feature is on.
                #[cfg(feature = "accessibility")]
                let a11y_block = {
                    let block = self.a11y_process_key(
                        Duration::from_micros(time.micros()),
                        event.key_code(),
                        key_state,
                    );
                    if block == crate::accessibility::KbMonBlock::ModifierFirstPress {
                        return;
                    }
                    block != crate::accessibility::KbMonBlock::Pass
                };
                #[cfg(not(feature = "accessibility"))]
                let a11y_block = false;

                let keyboard = self.seat.get_keyboard().unwrap();
                keyboard.input_from_source::<(), _>(
                    source,
                    self,
                    event.key_code(),
                    key_state,
                    serial,
                    time,
                    |data, modifiers, handle| {
                        // VT-switch is the hardware/session-level escape
                        // hatch and must stay reachable even if
                        // accessibility (buggy or otherwise) is currently
                        // grabbing everything -- checked first, before
                        // `a11y_block` gets a say, same reasoning the
                        // lock/inhibit gates below already use for their
                        // own escape-hatch ordering. Wrapped in its own
                        // press check (rather than relying on the shared
                        // guard further down, which now comes after this)
                        // to keep this block's own behavior byte-for-byte
                        // unchanged from before.
                        if key_state == KeyState::Pressed {
                            // Ctrl+Alt+F<N>: usually resolves to a distinct
                            // XF86Switch_VT_N keysym once libinput/DRM (not a host
                            // compositor) owns the keyboard -- xkbcommon's default
                            // keymap maps that combo to this range at the
                            // *modified* level, not literally "F<N> plus two held
                            // modifiers", which is why this checks
                            // `modified_sym()` rather than the `raw_syms()`
                            // keybind matching below uses. Not every keymap
                            // resolves it that way, though, so this also falls
                            // back to modifiers+base-keysym: raw_syms() for an
                            // F-key is always the plain F<N> symbol regardless of
                            // modifiers (F-keys have no shift level), so that
                            // check doesn't depend on the keymap doing anything
                            // special at all. No-op under winit, where
                            // `data.session` stays `None` -- there's a host
                            // compositor already handling VT switches there.
                            let modified = handle.modified_sym().raw();
                            let raw = handle.raw_syms().first().map(|s| s.raw());
                            tracing::debug!(
                                ?modified,
                                ?raw,
                                ?modifiers,
                                "Key pressed (checked against VT-switch)"
                            );
                            let vt_switch = (keysyms::KEY_XF86Switch_VT_1
                                ..=keysyms::KEY_XF86Switch_VT_12)
                                .contains(&modified)
                                .then(|| (modified - keysyms::KEY_XF86Switch_VT_1 + 1) as i32)
                                .or_else(|| {
                                    if !(modifiers.ctrl && modifiers.alt) {
                                        return None;
                                    }
                                    let raw = raw?;
                                    (keysyms::KEY_F1..=keysyms::KEY_F12)
                                        .contains(&raw)
                                        .then(|| (raw - keysyms::KEY_F1 + 1) as i32)
                                });
                            if let Some(vt) = vt_switch {
                                match data.session.as_mut() {
                                    Some(session) => {
                                        tracing::info!(vt, "Switching VT");
                                        if let Err(err) = session.change_vt(vt) {
                                            tracing::warn!(vt, %err, "Failed to switch VT");
                                        }
                                    }
                                    None => tracing::debug!(
                                        vt,
                                        "VT-switch key seen but no session (winit backend)"
                                    ),
                                }
                                return FilterResult::Intercept(());
                            }
                        }

                        if a11y_block {
                            // Mirrors niri's own workaround: forward a
                            // grabbed *modifier's* release to the client
                            // anyway, since Wayland's own
                            // wl_keyboard.enter/modifiers events can leak
                            // it to a freshly-focused client regardless
                            // (e.g. opening an a11y tool's own menu with a
                            // modifier still logically held) -- better to
                            // let that one case through than have the
                            // client's own key presses silently do
                            // nothing until the modifier is re-tapped.
                            let is_modifier = matches!(
                                handle.modified_sym(),
                                Keysym::Shift_L
                                    | Keysym::Shift_R
                                    | Keysym::Control_L
                                    | Keysym::Control_R
                                    | Keysym::Super_L
                                    | Keysym::Super_R
                                    | Keysym::Alt_L
                                    | Keysym::Alt_R
                            );
                            if key_state != KeyState::Pressed && is_modifier {
                                return FilterResult::Forward;
                            }
                            return FilterResult::Intercept(());
                        }

                        if key_state != KeyState::Pressed {
                            let released_syms = all_layout_syms(&handle);
                            let mut released_helper = false;
                            for keysym in &released_syms {
                                released_helper |= data.input.helper_keys_down.remove(keysym);
                            }
                            if released_helper {
                                return FilterResult::Intercept(());
                            }

                            // Minimap peek dismissal is state-checked, not
                            // tied to catching one specific release event:
                            // a release can go missing (host focus loss,
                            // VT switch -- the exact reasons
                            // `release_stuck_keys` exists), so this
                            // recomputes "is the chord still fully held"
                            // from `modifiers`, which XKB has already
                            // updated for this event by the time this
                            // closure runs. Covers both ways the chord can
                            // break: the trigger key itself releasing, or a
                            // required modifier releasing while the
                            // trigger key stays down.
                            let trigger_released = data.input.minimap_trigger_down
                                && released_syms.contains(&data.config.minimap.keysym);
                            if data.input.minimap_trigger_down {
                                let held = Mods {
                                    ctrl: modifiers.ctrl,
                                    alt: modifiers.alt,
                                    shift: modifiers.shift,
                                    logo: modifiers.logo,
                                };
                                if trigger_released || !data.config.minimap.mods.is_held_by(held) {
                                    data.input.minimap_trigger_down = false;
                                    data.close_minimap_peek();
                                }
                            }
                            if trigger_released {
                                // Symmetric with the press below: a client
                                // never sees this key release without
                                // having seen the matching press either.
                                return FilterResult::Intercept(());
                            }
                            return FilterResult::Forward;
                        }

                        // Locked: no WM keybind fires (Super+anything must
                        // not reach `run_action` while the screen is
                        // supposed to be secured), but VT-switch above
                        // still works -- that's a hardware/session-level
                        // escape hatch, not something a lock client can or
                        // should be able to withhold. The key still
                        // forwards, landing on whatever `wl_keyboard`
                        // focus `reconcile_keyboard_focus` set (the lock
                        // surface, or nothing yet).
                        if !matches!(data.session_lock, SessionLock::Unlocked) {
                            return FilterResult::Forward;
                        }

                        let (keysym, latin_keysym) = match keybind_syms(&handle) {
                            Some(keysyms) => keysyms,
                            None => return FilterResult::Forward,
                        };

                        // Deliberately outside Waves: this is the one escape
                        // hatch for a valid but unusable config (for example,
                        // every normal bind was removed). It activates a
                        // temporary known-safe table without rewriting the
                        // file; the next successful reload/restart restores
                        // the user's table. It is checked before shortcut
                        // inhibition because a captured client must not be
                        // able to prevent recovery from compositor config.
                        if modifiers.ctrl
                            && modifiers.alt
                            && !modifiers.shift
                            && !modifiers.logo
                            && keysym == Keysym::Escape
                        {
                            data.input.rescue_keybinds_active = true;
                            data.input.active_mode = None;
                            data.input.helper_keys_down.clear();
                            data.toast = Toast::new(
                                "Rescue keybinds active until config reload",
                                ToastKind::Info,
                                crate::ui_theme::UiTheme::from_config(&data.config),
                                data.toast_output_width(),
                            );
                            data.request_redraw();
                            return FilterResult::Intercept(());
                        }

                        // Escape ends a waiting `pick-window` or
                        // `pick-color` and goes no further, so it cannot
                        // also close the app in focus.
                        if keysym == Keysym::Escape && data.pick_waiting() {
                            data.cancel_pick("cancelled");
                            return FilterResult::Intercept(());
                        }

                        // wp-keyboard-shortcuts-inhibit: the focused client
                        // holds an active inhibitor (a VM or remote-desktop
                        // session capturing input for its guest), so every
                        // combo below -- including the WM's own Super
                        // keybinds -- forwards to it instead of
                        // intercepting. VT-switch and the lock gate above
                        // both still win, same reasoning as the lock case:
                        // a stuck or malicious guest can't take away
                        // either escape hatch.
                        if data
                            .keyboard_focused_surface()
                            .and_then(|surface| {
                                data.seat.keyboard_shortcuts_inhibitor_for_surface(surface)
                            })
                            .is_some_and(|inhibitor| inhibitor.is_active())
                        {
                            // Only the toggle itself escapes the inhibitor,
                            // so a captured session can always be released
                            // from the keyboard (niri's allow-inhibiting).
                            let toggle = matching_keybind(
                                data.keybind_table(),
                                keysym,
                                latin_keysym,
                                modifiers,
                                &data.input.helper_keys_down,
                                data.spatial.engine.ownership()
                                    == crate::config::SpatialOwnership::Ocean,
                            )
                            .is_some_and(|bind| {
                                matches!(bind.action, Action::ToggleKeyboardShortcutsInhibit)
                            });
                            if toggle {
                                data.run_action(Action::ToggleKeyboardShortcutsInhibit);
                                return FilterResult::Intercept(());
                            }
                            return FilterResult::Forward;
                        }

                        tracing::trace!(?keysym, ?modifiers, "Key pressed");

                        // The portal picker is compositor-owned modal UI.
                        // While visible, no key press leaks into the client
                        // underneath it; arrows/Tab move and Enter/Escape
                        // accept/cancel.
                        #[cfg(feature = "screencast")]
                        if data.screencast_picker.is_some()
                            && data.handle_screencast_picker_key(keysym)
                        {
                            return FilterResult::Intercept(());
                        }

                        // Hold-to-peek the whole-world minimap (spatial
                        // roadmap S5's other half, alongside the compass).
                        // Unlike every entry in `table` below, a chord
                        // match here doesn't fire a one-shot action: it
                        // opens the peek and starts tracking the trigger
                        // keysym's own held state, since staying held is
                        // what keeps it open. Independent of `table`
                        // entirely (checked regardless of an active
                        // mode/rescue-mode) so it stays reachable the
                        // same way the screencast picker's own keys do.
                        //
                        // Only intercepted if a peek actually opened.
                        // `open_minimap_peek` itself no-ops under Classic,
                        // with `minimap.enabled = false`, or with no
                        // resolvable output -- and this chord must fall
                        // through to `table` below in all of those cases,
                        // or it would silently shadow an ordinary user
                        // keybind on the same combo for zero benefit
                        // (exactly what a Classic-engine config, the
                        // common case, would otherwise get).
                        if keybind_sym_matches(keysym, latin_keysym, data.config.minimap.keysym) {
                            let held = Mods {
                                ctrl: modifiers.ctrl,
                                alt: modifiers.alt,
                                shift: modifiers.shift,
                                logo: modifiers.logo,
                            };
                            if data.config.minimap.mods.is_held_by(held) {
                                if let Some(output) = data.primary_output() {
                                    data.open_minimap_peek(&output);
                                }
                                if data.minimap_peek.is_some() {
                                    data.input.minimap_trigger_down = true;
                                    return FilterResult::Intercept(());
                                }
                            }
                        }

                        // A mode fully replaces the base table rather
                        // than layering on top of it (matches sway/
                        // Hyprland: while "in a mode," only that mode's
                        // own binds fire as compositor actions -- an
                        // empty slice for an active_mode name that
                        // somehow isn't in `modes` shouldn't happen
                        // (reload_config clears it if the name vanishes),
                        // but degrades safely to "nothing matches,
                        // everything forwards" rather than panicking.
                        let table: &[Keybind] = data.keybind_table();
                        let action = matching_keybind(
                            table,
                            keysym,
                            latin_keysym,
                            modifiers,
                            &data.input.helper_keys_down,
                            data.spatial.engine.ownership()
                                == crate::config::SpatialOwnership::Ocean,
                        )
                        .map(|bind| bind.action.clone());

                        match action {
                            Some(action) => {
                                tracing::trace!("Matched keybind action");
                                data.run_action(action);
                                FilterResult::Intercept(())
                            }
                            None => {
                                // Helper keys are ordinary keys too, so a
                                // press in Cyrillic must be recognized as
                                // the same configured Latin helper (and
                                // stored under every layout alias so the
                                // release below can clear all of them).
                                let helper_syms = all_layout_syms(&handle);
                                if table.iter().any(|bind| {
                                    helper_syms.iter().any(|sym| bind.uses_helper_key(*sym))
                                }) {
                                    data.input.helper_keys_down.extend(helper_syms);
                                    FilterResult::Intercept(())
                                } else {
                                    FilterResult::Forward
                                }
                            }
                        }
                    },
                );
                // A `grp:` xkb option (Alt+Super+Space here) changes the
                // group inside `keyboard.input` with no action involved;
                // announce it once the keyboard lock is released.
                self.notify_keyboard_layout_changed();
            }
            InputEvent::PointerMotion { event, .. } => {
                self.note_pointer_motion();
                let device = event.device();

                // The screencast source picker is compositor-owned modal
                // chrome: while it is open, motion only moves the real
                // cursor and updates its hover highlight -- nothing reaches
                // a client underneath, the same rule the minimap peek and
                // the picker's own keys already follow.
                #[cfg(feature = "screencast")]
                if self.screencast_picker.is_some() {
                    let pointer = self.seat.get_pointer().unwrap();
                    let new_loc = self.clamp_input_device_position(
                        &device,
                        pointer.current_location() + event.delta(),
                    );
                    self.handle_screencast_picker_motion((new_loc.x, new_loc.y));
                    pointer.motion(
                        self,
                        None,
                        &MotionEvent {
                            location: new_loc,
                            serial: SERIAL_COUNTER.next_serial(),
                            time: event.time(),
                        },
                    );
                    pointer.frame(self);
                    if self.udev_gpu.is_some() {
                        self.request_redraw();
                    }
                    return;
                }

                // The minimap peek is compositor-owned modal chrome, the
                // same "no input leaks to a client underneath it" rule the
                // screencast picker already applies to keys -- so this
                // skips relative-motion delivery, surface-under hit
                // testing, and pointer-constraint handling entirely rather
                // than just not acting on their results. Still moves the
                // real cursor sprite (`pointer.motion` with no focus
                // target) so there's visual feedback while aiming a click.
                if self.minimap_peek.is_some() {
                    let pointer = self.seat.get_pointer().unwrap();
                    let new_loc = self.clamp_input_device_position(
                        &device,
                        pointer.current_location() + event.delta(),
                    );
                    self.update_minimap_pointer(new_loc);
                    pointer.motion(
                        self,
                        None,
                        &MotionEvent {
                            location: new_loc,
                            serial: SERIAL_COUNTER.next_serial(),
                            time: event.time(),
                        },
                    );
                    pointer.frame(self);
                    if self.udev_gpu.is_some() {
                        self.request_redraw();
                    }
                    return;
                }

                // Relative motion: what every real mouse/trackpad sends
                // (absolute is tablets/touchscreens, or a nested backend's
                // host compositor giving already-absolute coordinates).
                // Accumulates the event's delta onto the pointer's own
                // last-known position, clamped so it can't wander off the
                // mapped output(s) entirely.
                let pointer = self.seat.get_pointer().unwrap();
                let current_loc = pointer.current_location();
                let under = self.surface_under(current_loc);

                // Always emit relative motion first, regardless of any
                // active pointer constraint: wp_relative_pointer is an
                // independent protocol that any client can opt into (FPS
                // clients bind both this and pointer-constraints, but
                // non-FPS clients like design tools use it for
                // pressure-sensitive input too). Constraint enforcement
                // only gates the regular `motion` call below.
                let relative_surface = under.as_ref().map(|(s, _)| s.clone());
                let relative_previous = relative_surface
                    .as_ref()
                    .and_then(|surface| self.apply_pointer_client_scale(surface));
                pointer.relative_motion(
                    self,
                    under.as_ref().map(|(s, l)| (s.clone(), *l)),
                    &RelativeMotionEvent {
                        delta: event.delta(),
                        delta_unaccel: event.delta_unaccel(),
                        time: event.time(),
                    },
                );
                if let (Some(surface), Some(previous)) =
                    (relative_surface.as_ref(), relative_previous)
                {
                    self.restore_pointer_client_scale(surface, previous);
                }

                // Walk up from the focused surface (which may be a
                // subsurface) to find any constraint registered on its
                // xdg-toplevel root. Constraints are typically set on the
                // toplevel; the focused surface may be a subsurface.
                let constraint_root = under
                    .as_ref()
                    .and_then(|(s, _)| self.root_with_constraint(s, &pointer));

                // Inspect the active constraint, if any, and decide what
                // kind of clamp/skip applies this event.
                let mut locked = false;
                let mut confined = false;
                let mut confine_region: Option<RegionAttributes> = None;
                if let Some(root) = constraint_root.as_ref() {
                    with_pointer_constraint(root, &pointer, |c| match c {
                        Some(c) if c.is_active() => match &*c {
                            PointerConstraint::Locked(_) => locked = true,
                            PointerConstraint::Confined(confined_ptr) => {
                                confined = true;
                                // None means "whole surface"; we model that
                                // by leaving confine_region empty and
                                // checking surface membership instead.
                                if let Some(region) = confined_ptr.region() {
                                    confine_region = Some(region.clone());
                                }
                            }
                        },
                        _ => {}
                    });
                }

                // Locked pointer: client gets only relative motion (already
                // emitted above). Skip the regular motion call entirely so
                // the cursor stays put; just close out the frame.
                if locked {
                    pointer.frame(self);
                    if self.udev_gpu.is_some() {
                        self.request_redraw();
                    }
                    return;
                }

                let new_loc =
                    self.clamp_input_device_position(&device, current_loc + event.delta());
                let new_under = self.surface_under(new_loc);

                // Confined pointer: drop events that would leave either the
                // constraint's region (if specified) or the surface itself
                // (if no region).
                if confined {
                    let new_root = new_under.as_ref().and_then(|(s, _)| self.surface_root(s));
                    let mut drop_motion = false;
                    if let Some(region) = &confine_region {
                        // Scroll's origin encodes the inverse transform at
                        // the sampled point during a visual resize.
                        let target = if self.spatial.engine.projection()
                            == Some(crate::config::WorkspaceProjection::Scroll)
                        {
                            new_under
                                .as_ref()
                                .filter(|_| new_root.as_ref() == constraint_root.as_ref())
                        } else {
                            under.as_ref()
                        };
                        drop_motion = target.is_none_or(|(_, origin)| {
                            !region.contains((new_loc - *origin).to_i32_round())
                        });
                    } else if let Some(root_surf) = constraint_root.as_ref() {
                        // No region: confine to the surface itself. If the
                        // surface-under at the new location has a different
                        // root, drop the motion.
                        if new_root.as_ref() != Some(root_surf) {
                            drop_motion = true;
                        }
                    }
                    if drop_motion {
                        pointer.frame(self);
                        if self.udev_gpu.is_some() {
                            self.request_redraw();
                        }
                        return;
                    }
                }

                self.send_pointer_motion(&pointer, new_under.clone(), new_loc, event.time());
                pointer.frame(self);
                self.focus_follows_mouse(new_loc, new_under.as_ref().map(|(s, _)| s));

                // After moving, activate any constraint the pointer is now
                // sitting inside. The protocol requires the compositor to
                // call `activate()` to send `locked`/`confined` to the
                // client, and clients wait on that signal before assuming
                // the constraint is in effect.
                if let Some((root_surf, surface_loc, view_scale)) =
                    new_under.as_ref().and_then(|(s, l)| {
                        Some((
                            self.root_with_constraint(s, &pointer)?,
                            *l,
                            self.pointer_view_scale_for_surface(s),
                        ))
                    })
                {
                    with_pointer_constraint(&root_surf, &pointer, |c| {
                        if let Some(c) = c {
                            if !c.is_active() {
                                let local = Point::from((
                                    (new_loc.x - surface_loc.x) / view_scale,
                                    (new_loc.y - surface_loc.y) / view_scale,
                                ))
                                .to_i32_round();
                                let in_region =
                                    c.region().map(|r| r.contains(local)).unwrap_or(true);
                                if in_region {
                                    c.activate();
                                }
                            }
                        }
                    });
                }

                if self.udev_gpu.is_some() {
                    self.request_redraw();
                }
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                self.note_pointer_motion();
                // No output to map an absolute position onto -- reachable
                // during shutdown if a host compositor (winit backend)
                // delivers a final motion event after outputs are already
                // torn down. Nothing sensible to do with it; drop it rather
                // than panic on the `Space` lookups below.
                let Some(pos) = self.absolute_location(&event) else {
                    return;
                };

                if self.minimap_peek.is_some() {
                    let pointer = self.seat.get_pointer().unwrap();
                    self.update_minimap_pointer(pos);
                    pointer.motion(
                        self,
                        None,
                        &MotionEvent {
                            location: pos,
                            serial: SERIAL_COUNTER.next_serial(),
                            time: event.time(),
                        },
                    );
                    pointer.frame(self);
                    if self.udev_gpu.is_some() {
                        self.request_redraw();
                    }
                    return;
                }

                let pointer = self.seat.get_pointer().unwrap();

                let under = self.surface_under(pos);
                let hovered = under.as_ref().map(|(surface, _)| surface.clone());
                self.send_pointer_motion(&pointer, under, pos, event.time());
                pointer.frame(self);
                self.focus_follows_mouse(pos, hovered.as_ref());

                // Only the udev backend composites its own cursor (see
                // cursor.rs); under winit the host draws the real one, so
                // marking every motion dirty there would just burn cycles
                // recompositing a frame that looks identical either way.
                if self.udev_gpu.is_some() {
                    self.request_redraw();
                }
            }
            InputEvent::PointerButton { event, .. } => {
                self.refresh_scroll_pointer_focus();
                let pointer = self.seat.get_pointer().unwrap();

                let serial = SERIAL_COUNTER.next_serial();

                let button = event.button_code();

                let button_state = event.state();

                if suppress_consumed_pointer_release(
                    &mut self.input.suppressed_pointer_buttons,
                    button,
                    button_state,
                ) {
                    return;
                }

                // Locked: forward the click to whatever `surface_under`
                // already resolved (the lock surface, via the motion path
                // that ran before this button event) and skip every WM
                // action below -- no raise, no focus-window, no grab-start.
                // Same shape as the Exclusive-layer early-return further
                // down, just unconditional.
                if !matches!(self.session_lock, SessionLock::Unlocked) {
                    let button_event = ButtonEvent {
                        button,
                        state: button_state,
                        serial,
                        time: event.time(),
                    };
                    self.dispatch_ending_pointer_grab(&pointer, |state| {
                        pointer.button(state, &button_event);
                    });
                    pointer.frame(self);
                    return;
                }

                // The screencast source picker is modal: a press on a row
                // shares it, the Cancel button (or the panel's outside)
                // cancels, and nothing reaches a client while it is open.
                #[cfg(feature = "screencast")]
                if self.screencast_picker.is_some() {
                    if button_state == ButtonState::Pressed {
                        let loc = self.seat.get_pointer().unwrap().current_location();
                        self.handle_screencast_picker_button((loc.x, loc.y));
                    }
                    return;
                }

                // The minimap peek is compositor-owned modal chrome with no
                // client "under" it in any meaningful sense -- consume the
                // button fully rather than routing it through
                // `pointer.button()`, which is the call that runs grab
                // dispatch. This also means `minimap_click_travel`'s own
                // use of the peek's tracked `last_location` (never
                // `current_location()` from inside a grab callback) is the
                // only pointer-position read this path needs.
                if self.minimap_peek.is_some() {
                    if button_state == ButtonState::Pressed {
                        self.input.suppressed_pointer_buttons.insert(button);
                        self.minimap_click_travel();
                    }
                    return;
                }

                // A waiting `pick-window` or `pick-color` owns the next
                // press: the left button answers with the window or the
                // pixel under the pointer, any other button cancels. The
                // click is consumed here, never forwarded or turned into a
                // grab, and the position was tracked by motion, not read
                // from a grab.
                if button_state == ButtonState::Pressed && self.pick_waiting() {
                    self.input.suppressed_pointer_buttons.insert(button);
                    self.answer_pick(button, pointer.current_location());
                    return;
                }

                // A popup pointer grab still owns dispatch, but a press is
                // also an ordinary WM activation gesture. Resolve only the
                // plain focus/raise part here; move/resize/split grabs remain
                // forbidden while any pointer grab is live. Clicking a
                // different root makes the centralized focus authority
                // dismiss the popup before Smithay forwards the press.
                if button_state == ButtonState::Pressed
                    && pointer.is_grabbed()
                    && self.input.popup_grab.is_some()
                {
                    let pos = pointer.current_location();
                    if let Some(layer) = self.layer_under_pointer(pos) {
                        if layer.cached_state().keyboard_interactivity
                            != KeyboardInteractivity::None
                        {
                            self.focus_layer(layer.wl_surface().clone(), serial);
                        }
                    } else if self.exclusive_layer().is_none() {
                        if let Some((window, _)) = self.window_under(pos) {
                            let surface = window.toplevel().unwrap().wl_surface().clone();
                            if !self.spatial.workspaces.layout.contains(&surface) {
                                self.space.raise_element(&window, false);
                            }
                            self.focus_window_from_pointer(Some(surface), serial);
                        } else {
                            self.focus_window_from_pointer(None, serial);
                        }
                    }
                }

                if ButtonState::Pressed == button_state && !pointer.is_grabbed() {
                    // Layer surfaces (bars, launchers, lock screens) sit
                    // outside window management entirely: no raise, no
                    // tiling, no grabs, just their own declared keyboard
                    // interactivity. Checked first so a launcher/bar
                    // visually overlapping the tiled area (most don't
                    // reserve an exclusive zone) doesn't fall through into
                    // window-click or split-drag handling underneath it.
                    if let Some(layer) = self.layer_under_pointer(pointer.current_location()) {
                        if layer.cached_state().keyboard_interactivity
                            != KeyboardInteractivity::None
                        {
                            self.focus_layer(layer.wl_surface().clone(), serial);
                        }
                        let button_event = ButtonEvent {
                            button,
                            state: button_state,
                            serial,
                            time: event.time(),
                        };
                        self.dispatch_ending_pointer_grab(&pointer, |state| {
                            pointer.button(state, &button_event);
                        });
                        pointer.frame(self);
                        return;
                    }

                    // An Exclusive layer owns keyboard interaction for its
                    // mapped lifetime. A click outside its geometry must not
                    // raise, activate, resize, or start a grab on an ordinary
                    // window behind it (important for lock-screen surfaces).
                    if self.exclusive_layer().is_some() {
                        let button_event = ButtonEvent {
                            button,
                            state: button_state,
                            serial,
                            time: event.time(),
                        };
                        self.dispatch_ending_pointer_grab(&pointer, |state| {
                            pointer.button(state, &button_event);
                        });
                        pointer.frame(self);
                        return;
                    }

                    let under = self.window_under(pointer.current_location());

                    // Depth `wake = click`: the first press on a sleeping
                    // window wakes and focuses it and never reaches the app,
                    // the same consumed-press pattern as `pick-window`.
                    if let Some(surface) = under
                        .as_ref()
                        .and_then(|(window, _)| window.toplevel())
                        .map(|toplevel| toplevel.wl_surface().clone())
                    {
                        if self.depth_wake_on_click(&surface) {
                            self.input.suppressed_pointer_buttons.insert(button);
                            self.focus_window_from_pointer(Some(surface), serial);
                            self.refresh_pointer_focus();
                            return;
                        }
                    }

                    // Modifier-drag moves/resizes floaters and drag-swaps tiles.
                    // Use physically held modifiers rather than XKB effective
                    // state, which can include latched, locked, or stale host
                    // state. TileMoveGrab retains pointer motion internally and
                    // must not re-lock the pointer from its button callback.
                    let modifier_drag = self
                        .config
                        .pointer_modifier
                        .is_held_by(self.held_modifiers())
                        && (button == BTN_LEFT || button == BTN_RIGHT);
                    if modifier_drag {
                        if let Some((window, loc)) = under.clone() {
                            let wl_surface = window.toplevel().unwrap().wl_surface().clone();
                            if self.fullscreen.contains_key(&wl_surface)
                                || self.maximized.contains_key(&wl_surface)
                            {
                                // Fullscreen/maximized are output-owned placements;
                                // a compositor drag must not move/resize it
                                // behind the protocol state's back.
                            } else if self.spatial.engine.ownership()
                                == crate::config::SpatialOwnership::Ocean
                                && self.config.ocean.smart_tiling
                                && button == BTN_LEFT
                                && self.spatial.ocean.is_tiled(&wl_surface)
                            {
                                let Some(output) = self
                                    .output_for_point(pointer.current_location())
                                    .map(|output| output.name())
                                else {
                                    return;
                                };
                                let Some(initial_rect) = self.spatial.ocean.world_rect(
                                    &wl_surface,
                                    self.config.gaps,
                                    self.config.bsp_split_bias,
                                ) else {
                                    return;
                                };
                                let view_scale = self.spatial.ocean.camera(&output).zoom;
                                self.focus_window_from_pointer(Some(wl_surface.clone()), serial);
                                let start_data = PointerGrabStartData {
                                    focus: Some((wl_surface.clone(), loc.to_f64())),
                                    button,
                                    location: pointer.current_location(),
                                };
                                let grab = OceanTileMoveGrab::start(
                                    start_data,
                                    window,
                                    wl_surface,
                                    output,
                                    initial_rect.loc,
                                    view_scale,
                                );
                                pointer.set_grab(self, grab, serial, Focus::Clear);
                                return;
                            } else if self.spatial.engine.ownership()
                                == crate::config::SpatialOwnership::Ocean
                                && self.config.ocean.freeform_windows
                                && self.spatial.ocean.is_tiled(&wl_surface)
                            {
                                // In Ocean a reef is a useful local tiling
                                // tool, not a cage. Beginning either ordinary
                                // compositor drag detaches this tile at its
                                // exact world rectangle and continues as a
                                // zoom-aware free move/resize.
                                self.toggle_floating(&wl_surface);
                                let Some(model_rect) =
                                    self.spatial.ocean.floating_rect(&wl_surface)
                                else {
                                    return;
                                };
                                self.spatial.ocean.raise_floating(&wl_surface);
                                self.space.raise_element(&window, false);
                                self.focus_window_from_pointer(Some(wl_surface.clone()), serial);
                                let start_data = PointerGrabStartData {
                                    focus: Some((wl_surface.clone(), loc.to_f64())),
                                    button,
                                    location: pointer.current_location(),
                                };
                                let view_scale = self
                                    .output_for_point(pointer.current_location())
                                    .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                                    .unwrap_or(1.0);
                                let last_location = start_data.location;
                                if button == BTN_LEFT {
                                    pointer.set_grab(
                                        self,
                                        MoveSurfaceGrab {
                                            start_data,
                                            window,
                                            initial_window_location: model_rect.loc,
                                            view_scale,
                                            smart_attach_ocean: self.config.ocean.smart_tiling,
                                            last_location,
                                            completion: GrabCompletion::default(),
                                        },
                                        serial,
                                        Focus::Clear,
                                    );
                                } else {
                                    pointer.set_grab(
                                        self,
                                        ResizeSurfaceGrab::start(
                                            start_data,
                                            window,
                                            ResizeEdge::BOTTOM_RIGHT,
                                            model_rect,
                                            view_scale,
                                        ),
                                        serial,
                                        Focus::Clear,
                                    );
                                }
                                return;
                            } else if !self.spatial.workspaces.layout.contains(&wl_surface)
                                && !self.spatial.ocean.is_tiled(&wl_surface)
                            {
                                self.spatial.ocean.raise_floating(&wl_surface);
                                self.space.raise_element(&window, false);
                                self.focus_window_from_pointer(Some(wl_surface.clone()), serial);

                                let start_data = PointerGrabStartData {
                                    focus: Some((wl_surface.clone(), loc.to_f64())),
                                    button,
                                    location: pointer.current_location(),
                                };
                                let model_loc = self
                                    .spatial
                                    .ocean
                                    .floating_rect(&wl_surface)
                                    .map(|rect| rect.loc)
                                    .unwrap_or(loc);
                                let view_scale = self
                                    .output_for_point(pointer.current_location())
                                    .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                                    .unwrap_or(1.0);

                                if button == BTN_LEFT {
                                    let last_location = start_data.location;
                                    let grab = MoveSurfaceGrab {
                                        start_data,
                                        window,
                                        initial_window_location: model_loc,
                                        view_scale,
                                        smart_attach_ocean: self.spatial.engine.ownership()
                                            == crate::config::SpatialOwnership::Ocean
                                            && self.config.ocean.smart_tiling,
                                        last_location,
                                        completion: GrabCompletion::default(),
                                    };
                                    pointer.set_grab(self, grab, serial, Focus::Clear);
                                } else {
                                    let initial_rect =
                                        Rectangle::new(model_loc, window.geometry().size);
                                    let grab = ResizeSurfaceGrab::start(
                                        start_data,
                                        window,
                                        ResizeEdge::BOTTOM_RIGHT,
                                        initial_rect,
                                        view_scale,
                                    );
                                    pointer.set_grab(self, grab, serial, Focus::Clear);
                                }
                                return;
                            } else if button == BTN_LEFT {
                                let output = self
                                    .spatial
                                    .workspaces
                                    .layout
                                    .output_of(&wl_surface)
                                    .map(str::to_string);
                                let workspace =
                                    self.spatial.workspaces.layout.workspace_of(&wl_surface);
                                if let (Some(output), Some(workspace)) = (output, workspace) {
                                    self.focus_window_from_pointer(
                                        Some(wl_surface.clone()),
                                        serial,
                                    );

                                    let start_data = PointerGrabStartData {
                                        focus: Some((wl_surface.clone(), loc.to_f64())),
                                        button,
                                        location: pointer.current_location(),
                                    };
                                    let grab = TileMoveGrab::start(
                                        start_data, window, wl_surface, output, workspace, loc,
                                    );
                                    pointer.set_grab(self, grab, serial, Focus::Clear);
                                    return;
                                }
                            } else if button == BTN_RIGHT {
                                // Resize a tiled window by dragging its own
                                // body, matching Hyprland's own
                                // `bindm ... resizewindow` -- the tiled
                                // counterpart to the floating modifier+Right-drag
                                // resize above, and distinct from
                                // TileResizeGrab (no modifier, requires
                                // hitting the shared border pixel-exactly).
                                if let Some(start) = self.scroll_resize_start(&wl_surface) {
                                    self.focus_window_from_pointer(
                                        Some(wl_surface.clone()),
                                        serial,
                                    );
                                    let start_data = PointerGrabStartData {
                                        focus: Some((wl_surface.clone(), loc.to_f64())),
                                        button,
                                        location: pointer.current_location(),
                                    };
                                    let grab = crate::grabs::ScrollResizeGrab::start(
                                        start_data, wl_surface, start,
                                    );
                                    pointer.set_grab(self, grab, serial, Focus::Clear);
                                    return;
                                }
                                let output = self.output_for_window(&window);
                                let area = output.as_ref().and_then(|o| self.output_tiling_area(o));
                                if let (Some(output), Some(area)) = (output, area) {
                                    let workspace = self
                                        .spatial
                                        .workspaces
                                        .layout
                                        .active_workspace(&output.name());
                                    let handles: Vec<_> = self
                                        .spatial
                                        .workspaces
                                        .layout
                                        .resize_splits(&output.name(), workspace, area, &wl_surface)
                                        .into_iter()
                                        .flat_map(|hit| self.connected_resize_handles(&hit))
                                        .collect();
                                    if !handles.is_empty() {
                                        self.focus_window_from_pointer(
                                            Some(wl_surface.clone()),
                                            serial,
                                        );

                                        let start_data = PointerGrabStartData {
                                            focus: Some((wl_surface, loc.to_f64())),
                                            button,
                                            location: pointer.current_location(),
                                        };
                                        let grab = TileWindowResizeGrab::start(start_data, handles);
                                        pointer.set_grab(self, grab, serial, Focus::Clear);
                                        return;
                                    }

                                    // BSP found no adjacent split (not a
                                    // BSP-tiled window) -- try cascade's own
                                    // grid boundaries next.
                                    let cascade_hits =
                                        self.spatial.workspaces.layout.cascade_resize_splits(
                                            &output.name(),
                                            workspace,
                                            area,
                                            &wl_surface,
                                        );
                                    if !cascade_hits.is_empty() {
                                        self.focus_window_from_pointer(
                                            Some(wl_surface.clone()),
                                            serial,
                                        );

                                        let start_data = PointerGrabStartData {
                                            focus: Some((wl_surface, loc.to_f64())),
                                            button,
                                            location: pointer.current_location(),
                                        };
                                        let grab =
                                            CascadeResizeGrab::start(start_data, cascade_hits);
                                        pointer.set_grab(self, grab, serial, Focus::Clear);
                                        return;
                                    }
                                }
                            }
                        }
                    }

                    let canvas_pan = self.spatial.engine.ownership()
                        == crate::config::SpatialOwnership::Ocean
                        && under.is_none()
                        && self.config.ocean.canvas_pan_button.matches(button)
                        && (!self.config.ocean.canvas_pan_requires_modifier
                            || self
                                .config
                                .pointer_modifier
                                .is_held_by(self.held_modifiers()));
                    if canvas_pan {
                        if let Some(output) = self.output_for_point(pointer.current_location()) {
                            let start_data = PointerGrabStartData {
                                focus: None,
                                button,
                                location: pointer.current_location(),
                            };
                            pointer.set_grab(
                                self,
                                OceanPanGrab::start(start_data, output.name()),
                                serial,
                                Focus::Clear,
                            );
                            return;
                        }
                    }

                    // A plain (no-modifier) left click landing on a
                    // floating window's own edge resizes it directly, the
                    // same convention niri and Hyprland both use -- the
                    // floating counterpart to the tiled hit_test_split drag
                    // just below. Skipped entirely once `modifier_drag` above
                    // already claimed the click.
                    if !modifier_drag && button == BTN_LEFT {
                        if let Some((window, loc)) = under.clone() {
                            let wl_surface = window.toplevel().unwrap().wl_surface().clone();
                            if !self.spatial.workspaces.layout.contains(&wl_surface)
                                && !self.spatial.ocean.is_tiled(&wl_surface)
                                && !self.fullscreen.contains_key(&wl_surface)
                                && !self.maximized.contains_key(&wl_surface)
                            {
                                let view_scale = self
                                    .output_for_point(pointer.current_location())
                                    .map(|output| self.spatial.ocean.camera(&output.name()).zoom)
                                    .unwrap_or(1.0);
                                let rect = Rectangle::new(
                                    loc,
                                    Size::from((
                                        (window.geometry().size.w as f64 * view_scale)
                                            .round()
                                            .max(1.0)
                                            as i32,
                                        (window.geometry().size.h as f64 * view_scale)
                                            .round()
                                            .max(1.0)
                                            as i32,
                                    )),
                                );
                                let threshold = (self.config.gaps as f64).max(4.0);
                                if let Some(edge) = floating_resize_edge(
                                    rect,
                                    pointer.current_location(),
                                    threshold,
                                ) {
                                    self.spatial.ocean.raise_floating(&wl_surface);
                                    self.space.raise_element(&window, false);
                                    self.focus_window_from_pointer(
                                        Some(wl_surface.clone()),
                                        serial,
                                    );

                                    let start_data = PointerGrabStartData {
                                        focus: Some((wl_surface.clone(), loc.to_f64())),
                                        button,
                                        location: pointer.current_location(),
                                    };
                                    let model_rect = self
                                        .spatial
                                        .ocean
                                        .floating_rect(&wl_surface)
                                        .unwrap_or(rect);
                                    let grab = ResizeSurfaceGrab::start(
                                        start_data, window, edge, model_rect, view_scale,
                                    );
                                    pointer.set_grab(self, grab, serial, Focus::Clear);
                                    return;
                                }
                            }
                        }
                    }

                    // A plain click that hit nothing might still have
                    // landed in the gap between two tiled windows -- drag
                    // that to adjust the split ratio, the tiled equivalent
                    // of the Super+drag floating resize above. No modifier
                    // needed, matching how i3/sway let you drag borders
                    // directly; a click that's genuinely on empty desktop
                    // won't be within hit_test_split's threshold of any
                    // split boundary.
                    if under.is_none() && button == BTN_LEFT {
                        let output_area = self
                            .output_for_point(pointer.current_location())
                            .and_then(|output| {
                                let output_geo = self.space.output_geometry(&output)?;
                                let mut area = layer_map_for_output(&output).non_exclusive_zone();
                                area.loc += output_geo.loc;
                                Some((output, area))
                            });
                        if let Some((output, area)) = output_area {
                            let workspace = self
                                .spatial
                                .workspaces
                                .layout
                                .active_workspace(&output.name());
                            let gap = self.gaps_for(&output.name(), workspace);
                            let hit = self.spatial.workspaces.layout.hit_test_split(
                                &output.name(),
                                workspace,
                                area,
                                gap,
                                pointer.current_location(),
                            );
                            if let Some(hit) = hit {
                                let handles = self.connected_resize_handles(&hit);
                                if !handles.is_empty() {
                                    let start_data = PointerGrabStartData {
                                        focus: None,
                                        button,
                                        location: pointer.current_location(),
                                    };
                                    let grab = TileResizeGrab::start(start_data, handles);
                                    pointer.set_grab(self, grab, serial, Focus::Clear);
                                    return;
                                }
                            }

                            // BSP found no split boundary here -- try
                            // cascade's own grid boundaries next.
                            let cascade_hit = self.spatial.workspaces.layout.cascade_hit_test(
                                &output.name(),
                                workspace,
                                area,
                                gap,
                                pointer.current_location(),
                            );
                            if let Some(hit) = cascade_hit {
                                let start_data = PointerGrabStartData {
                                    focus: None,
                                    button,
                                    location: pointer.current_location(),
                                };
                                let grab = CascadeResizeGrab::start(start_data, vec![hit]);
                                pointer.set_grab(self, grab, serial, Focus::Clear);
                                return;
                            }
                        }
                    }

                    if let Some((window, _loc)) = under {
                        let wl_surface = window.toplevel().unwrap().wl_surface().clone();

                        if !self.spatial.workspaces.layout.contains(&wl_surface) {
                            self.spatial.ocean.raise_floating(&wl_surface);
                            self.space.raise_element(&window, false);
                        }
                        self.focus_window_from_pointer(Some(wl_surface), serial);
                    } else {
                        self.focus_window_from_pointer(None, serial);
                    }
                };

                let button_event = ButtonEvent {
                    button,
                    state: button_state,
                    serial,
                    time: event.time(),
                };
                self.dispatch_ending_pointer_grab(&pointer, |state| {
                    pointer.button(state, &button_event);
                });
                pointer.frame(self);
            }
            InputEvent::TouchDown { event, .. } => {
                #[cfg(feature = "screencast")]
                if self.screencast_picker.is_some() {
                    return;
                }
                if self.minimap_peek.is_some() {
                    return;
                }
                let Some(touch) = self.seat.get_touch() else {
                    return;
                };
                let Some(location) = self.touch_location(&event) else {
                    return;
                };
                let serial = SERIAL_COUNTER.next_serial();
                let under = self.surface_under(location);
                touch.down(
                    self,
                    under.clone(),
                    &TouchDownData {
                        slot: event.slot(),
                        location,
                        serial,
                        time: event.time(),
                    },
                );
                self.input.touch_slots.insert(event.slot(), location);

                // Touch is an activation gesture just like a primary-button
                // press. Keep the actual wl_touch target above unchanged,
                // but route WM focus through the same centralized window/
                // layer authority pointer clicks use. Locked sessions only
                // forward to the lock surface and never alter WM focus.
                if matches!(self.session_lock, SessionLock::Unlocked) {
                    if let Some(layer) = self.layer_under_pointer(location) {
                        if layer.cached_state().keyboard_interactivity
                            != KeyboardInteractivity::None
                        {
                            self.focus_layer(layer.wl_surface().clone(), serial);
                        }
                    } else if self.exclusive_layer().is_none() {
                        if let Some((window, _)) = self.window_under(location) {
                            let surface = window.toplevel().unwrap().wl_surface().clone();
                            if !self.spatial.workspaces.layout.contains(&surface) {
                                self.space.raise_element(&window, false);
                            }
                            self.focus_window_from_pointer(Some(surface), serial);
                        } else if under.is_none() {
                            self.focus_window_from_pointer(None, serial);
                        }
                    }
                }
            }
            InputEvent::TouchMotion { event, .. } => {
                #[cfg(feature = "screencast")]
                if self.screencast_picker.is_some() {
                    return;
                }
                if self.minimap_peek.is_some() {
                    return;
                }
                let Some(touch) = self.seat.get_touch() else {
                    return;
                };
                let Some(location) = self.touch_location(&event) else {
                    return;
                };
                let under = self.surface_under(location);
                if let Some(last) = self.input.touch_slots.get_mut(&event.slot()) {
                    *last = location;
                }
                touch.motion(
                    self,
                    under,
                    &TouchMotionData {
                        slot: event.slot(),
                        location,
                        time: event.time(),
                    },
                );
            }
            InputEvent::TouchUp { event, .. } => {
                // The slot ends here whether or not a modal swallows it.
                self.input.touch_slots.remove(&event.slot());
                #[cfg(feature = "screencast")]
                if self.screencast_picker.is_some() {
                    return;
                }
                if self.minimap_peek.is_some() {
                    return;
                }
                let Some(touch) = self.seat.get_touch() else {
                    return;
                };
                let serial = SERIAL_COUNTER.next_serial();
                touch.up(
                    self,
                    &TouchUpData {
                        slot: event.slot(),
                        serial,
                        time: event.time(),
                    },
                );
            }
            InputEvent::TouchFrame { .. } => {
                if let Some(touch) = self.seat.get_touch() {
                    touch.frame(self);
                }
            }
            InputEvent::TouchCancel { .. } => self.cancel_touch_sequences(),
            // A tablet tool drives the same on-screen pointer a mouse does
            // (one cursor, one `PointerHandle`), so motion/frame go through
            // `pointer.motion()` exactly like `PointerMotionAbsolute` --
            // `zwp_tablet_tool_v2`'s own axis/proximity/tip/button state is
            // layered on top for clients that understand the tablet
            // protocol specifically. No synthetic `pointer.button()` on
            // tip down/up: a client using the tablet protocol expects only
            // the tablet tip event for that physical contact, not a second
            // synthesized mouse click for the same action.
            InputEvent::TabletToolAxis { event, .. } => {
                self.note_pointer_motion();
                let tablet_seat = self.seat.tablet_seat();
                let Some(location) = self.touch_location(&event) else {
                    return;
                };
                let pointer = self.seat.get_pointer().unwrap();
                let under = self.surface_under(location);
                let tool = tablet_seat.get_tool(&event.tool());

                pointer.motion(
                    self,
                    under.clone(),
                    &MotionEvent {
                        location,
                        serial: SERIAL_COUNTER.next_serial(),
                        time: event.time(),
                    },
                );
                // Not recorded by `send_pointer_motion`; the next refresh
                // must not trust an older record.
                self.input.pointer_contents = None;

                if let Some(tool) = tool {
                    tool.axis(self, tablet_axis_frame(&event));
                    tool.motion(
                        self,
                        under,
                        &tablet::tool::MotionEvent {
                            location,
                            serial: SERIAL_COUNTER.next_serial(),
                            time: event.time(),
                        },
                    );
                    tool.frame(self, event.time());
                }
                pointer.frame(self);
                if self.udev_gpu.is_some() {
                    self.request_redraw();
                }
            }
            InputEvent::TabletToolProximity { event, .. } => {
                self.note_pointer_motion();
                let tablet_seat = self.seat.tablet_seat();
                let Some(location) = self.touch_location(&event) else {
                    return;
                };
                let tool_desc = event.tool();
                let dh = self.display_handle.clone();
                let tool = tablet_seat
                    .get_tool(&tool_desc)
                    .unwrap_or_else(|| tablet_seat.add_wp_tool(self, &dh, &tool_desc));

                let pointer = self.seat.get_pointer().unwrap();
                let under = self.surface_under(location);
                let tablet = tablet_seat.get_tablet(&TabletDescriptor::from(&event.device()));

                pointer.motion(
                    self,
                    under.clone(),
                    &MotionEvent {
                        location,
                        serial: SERIAL_COUNTER.next_serial(),
                        time: event.time(),
                    },
                );
                pointer.frame(self);
                self.input.pointer_contents = None;

                if let Some(tablet) = tablet {
                    match event.state() {
                        ProximityState::In => tool.proximity_in(
                            self,
                            under,
                            tablet,
                            &tablet::tool::ProximityInEvent {
                                location,
                                axis: Some(tablet_axis_frame(&event)),
                                serial: SERIAL_COUNTER.next_serial(),
                                time: event.time(),
                            },
                        ),
                        ProximityState::Out => tool.proximity_out(
                            self,
                            &tablet::tool::ProximityOutEvent {
                                serial: SERIAL_COUNTER.next_serial(),
                                time: event.time(),
                            },
                        ),
                    }
                    tool.frame(self, event.time());
                }
                if self.udev_gpu.is_some() {
                    self.request_redraw();
                }
            }
            InputEvent::TabletToolTip { event, .. } => {
                // A modal swallows new contacts but never a lift: Smithay
                // sends it only to a surface that saw the matching tip down.
                let lift = matches!(event.tip_state(), TabletToolTipState::Up);
                #[cfg(feature = "screencast")]
                if self.screencast_picker.is_some() && !lift {
                    return;
                }
                if self.minimap_peek.is_some() && !lift {
                    return;
                }
                let tool = self.seat.tablet_seat().get_tool(&event.tool());
                let Some(tool) = tool else { return };
                let serial = SERIAL_COUNTER.next_serial();
                match event.tip_state() {
                    TabletToolTipState::Down => {
                        tool.down(
                            self,
                            &tablet::tool::DownEvent {
                                serial,
                                time: event.time(),
                            },
                        );

                        // Tip contact is a real activation gesture, same
                        // treatment TouchDown gives WM focus above: route
                        // through the centralized window/layer focus
                        // authority, leaving the tablet protocol's own tip
                        // event as the only thing the client sees for the
                        // contact itself.
                        if matches!(self.session_lock, SessionLock::Unlocked) {
                            let location = self.seat.get_pointer().unwrap().current_location();
                            if let Some(layer) = self.layer_under_pointer(location) {
                                if layer.cached_state().keyboard_interactivity
                                    != KeyboardInteractivity::None
                                {
                                    self.focus_layer(layer.wl_surface().clone(), serial);
                                }
                            } else if self.exclusive_layer().is_none() {
                                if let Some((window, _)) = self.window_under(location) {
                                    let surface = window.toplevel().unwrap().wl_surface().clone();
                                    if !self.spatial.workspaces.layout.contains(&surface) {
                                        self.space.raise_element(&window, false);
                                    }
                                    self.focus_window_from_pointer(Some(surface), serial);
                                }
                            }
                        }
                    }
                    TabletToolTipState::Up => {
                        tool.up(
                            self,
                            &tablet::tool::UpEvent {
                                serial,
                                time: event.time(),
                            },
                        );
                    }
                }
                tool.frame(self, event.time());
            }
            InputEvent::TabletToolButton { event, .. } => {
                let tool = self.seat.tablet_seat().get_tool(&event.tool());
                if let Some(tool) = tool {
                    tool.button(
                        self,
                        &tablet::tool::ButtonEvent {
                            serial: SERIAL_COUNTER.next_serial(),
                            button: event.button(),
                            state: event.button_state(),
                            time: event.time(),
                        },
                    );
                    tool.frame(self, event.time());
                }
            }
            InputEvent::DeviceAdded { device } => {
                if device.has_capability(DeviceCapability::TabletTool) {
                    let dh = self.display_handle.clone();
                    self.seat
                        .tablet_seat()
                        .add_wp_tablet(&dh, &TabletDescriptor::from(&device));
                }
            }
            InputEvent::DeviceRemoved { device } => {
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
            InputEvent::PointerAxis { event, .. } => {
                // Navigation can move a new client under a stationary mouse.
                // Resolve it before applying its rules or delivering the wheel.
                self.refresh_scroll_pointer_focus();
                let source = event.source();

                let horizontal_amount = event.amount(Axis::Horizontal).unwrap_or_else(|| {
                    event.amount_v120(Axis::Horizontal).unwrap_or(0.0) * 15.0 / 120.
                });
                let vertical_amount = event.amount(Axis::Vertical).unwrap_or_else(|| {
                    event.amount_v120(Axis::Vertical).unwrap_or(0.0) * 15.0 / 120.
                });
                let horizontal_amount_discrete = event.amount_v120(Axis::Horizontal);
                let vertical_amount_discrete = event.amount_v120(Axis::Vertical);

                if matches!(self.session_lock, SessionLock::Unlocked)
                    && self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
                    && self.config.ocean.zoom_enabled
                    && self.config.ocean.modifier_zoom
                    && vertical_amount != 0.0
                    && self
                        .config
                        .pointer_modifier
                        .is_held_by(self.held_modifiers())
                {
                    let pointer = self.seat.get_pointer().unwrap();
                    let location = pointer.current_location();
                    if let Some(output) = self.output_for_point(location) {
                        if let Some(output_geo) = self.space.output_geometry(&output) {
                            let steps = vertical_amount_discrete
                                .map(|value| value / 120.0)
                                .unwrap_or(vertical_amount / 15.0);
                            let current = self.spatial.ocean.camera(&output.name()).zoom;
                            let target = (current / self.config.ocean.zoom_step.powf(steps))
                                .clamp(self.config.ocean.min_zoom, self.config.ocean.max_zoom);
                            self.spatial.ocean.zoom_at(
                                &output.name(),
                                location - output_geo.loc.to_f64(),
                                target,
                                Duration::from_millis(
                                    self.config.ocean.camera_animation_ms.min(120),
                                ),
                            );
                            self.refresh_pointer_focus();
                            self.request_redraw();
                            return;
                        }
                    }
                }

                // Scroll's optional stack camera: Mod+wheel up/down pans the
                // focused column vertically. Horizontal Mod+wheel is left to
                // the client for now; without Mod the event passes through.
                if matches!(self.session_lock, SessionLock::Unlocked)
                    && self.spatial.engine.projection()
                        == Some(crate::config::WorkspaceProjection::Scroll)
                    && self.config.scroll.stack != crate::scroll::StackMode::Fit
                    && self
                        .config
                        .pointer_modifier
                        .is_held_by(self.held_modifiers())
                    && (vertical_amount != 0.0
                        || vertical_amount_discrete.is_some_and(|v120| v120 != 0.0))
                {
                    let surface = self
                        .seat
                        .get_pointer()
                        .and_then(|pointer| pointer.current_focus())
                        .or_else(|| self.focused_window_surface());
                    if let Some(surface) = surface {
                        let surface = self.surface_root(&surface).unwrap_or(surface);
                        if self.spatial.workspaces.layout.contains(&surface) {
                            let owner = self
                                .spatial
                                .workspaces
                                .layout
                                .output_of(&surface)
                                .map(str::to_owned);
                            if let Some(owner) = owner {
                                if let Some(output) = self.output_by_name(&owner) {
                                    if let Some(area) = self.output_tiling_area(&output) {
                                        let gap = self.gaps_for(
                                            &owner,
                                            self.spatial.workspaces.layout.active_workspace(&owner),
                                        );
                                        let viewport = f64::from(area.size.h - 2 * gap).max(1.0);
                                        let delta = stack_wheel_delta(
                                            vertical_amount,
                                            vertical_amount_discrete,
                                            viewport,
                                        );
                                        self.scroll_stack_wheel(&surface, delta);
                                    }
                                }
                            }
                            // Mod+wheel belongs to the compositor even when
                            // the column fits; never leak it to the client.
                            return;
                        }
                    }
                }

                // niri's `scroll-factor`: multiplies the continuous scroll
                // delta for whatever window currently has pointer focus.
                // Discrete wheel-click (v120) counts are left alone --
                // scaling a fixed-size click count doesn't have the same
                // obviously-correct meaning a continuous delta does.
                let scroll_factor = self
                    .seat
                    .get_pointer()
                    .and_then(|pointer| pointer.current_focus())
                    .map(|surface| {
                        self.resolve_window_rules_for(&surface)
                            .scroll_factor
                            .unwrap_or(1.0)
                    })
                    .unwrap_or(1.0);
                let horizontal_amount = horizontal_amount * scroll_factor;
                let vertical_amount = vertical_amount * scroll_factor;

                let mut frame = AxisFrame::new(event.time()).source(source);
                if horizontal_amount != 0.0 {
                    frame = frame.value(Axis::Horizontal, horizontal_amount);
                    if let Some(discrete) = horizontal_amount_discrete {
                        frame = frame.v120(Axis::Horizontal, discrete as i32);
                    }
                }
                if vertical_amount != 0.0 {
                    frame = frame.value(Axis::Vertical, vertical_amount);
                    if let Some(discrete) = vertical_amount_discrete {
                        frame = frame.v120(Axis::Vertical, discrete as i32);
                    }
                }

                if source == AxisSource::Finger {
                    if event.amount(Axis::Horizontal) == Some(0.0) {
                        frame = frame.stop(Axis::Horizontal);
                    }
                    if event.amount(Axis::Vertical) == Some(0.0) {
                        frame = frame.stop(Axis::Vertical);
                    }
                }

                let pointer = self.seat.get_pointer().unwrap();
                let focus_surface = pointer.current_focus();
                let previous = focus_surface
                    .as_ref()
                    .and_then(|surface| self.apply_pointer_client_scale(surface));
                pointer.axis(self, frame);
                if let (Some(surface), Some(previous)) = (focus_surface.as_ref(), previous) {
                    self.restore_pointer_client_scale(surface, previous);
                }
                pointer.frame(self);
            }
            InputEvent::SwitchToggle { event, .. } => {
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
                            tracing::trace!(
                                closed,
                                "Lid switch event with no state change, ignoring"
                            );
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
            // wp-pointer-gestures: real libinput touchpads (udev backend
            // only -- winit never emits these, same as relative motion)
            // report swipe/pinch/hold as their own event stream, not as
            // pointer motion. Forward to the pointer handle unchanged:
            // Smithay routes through any active grab first (the grabs all
            // pass these through to the default grab), and the default
            // grab delivers to whichever client created gesture objects
            // for the focused surface. No client bound the protocol, the
            // events simply go nowhere.
            InputEvent::GestureSwipeBegin { event, .. } => {
                let fingers = GestureBeginEvent::fingers(&event);
                let touchpad = &self.config.input.touchpad;
                let has_action = touchpad.swipe_left.is_some()
                    || touchpad.swipe_right.is_some()
                    || touchpad.swipe_up.is_some()
                    || touchpad.swipe_down.is_some();
                let action_match = has_action
                    && touchpad
                        .gesture_swipe_fingers
                        .is_some_and(|configured| configured == fingers);
                let workspace_fallback = touchpad
                    .workspace_swipe_fingers
                    .is_some_and(|configured| configured == fingers);
                let compositor_swipe = (action_match || workspace_fallback)
                    && matches!(self.session_lock, SessionLock::Unlocked)
                    && self.exclusive_layer().is_none();
                if compositor_swipe
                    && workspace_fallback
                    && !action_match
                    && self.spatial.engine.projection()
                        == Some(crate::config::WorkspaceProjection::Scroll)
                {
                    if let Some(output) = self.primary_output() {
                        let workspace = self
                            .spatial
                            .workspaces
                            .layout
                            .active_workspace(&output.name());
                        let initial_offset = self.spatial.workspaces.layout.scroll.offset(
                            &output.name(),
                            self.spatial.workspaces.layout.scroll_key(workspace),
                        );
                        self.input.compositor_gesture = Some(CompositorGesture::Scroll {
                            output: output.name(),
                            workspace,
                            initial_offset,
                        });
                        return;
                    }
                }
                if compositor_swipe {
                    // Decided once, at Begin: a config change mid-drag must
                    // not switch which model an already-running gesture
                    // follows out from under it. `!action_match` mirrors
                    // End's own bound-action-wins-over-workspace-fallback
                    // precedence -- direction isn't known yet at Begin, so
                    // this can't do better than gating on finger count, but
                    // it means swim never silently swallows a configured
                    // swipe_up/down/left/right bound at the same finger
                    // count `workspace_swipe_fingers` uses.
                    let swim = workspace_fallback && !action_match && self.swim_enabled();
                    self.input.compositor_gesture = Some(CompositorGesture::Swipe {
                        workspace_fallback,
                        swim,
                        delta_x: 0.0,
                        delta_y: 0.0,
                    });
                    return;
                }
                // `pointer_modifier` + a configured finger count: the
                // touchpad counterpart of `pointer_modifier`+left-drag,
                // with the two-finger touch itself standing in for the
                // button press. Checked after the plain-swipe path above so
                // an overlapping finger-count config still favors bound
                // swipe actions/workspace navigation, matching how those
                // already take priority over everything below them.
                // `!is_grabbed()` mirrors the same guard every mouse-driven
                // `set_grab` call in the button handler above uses: it keeps
                // distinct interactions from cancelling one another. The
                // grabs also carry an explicit completion token, so any
                // forced teardown remains cleanup-only.
                let modifier_pan = matches!(self.session_lock, SessionLock::Unlocked)
                    && self.exclusive_layer().is_none()
                    && !self.seat.get_pointer().unwrap().is_grabbed()
                    && self
                        .config
                        .input
                        .touchpad
                        .modifier_pan_fingers
                        .is_some_and(|configured| configured == fingers)
                    && self
                        .config
                        .pointer_modifier
                        .is_held_by(self.held_modifiers());
                if let Some(completion) = modifier_pan
                    .then(|| self.start_gesture_modifier_move())
                    .flatten()
                {
                    self.input.compositor_gesture = Some(CompositorGesture::ModifierMove {
                        last_location: self.seat.get_pointer().unwrap().current_location(),
                        completion,
                    });
                    return;
                }
                let pointer = self.seat.get_pointer().unwrap();
                pointer.gesture_swipe_begin(
                    self,
                    &GestureSwipeBeginEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        time: Event::time(&event),
                        fingers,
                    },
                );
            }
            InputEvent::GestureSwipeUpdate { event, .. } => {
                let delta = BackendGestureSwipeUpdateEvent::delta(&event);
                let modifier_move_from = match &self.input.compositor_gesture {
                    Some(CompositorGesture::ModifierMove { last_location, .. }) => {
                        Some(*last_location)
                    }
                    _ => None,
                };
                if let Some(last_location) = modifier_move_from {
                    let new_location = self.clamp_to_outputs(last_location + delta);
                    if let Some(CompositorGesture::ModifierMove { last_location, .. }) =
                        &mut self.input.compositor_gesture
                    {
                        *last_location = new_location;
                    }
                    let pointer = self.seat.get_pointer().unwrap();
                    pointer.motion(
                        self,
                        None,
                        &MotionEvent {
                            location: new_location,
                            serial: SERIAL_COUNTER.next_serial(),
                            time: Event::time(&event),
                        },
                    );
                    pointer.frame(self);
                    return;
                }
                if let Some(CompositorGesture::Scroll {
                    output, workspace, ..
                }) = &self.input.compositor_gesture
                {
                    let output = output.clone();
                    let workspace = *workspace;
                    self.update_scroll_gesture(&output, workspace, delta.x, delta.y);
                    return;
                }
                let swim = if let Some(CompositorGesture::Swipe {
                    swim,
                    delta_x,
                    delta_y,
                    ..
                }) = &mut self.input.compositor_gesture
                {
                    *delta_x += delta.x;
                    *delta_y += delta.y;
                    Some(*swim)
                } else {
                    None
                };
                match swim {
                    Some(true) => {
                        self.run_swim_update(delta.x);
                        return;
                    }
                    Some(false) => return,
                    None => {}
                }
                let pointer = self.seat.get_pointer().unwrap();
                pointer.gesture_swipe_update(
                    self,
                    &GestureSwipeUpdateEvent {
                        time: Event::time(&event),
                        delta: BackendGestureSwipeUpdateEvent::delta(&event),
                    },
                );
            }
            InputEvent::GestureSwipeEnd { event, .. } => {
                // Checked (and cleared) before the `.take()` below: that
                // call unconditionally clears `compositor_gesture` as a
                // side effect of evaluating its scrutinee, so a `ModifierMove`
                // left unhandled here would still get silently cleared,
                // leaking the grab it started forever (nothing else would
                // ever call `unset_grab` on it).
                if matches!(
                    &self.input.compositor_gesture,
                    Some(CompositorGesture::ModifierMove { .. })
                ) {
                    let Some(CompositorGesture::ModifierMove { completion, .. }) =
                        self.input.compositor_gesture.take()
                    else {
                        unreachable!();
                    };
                    if modifier_move_completed(
                        GestureEndEvent::cancelled(&event),
                        matches!(self.session_lock, SessionLock::Unlocked),
                    ) {
                        completion.mark_complete();
                    }
                    let pointer = self.seat.get_pointer().unwrap();
                    let time = Event::time(&event);
                    self.dispatch_ending_pointer_grab(&pointer, |state| {
                        pointer.unset_grab(state, SERIAL_COUNTER.next_serial(), time);
                    });
                    return;
                }
                if matches!(
                    self.input.compositor_gesture,
                    Some(CompositorGesture::Scroll { .. })
                ) {
                    if let Some(CompositorGesture::Scroll {
                        output,
                        workspace,
                        initial_offset,
                    }) = self.input.compositor_gesture.take()
                    {
                        self.finish_scroll_gesture(
                            &output,
                            workspace,
                            initial_offset,
                            GestureEndEvent::cancelled(&event),
                        );
                    }
                    return;
                }
                if let Some(CompositorGesture::Swipe {
                    workspace_fallback,
                    swim,
                    delta_x,
                    delta_y,
                }) = self.input.compositor_gesture.take()
                {
                    if swim {
                        let locked = !matches!(self.session_lock, SessionLock::Unlocked);
                        let cancelled = GestureEndEvent::cancelled(&event) || locked;
                        self.run_swim_release(cancelled);
                        return;
                    }
                    if !GestureEndEvent::cancelled(&event)
                        && matches!(self.session_lock, SessionLock::Unlocked)
                    {
                        let threshold = self
                            .config
                            .input
                            .touchpad
                            .workspace_swipe_distance
                            .unwrap_or(200.0)
                            .max(1.0);
                        let direction = completed_swipe_direction(delta_x, delta_y, threshold);
                        let action = direction.and_then(|direction| {
                            let touchpad = &self.config.input.touchpad;
                            match direction {
                                Direction::Left => touchpad.swipe_left.clone(),
                                Direction::Right => touchpad.swipe_right.clone(),
                                Direction::Up => touchpad.swipe_up.clone(),
                                Direction::Down => touchpad.swipe_down.clone(),
                            }
                        });
                        if let Some(action) = action {
                            self.run_action(action);
                        } else if workspace_fallback {
                            self.run_workspace_swipe(delta_x, delta_y, threshold);
                        }
                    }
                    return;
                }
                let pointer = self.seat.get_pointer().unwrap();
                pointer.gesture_swipe_end(
                    self,
                    &GestureSwipeEndEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        time: Event::time(&event),
                        cancelled: GestureEndEvent::cancelled(&event),
                    },
                );
            }
            InputEvent::GesturePinchBegin { event, .. } => {
                let fingers = GestureBeginEvent::fingers(&event);
                let touchpad = &self.config.input.touchpad;
                let compositor_pinch = (touchpad.pinch_in.is_some()
                    || touchpad.pinch_out.is_some())
                    && touchpad
                        .gesture_pinch_fingers
                        .is_some_and(|configured| configured == fingers)
                    && matches!(self.session_lock, SessionLock::Unlocked)
                    && self.exclusive_layer().is_none();
                if compositor_pinch {
                    self.input.compositor_gesture = Some(CompositorGesture::Pinch { scale: 1.0 });
                    return;
                }
                let pointer = self.seat.get_pointer().unwrap();
                pointer.gesture_pinch_begin(
                    self,
                    &GesturePinchBeginEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        time: Event::time(&event),
                        fingers: GestureBeginEvent::fingers(&event),
                    },
                );
            }
            InputEvent::GesturePinchUpdate { event, .. } => {
                if let Some(CompositorGesture::Pinch { scale }) = &mut self.input.compositor_gesture
                {
                    *scale = BackendGesturePinchUpdateEvent::scale(&event);
                    return;
                }
                let pointer = self.seat.get_pointer().unwrap();
                pointer.gesture_pinch_update(
                    self,
                    &GesturePinchUpdateEvent {
                        time: Event::time(&event),
                        delta: BackendGesturePinchUpdateEvent::delta(&event),
                        scale: BackendGesturePinchUpdateEvent::scale(&event),
                        rotation: BackendGesturePinchUpdateEvent::rotation(&event),
                    },
                );
            }
            InputEvent::GesturePinchEnd { event, .. } => {
                if let Some(CompositorGesture::Pinch { scale }) =
                    self.input.compositor_gesture.take()
                {
                    if !GestureEndEvent::cancelled(&event)
                        && matches!(self.session_lock, SessionLock::Unlocked)
                    {
                        let action = if scale <= 0.8 {
                            self.config.input.touchpad.pinch_in.clone()
                        } else if scale >= 1.2 {
                            self.config.input.touchpad.pinch_out.clone()
                        } else {
                            None
                        };
                        if let Some(action) = action {
                            self.run_action(action);
                        }
                    }
                    return;
                }
                let pointer = self.seat.get_pointer().unwrap();
                pointer.gesture_pinch_end(
                    self,
                    &GesturePinchEndEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        time: Event::time(&event),
                        cancelled: GestureEndEvent::cancelled(&event),
                    },
                );
            }
            InputEvent::GestureHoldBegin { event, .. } => {
                let pointer = self.seat.get_pointer().unwrap();
                pointer.gesture_hold_begin(
                    self,
                    &GestureHoldBeginEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        time: Event::time(&event),
                        fingers: GestureBeginEvent::fingers(&event),
                    },
                );
            }
            InputEvent::GestureHoldEnd { event, .. } => {
                let pointer = self.seat.get_pointer().unwrap();
                pointer.gesture_hold_end(
                    self,
                    &GestureHoldEndEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        time: Event::time(&event),
                        cancelled: GestureEndEvent::cancelled(&event),
                    },
                );
            }
            _ => {}
        }
    }

    pub(crate) fn run_action(&mut self, action: Action) {
        match action {
            Action::SpawnTerminal => {
                let terminal = self.config.terminal.clone();
                self.run_action(Action::Spawn(terminal));
            }
            Action::Spawn(cmd) => {
                if let Err(err) = crate::spawn(&cmd) {
                    // A shipped bind whose whole tool list is missing (no
                    // launcher, no brightnessctl on a desktop) does nothing.
                    if err.kind() == std::io::ErrorKind::NotFound
                        && crate::tools::quiet_missing(&cmd)
                    {
                        return;
                    }
                    tracing::warn!(%err, cmd, "Failed to spawn command");
                    let message = crate::text::bounded_prefixed(
                        "Failed to spawn: ",
                        &cmd,
                        crate::ipc::MAX_REQUEST_BYTES,
                    );
                    self.toast = Toast::new(
                        &message,
                        ToastKind::Error,
                        crate::ui_theme::UiTheme::from_config(&self.config),
                        self.toast_output_width(),
                    );
                    self.request_redraw();
                }
            }
            Action::CloseWindow => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    let window = self
                        .space
                        .elements()
                        .find(|w| {
                            w.toplevel()
                                .map(|t| t.wl_surface() == &surface)
                                .unwrap_or(false)
                        })
                        .cloned();
                    if let Some(window) = window {
                        window.toplevel().unwrap().send_close();
                    }
                }
            }
            Action::FocusApp(app_id) => {
                if let Some(surface) = self.app_activation_target(&app_id) {
                    self.activate_toplevel(&surface);
                }
            }
            Action::SetEngine(engine) => {
                if !self.activation_blocked() {
                    self.migrate_spatial_engine(engine);
                }
            }
            Action::ScrollView(direction) => self.scroll_view(direction),
            Action::Column(action) => self.column_action(action),
            Action::FocusWindow(id) => {
                if let Some(surface) = self.window_surface_by_id(id) {
                    self.activate_toplevel(&surface);
                }
            }
            Action::ScreencastStop(id) => {
                if let Err(err) = self.stop_screencast(id) {
                    tracing::warn!(id, %err, "Failed to stop screencast");
                }
            }
            Action::CloseApp(app_id) => {
                if app_id.is_empty() {
                    return;
                }
                let windows: Vec<smithay::desktop::Window> = self
                    .space
                    .elements()
                    .filter(|window| {
                        window.toplevel().is_some_and(|toplevel| {
                            let (id, _) = self.toplevel_identity(toplevel.wl_surface());
                            id.as_deref() == Some(app_id.as_str())
                        })
                    })
                    .cloned()
                    .collect();
                for window in windows {
                    if let Some(toplevel) = window.toplevel() {
                        toplevel.send_close();
                    }
                }
            }
            Action::ToggleFloating => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_floating(&surface);
                }
            }
            Action::ToggleFullscreen => {
                self.toggle_fullscreen();
            }
            Action::ToggleWindowedFullscreen => {
                self.toggle_windowed_fullscreen();
            }
            Action::ToggleBorderFullscreen => {
                self.toggle_maximize();
            }
            Action::ResizeToMonitor => {
                self.resize_to_monitor();
            }
            Action::TogglePin => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_pin(&surface);
                }
            }
            Action::ToggleOutputPin => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_output_pin(&surface);
                }
            }
            Action::TogglePseudoTile => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_pseudo_tile(&surface);
                }
            }
            Action::ToggleFloatAmbient => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.toggle_float_ambient(&surface);
                }
            }
            Action::ToggleFloatAnchor => self.toggle_float_anchor(),
            Action::RaiseWindow => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.raise_window(&surface);
                }
            }
            Action::LowerWindow => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.lower_window(&surface);
                }
            }
            Action::FocusUrgent => {
                self.focus_urgent();
            }
            Action::ReloadConfig => self.reload_config(),
            Action::LoadConfigFile(path) => self.load_config_file(&path),
            Action::ToggleKeyboardShortcutsInhibit => self.toggle_keyboard_shortcuts_inhibit(),
            Action::ToggleTouchpad => self.toggle_touchpad(),
            Action::FocusFloating => self.focus_window_kind(true),
            Action::FocusTiling => self.focus_window_kind(false),
            Action::SwitchFocusFloatingTiling => self.switch_focus_floating_tiling(),
            Action::TagWindow(tag) => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.tag_window(&surface, &tag);
                }
            }
            Action::UntagWindow(tag) => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.untag_window(&surface, &tag);
                }
            }
            Action::ToggleTag(tag) => {
                self.toggle_tag(&tag);
            }
            Action::ToggleDpms => {
                self.toggle_dpms();
            }
            Action::PowerOffMonitors => self.set_all_outputs_power(false),
            Action::PowerOnMonitors => self.set_all_outputs_power(true),
            Action::SwitchLayout(target) => {
                let Some(keyboard) = self.seat.get_keyboard() else {
                    return;
                };
                let codes = self.keyboard_layout_codes();
                keyboard.with_xkb_state(self, |mut context| match &target {
                    LayoutSwitch::Next => context.cycle_next_layout(),
                    LayoutSwitch::Previous => context.cycle_prev_layout(),
                    LayoutSwitch::Index(index) => {
                        let count = context.xkb().lock().unwrap().layouts().count();
                        if (*index as usize) < count {
                            context.set_layout(Layout(*index));
                        } else {
                            tracing::warn!(
                                index,
                                count,
                                "switch-layout: index is out of range, ignoring"
                            );
                        }
                    }
                    LayoutSwitch::Name(name) => {
                        let needle = name.to_ascii_lowercase();
                        let found = {
                            let xkb = context.xkb().lock().unwrap();
                            xkb.layouts()
                                .find(|layout| {
                                    xkb.layout_name(*layout).to_ascii_lowercase() == needle
                                })
                                .map(|layout| layout.0)
                        }
                        .or_else(|| {
                            codes
                                .iter()
                                .position(|code| *code == *name || *code == needle)
                                .map(|index| index as u32)
                        });
                        match found {
                            Some(index) => context.set_layout(Layout(index)),
                            None => tracing::warn!(
                                %name,
                                "switch-layout: no layout with that code or name, ignoring"
                            ),
                        }
                    }
                });
                self.notify_keyboard_layout_changed();
            }
            Action::ToggleScratchpad(name) => {
                if let Some(output) = self.primary_output() {
                    self.toggle_scratchpad(&output, name.as_deref());
                }
            }
            Action::MoveToScratchpad(name) => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.move_to_scratchpad(&surface, name.as_deref());
                }
            }
            Action::CycleFocus => {
                self.cycle_focus();
            }
            Action::FocusWindowPrevious => self.focus_previous_window(),
            Action::FocusDirection(direction) => {
                self.focus_direction(direction);
            }
            Action::FocusMonitor(direction) => {
                if let Some(output) = self.monitor_in_direction(direction) {
                    self.focus_monitor(&output);
                }
            }
            Action::FocusMonitorNamed(name) => {
                if let Some(output) = self.output_by_name(&name) {
                    self.focus_monitor(&output);
                }
            }
            Action::CreateVirtualOutput {
                name,
                width,
                height,
                refresh_mhz,
            } => {
                if let Err(error) = self.create_virtual_output(
                    name,
                    (width, height),
                    refresh_mhz,
                    crate::state::VirtualOutputOrigin::Runtime,
                ) {
                    tracing::warn!(%error, "Could not create virtual output");
                }
            }
            Action::RemoveVirtualOutput(name) => {
                if let Err(error) = self.remove_virtual_output(&name) {
                    tracing::warn!(%error, "Could not remove virtual output");
                }
            }
            Action::FocusDirectionOrMonitor(direction) => {
                self.focus_direction_or_monitor(direction);
            }
            Action::MoveWindowToMonitor(direction) => {
                self.move_focused_window_to_monitor_direction(direction);
            }
            Action::MoveWindowToMonitorNamed(name) => {
                if let Some(output) = self.output_by_name(&name) {
                    self.move_focused_window_to_monitor(&output);
                }
            }
            Action::MoveColumnToMonitor(direction) => {
                self.move_column_to_monitor_direction(direction);
            }
            Action::MoveColumnToMonitorNamed(name) => {
                if let Some(output) = self.output_by_name(&name) {
                    self.move_column_to_monitor(&output);
                }
            }
            Action::MoveWorkspaceToMonitor(direction) => {
                if let Some(output) = self.monitor_in_direction(direction) {
                    self.move_workspace_to_monitor(&output);
                }
            }
            Action::MoveWorkspaceToMonitorNamed(name) => {
                if let Some(output) = self.output_by_name(&name) {
                    self.move_workspace_to_monitor(&output);
                }
            }
            Action::SwapDirection(direction) => {
                self.swap_direction(direction);
            }
            Action::Resize(direction) => {
                self.keyboard_resize(direction);
            }
            Action::MoveFloating(direction) => {
                self.keyboard_move_floating(direction);
            }
            Action::Snap(zone) => {
                self.keyboard_snap(zone);
            }
            Action::CenterWindow => self.center_floating_window(),
            Action::GroupDirection(direction) => {
                self.group_direction(direction);
            }
            Action::Ungroup => {
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.ungroup(&surface);
                }
            }
            Action::CycleTabForward => {
                self.cycle_tab(true);
            }
            Action::CycleTabBackward => {
                self.cycle_tab(false);
            }
            Action::SwitchWorkspace(workspace) => {
                if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                    let Some(output) = self.primary_output() else {
                        return;
                    };
                    match workspace {
                        // Numbered keys are app-slots ("like focus but
                        // faster"), not bookmark jumps -- see
                        // `jump_to_app_slot`. A named ref (nothing binds
                        // one by default, but nothing stops a custom
                        // config from doing so) keeps the old bookmark
                        // behavior, since app-slots are inherently numbered.
                        crate::config::WorkspaceRef::Number(number) => {
                            self.jump_to_app_slot(&output, number as usize);
                        }
                        crate::config::WorkspaceRef::Name(name) => {
                            if self.spatial.ocean.animate_to_bookmark(
                                &output.name(),
                                &name,
                                Duration::from_millis(self.config.ocean.camera_animation_ms),
                                self.config.ocean.camera_sway,
                            ) {
                                self.request_redraw();
                            } else {
                                tracing::warn!(bookmark = %name, "Ocean bookmark not found");
                            }
                        }
                    }
                    return;
                }
                let Some(workspace) = self.resolve_workspace_ref(&workspace) else {
                    return;
                };
                // Always the currently-focused/pointer output -- same
                // resolution order `primary_output` uses everywhere else --
                // so the keybind acts on whichever monitor you're actually
                // looking at, not some fixed one.
                if let Some(output) = self.primary_output() {
                    self.switch_workspace(&output, workspace);
                }
            }
            Action::WorkspaceStep(step) => self.workspace_step(step),
            Action::FocusWorkspacePrevious => self.focus_previous_workspace(),
            Action::MoveToWorkspace(workspace) => {
                if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                    tracing::warn!(
                        ?workspace,
                        "move-to-workspace has no Ocean meaning; window dredge belongs to S4"
                    );
                    return;
                }
                let Some(workspace) = self.resolve_workspace_ref(&workspace) else {
                    return;
                };
                let focused = self.focused_window_surface();
                if let Some(surface) = focused {
                    self.move_to_workspace(&surface, workspace);
                }
            }
            Action::MoveColumnToWorkspace(workspace) => {
                let Some(workspace) = self.resolve_workspace_ref(&workspace) else {
                    return;
                };
                self.move_column_to_workspace(workspace);
            }
            Action::SwitchWorkspaceOn(name, workspace) => {
                let Some(output) = self.output_by_name(&name) else {
                    tracing::warn!(output = %name, "workspace-on: no such output");
                    return;
                };
                if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                    // Same app-slot meaning `workspace:N` has under Ocean.
                    if let crate::config::WorkspaceRef::Number(number) = workspace {
                        self.jump_to_app_slot(&output, number as usize);
                    }
                    return;
                }
                let Some(workspace) = self.resolve_workspace_ref(&workspace) else {
                    return;
                };
                self.switch_workspace(&output, workspace);
            }
            Action::SwapWorkspacesWithOutput(name) => {
                let Some(this_output) = self.primary_output() else {
                    return;
                };
                let Some(other_output) = self.output_by_name(&name) else {
                    tracing::warn!(output = %name, "swap-workspaces: no such output");
                    return;
                };
                self.swap_workspaces(&this_output, &other_output);
            }
            Action::EnterMode(name) => {
                if self.config.modes.contains_key(&name) {
                    self.input.active_mode = Some(name);
                } else {
                    tracing::warn!(name, "mode not found in config, ignoring");
                }
            }
            Action::ExitMode => {
                self.input.active_mode = None;
            }
            Action::SetLayout(algorithm) => {
                self.set_layout_algorithm(algorithm);
            }
            Action::GrowMaster => {
                self.adjust_master_ratio(0.05);
            }
            Action::ShrinkMaster => {
                self.adjust_master_ratio(-0.05);
            }
            Action::ToggleOverview => {
                self.toggle_overview();
            }
            Action::SinkWindow => {
                if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                    if !self.config.ocean.depth_enabled {
                        return;
                    }
                    let Some(surface) = self.focused_window_surface() else {
                        return;
                    };
                    let Some(output) = self.primary_output() else {
                        return;
                    };
                    let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size)
                    else {
                        return;
                    };
                    if self.spatial.ocean.sink_window(
                        &surface,
                        &output.name(),
                        viewport,
                        self.config.gaps,
                        self.config.bsp_split_bias,
                    ) {
                        self.retile();
                        self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
                    }
                } else {
                    self.sink_window();
                }
            }
            Action::Dive => {
                self.dive();
            }
            Action::DepthNext => {
                self.cycle_depth_deck(1);
            }
            Action::DepthPrevious => {
                self.cycle_depth_deck(-1);
            }
            Action::DepthSelect => {
                self.select_depth_deck();
            }
            Action::DepthCancel => {
                self.close_depth_deck();
            }
            Action::DepthDown => {
                if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                    if !self.config.ocean.depth_enabled {
                        return;
                    }
                    let Some(output) = self.primary_output() else {
                        return;
                    };
                    let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size)
                    else {
                        return;
                    };
                    if self.spatial.ocean.navigate_depth(
                        &output.name(),
                        viewport,
                        true,
                        (
                            Duration::from_millis(self.config.ocean.camera_animation_ms),
                            self.config.ocean.camera_sway,
                        ),
                    ) {
                        self.request_redraw();
                    }
                } else {
                    self.switch_depth(true);
                }
            }
            Action::DepthUp => {
                if self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean {
                    if !self.config.ocean.depth_enabled {
                        return;
                    }
                    let Some(output) = self.primary_output() else {
                        return;
                    };
                    let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size)
                    else {
                        return;
                    };
                    if self.spatial.ocean.navigate_depth(
                        &output.name(),
                        viewport,
                        false,
                        (
                            Duration::from_millis(self.config.ocean.camera_animation_ms),
                            -self.config.ocean.camera_sway,
                        ),
                    ) {
                        self.request_redraw();
                    }
                } else {
                    self.switch_depth(false);
                }
            }
            Action::OceanPan(direction) => {
                if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
                    return;
                }
                let Some(output) = self.primary_output() else {
                    return;
                };
                let Some(output_geo) = self.space.output_geometry(&output) else {
                    return;
                };
                let reef_resized = self
                    .spatial
                    .ocean
                    .ensure_default_reef(&output.name(), output_geo.size);
                let camera = self.spatial.ocean.camera(&output.name());
                let step = self.config.ocean.camera_step as f64 / camera.zoom.max(0.05);
                let (dx, dy) = match direction {
                    Direction::Left => (-step, 0.0),
                    Direction::Right => (step, 0.0),
                    Direction::Up => (0.0, -step),
                    Direction::Down => (0.0, step),
                };
                self.spatial.ocean.animate_pan(
                    &output.name(),
                    dx,
                    dy,
                    Duration::from_millis(self.config.ocean.camera_animation_ms),
                    self.config.ocean.camera_sway,
                );
                if reef_resized {
                    self.retile();
                } else {
                    self.request_redraw();
                }
            }
            Action::OceanZoomIn | Action::OceanZoomOut | Action::OceanZoomReset => {
                if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean
                    || !self.config.ocean.zoom_enabled
                {
                    return;
                }
                let Some(output) = self.primary_output() else {
                    return;
                };
                let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
                    return;
                };
                let current = self.spatial.ocean.camera(&output.name()).zoom;
                let target = match action {
                    Action::OceanZoomIn => current * self.config.ocean.zoom_step,
                    Action::OceanZoomOut => current / self.config.ocean.zoom_step,
                    Action::OceanZoomReset => 1.0,
                    _ => unreachable!(),
                }
                .clamp(self.config.ocean.min_zoom, self.config.ocean.max_zoom);
                self.spatial.ocean.zoom_at(
                    &output.name(),
                    Point::from((viewport.w as f64 / 2.0, viewport.h as f64 / 2.0)),
                    target,
                    Duration::from_millis(self.config.ocean.camera_animation_ms),
                );
                self.queue_pointer_focus_refresh();
                self.request_redraw();
            }
            Action::OceanCenterFocused => {
                if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
                    return;
                }
                let Some(surface) = self.focused_window_surface() else {
                    return;
                };
                let Some(output) = self.primary_output() else {
                    return;
                };
                let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
                    return;
                };
                let Some(rect) = self.spatial.ocean.world_rect(
                    &surface,
                    self.config.gaps,
                    self.config.bsp_split_bias,
                ) else {
                    return;
                };
                self.spatial.ocean.center_on_rect(
                    &output.name(),
                    viewport,
                    rect,
                    Duration::from_millis(self.config.ocean.camera_animation_ms),
                    self.config.ocean.camera_sway,
                );
                self.request_redraw();
            }
            Action::OceanDredgeWindow => {
                if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean
                    || !self.config.ocean.depth_enabled
                {
                    return;
                }
                let Some(output) = self.primary_output() else {
                    return;
                };
                let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
                    return;
                };
                if let Some(surface) = self.spatial.ocean.dredge_nearest(
                    &output.name(),
                    viewport,
                    self.config.gaps,
                    self.config.bsp_split_bias,
                ) {
                    self.retile();
                    self.focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
                    self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
                }
            }
            Action::OceanSurfaceWindow => {
                if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean
                    || !self.config.ocean.depth_enabled
                {
                    return;
                }
                let Some(surface) = self.focused_window_surface() else {
                    return;
                };
                let Some(output) = self.primary_output() else {
                    return;
                };
                let Some(viewport) = self.space.output_geometry(&output).map(|geo| geo.size) else {
                    return;
                };
                if let Some(rect) = self.spatial.ocean.surface_window(
                    &surface,
                    self.config.gaps,
                    self.config.bsp_split_bias,
                ) {
                    self.retile();
                    self.spatial.ocean.center_on_rect(
                        &output.name(),
                        viewport,
                        rect,
                        Duration::from_millis(self.config.ocean.camera_animation_ms),
                        -self.config.ocean.camera_sway,
                    );
                    self.emit_ipc_event(crate::ipc::IpcEvent::WindowChanged { surface });
                    self.request_redraw();
                }
            }
            Action::OceanBookmark(name) => {
                if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
                    return;
                }
                let Some(output) = self.primary_output() else {
                    return;
                };
                if self.spatial.ocean.animate_to_bookmark(
                    &output.name(),
                    &name,
                    Duration::from_millis(self.config.ocean.camera_animation_ms),
                    self.config.ocean.camera_sway,
                ) {
                    self.request_redraw();
                } else {
                    tracing::warn!(bookmark = %name, "Ocean bookmark not found");
                }
            }
            Action::OceanSaveBookmark(name) => {
                if self.spatial.engine.ownership() != crate::config::SpatialOwnership::Ocean {
                    return;
                }
                let Some(output) = self.primary_output() else {
                    return;
                };
                if !self
                    .spatial
                    .ocean
                    .save_bookmark(&output.name(), name.clone())
                {
                    tracing::warn!(bookmark = %name, "Ocean runtime bookmark cap reached");
                }
            }
            Action::Quit => {
                self.loop_signal.stop();
            }
        }
    }
}

/// The axis values a tablet tool event changed, in Smithay's frame shape.
fn tablet_axis_frame<E: TabletToolEvent<B>, B: InputBackend>(event: &E) -> tablet::tool::AxisFrame {
    tablet::tool::AxisFrame {
        pressure: event.pressure_has_changed().then(|| event.pressure()),
        distance: event.distance_has_changed().then(|| event.distance()),
        tilt: event.tilt_has_changed().then(|| event.tilt()),
        rotation: event.rotation_has_changed().then(|| event.rotation()),
        slider: event.slider_has_changed().then(|| event.slider_position()),
        wheel: event
            .wheel_has_changed()
            .then(|| (event.wheel_delta(), event.wheel_delta_discrete())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::input::keyboard::xkb;
    use smithay::utils::{Point, Size};

    fn rect() -> Rectangle<i32, Logical> {
        Rectangle::new(Point::from((100, 100)), Size::from((200, 200)))
    }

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
    fn mouse_scroll_method_only_accepts_methods_a_mouse_has() {
        assert_eq!(mouse_scroll_method("none"), Some(ScrollMethod::NoScroll));
        assert_eq!(
            mouse_scroll_method("on-button-down"),
            Some(ScrollMethod::OnButtonDown)
        );
        assert_eq!(mouse_scroll_method("two-finger"), None);
        assert_eq!(mouse_scroll_method("edge"), None);
    }

    #[test]
    fn absolute_device_position_uses_target_output_size_and_offset() {
        let output = Rectangle::new((-1920, 240).into(), (1920, 1080).into());
        let local = Point::from((960.0, 540.0));
        assert_eq!(
            absolute_position_on_output(local, output),
            Point::from((-960.0, 780.0))
        );
    }

    #[test]
    fn mapped_relative_position_clamps_to_only_the_target_output() {
        let output = Rectangle::new((2560, -100).into(), (1280, 720).into());
        assert_eq!(
            crate::state::nearest_point_in_output_rects(Point::from((100.0, 900.0)), [output],),
            Some(Point::from((2560.0, 620.0_f64.next_down())))
        );
    }

    #[test]
    fn held_helpers_choose_the_most_specific_matching_chord() {
        let h = xkb::keysym_from_name("h", xkb::KEYSYM_CASE_INSENSITIVE);
        let p = xkb::keysym_from_name("p", xkb::KEYSYM_CASE_INSENSITIVE);
        let r = xkb::keysym_from_name("r", xkb::KEYSYM_CASE_INSENSITIVE);
        let table = [
            Keybind {
                mods: Default::default(),
                held_keysyms: Vec::new(),
                keysym: h,
                action: Action::ToggleFullscreen,
                combo: String::new(),
                action_text: String::new(),
            },
            Keybind {
                mods: Default::default(),
                held_keysyms: vec![p],
                keysym: h,
                action: Action::CloseWindow,
                combo: String::new(),
                action_text: String::new(),
            },
            Keybind {
                mods: Default::default(),
                held_keysyms: vec![p, r],
                keysym: h,
                action: Action::ToggleFloating,
                combo: String::new(),
                action_text: String::new(),
            },
        ];

        let none = HashSet::new();
        assert!(matches!(
            matching_keybind(&table, h, None, &ModifiersState::default(), &none, true,)
                .map(|bind| &bind.action),
            Some(Action::ToggleFullscreen)
        ));

        let one = HashSet::from([p]);
        assert!(matches!(
            matching_keybind(&table, h, None, &ModifiersState::default(), &one, true)
                .map(|bind| &bind.action),
            Some(Action::CloseWindow)
        ));

        let two = HashSet::from([p, r]);
        assert!(matches!(
            matching_keybind(&table, h, None, &ModifiersState::default(), &two, true)
                .map(|bind| &bind.action),
            Some(Action::ToggleFloating)
        ));
    }

    #[test]
    fn latin_bind_matches_cyrillic_layout_alias() {
        let v = xkb::keysym_from_name("v", xkb::KEYSYM_CASE_INSENSITIVE);
        let cyrillic_em = xkb::keysym_from_name("Cyrillic_em", xkb::KEYSYM_CASE_INSENSITIVE);
        let table = [Keybind {
            mods: Default::default(),
            held_keysyms: Vec::new(),
            keysym: v,
            action: Action::CloseWindow,
            combo: String::new(),
            action_text: String::new(),
        }];
        let none = HashSet::new();

        assert!(matching_keybind(
            &table,
            cyrillic_em,
            Some(v),
            &ModifiersState::default(),
            &none,
            true,
        )
        .is_some());
        assert!(matching_keybind(
            &table,
            cyrillic_em,
            None,
            &ModifiersState::default(),
            &none,
            true,
        )
        .is_none());
    }

    #[test]
    fn active_layout_bind_wins_over_latin_alias() {
        let v = xkb::keysym_from_name("v", xkb::KEYSYM_CASE_INSENSITIVE);
        let cyrillic_em = xkb::keysym_from_name("Cyrillic_em", xkb::KEYSYM_CASE_INSENSITIVE);
        let table = [
            Keybind {
                mods: Default::default(),
                held_keysyms: Vec::new(),
                keysym: cyrillic_em,
                action: Action::ToggleFullscreen,
                combo: String::new(),
                action_text: String::new(),
            },
            Keybind {
                mods: Default::default(),
                held_keysyms: Vec::new(),
                keysym: v,
                action: Action::CloseWindow,
                combo: String::new(),
                action_text: String::new(),
            },
        ];
        let none = HashSet::new();

        assert!(matches!(
            matching_keybind(
                &table,
                cyrillic_em,
                Some(v),
                &ModifiersState::default(),
                &none,
                true,
            )
            .map(|bind| &bind.action),
            Some(Action::ToggleFullscreen)
        ));
    }

    #[test]
    fn interior_click_is_not_a_resize() {
        assert_eq!(
            floating_resize_edge(rect(), Point::from((200.0, 200.0)), 4.0),
            None
        );
    }

    #[test]
    fn near_each_single_edge_hits_only_that_edge() {
        let r = rect();
        assert_eq!(
            floating_resize_edge(r, Point::from((101.0, 200.0)), 4.0),
            Some(ResizeEdge::LEFT)
        );
        assert_eq!(
            floating_resize_edge(r, Point::from((299.0, 200.0)), 4.0),
            Some(ResizeEdge::RIGHT)
        );
        assert_eq!(
            floating_resize_edge(r, Point::from((200.0, 101.0)), 4.0),
            Some(ResizeEdge::TOP)
        );
        assert_eq!(
            floating_resize_edge(r, Point::from((200.0, 299.0)), 4.0),
            Some(ResizeEdge::BOTTOM)
        );
    }

    #[test]
    fn corner_hits_both_adjacent_edges() {
        assert_eq!(
            floating_resize_edge(rect(), Point::from((101.0, 101.0)), 4.0),
            Some(ResizeEdge::TOP_LEFT)
        );
        assert_eq!(
            floating_resize_edge(rect(), Point::from((299.0, 299.0)), 4.0),
            Some(ResizeEdge::BOTTOM_RIGHT)
        );
    }

    #[test]
    fn stack_wheel_maps_mouse_notches_and_touchpad_pixels() {
        assert!((stack_wheel_delta(0.0, Some(120.0), 800.0) - 200.0).abs() < 1e-6);
        assert!((stack_wheel_delta(0.0, Some(-120.0), 800.0) + 200.0).abs() < 1e-6);
        assert!((stack_wheel_delta(10.0, None, 800.0) - 30.0).abs() < 1e-6);
    }

    #[test]
    fn horizontal_workspace_swipe_moves_one_workspace_without_wrapping_zero() {
        assert_eq!(workspace_swipe_target(3, -220.0, 12.0, 200.0), Some(4));
        assert_eq!(workspace_swipe_target(3, 220.0, 12.0, 200.0), Some(2));
        assert_eq!(workspace_swipe_target(1, 220.0, 12.0, 200.0), None);
    }

    #[test]
    fn short_or_vertical_workspace_swipe_is_ignored() {
        assert_eq!(workspace_swipe_target(3, 199.0, 0.0, 200.0), None);
        assert_eq!(workspace_swipe_target(3, 220.0, 300.0, 200.0), None);
    }

    #[test]
    fn swim_advance_target_steps_by_one_each_direction() {
        assert_eq!(swim_advance_target(3, 1), (4, 1));
        assert_eq!(swim_advance_target(3, -1), (2, -1));
        assert_eq!(swim_advance_target(3, 0), (3, 0));
    }

    #[test]
    fn swim_advance_target_refuses_to_step_down_into_the_scratchpad() {
        assert_eq!(swim_advance_target(1, -1), (1, 0));
        // A multi-step fling against the boundary lands exactly on the
        // edge, applying only the steps that fit.
        assert_eq!(swim_advance_target(2, -5), (1, -1));
    }

    #[test]
    fn swim_advance_target_refuses_to_overflow_stepping_up() {
        assert_eq!(swim_advance_target(u32::MAX, 1), (u32::MAX, 0));
        assert_eq!(swim_advance_target(u32::MAX - 1, 3), (u32::MAX, 1));
    }

    #[test]
    fn swim_advance_target_applies_multiple_steps_within_bounds() {
        assert_eq!(swim_advance_target(3, 3), (6, 3));
        assert_eq!(swim_advance_target(6, -3), (3, -3));
    }

    #[test]
    fn swim_advance_target_extreme_advances_stop_at_the_boundary() {
        // M-46: a saturated gesture delta can produce an i32 extreme. The
        // old implementation looped `advances.unsigned_abs()` times, which
        // for these inputs would have taken far too long to run as a test
        // (or frozen the real event loop) instead of returning immediately.
        assert_eq!(swim_advance_target(u32::MAX - 2, i32::MAX), (u32::MAX, 2));
        assert_eq!(swim_advance_target(3, i32::MIN), (1, -2));
        // `current` implausibly close to `u32::MAX` with `advances ==
        // i32::MIN`: the defensive `i32::MAX` cap on `room` stops one step
        // short of the scratchpad boundary rather than risk overflowing
        // the `-(steps as i32)` cast: 4294967295 - i32::MAX == i32::MAX + 1.
        assert_eq!(
            swim_advance_target(u32::MAX, i32::MIN),
            (i32::MAX as u32 + 1, -(i32::MAX))
        );
    }

    #[test]
    fn compositor_swipe_uses_the_dominant_axis() {
        assert_eq!(
            completed_swipe_direction(-240.0, 20.0, 200.0),
            Some(Direction::Left)
        );
        assert_eq!(
            completed_swipe_direction(20.0, 240.0, 200.0),
            Some(Direction::Down)
        );
        assert_eq!(completed_swipe_direction(199.0, 0.0, 200.0), None);
    }

    #[test]
    fn consumed_pointer_press_suppresses_only_its_paired_release() {
        let mut suppressed = HashSet::new();
        let consumed = 0x110;
        let other = 0x111;

        suppressed.insert(consumed);
        assert!(!suppress_consumed_pointer_release(
            &mut suppressed,
            other,
            ButtonState::Released,
        ));
        assert!(suppress_consumed_pointer_release(
            &mut suppressed,
            consumed,
            ButtonState::Released,
        ));
        assert!(!suppress_consumed_pointer_release(
            &mut suppressed,
            consumed,
            ButtonState::Released,
        ));
    }

    #[test]
    fn fresh_pointer_press_clears_stale_release_suppression() {
        let mut suppressed = HashSet::from([0x110]);
        assert!(!suppress_consumed_pointer_release(
            &mut suppressed,
            0x110,
            ButtonState::Pressed,
        ));
        assert!(!suppress_consumed_pointer_release(
            &mut suppressed,
            0x110,
            ButtonState::Released,
        ));
    }

    #[test]
    fn modifier_move_commits_only_on_an_unlocked_successful_end() {
        assert!(modifier_move_completed(false, true));
        assert!(!modifier_move_completed(true, true));
        assert!(!modifier_move_completed(false, false));
        assert!(!modifier_move_completed(true, false));
    }
}
