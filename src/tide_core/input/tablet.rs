//! Drawing tablet tool events.

use smithay::{
    backend::input::{
        Event, InputBackend, ProximityState, TabletToolButtonEvent, TabletToolEvent,
        TabletToolProximityEvent, TabletToolTipEvent, TabletToolTipState,
    },
    input::{
        pointer::MotionEvent,
        tablet::{self, TabletDescriptor, TabletSeatTrait},
    },
    utils::SERIAL_COUNTER,
    wayland::shell::wlr_layer::KeyboardInteractivity,
};

use super::MappedInputDevice;
use crate::state::{SessionLock, Tide};

/// The axis values a tablet tool event changed, in Smithay's frame shape.
pub(super) fn tablet_axis_frame<E: TabletToolEvent<B>, B: InputBackend>(
    event: &E,
) -> tablet::tool::AxisFrame {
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

impl Tide {
    /// A tablet tool drives the same on-screen pointer a mouse does
    /// (one cursor, one `PointerHandle`), so motion/frame go through
    /// `pointer.motion()` exactly like `PointerMotionAbsolute` --
    /// `zwp_tablet_tool_v2`'s own axis/proximity/tip/button state is
    /// layered on top for clients that understand the tablet
    /// protocol specifically. No synthetic `pointer.button()` on
    /// tip down/up: a client using the tablet protocol expects only
    /// the tablet tip event for that physical contact, not a second
    /// synthesized mouse click for the same action.
    pub(super) fn handle_tablet_tool_axis<I: InputBackend>(&mut self, event: I::TabletToolAxisEvent)
    where
        I::Device: MappedInputDevice,
    {
        self.note_pointer_motion();
        let tablet_seat = self.seat.tablet_seat();
        let Some(location) = self.touch_location(&event) else {
            return;
        };
        // A region drag is the pen's only audience: the cursor and the
        // drag follow it, no client sees it.
        if self.region_pick.is_some() {
            self.region_pick_pointer_to(location, event.time());
            return;
        }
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

    pub(super) fn handle_tablet_tool_proximity<I: InputBackend>(
        &mut self,
        event: I::TabletToolProximityEvent,
    ) where
        I::Device: MappedInputDevice,
    {
        self.note_pointer_motion();
        let tablet_seat = self.seat.tablet_seat();
        let Some(location) = self.touch_location(&event) else {
            return;
        };
        let tool_desc = event.tool();
        if self.region_pick.is_some() {
            self.region_pick_pointer_to(location, event.time());
            // A pen that leaves range lets go of the drag, as lifting the
            // tip does, so the drag never waits for a tip-up that will not
            // come. A client that had the pen in range still hears it leave.
            if event.state() == ProximityState::Out {
                self.region_pick_pen_tip(false);
            }
            if let (ProximityState::Out, Some(tool)) =
                (event.state(), tablet_seat.get_tool(&tool_desc))
            {
                tool.proximity_out(
                    self,
                    &tablet::tool::ProximityOutEvent {
                        serial: SERIAL_COUNTER.next_serial(),
                        time: event.time(),
                    },
                );
                tool.frame(self, event.time());
            }
            return;
        }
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

    pub(super) fn handle_tablet_tool_tip<I: InputBackend>(&mut self, event: I::TabletToolTipEvent)
    where
        I::Device: MappedInputDevice,
    {
        // A modal swallows new contacts but never a lift: Smithay
        // sends it only to a surface that saw the matching tip down.
        let lift = matches!(event.tip_state(), TabletToolTipState::Up);
        // A region drag starts and ends on the tip.
        if self.region_pick.is_some() {
            self.region_pick_pen_tip(!lift);
        }
        if self.modal_swallows_contact() && !lift {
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

    pub(super) fn handle_tablet_tool_button<I: InputBackend>(
        &mut self,
        event: I::TabletToolButtonEvent,
    ) where
        I::Device: MappedInputDevice,
    {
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
}
