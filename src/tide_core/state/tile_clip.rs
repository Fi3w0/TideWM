//! Classic tiles clip a client that draws larger than its tile.
//!
//! Classic ignores client minimum sizes, like sway, i3 and Hyprland, so a
//! client with a large minimum keeps drawing at it inside a smaller tile.
//! Its surfaces are cropped to the tile when drawn (`PlacedWindow::tile`)
//! and its input stops at the tile edge, so the excess never covers or
//! takes clicks from a neighbour. Popups are exempt from both.

use smithay::{
    desktop::{Window, WindowSurfaceType},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Size},
};

use super::Tide;

impl Tide {
    /// The size of the Classic tile `surface` was last configured to, while
    /// it is tiled there. `None` for floating and fullscreen windows and in
    /// Scroll and Ocean, which keep their own presentation.
    pub(crate) fn classic_tile_size(&self, surface: &WlSurface) -> Option<Size<i32, Logical>> {
        if !self.spatial.hit_tests_through_space()
            || !self.spatial.workspaces.layout.contains(surface)
            || self.fullscreen.contains_key(surface)
            || self
                .spatial
                .workspaces
                .floating_workspace
                .contains_key(surface)
        {
            return None;
        }
        // A tile with no area promises the client nothing (a 0x0 configure
        // would let it pick its own size), so it is never cut to.
        self.expected_tiled_size
            .get(surface)
            .copied()
            .filter(|tile| tile.w > 0 && tile.h > 0)
    }

    /// Whether a Classic tile takes pointer input at `pos`, given its window
    /// and render location from `Space`. On an axis where the window draws
    /// larger than its tile, input stops at the tile edge; on any other axis
    /// it reaches wherever the input region does (shadows and margins
    /// included). Popups take it wherever they are. Windows that are not
    /// tiled take it wherever their input region reaches.
    fn tile_admits(
        &self,
        window: &Window,
        render_location: Point<i32, Logical>,
        pos: Point<f64, Logical>,
    ) -> bool {
        let Some(tile) = window
            .toplevel()
            .and_then(|toplevel| self.classic_tile_size(toplevel.wl_surface()))
        else {
            return true;
        };
        let geometry = window.geometry();
        let origin = (render_location + geometry.loc).to_f64();
        let within = |at: f64, start: f64, drawn: i32, tile: i32| {
            drawn <= tile || (start..start + f64::from(tile)).contains(&at)
        };
        (within(pos.x, origin.x, geometry.size.w, tile.w)
            && within(pos.y, origin.y, geometry.size.h, tile.h))
            || window
                .surface_under(pos - render_location.to_f64(), WindowSurfaceType::POPUP)
                .is_some()
    }

    /// `Space::element_under` with each Classic tile's input cut at its
    /// tile edge (see `tile_admits`).
    pub(crate) fn tiled_element_under(
        &self,
        pos: Point<f64, Logical>,
    ) -> Option<(&Window, Point<i32, Logical>)> {
        self.space
            .element_under_admitted(pos, |window, render_location| {
                self.tile_admits(window, render_location, pos)
            })
    }
}
