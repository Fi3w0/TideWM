//! Draws the region drag: a dim over every output with a clear hole where
//! the rectangle is, an outline around it, and a small label with its
//! logical size and its stream's pixels next to it.
//!
//! The look is the screencast picker's: the same dim, the same 2 px
//! selection ring in the panel's text colour, and the label is a small
//! panel-coloured chip with the panel's hairline, font and corner radius.
//! `region_picker { }` sets the dim, the outline and whether the label
//! shows. The dim and outline are solid colour elements placed on whole
//! physical pixels, so the hole has no seams at fractional scales; the
//! label is CPU drawn once per text and scale.

use std::collections::HashMap;

use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            element::{
                memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
                solid::{SolidColorBuffer, SolidColorRenderElement},
                Kind,
            },
            gles::GlesRenderer,
        },
    },
    utils::{Logical, Rectangle, Size, Transform},
};

use crate::{backend::udev::OutputRenderElements, config::RegionPickerConfig};

/// The picker panel's fill, hairline and text (`source_picker::draw`).
const PANEL: [f32; 4] = [
    0x17 as f32 / 255.0,
    0x17 as f32 / 255.0,
    0x17 as f32 / 255.0,
    1.0,
];
const LINE: [f32; 4] = [
    0x26 as f32 / 255.0,
    0x26 as f32 / 255.0,
    0x26 as f32 / 255.0,
    1.0,
];
const TEXT: [f32; 4] = [
    0xed as f32 / 255.0,
    0xed as f32 / 255.0,
    0xed as f32 / 255.0,
    1.0,
];
/// The picker's label size and its small corner radius.
const LABEL_TEXT: f32 = 13.0;
const LABEL_H: i32 = 26;
const LABEL_PAD: i32 = 10;
const LABEL_RADIUS: f32 = 8.0;
/// Gap between the rectangle and its label.
const LABEL_GAP: i32 = 8;
/// Distance from the top of the output to the requester's chip.
pub(super) const CAPTION_TOP: i32 = 28;
/// Widest label text kept, in logical pixels.
const LABEL_MAX_TEXT: i32 = 320;

/// What one output shows of the drag.
pub(crate) struct RegionView {
    pub(crate) output: String,
    /// The output's logical size.
    pub(crate) size: (i32, i32),
    pub(crate) scale: f64,
    /// The rectangle, output local, when it is on this output.
    pub(crate) selection: Option<Rectangle<i32, Logical>>,
    /// Its size in the pixels a capture of it would have, as the picked
    /// region's stream gets them.
    pub(crate) stream: Option<(i32, i32)>,
    /// A line naming who asked for the pick, shown at the top of the
    /// output, for a request from a sandboxed app.
    pub(crate) caption: Option<String>,
}

/// The label's text: the logical size, then the stream's pixels.
/// `464 × 288 (580 × 360 px)`.
fn label_text(logical: Size<i32, Logical>, stream: Option<(i32, i32)>) -> String {
    match stream {
        Some((w, h)) => format!("{} \u{d7} {} ({w} \u{d7} {h} px)", logical.w, logical.h),
        None => format!("{} \u{d7} {}", logical.w, logical.h),
    }
}

/// The label drawn for one text at one scale.
pub(super) struct Label {
    text: String,
    scale: f64,
    size: (i32, i32),
    /// The buffer's size in pixels.
    pixels: (i32, i32),
    buffer: MemoryRenderBuffer,
}

impl Label {
    /// Whether this label is the one for `text` at scale `k`.
    pub(super) fn is(&self, text: &str, k: f64) -> bool {
        self.text == text && self.scale == k
    }

    /// The label's logical size.
    pub(super) fn size(&self) -> (i32, i32) {
        self.size
    }
}

/// Buffers kept across frames, so damage tracking sees the same elements.
#[derive(Default)]
pub(crate) struct RegionOverlay {
    /// The dim around the hole on each output: above, below, left, right.
    dims: HashMap<String, [SolidColorBuffer; 4]>,
    outline: [SolidColorBuffer; 4],
    label: Option<Label>,
    /// The requester's line, one chip per output since scales differ.
    captions: HashMap<String, Label>,
}

