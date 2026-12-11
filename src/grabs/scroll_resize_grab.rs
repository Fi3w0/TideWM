//! Modifier+right-drag on a Scroll tile: dragging along the strip changes
//! the column width, dragging across it changes the window's share of a
//! shared column. Scroll's counterpart to `tile_window_resize_grab.rs`.

use crate::Tide;
use smithay::{
    input::pointer::{
        ButtonEvent, GrabStartData as PointerGrabStartData, MotionEvent, PointerGrab,
        PointerInnerHandle,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
};

/// What the drag started from, measured once at button press.
pub struct ScrollResizeStart {
    /// Column head, which carries the column width.
    pub head: WlSurface,
    pub width: f64,
    /// Usable viewport length along the strip, in logical pixels.
    pub viewport: f64,
    /// The dragged window's row share and current cross size; `None` when
    /// it has its column to itself.
    pub row: Option<(f64, f64)>,
    pub horizontal: bool,
    /// Paged strip: the page always fills the viewport, so only the split
    /// between its windows (the row share) changes.
    pub pages: bool,
}

pub struct ScrollResizeGrab {
    start_data: PointerGrabStartData<Tide>,
    surface: WlSurface,
    start: ScrollResizeStart,
}

impl ScrollResizeGrab {
    pub fn start(
        start_data: PointerGrabStartData<Tide>,
        surface: WlSurface,
        start: ScrollResizeStart,
    ) -> Self {
        Self {
            start_data,
            surface,
            start,
        }
    }
}

impl PointerGrab<Tide> for ScrollResizeGrab {
    fn motion(
        &mut self,
        data: &mut Tide,
        handle: &mut PointerInnerHandle<'_, Tide>,
        _focus: Option<(WlSurface, Point<f64, Logical>)>,
        event: &MotionEvent,
    ) {
        // While the grab is active, no client has pointer focus.
        handle.motion(data, None, event);
        if !data.spatial.workspaces.layout.contains(&self.surface)
            || !data.spatial.workspaces.layout.contains(&self.start.head)
        {
            return;
        }
        let delta = event.location - self.start_data.location;
        let (along, across) = if self.start.horizontal {
            (delta.x, delta.y)
        } else {
            (delta.y, delta.x)
        };
        if !self.start.pages {
            data.spatial.workspaces.layout.scroll.resize(
                self.start.head.clone(),
                self.start.width + along / self.start.viewport.max(1.0),
            );
        }
        if let Some((weight, cross)) = self.start.row {
            let cross = cross.max(1.0);
            data.spatial
                .workspaces
                .layout
                .scroll
                .set_weight(&self.surface, weight * (cross + across).max(1.0) / cross);
            if self.start.pages {
                data.spatial
                    .workspaces
                    .layout
                    .scroll_clamp_page_split(&self.surface);
            }
        }
        data.retile_viscous();
        data.reveal_scroll_window(&self.surface);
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
