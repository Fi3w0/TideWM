//! Ocean's default new-window placement: beside the focused window.

use smithay::{
    desktop::Window,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Size},
};

use super::Tide;

/// Share of the output a client without a size of its own gets, per axis.
const DEFAULT_WIDTH_FRACTION: f64 = 0.5;
const DEFAULT_HEIGHT_FRACTION: f64 = 0.6;

/// Largest side a placed window may have, whatever a client asks for.
use crate::tide_core::window_limits::MAX_MIN_SIDE as MAX_PLACED_SIDE;

/// The size a new window opens at: what the client already drew, or a share
/// of the output when it has none yet. The client's hints (`clamp`) apply,
/// but the result never exceeds the visible world view (at least the output
/// itself, at most [`MAX_PLACED_SIDE`]), so a huge size or minimum from the
/// client cannot make a window that overflows the world's integer
/// coordinates.
pub(super) fn placed_size(
    client: Size<i32, Logical>,
    viewport: Size<i32, Logical>,
    zoom: f64,
    clamp: impl FnOnce(Size<i32, Logical>) -> Size<i32, Logical>,
) -> Size<i32, Logical> {
    let zoom = zoom.max(0.05);
    let bound = |output: i32| {
        let world = (f64::from(output) / zoom)
            .round()
            .min(f64::from(MAX_PLACED_SIDE));
        (world as i32).max(output).clamp(1, MAX_PLACED_SIDE)
    };
    let (max_w, max_h) = (bound(viewport.w), bound(viewport.h));
    let natural: Size<i32, Logical> = if client.w > 0 && client.h > 0 {
        (client.w.min(max_w), client.h.min(max_h)).into()
    } else {
        (
            ((f64::from(viewport.w) * DEFAULT_WIDTH_FRACTION).round() as i32).clamp(1, max_w),
            ((f64::from(viewport.h) * DEFAULT_HEIGHT_FRACTION).round() as i32).clamp(1, max_h),
        )
            .into()
    };
    let wanted = clamp(natural);
    (wanted.w.clamp(1, max_w), wanted.h.clamp(1, max_h)).into()
}

impl Tide {
    /// Maps a new Ocean window as a free window beside `anchor` (the focused
    /// window) without touching any other window, then asks the client for the
    /// chosen size when it differs from what it drew. `floated_by_rule` says
    /// a rule or dialog heuristic floats it anyway. Dialogs, float rules and
    /// explicit positions re-place it afterwards through the usual floating
    /// path, so this only provides the neutral starting spot.
    pub(crate) fn place_ocean_beside(
        &mut self,
        surface: &WlSurface,
        window: Window,
        output: &Output,
        viewport: Size<i32, Logical>,
        anchor: Option<&WlSurface>,
        floated_by_rule: bool,
    ) {
        let constraints = self.floating_size_constraints_for(surface);
        let zoom = self.spatial.ocean.camera(&output.name()).zoom;
        let size = placed_size(window.geometry().size, viewport, zoom, |natural| {
            constraints.clamp(natural)
        });
        let drawn = window.geometry().size;
        let rect = self.spatial.ocean.insert_beside(
            &output.name(),
            viewport,
            window.clone(),
            anchor,
            size,
            self.config.gaps,
            self.config.bsp_split_bias,
        );
        if drawn != rect.size {
            if let Some(toplevel) = window.toplevel() {
                toplevel.with_pending_state(|state| state.size = Some(rect.size));
                toplevel.send_pending_configure();
            }
        }
        // A float the user asked for (rule, dialog) stays a float when the
        // engine changes; only windows this placement opened are re-tiled.
        if !floated_by_rule {
            self.spatial.ocean.mark_placed(surface);
        }
        self.physics.buoyancy_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(w: i32, h: i32) -> Size<i32, Logical> {
        (w, h).into()
    }

    #[test]
    fn client_size_wins_and_a_missing_one_takes_a_share_of_the_output() {
        let viewport = size(1920, 1080);
        let keep = |s| s;
        assert_eq!(
            placed_size(size(640, 480), viewport, 1.0, keep),
            size(640, 480)
        );
        assert_eq!(placed_size(size(0, 0), viewport, 1.0, keep), size(960, 648));
        assert_eq!(
            placed_size(size(0, 300), viewport, 1.0, keep),
            size(960, 648)
        );
        assert_eq!(placed_size(size(0, 0), size(0, 0), 1.0, keep), size(1, 1));
    }

    #[test]
    fn a_huge_client_size_or_minimum_is_capped_to_the_view() {
        let viewport = size(1920, 1080);
        let keep = |s| s;
        assert_eq!(
            placed_size(size(i32::MAX, i32::MAX), viewport, 1.0, keep),
            viewport
        );
        // A minimum the client sets to the integer limit cannot push the
        // placed size past the cap either.
        let huge_min = |_: Size<i32, Logical>| size(i32::MAX, i32::MAX);
        assert_eq!(
            placed_size(size(400, 300), viewport, 1.0, huge_min),
            viewport
        );
        // Zoomed out, the visible world is larger; zoomed in it never drops
        // below the output.
        assert_eq!(
            placed_size(size(i32::MAX, 100), viewport, 0.25, keep),
            size(7680, 100)
        );
        assert_eq!(
            placed_size(size(i32::MAX, 100), viewport, 2.0, keep),
            size(1920, 100)
        );
        assert_eq!(
            placed_size(size(i32::MAX, 100), viewport, 0.0, keep),
            size(16_384, 100)
        );
    }

    #[test]
    fn a_client_minimum_below_the_cap_is_honoured() {
        let min = |s: Size<i32, Logical>| size(s.w.max(1500), s.h.max(900));
        assert_eq!(
            placed_size(size(400, 300), size(1920, 1080), 1.0, min),
            size(1500, 900)
        );
    }
}