impl RegionOverlay {
    /// The drag on one output, frontmost first.
    pub(crate) fn elements(
        &mut self,
        renderer: &mut GlesRenderer,
        view: &RegionView,
        style: &RegionPickerConfig,
    ) -> Vec<OutputRenderElements> {
        let k = view.scale;
        let px = |value: i32| (value as f64 * k).round() as i32;
        let (out_w, out_h) = (px(view.size.0), px(view.size.1));
        let mut elements = Vec::new();
        let hole = view.selection.map(|rect| {
            let x0 = px(rect.loc.x).clamp(0, out_w);
            let y0 = px(rect.loc.y).clamp(0, out_h);
            let x1 = px(rect.loc.x + rect.size.w).clamp(x0, out_w);
            let y1 = px(rect.loc.y + rect.size.h).clamp(y0, out_h);
            (x0, y0, x1, y1)
        });

        if let Some(text) = view.caption.as_deref() {
            elements.extend(self.caption_element(renderer, view, text));
        }
        if let (Some(rect), true) = (view.selection, style.size_label) {
            elements.extend(self.label_element(renderer, view, rect));
        }
        if let (Some((x0, y0, x1, y1)), true) = (hole, style.border_width > 0) {
            // The outline sits outside the hole, so the region stays clear.
            let width = px(style.border_width).max(1);
            let edges = [
                (x0 - width, y0 - width, x1 - x0 + width * 2, width),
                (x0 - width, y1, x1 - x0 + width * 2, width),
                (x0 - width, y0, width, y1 - y0),
                (x1, y0, width, y1 - y0),
            ];
            for (buffer, edge) in self.outline.iter_mut().zip(edges) {
                elements.extend(solid(buffer, edge, style.border_color, 1.0));
            }
        }
        if style.dim > 0.0 {
            let (x0, y0, x1, y1) = hole.unwrap_or((0, 0, 0, 0));
            let parts = if hole.is_some() {
                [
                    (0, 0, out_w, y0),
                    (0, y1, out_w, out_h - y1),
                    (0, y0, x0, y1 - y0),
                    (x1, y0, out_w - x1, y1 - y0),
                ]
            } else {
                [
                    (0, 0, out_w, out_h),
                    (0, 0, 0, 0),
                    (0, 0, 0, 0),
                    (0, 0, 0, 0),
                ]
            };
            let dims = self.dims.entry(view.output.clone()).or_default();
            for (buffer, part) in dims.iter_mut().zip(parts) {
                elements.extend(solid(buffer, part, [0.0, 0.0, 0.0, 1.0], style.dim));
            }
        }
        elements
    }

    /// The requester's chip, centred near the top of the output.
    fn caption_element(
        &mut self,
        renderer: &mut GlesRenderer,
        view: &RegionView,
        text: &str,
    ) -> Option<OutputRenderElements> {
        let fresh = self
            .captions
            .get(&view.output)
            .is_some_and(|label| label.text == text && label.scale == view.scale);
        if !fresh {
            self.captions.insert(
                view.output.clone(),
                draw_label(text.to_string(), view.scale),
            );
        }
        let label = self.captions.get(&view.output)?;
        let (w, h) = label.size;
        let x = ((view.size.0 - w) / 2).max(0);
        let y = CAPTION_TOP.min((view.size.1 - h).max(0));
        chip_element(renderer, label, view.scale, (x, y))
    }

    /// The size chip under the rectangle's bottom-right corner, or above
    /// it, or inside it when neither fits on the output.
    fn label_element(
        &mut self,
        renderer: &mut GlesRenderer,
        view: &RegionView,
        rect: Rectangle<i32, Logical>,
    ) -> Option<OutputRenderElements> {
        let text = label_text(rect.size, view.stream);
        let fresh = self
            .label
            .as_ref()
            .is_some_and(|label| label.text == text && label.scale == view.scale);
        if !fresh {
            self.label = Some(draw_label(text, view.scale));
        }
        let label = self.label.as_ref()?;
        let (w, h) = label.size;
        let right = rect.loc.x + rect.size.w;
        let x = (right - w).clamp(0, (view.size.0 - w).max(0));
        let below = rect.loc.y + rect.size.h + LABEL_GAP;
        let above = rect.loc.y - LABEL_GAP - h;
        let y = if below + h <= view.size.1 {
            below
        } else if above >= 0 {
            above
        } else {
            (rect.loc.y + rect.size.h - LABEL_GAP - h).clamp(0, (view.size.1 - h).max(0))
        };
        chip_element(renderer, label, view.scale, (x, y))
    }
}

