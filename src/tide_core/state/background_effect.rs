//! Serves `ext-background-effect-v1` blur requests with the frost look.
//!
//! A client with a committed blur region joins the existing backdrop
//! pipeline (`backdrop_textures` capture, frost shader) exactly like a
//! `glass = frost` window or a `layer_rule { blur }` layer. The frost
//! settings are the global `frost { }` block, so the protocol adds no look
//! of its own. The client's region becomes a coverage mask over the capture
//! rectangle; a region that covers the whole rectangle needs no mask. The
//! renderer calls live in `backend/background_blur.rs`.

use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
};

use smithay::{
    backend::renderer::{
        gles::{GlesRenderer, GlesTexture},
        ContextId, Renderer, Texture,
    },
    desktop::layer_map_for_output,
    output::Output,
    reexports::wayland_server::{
        backend::GlobalId, protocol::wl_surface::WlSurface, DisplayHandle,
    },
    utils::{IsAlive, Logical, Physical, Rectangle},
    wayland::background_effect::BackgroundEffectState,
    wayland::compositor::RectangleKind,
};

use super::Tide;
use crate::backend::background_blur::{blur_element, coverage_for, BlurRounding, CachedCoverage};
use crate::backend::udev::OutputRenderElements;
use crate::config::FrostConfig;
use crate::handlers::background_effect::{committed_region, RegionOps};

/// A surface's rasterized blur region on one output.
pub(crate) struct BackgroundMask {
    context: ContextId<GlesTexture>,
    /// Fingerprint of everything the pixels depend on.
    key: u64,
    coverage: CachedCoverage,
    /// Advances whenever the mask changes, for the frost element's damage
    /// identity.
    version: usize,
}

/// The manager global (present while the effect is active) and the
/// rasterized blur regions per surface and output name.
pub struct BackgroundEffect {
    global: Option<BackgroundEffectState>,
    #[allow(clippy::mutable_key_type)] // WlSurface keys, like the other render caches
    masks: HashMap<(WlSurface, String), BackgroundMask>,
}

impl BackgroundEffect {
    pub(crate) fn new(active: bool, display: &DisplayHandle) -> Self {
        Self {
            global: active.then(|| crate::handlers::background_effect::register(display)),
            masks: HashMap::new(),
        }
    }

    /// Whether the manager global is currently advertised.
    #[cfg(test)]
    pub(crate) fn advertised(&self) -> bool {
        self.global.is_some()
    }
}

/// Where a client's blur lands: the surface-local area the capture covers
/// and its physical rectangle on the output.
pub(super) struct BlurArea {
    /// Surface-local origin and logical size of the captured area (the xdg
    /// window geometry, or the whole layer surface).
    pub logical: Rectangle<i32, Logical>,
    pub physical: Rectangle<i32, Physical>,
}

impl BackgroundMask {
    /// The mask to draw with (outer `None`: nothing to draw; inner `None`:
    /// no mask needed) and its version.
    #[allow(clippy::type_complexity)]
    fn resolved(&self) -> Option<(Option<GlesTexture>, usize)> {
        match &self.coverage {
            CachedCoverage::Empty => None,
            CachedCoverage::Full => Some((None, self.version)),
            CachedCoverage::Mask(texture) => Some((Some(texture.clone()), self.version)),
        }
    }
}

fn mask_key(ops: &RegionOps, logical: Rectangle<i32, Logical>, tex: (i32, i32)) -> u64 {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    for (kind, rect) in ops {
        matches!(kind, RectangleKind::Add).hash(&mut hash);
        (rect.loc.x, rect.loc.y, rect.size.w, rect.size.h).hash(&mut hash);
    }
    (logical.loc.x, logical.loc.y, logical.size.w, logical.size.h).hash(&mut hash);
    tex.hash(&mut hash);
    hash.finish()
}

/// Largest mask edge, matching the capture texture limits in practice.
const MAX_MASK_EDGE: i32 = 16384;

impl Tide {
    /// Whether blur requests are served at all: the config switch and the
    /// global frost look it reuses. Also decides the advertised capability.
    pub(crate) fn background_effect_active(&self) -> bool {
        self.config.background_effect && self.config.frost.enabled
    }

    /// A window's root surface has a committed blur region and nothing
    /// (a rule's `frost { enabled = false }`, the master switch) forbids it.
    pub(super) fn window_background_blur(&self, surface: &WlSurface) -> bool {
        self.background_effect_active()
            && self.frost_config_for_surface(surface).enabled
            && committed_region(surface).is_some()
    }

    /// A layer surface has a committed blur region.
    pub(super) fn layer_background_blur(&self, surface: &WlSurface) -> bool {
        self.background_effect_active() && committed_region(surface).is_some()
    }

    /// Installs a reloaded config and brings the manager global in line.
    pub(super) fn replace_config(&mut self, config: crate::config::Config) {
        self.config = config;
        self.sync_background_effect_global();
    }

    /// Creates or retracts the manager global to match the config. Clients
    /// already bound keep their object; drawing stops through
    /// `background_effect_active`, which is the protocol's "capability went
    /// away" behavior.
    pub(crate) fn sync_background_effect_global(&mut self) {
        let want = self.background_effect_active();
        if want && self.background_effect.global.is_none() {
            self.background_effect.global = Some(crate::handlers::background_effect::register(
                &self.display_handle,
            ));
        } else if !want {
            if let Some(state) = self.background_effect.global.take() {
                let global: GlobalId = state.global();
                self.retract_output_global(global);
            }
            self.background_effect.masks.clear();
        }
    }

