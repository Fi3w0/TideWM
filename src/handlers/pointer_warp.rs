use smithay::{
    backend::{input::InputTime, renderer::utils::with_renderer_surface_state},
    input::pointer::{ClickGrab, PointerHandle},
    reexports::wayland_server::{
        protocol::{wl_pointer::WlPointer, wl_surface::WlSurface},
        DisplayHandle,
    },
    utils::{Logical, Point, Rectangle, Serial},
    wayland::{
        pointer_constraints::with_pointer_constraint,
        pointer_warp::{PointerWarpHandler, PointerWarpManager},
    },
};

use crate::Tide;

pub(crate) fn register(display: &DisplayHandle) {
    PointerWarpManager::new::<Tide>(display);
}

impl PointerWarpHandler for Tide {
    fn warp_pointer(
        &mut self,
        surface: WlSurface,
        resource: WlPointer,
        position: Point<f64, Logical>,
        serial: Serial,
    ) {
        let Some(pointer) = PointerHandle::<Self>::from_resource(&resource) else {
            return;
        };
        if self.seat.get_pointer().as_ref() != Some(&pointer)
            || pointer.current_focus().as_ref() != Some(&surface)
            || pointer.last_enter() != Some(serial)
            || pointer.with_grab(|_, grab| !grab.is::<ClickGrab<Self>>()) == Some(true)
            || self.depth_blocks_pointer(&surface)
        {
            return;
        }

        // Preserve established pointer locks and confinement.
        if self
            .root_with_constraint(&surface, &pointer)
            .is_some_and(|root| {
                with_pointer_constraint(&root, &pointer, |constraint| {
                    constraint.is_some_and(|constraint| constraint.is_active())
                })
            })
        {
            return;
        }

        let size = with_renderer_surface_state(&surface, |state| state.surface_size()).flatten();
        if !size.is_some_and(|size| Rectangle::from_size(size.to_f64()).contains(position)) {
            return;
        }

        let Some((focused, origin)) = self.surface_under(pointer.current_location()) else {
            return;
        };
        if focused != surface {
            return;
        }
        let scale = self.pointer_view_scale_for_surface(&surface);
        let location = origin + position.upscale(scale);
        let Some(hit) = self.surface_under(location) else {
            return;
        };
        // A popup or another window might cover the destination. Also skip
        // a warp if a resize animation changed the apparent local origin.
        if hit.0 != surface || (hit.1 - origin).x.abs() > 0.001 || (hit.1 - origin).y.abs() > 0.001
        {
            return;
        }

        self.send_pointer_motion(&pointer, Some(hit), location, InputTime::now());
        pointer.frame(self);
        self.note_pointer_motion();
        self.request_redraw();
    }
}

#[cfg(test)]
#[path = "pointer_warp_test.rs"]
mod tests;
