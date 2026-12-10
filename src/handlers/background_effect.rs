//! `ext-background-effect-v1`: a client asks for the desktop behind part of
//! its surface to be blurred. Smithay owns the protocol objects and the
//! double-buffered `BackgroundEffectSurfaceCachedState`; this module bounds
//! what a client can hand us and exposes the committed region to the
//! renderer (`tide_core/state/background_effect.rs`).

use smithay::reexports::wayland_server::{protocol::wl_surface::WlSurface, DisplayHandle};
use smithay::utils::{Logical, Rectangle};
use smithay::wayland::background_effect::{
    BackgroundEffectState, BackgroundEffectSurfaceCachedState, Capability,
    ExtBackgroundEffectHandler,
};
use smithay::wayland::compositor::{with_states, RectangleKind, RegionAttributes};

use crate::Tide;

/// A `wl_region` can hold any number of rectangles. Only the first
/// operations are honoured; the rest are ignored (the protocol defines no
/// error for an oversized region).
pub(crate) const MAX_REGION_OPS: usize = 64;

/// Coordinates are clamped to this magnitude so `loc + size` and the
/// logical-to-pixel maths in the rasterizer cannot overflow.
const COORD_LIMIT: i64 = 1 << 20;

/// Add and subtract rectangles in surface-local logical coordinates,
/// applied in order.
pub(crate) type RegionOps = Vec<(RectangleKind, Rectangle<i32, Logical>)>;

/// Bounds a client region: at most [`MAX_REGION_OPS`] operations, no empty
/// or negative rectangles, coordinates clamped to a safe range.
pub(crate) fn sanitize_region(attrs: &RegionAttributes) -> RegionOps {
    let clamp = |value: i32| i64::from(value).clamp(-COORD_LIMIT, COORD_LIMIT);
    attrs
        .rects
        .iter()
        .filter(|(_, rect)| rect.size.w > 0 && rect.size.h > 0)
        .take(MAX_REGION_OPS)
        .map(|(kind, rect)| {
            let x0 = clamp(rect.loc.x);
            let y0 = clamp(rect.loc.y);
            let x1 =
                (i64::from(rect.loc.x) + i64::from(rect.size.w)).clamp(-COORD_LIMIT, COORD_LIMIT);
            let y1 =
                (i64::from(rect.loc.y) + i64::from(rect.size.h)).clamp(-COORD_LIMIT, COORD_LIMIT);
            (
                *kind,
                Rectangle::new(
                    (x0 as i32, y0 as i32).into(),
                    ((x1 - x0) as i32, (y1 - y0) as i32).into(),
                ),
            )
        })
        .collect()
}

/// Whether the operations can cover anything at all.
pub(crate) fn has_add(ops: &RegionOps) -> bool {
    ops.iter()
        .any(|(kind, _)| matches!(kind, RectangleKind::Add))
}

/// The blur region the client has committed on `surface`, bounded. `None`
/// when no blur is requested (no object, a null region, or a region with
/// nothing added).
pub(crate) fn committed_region(surface: &WlSurface) -> Option<RegionOps> {
    let attrs = with_states(surface, |states| {
        states
            .cached_state
            .get::<BackgroundEffectSurfaceCachedState>()
            .current()
            .blur_region
            .clone()
    })?;
    let ops = sanitize_region(&attrs);
    has_add(&ops).then_some(ops)
}

/// Advertises the manager global.
pub(crate) fn register(display: &DisplayHandle) -> BackgroundEffectState {
    BackgroundEffectState::new::<Tide>(display)
}

impl ExtBackgroundEffectHandler for Tide {
    fn capabilities(&self) -> Capability {
        if self.background_effect_active() {
            Capability::Blur
        } else {
            Capability::empty()
        }
    }
}

#[cfg(test)]
#[path = "background_effect_test.rs"]
mod tests;
