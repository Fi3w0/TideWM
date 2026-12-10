//! The Ocean canvas pan grab: pressing the pan button on empty canvas.

use smithay::{
    desktop::Window,
    input::pointer::{Focus, GrabStartData as PointerGrabStartData, PointerHandle},
    utils::{Logical, Point, Serial},
};

use crate::{grabs::OceanPanGrab, state::Tide};

impl Tide {
    /// Starts an Ocean canvas pan grab when pressing on empty space with the pan button.
    pub(super) fn try_canvas_pan_grab(
        &mut self,
        pointer: &PointerHandle<Tide>,
        button: u32,
        serial: Serial,
        under: &Option<(Window, Point<i32, Logical>)>,
    ) -> bool {
        let canvas_pan = self.spatial.engine.ownership() == crate::config::SpatialOwnership::Ocean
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
                return true;
            }
        }
        false
    }
}

impl Tide {
    /// The pointer modifier and a left press pan the canvas wherever the
    /// pointer is, windows included (`ocean { modifier_drag_pans }`). With
    /// Shift also held the press is left to the window move instead.
    pub(super) fn try_modifier_canvas_pan(
        &mut self,
        pointer: &PointerHandle<Tide>,
        button: u32,
        serial: Serial,
    ) -> bool {
        let modifier = self.config.pointer_modifier;
        let held = self.held_modifiers();
        if !self.ocean_navigation_enabled()
            || !self.config.ocean.nav.modifier_drag_pans
            || button != super::BTN_LEFT
            || !modifier.is_held_by(held)
            || (held.shift && !modifier.shift)
        {
            return false;
        }
        let Some(output) = self.output_for_point(pointer.current_location()) else {
            return false;
        };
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
        true
    }
}
