//! Pointer-constraint (`zwp_pointer_constraints_v1`) lookups shared by motion and pointer binds.

use smithay::{
    input::pointer::PointerHandle,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::{compositor::get_parent, pointer_constraints::with_pointer_constraint},
};

use crate::state::Tide;

impl Tide {
    /// Walk up through `surface`'s parent chain and return the first
    /// ancestor (including `surface` itself) that has a pointer constraint
    /// registered for `pointer`. Constraints are typically created on the
    /// xdg-toplevel's main surface, but `surface_under` may return a
    /// subsurface of that toplevel (a popup, a sub-surface the client uses
    /// for its own cursor, etc.) -- this resolves the disconnect.
    ///
    /// Returns `None` if no constraint is found anywhere in the chain.
    pub(crate) fn root_with_constraint(
        &self,
        surface: &WlSurface,
        pointer: &PointerHandle<Tide>,
    ) -> Option<WlSurface> {
        let mut current = Some(surface.clone());
        while let Some(s) = current.clone() {
            let mut found: Option<WlSurface> = None;
            with_pointer_constraint(&s, pointer, |c| {
                if c.is_some() {
                    found = Some(s.clone());
                }
            });
            if let Some(root) = found {
                return Some(root);
            }
            current = get_parent(&s);
        }
        None
    }

    /// `true` when the surface under the pointer holds an active lock or
    /// confine constraint. Games rely on every button reaching them there,
    /// so pointer binds stand down.
    pub(super) fn pointer_constraint_active(&self, pointer: &PointerHandle<Tide>) -> bool {
        let Some((surface, _)) = self.surface_under(pointer.current_location()) else {
            return false;
        };
        let Some(root) = self.root_with_constraint(&surface, pointer) else {
            return false;
        };
        let mut active = false;
        with_pointer_constraint(&root, pointer, |constraint| {
            if let Some(constraint) = constraint {
                active = constraint.is_active();
            }
        });
        active
    }
}
