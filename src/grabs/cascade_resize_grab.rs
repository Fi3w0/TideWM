//! Drags a cascade grid boundary (a row divider, or a cell divider within a
//! row) to adjust its ratio -- cascade's counterpart to `tile_resize_grab.rs`
//! (direct border drag, no modifier) and `tile_window_resize_grab.rs`
//! (modifier+body drag), minus BSP's connected-vessel propagation: a
//! cascade drag only ever touches the two rows or cells adjacent to the
//! dragged boundary, so one grab type covers both entry points -- a direct
//! border drag typically finds one boundary, a modifier+body drag against
//! both axes at once finds up to two.

use crate::{layout::Axis, layout::CascadeHit, Tide};
use smithay::{
    input::pointer::{
        ButtonEvent, GrabStartData as PointerGrabStartData, MotionEvent, PointerGrab,
        PointerInnerHandle,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
};

pub struct CascadeResizeGrab {
    start_data: PointerGrabStartData<Tide>,
    /// The boundary (or boundaries, for a two-axis body drag) this gesture
    /// drives. Each carries its own starting ratio, captured at hit-test
    /// time.
    hits: Vec<CascadeHit>,
}

impl CascadeResizeGrab {
    pub fn start(start_data: PointerGrabStartData<Tide>, hits: Vec<CascadeHit>) -> Self {
        Self { start_data, hits }
    }
}

impl PointerGrab<Tide> for CascadeResizeGrab {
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
            .hits
            .iter()
            .any(|hit| !data.spatial.workspaces.layout.cascade_hit_is_current(hit))
        {
            return;
        }

        let delta = event.location - self.start_data.location;
        for hit in &self.hits {
            let delta_pixels = match hit.axis {
                Axis::Horizontal => delta.x,
                Axis::Vertical => delta.y,
            };
            let Some(new_ratio) = hit.ratio_for_delta(delta_pixels) else {
                continue;
            };
            data.spatial
                .workspaces
                .layout
                .set_cascade_ratio(hit, new_ratio);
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
