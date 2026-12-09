//! Live thumbnails for the picker's cards.
//!
//! A window preview is the window's own surface tree, rounded, scaled into
//! its card and cut to the grid: the same building blocks as the live
//! overview's cards. A screen preview is a downscaled copy of the output's
//! last capture, refreshed a few times a second while the picker is open.
//! Both keep the source's aspect ratio and fit inside their box.

use smithay::{
    backend::allocator::Fourcc,
    backend::renderer::{
        element::{
            memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
            surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement},
            utils::{CropRenderElement, RescaleRenderElement},
            Kind,
        },
        gles::{GlesRenderer, GlesTexProgram},
    },
    desktop::Window,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Physical, Point, Rectangle, Scale, Size, Transform},
};

use super::geometry::Rect;
use crate::{
    backend::udev::OutputRenderElements, screencast::ScreencastFrame,
    visual::picker_thumb::PickerThumbElement,
};

/// Thumbnail corner radius, logical.
const RADIUS: f64 = 8.0;
/// Source pixels averaged per thumbnail pixel on each axis, at most.
const SAMPLES: usize = 4;

/// `content` scaled to fit `area` without cropping or enlarging, centered.
pub(crate) fn fit(area: Rect, content: (f64, f64)) -> Rect {
    if content.0 <= 0.0 || content.1 <= 0.0 || area.w <= 0 || area.h <= 0 {
        return Rect::new(area.x, area.y, 0, 0);
    }
    let factor = (area.w as f64 / content.0)
        .min(area.h as f64 / content.1)
        .min(1.0);
    let w = ((content.0 * factor).round() as i32).clamp(1, area.w);
    let h = ((content.1 * factor).round() as i32).clamp(1, area.h);
    Rect::new(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h)
}

fn physical(rect: Rect, scale: f64) -> Rectangle<i32, Physical> {
    let x0 = (rect.x as f64 * scale).round() as i32;
    let y0 = (rect.y as f64 * scale).round() as i32;
    let x1 = ((rect.x + rect.w) as f64 * scale).round() as i32;
    let y1 = ((rect.y + rect.h) as f64 * scale).round() as i32;
    Rectangle::new((x0, y0).into(), (x1 - x0, y1 - y0).into())
}

/// The window's surfaces scaled into `thumb`, cut to `clip` (both
/// output-local logical). Empty when the window has nothing to show.
pub(crate) fn window_elements(
    renderer: &mut GlesRenderer,
    window: &Window,
    surface: &WlSurface,
    (thumb, clip): (Rect, Rect),
    (scale, alpha): (f64, f32),
    program: &GlesTexProgram,
) -> Vec<OutputRenderElements> {
    let geometry = window.geometry();
    let natural = (geometry.size.w as f64, geometry.size.h as f64);
    let fitted = fit(thumb, natural);
    let Some(visible) = fitted.intersect(&clip) else {
        return Vec::new();
    };
    let factor = fitted.w as f64 / natural.0.max(1.0);
    let output_scale = Scale::from(scale);
    let anchor = Point::<i32, Physical>::from((
        (fitted.x as f64 * scale).round() as i32,
        (fitted.y as f64 * scale).round() as i32,
    ));
    let location = anchor - geometry.loc.to_f64().to_physical(scale).to_i32_round();
    let natural_rect = Rectangle::new(
        anchor,
        Size::<i32, Physical>::from((
            (natural.0 * scale).round() as i32,
            (natural.1 * scale).round() as i32,
        )),
    );
    // Rounding happens before the downscale, so its radius is pre-scaled.
    let radius = (RADIUS * scale / factor.max(0.01)) as f32;
    let antialias = (1.0 / factor.max(0.01)) as f32;
    let crop = physical(visible, scale);
    let surfaces: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
        render_elements_from_surface_tree(
            renderer,
            surface,
            location,
            output_scale,
            alpha,
            Kind::Unspecified,
        );
    surfaces
        .into_iter()
        .filter_map(|element| {
            let rounded = crate::decoration::RoundedSurfaceElement::new(
                element,
                program.clone(),
                natural_rect,
                [radius; 4],
                2.0,
                antialias,
                output_scale,
                None,
            );
            let scaled = RescaleRenderElement::from_element(rounded, anchor, factor);
            CropRenderElement::from_element(scaled, output_scale, crop)
        })
        .map(|element| OutputRenderElements::PickerThumb(PickerThumbElement::new(element)))
        .collect()
}

/// A screen preview: the downscaled pixels and the logical size they fill.
pub(crate) struct ScreenThumb {
    buffer: MemoryRenderBuffer,
    pixels: (i32, i32),
    logical: (i32, i32),
}

