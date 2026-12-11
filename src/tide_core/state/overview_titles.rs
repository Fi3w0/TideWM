//! The title under each spread card.
//!
//! One line of small text, centred under the card, drawn above the windows.
//! The lines are rasterised by `visual::overview_title` and kept in the
//! session's `TitleCache`, so a title is drawn again only when the title or
//! the card's width changes. While the cards zoom their width changes every
//! frame, so the width is taken in steps (`WIDTH_STEP`, rounded down: a title
//! never runs wider than its card), and the lines fade in with the last half
//! of the zoom.

use std::time::Instant;

use smithay::{
    backend::renderer::{
        element::{memory::MemoryRenderBufferRenderElement, Kind},
        gles::GlesRenderer,
    },
    output::Output,
    utils::{Physical, Point, Rectangle, Size},
};

use super::Tide;
use crate::{
    backend::udev::OutputRenderElements,
    config::OverviewMode,
    overview_title::{TITLE_GAP, TITLE_HEIGHT},
    placement::PlacedWindow,
};

/// Titles are rasterised for widths in multiples of this many pixels.
const WIDTH_STEP: i32 = 16;
/// A card narrower than this gets no title.
const MIN_CARD_WIDTH: i32 = 24;
/// Titles come from clients: only this many bytes are looked at.
const MAX_TITLE_BYTES: usize = 1024;
/// A title never fades below this, however dim its card is.
const MIN_ALPHA: f32 = 0.4;

impl Tide {
    /// The title lines for the spread's `placements`, frontmost first.
    pub(crate) fn overview_title_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        placements: &[PlacedWindow],
    ) -> Vec<OutputRenderElements> {
        if !self.config.overview.spread_titles || !self.live_overview_owns(output) {
            return Vec::new();
        }
        let Some(output_geo) = self.space.output_geometry(output) else {
            return Vec::new();
        };
        let color = crate::ui_theme::UiTheme::from_config(&self.config).text;
        let scale = output.current_scale().fractional_scale();
        let Some(overview) = self.live_overview.as_mut() else {
            return Vec::new();
        };
        if overview.mode != OverviewMode::Spread {
            return Vec::new();
        }
        let progress = overview.progress(Instant::now());
        let fade_in = (((progress - 0.5) * 2.0).clamp(0.0, 1.0)) as f32;
        let mut elements = Vec::with_capacity(placements.len());
        let mut shown = Vec::with_capacity(placements.len());
        for placement in placements {
            let Some(surface) = placement.surface() else {
                continue;
            };
            shown.push(surface.clone());
            let rect = placement.rect;
            if fade_in <= 0.0 || rect.size.w < MIN_CARD_WIDTH {
                continue;
            }
            let width = rect.size.w / WIDTH_STEP * WIDTH_STEP;
            let title = crate::text::bounded_text(
                &crate::tab_strip::window_title(surface),
                MAX_TITLE_BYTES,
            );
            let Some((buffer, pixel_w, pixel_h)) =
                overview.titles.line(surface, &title, width, scale, color)
            else {
                continue;
            };
            let at = Point::<f64, Physical>::from((
                (f64::from(rect.loc.x - output_geo.loc.x + (rect.size.w - width) / 2) * scale)
                    .round(),
                (f64::from(rect.loc.y - output_geo.loc.y + rect.size.h + TITLE_GAP) * scale)
                    .round(),
            ));
            let alpha = fade_in * (1.0 - placement.dim).clamp(MIN_ALPHA, 1.0);
            if let Ok(element) = MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                at,
                buffer,
                Some(alpha),
                Some(Rectangle::from_size(
                    (f64::from(pixel_w), f64::from(pixel_h)).into(),
                )),
                Some(Size::from((width, TITLE_HEIGHT))),
                Kind::Unspecified,
            ) {
                elements.push(OutputRenderElements::Composited(element));
            }
        }
        overview.titles.retain(|surface| shown.contains(surface));
        elements
    }
}