/// `label` drawn with its top-left corner at the logical point `at`.
pub(super) fn chip_element(
    renderer: &mut GlesRenderer,
    label: &Label,
    k: f64,
    at: (i32, i32),
) -> Option<OutputRenderElements> {
    MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        (at.0 as f64 * k, at.1 as f64 * k),
        &label.buffer,
        None,
        // The whole buffer, stretched over the label's logical size.
        Some(Rectangle::from_size(
            (f64::from(label.pixels.0), f64::from(label.pixels.1)).into(),
        )),
        Some(Size::from(label.size)),
        Kind::Unspecified,
    )
    .ok()
    .map(OutputRenderElements::Composited)
}

/// A solid fill over the physical rect `(x, y, w, h)`, or nothing when it
/// is empty. The buffer is sized in physical pixels and drawn at scale 1.
fn solid(
    buffer: &mut SolidColorBuffer,
    (x, y, w, h): (i32, i32, i32, i32),
    color: [f32; 4],
    alpha: f32,
) -> Option<OutputRenderElements> {
    if w <= 0 || h <= 0 {
        return None;
    }
    buffer.update((w, h), color);
    Some(OutputRenderElements::Dim(
        SolidColorRenderElement::from_buffer(buffer, (x, y), 1.0, alpha, Kind::Unspecified),
    ))
}

/// The size chip for `text` at scale `k`: the picker panel's fill inside
/// its 1 px hairline, the text centred.
pub(super) fn draw_label(text: String, k: f64) -> Label {
    let font = crate::toast::font();
    let text_px = crate::text::line_width(
        font,
        &text,
        LABEL_TEXT * k as f32,
        (LABEL_MAX_TEXT as f64 * k).round() as i32,
    );
    let w = (text_px as f64 / k).ceil() as i32 + LABEL_PAD * 2;
    let size = (w, LABEL_H);
    let (pw, ph) = (
        ((w as f64 * k).round() as i32).max(1),
        ((LABEL_H as f64 * k).round() as i32).max(1),
    );
    let mut pixels = vec![0u8; pw as usize * ph as usize * 4];
    let hairline = (k.round() as i32).max(1);
    let radius = LABEL_RADIUS * k as f32;
    for y in 0..ph {
        for x in 0..pw {
            let outer = crate::raster::rounded_rect_coverage(x, y, 0, 0, pw, ph, radius);
            if outer <= 0.0 {
                continue;
            }
            let inner = crate::raster::rounded_rect_coverage(
                x,
                y,
                hairline,
                hairline,
                pw - hairline * 2,
                ph - hairline * 2,
                (radius - hairline as f32).max(0.0),
            );
            let mut line = LINE;
            line[3] = outer;
            crate::text::blend_premultiplied(&mut pixels, pw, x, y, line);
            let mut fill = PANEL;
            fill[3] = inner;
            crate::text::blend_premultiplied(&mut pixels, pw, x, y, fill);
        }
    }
    let left = (pw - text_px) / 2;
    crate::text::draw_line(
        &mut pixels,
        pw,
        ph,
        font,
        &text,
        LABEL_TEXT * k as f32,
        (0, 0, pw, ph),
        left.max(0),
        TEXT,
    );
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (pw, ph),
        1,
        Transform::Normal,
        None,
    );
    Label {
        text,
        scale: k,
        size,
        pixels: (pw, ph),
        buffer,
    }
}

#[cfg(test)]
#[path = "region_overlay_tests.rs"]
mod tests;
