//! The Ocean overview's query chip, drawn above the windows.

use smithay::{backend::renderer::gles::GlesRenderer, output::Output};

use super::Tide;
use crate::backend::udev::OutputRenderElements;

impl Tide {
    /// The chip showing what was typed, on the overview's output. Like the
    /// other compositor-drawn modal UI it is not in screen captures.
    pub(crate) fn ocean_overview_chip_elements(
        &mut self,
        output: &Output,
        renderer: &mut GlesRenderer,
    ) -> Vec<OutputRenderElements> {
        if !self.ocean_overview_owns(output) {
            return Vec::new();
        }
        let Some(size) = self.space.output_geometry(output).map(|geo| geo.size) else {
            return Vec::new();
        };
        let Some(overview) = self.ocean_overview.as_ref() else {
            return Vec::new();
        };
        let text = overview.chip_text(overview.matching.len());
        self.ocean_overview_chip
            .element(
                renderer,
                (size.w, size.h),
                output.current_scale().fractional_scale(),
                &text,
            )
            .into_iter()
            .collect()
    }
}
