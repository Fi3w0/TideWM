//! Fractional scale delivery: pushes an output's preferred scale to window
//! and layer surfaces, and tracks xwayland-satellite surfaces that bound
//! `wp_fractional_scale`. Split out of `focus.rs`.

use smithay::{
    desktop::{self, layer_map_for_output, Window},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::fractional_scale::with_fractional_scale,
};

use super::Tide;

/// Marks an xwayland-satellite surface that bound `wp_fractional_scale`.
/// Smithay keeps that private, and placement pre-fills a preferred scale on
/// every window, so without the mark the first scale satellite hears looks
/// like no change.
pub(super) struct FractionalScaleBound;

impl Tide {
    /// Pushes `output`'s fractional scale to every surface in `window`'s
    /// tree that bound wp_fractional_scale. Cheap to call from placement
    /// paths: Smithay only emits the protocol event when the value
    /// actually changes.
    pub(crate) fn set_window_fractional_scale(&self, window: &Window, output: &Output) {
        let scale = output.current_scale().fractional_scale();
        let mut changed = false;
        window.with_surfaces(|_, states| {
            with_fractional_scale(states, |fractional| {
                changed |= fractional.preferred_scale() != Some(scale);
                fractional.set_preferred_scale(scale);
            });
        });
        // xwayland-satellite under a still pointer must be entered again to
        // see the new scale (see `PointerContents::preferred_scale`).
        if changed
            && window
                .toplevel()
                .is_some_and(|toplevel| self.is_xwayland_surface(toplevel.wl_surface()))
        {
            self.queue_pointer_focus_refresh();
        }
    }

    /// `surface`, under `root`, bound `wp_fractional_scale` and got its first
    /// preferred scale. A pointer already on `root` entered while
    /// xwayland-satellite still had its default scale, so enter it again.
    pub(crate) fn fractional_scale_bound(&self, surface: &WlSurface, root: &WlSurface) {
        if !self.is_xwayland_surface(surface) {
            return;
        }
        smithay::wayland::compositor::with_states(surface, |states| {
            states.data_map.insert_if_missing(|| FractionalScaleBound);
        });
        let pointer_root = self
            .seat
            .get_pointer()
            .and_then(|pointer| pointer.current_focus())
            .and_then(|focus| self.surface_root(&focus));
        if pointer_root.as_ref() == Some(root) {
            self.queue_pointer_focus_refresh();
        }
    }

    /// Same as `set_window_fractional_scale` for a layer-shell surface.
    pub(crate) fn set_layer_fractional_scale(
        &self,
        layer: &desktop::LayerSurface,
        output: &Output,
    ) {
        let scale = output.current_scale().fractional_scale();
        layer.with_surfaces(|_, states| {
            with_fractional_scale(states, |fractional| {
                fractional.set_preferred_scale(scale);
            });
        });
    }

    /// Refreshes mapped layer surfaces after their output's live scale changes.
    pub(crate) fn refresh_layer_fractional_scales(&self, output: &Output) {
        for layer in layer_map_for_output(output).layers() {
            self.set_layer_fractional_scale(layer, output);
        }
    }
}
