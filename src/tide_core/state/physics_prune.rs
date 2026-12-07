//! Pruning of per-window physics entries whose window no longer qualifies.

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use super::Tide;

impl Tide {
    /// Ambient float entries outlive a window only until the next tick: a
    /// window that stopped floating no longer keeps the frame pump alive.
    pub(super) fn prune_stale_float_ambient(&mut self) {
        let stale_ambient: Vec<WlSurface> = self
            .physics
            .window_float_ambient
            .keys()
            .filter(|surface| !self.is_floating(surface))
            .cloned()
            .collect();
        for surface in stale_ambient {
            self.physics.window_float_ambient.remove(&surface);
        }
    }
}
