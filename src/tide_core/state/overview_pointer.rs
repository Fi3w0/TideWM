//! Buttons in the overview, and closing a card's window.

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
};

use super::Tide;
use crate::config::OverviewMode;

const BTN_LEFT: u32 = 0x110;
const BTN_MIDDLE: u32 = 0x112;

impl Tide {
    /// One button press while the overview is up. A left click picks. In the
    /// spread a middle click on a card closes that window and leaves the
    /// overview up. Anything else closes the overview.
    pub(crate) fn overview_button(&mut self, button: u32, location: Point<f64, Logical>) {
        let spread = self
            .live_overview
            .as_ref()
            .is_some_and(|overview| overview.mode == OverviewMode::Spread);
        match button {
            BTN_LEFT => self.overview_click(location),
            BTN_MIDDLE if spread => {
                match self
                    .overview_target_at(location)
                    .and_then(|(_, surface)| surface)
                {
                    Some(surface) => self.close_window_surface(&surface),
                    None => self.close_overview(),
                }
            }
            _ => self.close_overview(),
        }
    }

    /// Whether this is a spread with no card to show: it closes on any key.
    pub(crate) fn overview_spread_is_empty(&self) -> bool {
        let Some(overview) = self.live_overview.as_ref() else {
            return false;
        };
        overview.mode == OverviewMode::Spread
            && self
                .output_by_name(&overview.output)
                .and_then(|output| self.overview_scene_now(&output))
                .is_some_and(|scene| scene.cards.is_empty())
    }

    /// Asks the window behind `surface` to close, by the path
    /// `Action::CloseWindow` takes. The window is found wherever it is: in
    /// the space, on another workspace, in a tab group or parked.
    pub(crate) fn close_window_surface(&mut self, surface: &WlSurface) {
        let window = self
            .space
            .elements()
            .find(|window| {
                window
                    .toplevel()
                    .is_some_and(|toplevel| toplevel.wl_surface() == surface)
            })
            .cloned()
            .or_else(|| self.mapped_toplevel_window(surface))
            .or_else(|| {
                self.spatial
                    .workspaces
                    .classic_depth
                    .entry(surface)
                    .map(|entry| entry.window.clone())
            });
        if let Some(toplevel) = window.as_ref().and_then(|window| window.toplevel()) {
            toplevel.send_close();
        }
    }
}
