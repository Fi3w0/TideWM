//! Drags the gap between two tiled windows to adjust their split ratio,
//! the tiled counterpart to `resize_grab.rs` (which resizes a single
//! floating window's buffer via xdg-shell configure). This grab doesn't
//! touch any client's buffer size directly -- it mutates the `BspLayout`
//! split addressed by `path` plus its configured parallel ancestor chain,
//! then lets `Tide::retile()` push the resulting geometry out like any
//! other layout change.

use crate::{layout::Axis, layout::SplitResizeHandle, Tide};
use smithay::{
    input::pointer::{
        ButtonEvent, GrabStartData as PointerGrabStartData, MotionEvent, PointerGrab,
        PointerInnerHandle,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
};

pub struct TileResizeGrab {
    start_data: PointerGrabStartData<Tide>,
    /// Primary split followed by same-axis ancestors with damped weights.
    /// Every ratio and span is captured at grab start, so the math never
    /// chases geometry it already changed.
    handles: Vec<SplitResizeHandle>,
}

impl TileResizeGrab {
    pub fn start(start_data: PointerGrabStartData<Tide>, handles: Vec<SplitResizeHandle>) -> Self {
        Self {
            start_data,
            handles,
        }
    }
}

impl PointerGrab<Tide> for TileResizeGrab {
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
        let Some(primary) = self.handles.first() else {
            return;
        };
        let delta_pixels = match primary.hit.axis {
            Axis::Horizontal => delta.x,
            Axis::Vertical => delta.y,
        };
        for handle in &self.handles {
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
