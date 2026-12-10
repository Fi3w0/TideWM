//! A window's own surface tree as render elements.

use smithay::{
    backend::renderer::{
        element::{
            surface::render_elements_from_surface_tree,
            utils::{CropRenderElement, RescaleRenderElement},
            Kind,
        },
        gles::{GlesRenderer, GlesTexProgram},
    },
    desktop::{space::SpaceRenderElements, PopupManager, Window},
    output::Output,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle, Scale, Size},
};

use super::Tide;

impl Tide {
    /// Popups remain unclipped above compositor decoration; only the
    /// toplevel's own surface/subsurface tree is rounded, and only it is
    /// cropped to a Classic tile it draws past (`PlacedWindow::tile`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn window_surface_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        window: &Window,
        surface: &WlSurface,
        render_location: Point<i32, Logical>,
        visual: crate::window_animation::VisualSample,
        alpha: f32,
        rounded_program: Option<GlesTexProgram>,
        floating: bool,
        fullscreen: bool,
        decoration_scale: f64,
        placement: &crate::placement::PlacedWindow,
    ) -> (
        Vec<crate::backend::udev::OutputRenderElements>,
        Vec<crate::backend::udev::OutputRenderElements>,
    ) {
        let output_scale = output.current_scale().fractional_scale();
        let scale = Scale::from(output_scale);
        let physical_location = render_location.to_physical_precise_round(output_scale);
        let natural_size = window.geometry().size;
        let visual_size = visual.rounded_size_or(natural_size);
        let resize_scale = Scale::from((
            visual_size.w as f64 / natural_size.w.max(1) as f64,
            visual_size.h as f64 / natural_size.h.max(1) as f64,
        ));
        let resize_active =
            (resize_scale.x - 1.0).abs() > 0.0001 || (resize_scale.y - 1.0).abs() > 0.0001;
        let physical_anchor =
            (render_location + window.geometry().loc).to_physical_precise_round(output_scale);
        let mut popups = Vec::new();
        for (popup, popup_offset) in PopupManager::popups_for_surface(surface) {
            let offset = (window.geometry().loc + popup_offset - popup.geometry().loc)
                .to_physical_precise_round(scale);
            for element in render_elements_from_surface_tree(
                renderer,
                popup.wl_surface(),
                physical_location + offset,
                scale,
                alpha,
                Kind::Unspecified,
            ) {
                if resize_active {
                    popups.push(crate::backend::udev::OutputRenderElements::AnimatedSurface(
                        RescaleRenderElement::from_element(element, physical_anchor, resize_scale),
                    ));
                } else {
                    popups.push(crate::backend::udev::OutputRenderElements::Space(
                        SpaceRenderElements::Surface(element),
                    ));
                }
            }
        }

        let mut rounding = self.rounding_config_for_surface(surface);
        if !crate::config::decoration_scale::is_identity(decoration_scale) {
            rounding = rounding.scaled(decoration_scale);
        }
        // A card cut to its row keeps its own rounding on the sides the row
        // leaves alone; the cut sides are squared so the cut stays straight.
        rounding.radii = placement.cut().square_cut_corners(rounding.radii);
        let clip = self.rounding_applies(&rounding, floating, fullscreen);
        let origin = render_location + window.geometry().loc;
        // A client drawn larger than its Classic tile is cut to the tile and
        // rounded at the tile's corners. The cut only happens with no resize
        // animation running, so the content is not rescaled here.
        let tile_crop = placement.tile_crop(visual.size, origin, output_scale);
        let shown_size = if tile_crop.is_some() {
            placement.frame_size(visual.size)
        } else {
            natural_size
        };
        let physical_rect =
            Rectangle::new(origin, shown_size).to_physical_precise_round(output_scale);
        let radii = rounding.radii.map(|radius| radius * output_scale as f32);
        let raw_main = render_elements_from_surface_tree(
            renderer,
            surface,
            physical_location,
            scale,
            alpha,
            Kind::Unspecified,
        );
        let cascade = self
            .render
            .motion
            .cascade_window_animations
            .get(surface)
            .map(crate::cascade_transition::CascadeTransition::sample);
        let retain_close_snapshot = (self.config.animations.enabled
            && self.config.animations.close.enabled)
            || (self.cascade_liquid_applies(surface)
                && self.config.cascade.drain != crate::config::CascadeLiquidPreset::None);
        if retain_close_snapshot {
            if let Some(snapshot) = crate::window_animation::WindowFrameSnapshot::capture(
                output.name(),
                physical_anchor,
                physical_rect,
                scale,
                resize_scale,
                &raw_main,
            ) {
                self.render
                    .gpu
                    .window_frame_snapshots
                    .insert(surface.clone(), snapshot);
            }
        }
        // An overview card cut to its row, a tile cut to its tile:
        // output-local physical pixels.
        let crop = match (self.placement_crop(output, placement), tile_crop) {
            (Some(row), Some(tile)) => Some(
                row.intersection(tile)
                    .unwrap_or(Rectangle::new(row.loc, Size::default())),
            ),
            (row, tile) => row.or(tile),
        };
        let mut main = Vec::with_capacity(raw_main.len());
        let saturation = self.depth_saturation(surface);
        let desaturate = saturation < 1.0;
        for element in raw_main {
            let surface_id = smithay::backend::renderer::element::Element::id(&element).clone();
            if let (true, Some(program)) = (
                clip || cascade.is_some() || desaturate,
                rounded_program.clone(),
            ) {
                let rounded = crate::decoration::RoundedSurfaceElement::new(
                    element,
                    program,
                    physical_rect,
                    if clip { radii } else { [0.0; 4] },
                    rounding.power,
                    rounding.antialias * output_scale as f32,
                    scale,
                    cascade,
                )
                .with_saturation(saturation);
                if let Some(crop) = crop {
                    if let Some(cropped) = CropRenderElement::from_element(
                        RescaleRenderElement::from_element(rounded, physical_anchor, resize_scale),
                        scale,
                        crop,
                    ) {
                        main.push(
                            crate::backend::udev::OutputRenderElements::CroppedRoundedSurface(
                                crate::backend::presentation::SurfaceRenderIdentity::new(
                                    cropped, surface_id,
                                ),
                            ),
                        );
                    }
                } else if resize_active {
                    main.push(
                        crate::backend::udev::OutputRenderElements::AnimatedRoundedSurface(
                            crate::backend::presentation::SurfaceRenderIdentity::new(
                                RescaleRenderElement::from_element(
                                    rounded,
                                    physical_anchor,
                                    resize_scale,
                                ),
                                surface_id,
                            ),
                        ),
                    );
                } else {
                    main.push(crate::backend::udev::OutputRenderElements::RoundedSurface(
                        crate::backend::presentation::SurfaceRenderIdentity::new(
                            rounded, surface_id,
                        ),
                    ));
                }
            } else if let Some(crop) = crop {
                if let Some(cropped) = CropRenderElement::from_element(
                    RescaleRenderElement::from_element(element, physical_anchor, resize_scale),
                    scale,
                    crop,
                ) {
                    main.push(crate::backend::udev::OutputRenderElements::CroppedSurface(
                        cropped,
                    ));
                }
            } else if resize_active {
                main.push(crate::backend::udev::OutputRenderElements::AnimatedSurface(
                    RescaleRenderElement::from_element(element, physical_anchor, resize_scale),
                ));
            } else {
                main.push(crate::backend::udev::OutputRenderElements::Space(
                    SpaceRenderElements::Surface(element),
                ));
            }
        }
        (popups, main)
    }
}
