//! Super+Right-drag on a *tiled* window's own body, the tiled counterpart
//! to `resize_grab.rs`'s floating resize and matching Hyprland's own
//! `bindm ... resizewindow` convention -- unlike `tile_resize_grab.rs`
//! (dragging the shared border directly, no modifier needed), this doesn't
//! require hitting the border pixel-exactly. Drives up to two connected
//! split chains at once (`Layouts::resize_splits` finds the nearest
//! enclosing split per axis), so a diagonal drag can resize both dimensions
//! in one gesture when the window has ancestors on both axes.

use crate::{layout::Axis, layout::SplitResizeHandle, Tide};
use smithay::{
    input::pointer::{
        ButtonEvent, GrabStartData as PointerGrabStartData, MotionEvent, PointerGrab,
        PointerInnerHandle,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
};

pub struct TileWindowResizeGrab {
    start_data: PointerGrabStartData<Tide>,
    /// Nearest split per axis plus their damped same-axis ancestors. Ratios,
    /// spans, and target-side signs are fixed at grab start.
    handles: Vec<SplitResizeHandle>,
}

impl TileWindowResizeGrab {
    pub fn start(start_data: PointerGrabStartData<Tide>, handles: Vec<SplitResizeHandle>) -> Self {
        Self {
            start_data,
            handles,
        }
    }
}

impl PointerGrab<Tide> for TileWindowResizeGrab {
    fn motion(
        &mut self,
        data: &mut Tide,
        handle: &mut PointerInnerHandle<'_, Tide>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        // While the grab is active, no client has pointer focus.
        handle.motion(data, None, event);

        if self
            .handles
            .iter()
            .any(|handle| !data.spatial.workspaces.layout.split_is_current(&handle.hit))
        {
            return;
        }

        let delta = event.location - self.start_data.location;
        for handle in &self.handles {
            let delta_pixels = match handle.hit.axis {
                Axis::Horizontal => delta.x,
                Axis::Vertical => delta.y,
            };
            let Some(new_ratio) = handle.ratio_for_delta(delta_pixels) else {
                continue;
            };
            data.spatial.workspaces.layout.set_ratio(
                &handle.hit.output,
                handle.hit.workspace,
                &handle.hit.path,
                new_ratio,
            );
        }
        data.retile_viscous();
    }

    fn button(
        &mut self,
        data: &mut Tide,
        handle: &mut PointerInnerHandle<'_, Tide>,
        event: &ButtonEvent,
    ) {
        handle.button(data, event);

        if !handle.current_pressed().contains(&self.start_data.button) {
            handle.unset_grab(self, data, event.serial, event.time, true);
        }
    }

    forward_relative_motion!();
    forward_pointer_events!();

    fn start_data(&self) -> &PointerGrabStartData<Tide> {
        &self.start_data
    }

    fn unset(&mut self, _data: &mut Tide) {}
}