    /// The blur layer for `surface`, drawn from its captured backdrop, or
    /// `None` when there is nothing to draw (no request, an empty region, no
    /// capture yet, or the shader failed to compile).
    fn background_blur_element(
        &mut self,
        renderer: &mut GlesRenderer,
        output_name: &str,
        surface: &WlSurface,
        area: &BlurArea,
        frost: FrostConfig,
        rounding: &BlurRounding,
    ) -> Option<OutputRenderElements> {
        let ops = committed_region(surface)?;
        let capture = self
            .render
            .gpu
            .backdrop_textures
            .get(surface)
            .map(|capture| (capture.id.clone(), capture.version, capture.texture.clone()))?;
        let size = capture.2.size();
        let tex = (
            size.w.clamp(1, MAX_MASK_EDGE),
            size.h.clamp(1, MAX_MASK_EDGE),
        );
        let mask = self.background_mask(renderer, output_name, surface, &ops, area.logical, tex)?;
        blur_element(
            renderer,
            &mut self.render.gpu.frost_glass_program,
            capture,
            area.physical,
            frost,
            rounding,
            mask,
        )
    }

    /// The cached mask for a surface on an output, rebuilt only when the
    /// region, area or capture size changed. The outer `None` means nothing
    /// is covered; an inner `None` means everything is.
    #[allow(clippy::type_complexity)]
    fn background_mask(
        &mut self,
        renderer: &mut GlesRenderer,
        output_name: &str,
        surface: &WlSurface,
        ops: &RegionOps,
        logical: Rectangle<i32, Logical>,
        tex: (i32, i32),
    ) -> Option<Option<(GlesTexture, usize)>> {
        let key = mask_key(ops, logical, tex);
        let context = renderer.context_id();
        let cache_key = (surface.clone(), output_name.to_string());
        let cached = self.background_effect.masks.get(&cache_key);
        let resolved = if let Some(entry) =
            cached.filter(|entry| entry.key == key && entry.context == context)
        {
            entry.resolved()
        } else {
            let version = cached.map_or(0, |entry| entry.version.wrapping_add(1));
            let coverage = coverage_for(renderer, ops, logical.loc, logical.size, tex)?;
            let entry = BackgroundMask {
                context,
                key,
                coverage,
                version,
            };
            let resolved = entry.resolved();
            self.background_effect.masks.insert(cache_key, entry);
            resolved
        };
        // Empty coverage draws nothing; Full draws without a mask.
        resolved.map(|(mask, version)| mask.map(|mask| (mask, version)))
    }

    /// Drops masks of surfaces that died or stopped asking for blur.
    pub(super) fn prune_background_masks(&mut self) {
        self.background_effect
            .masks
            .retain(|(surface, _), _| surface.alive() && committed_region(surface).is_some());
    }

    /// The blur element for a window's root surface. The capture covers the
    /// xdg window geometry, so the client's surface-local region is mapped
    /// relative to it (anything outside the geometry is not blurred).
    /// `opacity` is the window's compositor opacity, as for `glass = frost`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn window_background_blur_element(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        surface: &WlSurface,
        geometry: Rectangle<i32, Logical>,
        physical: Rectangle<i32, Physical>,
        opacity: f32,
        rounding: &crate::config::RoundingConfig,
    ) -> Option<OutputRenderElements> {
        let mut frost = self.frost_config_for_surface(surface);
        frost.opacity *= opacity;
        let scale = output.current_scale().fractional_scale() as f32;
        let blur_rounding = if rounding.enabled {
            BlurRounding {
                radii: rounding.radii.map(|radius| radius * scale),
                power: rounding.power,
                softness: rounding.antialias * scale,
            }
        } else {
            BlurRounding {
                radii: [frost.corner_radius * scale; 4],
                power: 2.0,
                softness: frost.corner_softness * scale,
            }
        };
        let area = BlurArea {
            logical: geometry,
            physical,
        };
        self.background_blur_element(
            renderer,
            &output.name(),
            surface,
            &area,
            frost,
            &blur_rounding,
        )
    }

    /// The blur element for a layer surface, using the global frost look.
    pub(super) fn layer_background_blur_element(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        surface: &WlSurface,
        physical: Rectangle<i32, Physical>,
    ) -> Option<OutputRenderElements> {
        let logical = {
            let layer_map = layer_map_for_output(output);
            let layer = layer_map
                .layers()
                .find(|layer| layer.wl_surface() == surface)?;
            layer_map.layer_geometry(layer)?
        };
        let frost = self.config.frost.clone();
        let scale = output.current_scale().fractional_scale() as f32;
        let rounding = BlurRounding {
            radii: [frost.corner_radius * scale; 4],
            power: 2.0,
            softness: frost.corner_softness * scale,
        };
        let area = BlurArea {
            logical: Rectangle::from_size(logical.size),
            physical,
        };
        self.background_blur_element(renderer, &output.name(), surface, &area, frost, &rounding)
    }
}
