use smithay::{
    backend::renderer::element::Kind,
    reexports::wayland_server::DisplayHandle,
    wayland::{
        alpha_modifier::{AlphaModifierState, AlphaModifierSurfaceCachedState},
        compositor::SurfaceData,
    },
};

use crate::Tide;

pub(crate) fn register(display: &DisplayHandle) {
    // Smithay's surface render elements apply the committed multiplier to
    // the compositor's element alpha, including when only the factor changes.
    AlphaModifierState::new::<Tide>(display);
}

pub(crate) fn cursor_kind(states: &SurfaceData) -> Kind {
    // Smithay's cursor-plane copy cache keys on buffer damage, so an
    // alpha-only commit could reuse the old pixels. Composite this cursor.
    let mut alpha = states.cached_state.get::<AlphaModifierSurfaceCachedState>();
    if alpha
        .current()
        .multiplier()
        .is_none_or(|factor| factor == u32::MAX)
    {
        Kind::Cursor
    } else {
        Kind::Unspecified
    }
}

#[cfg(test)]
#[path = "alpha_modifier_test.rs"]
mod tests;
