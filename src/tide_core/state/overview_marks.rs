//! The pin mark: a small dot in the corner of a card whose window is pinned.
//!
//! A pinned window follows the user through every workspace, so the overview
//! draws it once, in the current row. The dot says why it is there and not in
//! its own row. It is three solid fills stacked into a rounded square, so it
//! needs no texture and no shader.

use smithay::{
    backend::renderer::element::{
        solid::{SolidColorBuffer, SolidColorRenderElement},
        Kind,
    },
    output::Output,
    utils::{Logical, Point, Rectangle, Scale, Size},
};

use super::Tide;
use crate::{backend::udev::OutputRenderElements, placement::PlacedWindow};

/// Side of the mark and its distance from the card's top-right corner, in
/// logical pixels. Chrome-sized, so it does not shrink with the zoom.
const MARK: i32 = 8;
const INSET: i32 = 6;
/// The three fills: `(x, y, width, height)` inside the mark's square.
const PARTS: [(i32, i32, i32, i32); 3] = [(2, 0, 4, 2), (0, 2, 8, 4), (2, 6, 4, 2)];

impl Tide {
    /// Pin marks for every pinned card in `placements`, frontmost first.
    pub(super) fn overview_pin_marks(
        &mut self,
        output: &Output,
        placements: &[PlacedWindow],
    ) -> Vec<OutputRenderElements> {
        if !self.live_overview_owns(output) {
            return Vec::new();
        }
        let Some(output_geo) = self.space.output_geometry(output) else {
            return Vec::new();
        };
        let scale = Scale::from(output.current_scale().fractional_scale());
        let mut color = self.config.border.active_from;
        color[3] = 1.0;
        let Some(overview) = self.live_overview.as_mut() else {
            return Vec::new();
        };
        let marked: Vec<Rectangle<i32, Logical>> = placements
            .iter()
            .filter(|placement| placement.pin_mark)
            .map(|placement| {
                placement
                    .clip
                    .and_then(|clip| clip.intersection(placement.rect))
                    .unwrap_or(placement.rect)
            })
            .collect();
        let needed = marked.len() * PARTS.len();
        overview
            .pin_buffers
            .resize_with(needed.max(overview.pin_buffers.len()), || {
                SolidColorBuffer::new((0, 0), color)
            });
        let mut elements = Vec::with_capacity(needed);
        for (card, rect) in marked.iter().enumerate() {
            let corner: Point<i32, Logical> = Point::from((
                rect.loc.x + rect.size.w - INSET - MARK - output_geo.loc.x,
                rect.loc.y + INSET - output_geo.loc.y,
            ));
            for (part, (x, y, w, h)) in PARTS.iter().enumerate() {
                let buffer = &mut overview.pin_buffers[card * PARTS.len() + part];
                buffer.update(Size::from((*w, *h)), color);
                let at: Point<i32, Logical> = corner + Point::from((*x, *y));
                elements.push(OutputRenderElements::Dim(
                    SolidColorRenderElement::from_buffer(
                        buffer,
                        at.to_physical_precise_round(scale),
                        scale,
                        1.0,
                        Kind::Unspecified,
                    ),
                ));
            }
        }
        elements
    }
}
