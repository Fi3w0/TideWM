//! Frost and custom-effect layers for layer-shell surfaces, drawn from the
//! per-layer backdrop capture (`capture_layer_backdrops`). Moved out of
//! `effects.rs`; clients that ask for blur through `ext-background-effect-v1`
//! join the same path (see `background_effect.rs`).

use std::collections::HashMap;

use smithay::{
    backend::renderer::gles::GlesRenderer,
    desktop::layer_map_for_output,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Physical, Rectangle},
};

use super::Tide;
use crate::backend::background_blur::{layer_blur_element, BlurRounding};

impl Tide {
    /// The layer-shell analog of `glass_layer_elements`, much smaller:
    /// layers have no water mode, no per-window opacity/rounding to fold
    /// in, and no rule-scoped frost override -- just the global `frost { }`
    /// block, matching how Hyprland's own `layerrule = blur` has no
    /// per-namespace strength knob either. Callers merge the result into
    /// the same `glass_layers` map already threaded through
    /// `desktop_render_elements` for windows -- disjoint `WlSurface` keys,
    /// so a plain `HashMap::extend` is enough, no new parameter needed
    /// anywhere in that call chain.
    #[allow(clippy::mutable_key_type)]
    pub(crate) fn layer_glass_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
    ) -> HashMap<WlSurface, Vec<crate::backend::udev::OutputRenderElements>> {
        let mut result = HashMap::new();
        let output_scale = output.current_scale().fractional_scale();
        let frost_enabled = self.config.frost.enabled;
        // Surface, physical rect, `ignore_alpha` threshold, rule blur, and a
        // client `ext-background-effect-v1` request (only when no rule blurs).
        type LayerEffect = (WlSurface, Rectangle<i32, Physical>, Option<f32>, bool, bool);
        let eligible: Vec<LayerEffect> = {
            let layer_map = layer_map_for_output(output);
            layer_map
                .layers()
                .filter(|layer| !self.unmapped_layer_surfaces.contains(layer.wl_surface()))
                .filter_map(|layer| {
                    let blur = frost_enabled && self.config.layer_blur(layer.namespace());
                    let client = !blur && self.layer_background_blur(layer.wl_surface());
                    if !blur && !client && !self.custom_shader_drawable(layer.wl_surface()) {
                        return None;
                    }
                    let geometry = layer_map.layer_geometry(layer)?;
                    Some((
                        layer.wl_surface().clone(),
                        geometry.to_physical_precise_round(output_scale),
                        self.config.layer_ignore_alpha(layer.namespace()),
                        blur,
                        client,
                    ))
                })
                .collect()
        };
        if eligible.is_empty() {
            return result;
        }
        let frost = self.config.frost.clone();
        let scale = output_scale as f32;
        let corner_radii = [frost.corner_radius * scale; 4];
        let rounding_power = 2.0;
        let corner_softness = frost.corner_softness * scale;
        for (surface, physical_rect, ignore_alpha, blur, client) in eligible {
            let Some(capture) = self.render.gpu.backdrop_textures.get(&surface) else {
                continue;
            };
            let (id, version, texture) =
                (capture.id.clone(), capture.version, capture.texture.clone());
            let alpha_mask = ignore_alpha.and_then(|threshold| {
                self.render
                    .gpu
                    .layer_alpha_masks
                    .get(&surface)
                    .map(|mask| (mask.texture.clone(), mask.version, threshold))
            });
            // A layer's own effect replaces its frost; without a program yet
            // it falls back to frost if its rule also blurs.
            if let Some(element) = self.custom_shader_last_stage(
                renderer,
                &surface,
                (id.clone(), version, &texture),
                physical_rect,
                None,
                alpha_mask.as_ref(),
            ) {
                result.entry(surface).or_insert_with(Vec::new).push(
                    crate::backend::udev::OutputRenderElements::CustomShader(element),
                );
                continue;
            }
            if client {
                if let Some(element) =
                    self.layer_background_blur_element(renderer, output, &surface, physical_rect)
                {
                    result.entry(surface).or_insert_with(Vec::new).push(element);
                }
                continue;
            }
            if !blur {
                continue;
            }
            let rounding = BlurRounding {
                radii: corner_radii,
                power: rounding_power,
                softness: corner_softness,
            };
            if let Some(element) = layer_blur_element(
                renderer,
                &mut self.render.gpu.frost_glass_program,
                (id, version, texture),
                physical_rect,
                frost.clone(),
                &rounding,
                alpha_mask,
            ) {
                result.entry(surface).or_insert_with(Vec::new).push(element);
            }
        }
        result
    }
}
