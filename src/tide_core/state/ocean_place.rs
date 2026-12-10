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

/// The size a new window opens at: what the client already drew, or a share
/// of the output when it has none yet, never smaller than the client's own
/// minimum.
pub(super) fn natural_size(
    client: Size<i32, Logical>,
    viewport: Size<i32, Logical>,
) -> Size<i32, Logical> {
    if client.w > 0 && client.h > 0 {
        return client;
    }
    (
        ((f64::from(viewport.w) * DEFAULT_WIDTH_FRACTION).round() as i32).max(1),
        ((f64::from(viewport.h) * DEFAULT_HEIGHT_FRACTION).round() as i32).max(1),
    )
        .into()
}

impl Tide {
    /// Maps a new Ocean window as a free window beside `anchor` (the focused
    /// window) without touching any other window, then asks the client for the
    /// chosen size when it differs from what it drew. Dialogs, float rules and
    /// explicit positions re-place it afterwards through the usual floating
    /// path, so this only provides the neutral starting spot.
    pub(crate) fn place_ocean_beside(
        &mut self,
        surface: &WlSurface,
        window: Window,
        output: &Output,
        viewport: Size<i32, Logical>,
        anchor: Option<&WlSurface>,
    ) {
        let size = self
            .floating_size_constraints_for(surface)
            .clamp(natural_size(window.geometry().size, viewport));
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
        self.physics.buoyancy_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_size_wins_and_a_missing_one_takes_a_share_of_the_output() {
        let viewport: Size<i32, Logical> = (1920, 1080).into();
        assert_eq!(
            natural_size((640, 480).into(), viewport),
            Size::<i32, Logical>::from((640, 480))
        );
        assert_eq!(
            natural_size((0, 0).into(), viewport),
            Size::<i32, Logical>::from((960, 648))
        );
        assert_eq!(
            natural_size((0, 0).into(), (0, 0).into()),
            Size::<i32, Logical>::from((1, 1))
        );
    }
}
