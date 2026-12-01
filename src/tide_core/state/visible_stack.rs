//! What is drawn at one point of an output, front to back.
//!
//! Hit testing (`focus.rs`) answers where input goes and follows input
//! regions; this follows what the frame shows instead. The order mirrors
//! `desktop_render_elements`: fullscreen windows, the Overlay and Top layers
//! (with `layer_rule` z-order), the other windows, then the Bottom and
//! Background layers. Unmapped layer surfaces are not drawn and are left
//! out. The walk stops at the first surface that is opaque at the point,
//! because nothing behind it reaches that pixel.

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::layer_map_for_output,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point},
    wayland::shell::wlr_layer::Layer as WlrLayer,
};

use super::Tide;

/// One surface drawn at the point.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum VisibleSurface {
    /// A window, by its toplevel surface.
    Window(WlSurface),
    /// A layer surface, by its namespace.
    Layer(String),
}

impl Tide {
    /// The surfaces drawn at global logical `pos` on `output`, front to
    /// back, ending at the first one that fully covers the point.
    pub(crate) fn visible_stack_at(
        &self,
        output: &Output,
        pos: Point<f64, Logical>,
    ) -> Vec<VisibleSurface> {
        let placements = self.render_placements(output).unwrap_or_default();
        let (fullscreen, windows): (Vec<_>, Vec<_>) = placements
            .iter()
            .partition(|placement| placement.is_fullscreen());
        let mut stack = Vec::new();
        if self.push_windows(&mut stack, &fullscreen, pos)
            || self.push_layers(&mut stack, output, pos, &[WlrLayer::Overlay, WlrLayer::Top])
            || self.push_windows(&mut stack, &windows, pos)
        {
            return stack;
        }
        self.push_layers(
            &mut stack,
            output,
            pos,
            &[WlrLayer::Bottom, WlrLayer::Background],
        );
        stack
    }

    /// Adds the windows under `pos`; true once one of them is opaque there.
    fn push_windows(
        &self,
        stack: &mut Vec<VisibleSurface>,
        placements: &[&crate::placement::PlacedWindow],
        pos: Point<f64, Logical>,
    ) -> bool {
        for placement in placements {
            let Some(surface) = placement.surface() else {
                continue;
            };
            let Some((local, view)) = self.placement_local_point(placement, pos) else {
                continue;
            };
            stack.push(VisibleSurface::Window(surface.clone()));
            let view_scale = view.map_or(1.0, |(_, scale)| scale);
            if self.window_opaque_at(placement, surface, local, view_scale) {
                return true;
            }
        }
        false
    }

    /// Whether the window's own pixel at root-surface-local `local` hides
    /// everything behind it: drawn at full opacity, outside a clipped
    /// corner, with no custom effect, and inside the opaque region the
    /// client declared (or a buffer without alpha).
    fn window_opaque_at(
        &self,
        placement: &crate::placement::PlacedWindow,
        surface: &WlSurface,
        local: Point<f64, Logical>,
        view_scale: f64,
    ) -> bool {
        let alpha = self.window_render_alpha_for(surface, placement.is_fullscreen())
            * self.placement_visual_sample(placement).opacity;
        if alpha < 1.0
            || self
                .render
                .gpu
                .custom_shader_instances
                .contains_key(surface)
        {
            return false;
        }
        let rounding = self.rounding_config_for_surface(surface);
        if self.rounding_applies(
            &rounding,
            placement.is_floating(),
            placement.is_fullscreen(),
        ) {
            let geometry = placement.window.geometry().to_f64();
            let radius = rounding.radii.iter().copied().fold(0.0_f32, f32::max);
            // Radii are logical pixels of the drawn window; zoomed out, the
            // same corner covers more of the surface.
            let radius = f64::from(radius) / view_scale.clamp(0.05, 1.0);
            let x = local.x - geometry.loc.x;
            let y = local.y - geometry.loc.y;
            let near_x = x < radius || x >= geometry.size.w - radius;
            let near_y = y < radius || y >= geometry.size.h - radius;
            if near_x && near_y {
                return false;
            }
        }
        surface_opaque_at(surface, local)
    }

    /// Adds the mapped layer surfaces under `pos` on `kinds`, front to
    /// back; true once one of them is opaque there.
    fn push_layers(
        &self,
        stack: &mut Vec<VisibleSurface>,
        output: &Output,
        pos: Point<f64, Logical>,
        kinds: &[WlrLayer],
    ) -> bool {
        let Some(output_geo) = self.space.output_geometry(output) else {
            return false;
        };
        let map = layer_map_for_output(output);
        for kind in kinds {
            // Same order as the render: natural stacking, then z_order.
            let mut layers: Vec<_> = map.layers_on(*kind).rev().collect();
            layers.sort_by_key(|layer| {
                std::cmp::Reverse(self.config.layer_z_order(layer.namespace()).unwrap_or(0))
            });
            for layer in layers {
                if self.unmapped_layer_surfaces.contains(layer.wl_surface()) {
                    continue;
                }
                let Some(geometry) = map.layer_geometry(layer) else {
                    continue;
                };
                let local = pos - (output_geo.loc + geometry.loc).to_f64();
                if !layer.bbox_with_popups().to_f64().contains(local) {
                    continue;
                }
                stack.push(VisibleSurface::Layer(layer.namespace().to_string()));
                if surface_opaque_at(layer.wl_surface(), local) {
                    return true;
                }
            }
        }
        false
    }
}

/// Whether `surface`'s committed opaque region covers surface-local
/// `local`. Smithay counts the whole surface as opaque when its buffer has
/// no alpha channel.
fn surface_opaque_at(surface: &WlSurface, local: Point<f64, Logical>) -> bool {
    with_renderer_surface_state(surface, |state| {
        state
            .opaque_regions()
            .is_some_and(|regions| regions.iter().any(|region| region.to_f64().contains(local)))
    })
    .unwrap_or(false)
}
