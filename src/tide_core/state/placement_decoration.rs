//! Border and shadow elements for one placed window.
//!
//! Both follow the placement's `decoration_scale`, so a window drawn smaller
//! than its real size (an overview card) keeps a border and shadow in the
//! same proportion instead of full-size decoration around a small window.
//!
//! A placement with a `clip` (a card in a clipped Scroll row) gets the same
//! border and shadow as any other card, cropped to the clip. The corners on a
//! side the clip cuts are squared first, so the cut is a clean straight edge.

use smithay::{
    backend::renderer::{element::utils::CropRenderElement, gles::GlesPixelProgram},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Physical, Point, Rectangle, Scale},
};

use super::{KeyboardFocusTarget, Tide};
use crate::backend::udev::OutputRenderElements;

impl Tide {
    /// The placement's clip as an output-local physical rectangle, the space
    /// `CropRenderElement` crops in. `None` when the placement is not clipped.
    pub(super) fn placement_crop(
        &self,
        output: &Output,
        placement: &crate::placement::PlacedWindow,
    ) -> Option<Rectangle<i32, Physical>> {
        let clip = placement.clip?;
        let output_geo = self.space.output_geometry(output)?;
        let scale = output.current_scale().fractional_scale();
        Some(
            Rectangle::new(clip.loc - output_geo.loc, clip.size).to_physical_precise_round(scale),
        )
    }

    pub(super) fn window_border_element(
        &self,
        output: &Output,
        placement: &crate::placement::PlacedWindow,
        surface: &WlSurface,
        program: GlesPixelProgram,
        visual: crate::window_animation::VisualSample,
    ) -> Option<OutputRenderElements> {
        let window = &placement.window;
        let floating = placement.is_floating();
        let fullscreen = placement.is_fullscreen();
        let mut border = self.border_config_for_surface(surface);
        // A scaled placement (an overview card) keeps its border in
        // proportion with the window.
        if !crate::config::decoration_scale::is_identity(placement.decoration_scale) {
            border = border.scaled(placement.decoration_scale);
        }
        border = self.card_border_config(border, placement);
        border.opacity *= visual.opacity;
        border.inactive_opacity *= visual.opacity;
        border.urgent_opacity *= visual.opacity;
        // A smart-tiling drag's current swap target borrows the active
        // border as a magnet-style highlight -- no real focus change, no
        // new render element, just the existing per-window border reused
        // for a different reason while the drag hint names this surface.
        let focused = self.card_border_focus(placement).unwrap_or_else(|| {
            matches!(
                &self.input.keyboard_focus,
                KeyboardFocusTarget::Window(focused) if focused == surface
            ) || self.spatial.ocean.drag_hint() == Some(surface)
        });
        let urgent = self.urgent.contains(surface);
        if !border.enabled
            || border.width <= 0.0
            || (!focused && !urgent && !border.inactive_enabled)
            || (border.floating_only && !floating)
            || (fullscreen && !border.fullscreen)
        {
            return None;
        }
        let output_geo = self.space.output_geometry(output)?;
        let output_scale = output.current_scale().fractional_scale();
        let visual_offset = Point::from((
            visual.offset.x.round() as i32,
            visual.offset.y.round() as i32,
        ));
        let visual_size = visual.rounded_size_or(window.geometry().size);
        let logical_rect = Rectangle::new(
            placement.rect.loc - output_geo.loc + visual_offset,
            visual_size,
        );
        let physical_rect = logical_rect.to_physical_precise_round(output_scale);
        let mut rounding = self.rounding_config_for_surface(surface);
        if !crate::config::decoration_scale::is_identity(placement.decoration_scale) {
            rounding = rounding.scaled(placement.decoration_scale);
        }
        if !rounding.enabled {
            rounding.radii = [0.0; 4];
        }
        rounding.radii = placement.cut().square_cut_corners(rounding.radii);
        let id = smithay::backend::renderer::element::Id::from(surface);
        let element = crate::decoration::BorderElement::new(
            &id,
            physical_rect,
            output_scale,
            program,
            &rounding,
            &border,
            focused,
            urgent,
            self.border_time_secs(&border),
        );
        match self.placement_crop(output, placement) {
            None => Some(OutputRenderElements::Border(element)),
            Some(crop) => {
                CropRenderElement::from_element(element, Scale::from(output_scale), crop)
                    .map(OutputRenderElements::CroppedBorder)
            }
        }
    }

    pub(super) fn window_shadow_element(
        &self,
        output: &Output,
        placement: &crate::placement::PlacedWindow,
        surface: &WlSurface,
        program: GlesPixelProgram,
        visual: crate::window_animation::VisualSample,
    ) -> Option<OutputRenderElements> {
        let window = &placement.window;
        let floating = placement.is_floating();
        let fullscreen = placement.is_fullscreen();
        let mut config = self.shadow_config_for_surface(surface);
        config.opacity *= visual.opacity;
        config.inactive_opacity *= visual.opacity;
        config.urgent_opacity *= visual.opacity;
        if config.corner_radius == 0.0 {
            let rounding = self.rounding_config_for_surface(surface);
            if rounding.enabled {
                config.corner_radius = rounding.radii[0];
            }
        }
        if !crate::config::decoration_scale::is_identity(placement.decoration_scale) {
            config = config.scaled(placement.decoration_scale);
        }
        if !config.enabled
            || (config.floating_only && !floating)
            || (fullscreen && !config.fullscreen)
        {
            return None;
        }

        let output_geo = self.space.output_geometry(output)?;
        let output_scale = output.current_scale().fractional_scale();
        let visual_offset = Point::from((
            visual.offset.x.round() as i32,
            visual.offset.y.round() as i32,
        ));
        let visual_size = visual.rounded_size_or(window.geometry().size);
        let logical_rect = Rectangle::new(
            placement.rect.loc - output_geo.loc + visual_offset,
            visual_size,
        );
        let physical_rect = logical_rect.to_physical_precise_round(output_scale);
        let focused = matches!(
            &self.input.keyboard_focus,
            KeyboardFocusTarget::Window(focused) if focused == surface
        );
        let urgent = self.urgent.contains(surface);
        let id = crate::shadow::shadow_id(surface, &config, focused, urgent);
        let element = crate::shadow::ShadowElement::new(
            id,
            physical_rect,
            output_scale,
            program,
            config,
            focused,
            urgent,
        );
        match self.placement_crop(output, placement) {
            None => Some(OutputRenderElements::Shadow(element)),
            Some(crop) => {
                CropRenderElement::from_element(element, Scale::from(output_scale), crop)
                    .map(OutputRenderElements::CroppedShadow)
            }
        }
    }
}
