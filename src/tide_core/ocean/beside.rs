//! Free-window insertion for Ocean's default `placement = beside`.

use smithay::{
    desktop::Window,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, Size},
};

use super::{
    place::{beside_rect, BesideRequest},
    OceanSpace,
};
use crate::config::SplitBias;

impl OceanSpace {
    /// Remembers that `placement = beside` opened `surface`, so migration to
    /// Classic or Scroll tiles it rather than keeping it a float.
    pub(crate) fn mark_placed(&mut self, surface: &WlSurface) {
        self.placed.insert(surface.clone());
    }

    /// Hands the migration the windows opened by `placement = beside` that
    /// are still free, and forgets them.
    #[allow(clippy::mutable_key_type)]
    pub(crate) fn take_placed(&mut self) -> std::collections::HashSet<WlSurface> {
        std::mem::take(&mut self.placed)
    }

    /// Maps `window` as a free window of `size` beside `anchor`, the focused
    /// window, or at the viewport centre without one. Only the new window is
    /// placed: no reef is touched and no neighbour moves or shrinks, so the
    /// canvas grows instead of filling up. Windows of other outputs (in
    /// independent mode) and screen pins do not count as neighbours. Returns
    /// the world rectangle the window now occupies.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_beside(
        &mut self,
        output: &str,
        viewport: Size<i32, Logical>,
        window: Window,
        anchor: Option<&WlSurface>,
        size: Size<i32, Logical>,
        gap: i32,
        split_bias: SplitBias,
    ) -> Rectangle<i32, Logical> {
        self.ensure_default_reef(output, viewport);
        let camera = self.ensure_camera(output);
        let zoom = camera.zoom.max(0.05);
        let view = Rectangle::new(
            Point::from((
                camera.origin.x.round() as i32,
                camera.origin.y.round() as i32,
            )),
            Size::from((
                (f64::from(viewport.w) / zoom).round().max(1.0) as i32,
                (f64::from(viewport.h) / zoom).round().max(1.0) as i32,
            )),
        );
        let counts = |surface: &WlSurface| {
            !self.screen_pins.contains_key(surface) && self.visible_on_output(surface, output)
        };
        let obstacles: Vec<Rectangle<i32, Logical>> = self
            .world_layouts(gap, split_bias)
            .into_iter()
            .filter(|(other, _, _)| {
                other
                    .toplevel()
                    .is_some_and(|toplevel| counts(toplevel.wl_surface()))
            })
            .map(|(_, rect, _)| rect)
            .collect();
        let anchor_rect = anchor
            .filter(|surface| counts(surface))
            .and_then(|surface| self.world_rect(surface, gap, split_bias));
        let rect = beside_rect(&BesideRequest {
            size,
            anchor: anchor_rect,
            obstacles: &obstacles,
            view,
            gap,
        });
        if let Some(surface) = window
            .toplevel()
            .map(|toplevel| toplevel.wl_surface().clone())
        {
            self.entry_outputs
                .insert(surface.clone(), output.to_string());
            self.floating.insert(surface.clone(), (window, rect));
            self.raise_floating(&surface);
        }
        rect
    }
}
