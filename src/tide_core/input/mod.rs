//! Input dispatch and compositor action handling.

mod axis;
mod device_config;
mod devices;
mod gestures;
mod keybind_match;
mod keyboard;
mod pinch_hold;
mod pointer;
mod pointer_class;
mod swipe_nav;
mod tablet;
mod touch;

use smithay::{
    backend::{
        input::{
            ButtonState, Device as SmithayInputDevice, Event, InputBackend, InputEvent, InputTime,
            PointerButtonEvent,
        },
        winit::WinitVirtualDevice,
    },
    desktop::layer_map_for_output,
    input::tablet::TabletSeatTrait,
    input::{
        keyboard::Layout,
        pointer::{ButtonEvent, Focus, GrabStartData as PointerGrabStartData},
    },
    output::Output,
    reexports::input::Device as InputDevice,
    utils::{Logical, Point, Rectangle, Size, SERIAL_COUNTER},
    wayland::{
        shell::wlr_layer::KeyboardInteractivity, virtual_keyboard::VirtualKeyboardDevice,
        virtual_pointer::VirtualPointerDevice,
    },
};

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use super::actions::OceanZoomStep;
use crate::{
    config::{Action, LayoutSwitch},
    grabs::{
        resize_grab::ResizeEdge, CascadeResizeGrab, GrabCompletion, MoveSurfaceGrab, OceanPanGrab,
        OceanTileMoveGrab, ResizeSurfaceGrab, TileMoveGrab, TileResizeGrab, TileWindowResizeGrab,
    },
    state::{SessionLock, Tide},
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

impl Tide {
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
                &smithay::input::tablet::tool::MotionEvent {
                    location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
            tool.frame(self, time);
        }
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
            InputEvent::Keyboard { event, .. } => self.handle_keyboard::<I>(event),
            InputEvent::PointerMotion { event, .. } => self.handle_pointer_motion::<I>(event),
            InputEvent::PointerMotionAbsolute { event, .. } => {
                self.handle_pointer_motion_absolute::<I>(event)
            }
            InputEvent::PointerButton { event, .. } => {
                self.refresh_scroll_pointer_focus_unless_modal();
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

                // The screencast source picker is modal: a press selects a
                // source, its buttons act on release, a press outside the
                // panel cancels, and nothing reaches a client while it is open.
                #[cfg(feature = "screencast")]
                if self.screencast_picker.is_some() {
                    let loc = self.seat.get_pointer().unwrap().current_location();
                    let pressed = button_state == ButtonState::Pressed;
                    self.handle_screencast_picker_button((loc.x, loc.y), pressed);
                    return;
                }

                // The live overview takes the press: a card picks its
                // window, an empty row its workspace, outside the rows
                // closes. The release is swallowed with it.
                if self.live_overview.is_some() {
                    if button_state == ButtonState::Pressed {
                        self.input.suppressed_pointer_buttons.insert(button);
                        let location = self.seat.get_pointer().unwrap().current_location();
                        self.overview_button(button, location);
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
            InputEvent::TouchDown { event, .. } => self.handle_touch_down::<I>(event),
            InputEvent::TouchMotion { event, .. } => self.handle_touch_motion::<I>(event),
            InputEvent::TouchUp { event, .. } => self.handle_touch_up::<I>(event),
            InputEvent::TouchFrame { .. } => {
                if let Some(touch) = self.seat.get_touch() {
                    touch.frame(self);
                }
            }
            InputEvent::TouchCancel { .. } => self.cancel_touch_sequences(),
            InputEvent::TabletToolAxis { event, .. } => self.handle_tablet_tool_axis::<I>(event),
            InputEvent::TabletToolProximity { event, .. } => {
                self.handle_tablet_tool_proximity::<I>(event)
            }
            InputEvent::TabletToolTip { event, .. } => self.handle_tablet_tool_tip::<I>(event),
            InputEvent::TabletToolButton { event, .. } => {
                self.handle_tablet_tool_button::<I>(event)
            }
            InputEvent::DeviceAdded { device } => self.handle_device_added::<I>(device),
            InputEvent::DeviceRemoved { device } => self.handle_device_removed::<I>(device),
            InputEvent::PointerAxis { event, .. } => self.handle_pointer_axis::<I>(event),
            InputEvent::SwitchToggle { event, .. } => self.handle_switch_toggle::<I>(event),
            InputEvent::GestureSwipeBegin { event, .. } => {
                self.handle_gesture_swipe_begin::<I>(event)
            }
            InputEvent::GestureSwipeUpdate { event, .. } => {
                self.handle_gesture_swipe_update::<I>(event)
            }
            InputEvent::GestureSwipeEnd { event, .. } => self.handle_gesture_swipe_end::<I>(event),
            InputEvent::GesturePinchBegin { event, .. } => {
                self.handle_gesture_pinch_begin::<I>(event)
            }
            InputEvent::GesturePinchUpdate { event, .. } => {
                self.handle_gesture_pinch_update::<I>(event)
            }
            InputEvent::GesturePinchEnd { event, .. } => self.handle_gesture_pinch_end::<I>(event),
            InputEvent::GestureHoldBegin { event, .. } => {
                self.handle_gesture_hold_begin::<I>(event)
            }
            InputEvent::GestureHoldEnd { event, .. } => self.handle_gesture_hold_end::<I>(event),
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
                if let Some(surface) = self.focused_window_surface() {
                    self.close_window_surface(&surface);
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
            Action::GlobalShortcut(target) => self.activate_global_shortcut(&target),
            Action::ScreencastStop(id) => {
                if let Err(err) = self.stop_screencast(id) {
                    tracing::warn!(id, %err, "Failed to stop screencast");
                }
            }
            Action::ScreencastAnswer(answer) => {
                if let Err(err) = self.answer_screencast_chooser(answer.id, &answer.response) {
                    tracing::warn!(id = answer.id, %err, "Screencast chooser answer rejected");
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
                self.switch_workspace_action(workspace);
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
                self.move_to_workspace_action(workspace);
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
                let Some(workspace) = self.resolve_workspace_ref_on(Some(&name), &workspace) else {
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
            Action::SetWorkspaceName { workspace, name } => {
                if let Err(err) = self.set_workspace_name(workspace.as_ref(), name) {
                    tracing::warn!(%err, "set-workspace-name failed");
                }
            }
            Action::UnsetWorkspaceName { workspace } => {
                if let Err(err) = self.unset_workspace_name(workspace.as_ref()) {
                    tracing::warn!(%err, "unset-workspace-name failed");
                }
            }
            Action::MoveWorkspaceUp => self.move_workspace_step(-1),
            Action::MoveWorkspaceDown => self.move_workspace_step(1),
            Action::MoveWorkspaceToIndex(target) => self.move_workspace_to_index(target),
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
            Action::OverviewOpen => {
                if let Err(reason) = self.open_overview() {
                    tracing::debug!(reason, "overview-open refused");
                }
            }
            Action::OverviewAs(request) => {
                if let Err(reason) = self.overview_request(request) {
                    tracing::debug!(reason, "overview action refused");
                }
            }
            Action::LayerVisibility(request) => {
                if let Err(reason) = self.layer_visibility_request(&request) {
                    tracing::warn!(reason, "layer visibility action refused");
                }
            }
            Action::OverviewClose => self.close_overview(),
            Action::SinkWindow => self.run_sink_window(),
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
            Action::DepthDown => self.run_depth_step(true),
            Action::DepthUp => self.run_depth_step(false),
            Action::OceanPan(direction) => self.run_ocean_pan(direction),
            Action::OceanZoomIn => self.run_ocean_zoom(OceanZoomStep::In),
            Action::OceanZoomOut => self.run_ocean_zoom(OceanZoomStep::Out),
            Action::OceanZoomReset => self.run_ocean_zoom(OceanZoomStep::Reset),
            Action::OceanCenterFocused => self.run_ocean_center_focused(),
            Action::OceanDredgeWindow => self.run_ocean_dredge_window(),
            Action::OceanSurfaceWindow => self.run_ocean_surface_window(),
            Action::OceanBookmark(name) => self.run_ocean_bookmark(&name),
            Action::OceanSaveBookmark(name) => self.run_ocean_save_bookmark(name),
            Action::Quit => {
                self.loop_signal.stop();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::axis::stack_wheel_delta;
    use super::keybind_match::matching_keybind;
    use super::pointer::absolute_position_on_output;
    use super::swipe_nav::{
        completed_swipe_direction, modifier_move_completed, swim_advance_target,
        workspace_swipe_target,
    };
    use super::*;
    use crate::config::{Direction, Keybind};
    use smithay::input::keyboard::{xkb, ModifiersState};
    use smithay::utils::{Point, Size};

    fn rect() -> Rectangle<i32, Logical> {
        Rectangle::new(Point::from((100, 100)), Size::from((200, 200)))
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