impl ScreenThumb {
    /// Downscales `frame` to fit `thumb` at `scale`, with rounded corners.
    pub(crate) fn from_frame(frame: &ScreencastFrame, thumb: Rect, scale: f64) -> Option<Self> {
        let fitted = fit(thumb, (frame.width as f64, frame.height as f64));
        let w = ((fitted.w as f64 * scale).round() as i32).max(1);
        let h = ((fitted.h as f64 * scale).round() as i32).max(1);
        let pixels = downscale(frame, (w, h), (RADIUS * scale) as f32)?;
        let buffer = MemoryRenderBuffer::from_slice(
            &pixels,
            Fourcc::Argb8888,
            (w, h),
            1,
            Transform::Normal,
            None,
        );
        Some(Self {
            buffer,
            pixels: (w, h),
            logical: (fitted.w, fitted.h),
        })
    }

    /// The preview centered in `thumb`, cut to `clip` (output-local).
    pub(crate) fn element(
        &self,
        renderer: &mut GlesRenderer,
        (thumb, clip): (Rect, Rect),
        (scale, alpha): (f64, f32),
    ) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
        let (w, h) = self.logical;
        let fitted = Rect::new(
            thumb.x + (thumb.w - w) / 2,
            thumb.y + (thumb.h - h) / 2,
            w,
            h,
        );
        clipped(
            renderer,
            (&self.buffer, self.pixels),
            (fitted, clip),
            (scale, alpha),
        )
    }
}

/// A memory buffer of `pixels` size filling the output-local logical
/// `rect`, cut to `clip`, at `alpha`.
pub(crate) fn clipped(
    renderer: &mut GlesRenderer,
    (buffer, pixels): (&MemoryRenderBuffer, (i32, i32)),
    (rect, clip): (Rect, Rect),
    (scale, alpha): (f64, f32),
) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
    let visible = rect.intersect(&clip)?;
    let (bx, by) = (
        pixels.0 as f64 / rect.w.max(1) as f64,
        pixels.1 as f64 / rect.h.max(1) as f64,
    );
    let src = Rectangle::<f64, Logical>::new(
        (
            (visible.x - rect.x) as f64 * bx,
            (visible.y - rect.y) as f64 * by,
        )
            .into(),
        (visible.w as f64 * bx, visible.h as f64 * by).into(),
    );
    MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        (visible.x as f64 * scale, visible.y as f64 * scale),
        buffer,
        Some(alpha),
        Some(src),
        Some((visible.w, visible.h).into()),
        Kind::Unspecified,
    )
    .ok()
}

/// Box-filters an ARGB8888 frame down to `size`, opaque, with its corners
/// rounded by `radius` physical pixels. `None` for a malformed frame.
pub(crate) fn downscale(frame: &ScreencastFrame, size: (i32, i32), radius: f32) -> Option<Vec<u8>> {
    let (sw, sh, stride) = (
        frame.width as usize,
        frame.height as usize,
        frame.stride as usize,
    );
    let (dw, dh) = (size.0.max(1) as usize, size.1.max(1) as usize);
    if sw == 0 || sh == 0 || stride < sw * 4 || frame.pixels.len() < stride * (sh - 1) + sw * 4 {
        return None;
    }
    let mut out = vec![0u8; dw * dh * 4];
    for dy in 0..dh {
        let (y0, y1) = (
            dy * sh / dh,
            ((dy + 1) * sh / dh).max(dy * sh / dh + 1).min(sh),
        );
        for dx in 0..dw {
            let (x0, x1) = (
                dx * sw / dw,
                ((dx + 1) * sw / dw).max(dx * sw / dw + 1).min(sw),
            );
            let (stepx, stepy) = ((x1 - x0).div_ceil(SAMPLES), (y1 - y0).div_ceil(SAMPLES));
            let mut sum = [0u32; 3];
            let mut count = 0u32;
            for y in (y0..y1).step_by(stepy.max(1)) {
                for x in (x0..x1).step_by(stepx.max(1)) {
                    let i = y * stride + x * 4;
                    for (channel, total) in sum.iter_mut().enumerate() {
                        *total += u32::from(frame.pixels[i + channel]);
                    }
                    count += 1;
                }
            }
            let cover = crate::toast::rounded_rect_coverage_local(
                dx as i32, dy as i32, 0, 0, dw as i32, dh as i32, radius,
            );
            let o = (dy * dw + dx) * 4;
            for channel in 0..3 {
                let average = sum[channel] as f32 / count.max(1) as f32;
                out[o + channel] = (average * cover).round() as u8;
            }
            out[o + 3] = (255.0 * cover).round() as u8;
        }
    }
    Some(out)
}
