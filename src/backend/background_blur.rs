//! GPU side of `ext-background-effect-v1`: turns a client's blur region into
//! a coverage mask texture and builds the frost layer that uses it. The
//! state side (`state/background_effect.rs`) owns what to draw and the
//! caches; this file owns the renderer calls.

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::Id,
            gles::{GlesRenderer, GlesTexProgram, GlesTexture},
            ImportMem,
        },
    },
    utils::{Logical, Physical, Point, Rectangle, Size},
};

use super::udev::OutputRenderElements;
use crate::config::FrostConfig;
use crate::frost_glass::{frost_glass_commit, frost_glass_program, FrostGlassElement};
use crate::handlers::background_effect::RegionOps;
use crate::visual::region_mask::{rasterize, Coverage};

/// What a region covers in the capture rectangle.
pub(crate) enum CachedCoverage {
    /// Nothing: no blur is drawn.
    Empty,
    /// Everything: blur without a mask.
    Full,
    Mask(GlesTexture),
}

/// Frost rounding handed to the shader: radii and corner softness in
/// physical pixels, plus the rounding power.
pub(crate) struct BlurRounding {
    pub radii: [f32; 4],
    pub power: f32,
    pub softness: f32,
}

/// Rasterizes `ops` over the area at `origin` with `logical_size` into a
/// `tex`-sized coverage texture. `None` when the texture upload failed.
pub(crate) fn coverage_for(
    renderer: &mut GlesRenderer,
    ops: &RegionOps,
    origin: Point<i32, Logical>,
    logical_size: Size<i32, Logical>,
    tex: (i32, i32),
) -> Option<CachedCoverage> {
    Some(
        match rasterize(ops, origin, logical_size, (tex.0 as u32, tex.1 as u32)) {
            Coverage::Empty => CachedCoverage::Empty,
            Coverage::Full => CachedCoverage::Full,
            Coverage::Partial(pixels) => CachedCoverage::Mask(
                renderer
                    .import_memory(&pixels, Fourcc::Argb8888, tex.into(), false)
                    .map_err(|err| tracing::warn!(%err, "Failed to import blur region mask"))
                    .ok()?,
            ),
        },
    )
}

/// The frost layer over a captured backdrop. `mask` is the coverage
/// texture and its version, `None` for an unmasked (full) region. `None`
/// when the frost shader is unavailable.
#[allow(clippy::too_many_arguments)]
pub(crate) fn blur_element(
    renderer: &mut GlesRenderer,
    program_cache: &mut Option<GlesTexProgram>,
    capture: (Id, usize, GlesTexture),
    physical: Rectangle<i32, Physical>,
    frost: FrostConfig,
    rounding: &BlurRounding,
    mask: Option<(GlesTexture, usize)>,
) -> Option<OutputRenderElements> {
    let program = frost_glass_program(program_cache, renderer)?;
    let (id, version, texture) = capture;
    let commit = frost_glass_commit(
        version,
        &frost,
        rounding.radii,
        rounding.power,
        rounding.softness,
        mask.as_ref().map(|(_, mask_version)| (*mask_version, 0.0)),
    );
    let mut element = FrostGlassElement::new(
        id,
        commit,
        texture,
        physical,
        program,
        frost,
        rounding.radii,
        rounding.power,
        rounding.softness,
    );
    if let Some((mask, _)) = mask {
        element = element.with_coverage_mask(mask);
    }
    Some(OutputRenderElements::FrostGlass(element))
}

/// The frost layer of a `layer_rule { blur }` layer: like [`blur_element`],
/// but clipped by the layer's own alpha capture (`ignore_alpha`) instead of
/// a client region. `alpha_mask` is that capture, its version and the
/// threshold.
pub(crate) fn layer_blur_element(
    renderer: &mut GlesRenderer,
    program_cache: &mut Option<GlesTexProgram>,
    capture: (Id, usize, GlesTexture),
    physical: Rectangle<i32, Physical>,
    frost: FrostConfig,
    rounding: &BlurRounding,
    alpha_mask: Option<(GlesTexture, usize, f32)>,
) -> Option<OutputRenderElements> {
    let program = frost_glass_program(program_cache, renderer)?;
    let (id, version, texture) = capture;
    let commit_mask = alpha_mask
        .as_ref()
        .map(|(_, version, threshold)| (*version, *threshold));
    let mut element = FrostGlassElement::new(
        id,
        frost_glass_commit(
            version,
            &frost,
            rounding.radii,
            rounding.power,
            rounding.softness,
            commit_mask,
        ),
        texture,
        physical,
        program,
        frost,
        rounding.radii,
        rounding.power,
        rounding.softness,
    );
    if let Some((mask, _, threshold)) = alpha_mask {
        element = element.with_alpha_mask(mask, threshold);
    }
    Some(OutputRenderElements::FrostGlass(element))
}
