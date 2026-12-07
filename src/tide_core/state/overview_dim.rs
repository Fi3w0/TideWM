//! The flat dim behind the overview's rows.

use std::time::Instant;

use smithay::{
    backend::renderer::element::{
        solid::{SolidColorBuffer, SolidColorRenderElement},
        Kind,
    },
    output::Output,
    utils::Scale,
};

use super::Tide;
use crate::backend::udev::OutputRenderElements;

impl Tide {
    /// A black fill over the wallpaper and behind the cards. It fades in with
    /// the zoom, so a half-open overview is half dimmed.
    pub(super) fn overview_dim_element(&mut self, output: &Output) -> Option<OutputRenderElements> {
        let amount = self.config.overview.dim;
        if amount <= 0.0 || !self.live_overview_owns(output) {
            return None;
        }
        let size = self.space.output_geometry(output)?.size;
        let scale = output.current_scale().fractional_scale();
        let overview = self.live_overview.as_mut()?;
        let progress = overview.progress(Instant::now()).clamp(0.0, 1.0) as f32;
        let buffer = overview
            .dim
            .get_or_insert_with(|| SolidColorBuffer::new((0, 0), [0.0, 0.0, 0.0, 1.0]));
        buffer.update(size, [0.0, 0.0, 0.0, 1.0]);
        Some(OutputRenderElements::Dim(
            SolidColorRenderElement::from_buffer(
                buffer,
                (0, 0),
                Scale::from(scale),
                amount * progress,
                Kind::Unspecified,
            ),
        ))
    }
}
