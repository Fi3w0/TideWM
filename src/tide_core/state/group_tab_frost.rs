//! Captures the part of the desktop underneath each visible tab strip.

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            gles::{GlesRenderer, GlesTexture},
            ContextId, ImportMem, Renderer,
        },
    },
    output::Output,
    utils::{Physical, Rectangle},
};

use crate::{
    backdrop::BackdropCapture,
    backend::udev::OutputRenderElements,
    frost_glass::{frost_glass_commit, frost_glass_program, FrostGlassElement},
    tab_strip::TabShape,
};

use super::Smallvil;

pub(super) struct TabFrostRegion {
    pub group: usize,
    pub rect: Rectangle<i32, Physical>,
    pub shape: TabShape,
}

pub(super) struct TabFrostCache {
    renderer: ContextId<GlesTexture>,
    capture: BackdropCapture,
    shape: TabShape,
    mask: GlesTexture,
    mask_version: usize,
}

impl TabFrostCache {
    fn mask(renderer: &mut GlesRenderer, shape: TabShape) -> Option<GlesTexture> {
        let pixels = shape.coverage_pixels()?;
        renderer
            .import_memory(&pixels, Fourcc::Argb8888, shape.physical.into(), false)
            .map_err(|err| tracing::warn!(%err, "Failed to import tab frost coverage mask"))
            .ok()
    }

    fn new(
        renderer: &mut GlesRenderer,
        region: &TabFrostRegion,
        scale: f64,
        capture_scale: i32,
    ) -> Option<Self> {
        Some(Self {
            renderer: renderer.context_id(),
            capture: BackdropCapture::new(renderer, region.rect.size, capture_scale, scale)?,
            shape: region.shape,
            mask: Self::mask(renderer, region.shape)?,
            mask_version: 0,
        })
    }

    fn update_mask(&mut self, renderer: &mut GlesRenderer, shape: TabShape) -> Option<()> {
        if self.shape != shape {
            self.mask = Self::mask(renderer, shape)?;
            self.shape = shape;
            self.mask_version = self.mask_version.wrapping_add(1);
        }
        Some(())
    }
}

impl Smallvil {
    /// `regions` carry indices in the front-to-back desktop list. Work up
    /// from the bottom so inserting an effect never moves an upcoming index.
    pub(super) fn add_tab_frost(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        mut regions: Vec<(usize, TabFrostRegion)>,
        elements: &mut Vec<OutputRenderElements>,
    ) {
        let Some(output_rect) = self.space.output_geometry(output) else {
            return;
        };
        let scale = output.current_scale().fractional_scale();
        let viewport = Rectangle::from_size(output_rect.size).to_physical_precise_round(scale);
        regions.retain(|(_, region)| region.rect.overlaps(viewport));
        let output_name = output.name();
        for (index, group) in self.groups.iter_mut().enumerate() {
            let visible = regions.iter().any(|(_, region)| region.group == index);
            if !visible {
                group.tab_frost.remove(&output_name);
            }
        }
        if regions.is_empty() {
            return;
        }
        let Some(program) = frost_glass_program(&mut self.render.gpu.frost_glass_program, renderer)
        else {
            return;
        };
        let wallpaper = self
            .wallpaper_capture_element(output, renderer)
            .map(OutputRenderElements::Wallpaper);
        let mut config = self.config.frost.clone();
        // The per-tab mask supplies corner coverage, and the strip has no
        // continuous edge across its transparent gaps.
        config.liquid = 0.0;
        let capture_scale = self.config.backdrop_capture_scale;
        for (slot, region) in regions.into_iter().rev() {
            let cached = &mut self.groups[region.group].tab_frost;
            let context = renderer.context_id();
            if !cached
                .get(&output_name)
                .is_some_and(|entry| entry.renderer == context)
            {
                cached.remove(&output_name);
                let Some(entry) = TabFrostCache::new(renderer, &region, scale, capture_scale)
                else {
                    continue;
                };
                cached.insert(output_name.clone(), entry);
            }
            let Some(entry) = cached.get_mut(&output_name) else {
                continue;
            };
            if entry.update_mask(renderer, region.shape).is_none() {
                continue;
            }
            let behind: Vec<_> = elements[slot..].iter().chain(wallpaper.iter()).collect();
            if entry
                .capture
                .capture(renderer, region.rect, &behind, capture_scale, scale)
                .is_none()
            {
                continue;
            }
            let capture = &entry.capture;
            let frost = FrostGlassElement::new(
                capture.id.clone(),
                frost_glass_commit(
                    capture.version,
                    &config,
                    [0.0; 4],
                    2.0,
                    1.0,
                    Some((entry.mask_version, 0.0)),
                ),
                capture.texture.clone(),
                region.rect,
                program.clone(),
                config.clone(),
                [0.0; 4],
                2.0,
                1.0,
            )
            .with_coverage_mask(entry.mask.clone());
            elements.insert(slot, OutputRenderElements::FrostGlass(frost));
        }
    }

    pub(super) fn clear_tab_frost(&mut self) {
        for group in &mut self.groups {
            group.tab_frost.clear();
        }
    }

    pub(super) fn remove_tab_frost_output(&mut self, output: &str) {
        for group in &mut self.groups {
            group.tab_frost.remove(output);
        }
    }
}
