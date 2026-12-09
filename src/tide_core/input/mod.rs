//! Input dispatch and compositor action handling.

mod axis;
mod button;
mod device_config;
mod devices;
mod gestures;
mod grab_start;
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
        input::{Device as SmithayInputDevice, InputBackend, InputEvent, InputTime},
        winit::WinitVirtualDevice,
    },
    input::keyboard::Layout,
    input::tablet::TabletSeatTrait,
    output::Output,
    reexports::input::Device as InputDevice,
    utils::SERIAL_COUNTER,
    wayland::{virtual_keyboard::VirtualKeyboardDevice, virtual_pointer::VirtualPointerDevice},
};

use std::{collections::HashMap, time::Duration};

use super::actions::OceanZoomStep;
use crate::{
    config::{Action, LayoutSwitch},
    state::Tide,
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
            InputEvent::PointerButton { event, .. } => self.handle_pointer_button::<I>(event),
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
mod tests;
