//! The Ocean overview's query chip: one line in the screencast picker's
//! label style (panel fill, hairline, text colour, font and 8 px corner
//! radius), centred near the top of the output. The text is drawn once per
//! text and scale.

use smithay::backend::renderer::gles::GlesRenderer;

use super::region_overlay::{chip_element, draw_label, Label, CAPTION_TOP};
use crate::backend::udev::OutputRenderElements;

#[derive(Default)]
pub(crate) struct OverviewChip {
    label: Option<Label>,
}

impl OverviewChip {
    /// The chip for `text` on an output of logical `size` and scale `k`.
    pub(crate) fn element(
        &mut self,
        renderer: &mut GlesRenderer,
        size: (i32, i32),
        k: f64,
        text: &str,
    ) -> Option<OutputRenderElements> {
        if !self.label.as_ref().is_some_and(|label| label.is(text, k)) {
            self.label = Some(draw_label(text.to_string(), k));
        }
        let label = self.label.as_ref()?;
        let (w, h) = label.size();
        let x = ((size.0 - w) / 2).max(0);
        let y = CAPTION_TOP.min((size.1 - h).max(0));
        chip_element(renderer, label, k, (x, y))
    }
}
