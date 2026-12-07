//! Border and shadow elements for one placed window.
//!
//! Both follow the placement's `decoration_scale`, so a window drawn smaller
//! than its real size (an overview card) keeps a border and shadow in the
//! same proportion instead of full-size decoration around a small window.

use smithay::{
    backend::renderer::gles::GlesPixelProgram,
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Point, Rectangle},
};

use super::{KeyboardFocusTarget, Tide};

impl Tide {
    pub(super) fn window_border_element(
        &self,
        output: &Output,
        placement: &crate::placement::PlacedWindow,
        surface: &WlSurface,
        program: GlesPixelProgram,
        visual: crate::window_animation::VisualSample,
    ) -> Option<crate::decoration::BorderElement> {
        // A card cut to its row has no whole edge to put a border on.
        if placement.clip.is_some() {
            return None;
        }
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
        let id = smithay::backend::renderer::element::Id::from(surface);
        Some(crate::decoration::BorderElement::new(
            &id,
            physical_rect,
            output_scale,
            program,
            &rounding,
            &border,
            focused,
            urgent,
            self.border_time_secs(&border),
        ))
    }

    pub(super) fn window_shadow_element(
        &self,
        output: &Output,
        placement: &crate::placement::PlacedWindow,
        surface: &WlSurface,
        program: GlesPixelProgram,
        visual: crate::window_animation::VisualSample,
    ) -> Option<crate::shadow::ShadowElement> {
        if placement.clip.is_some() {
            return None;
        }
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
        Some(crate::shadow::ShadowElement::new(
            id,
            physical_rect,
            output_scale,
            program,
            config,
            focused,
            urgent,
        ))
    }
}
