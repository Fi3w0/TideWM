//! Region captures: the part of an output a capture copies out. Shared by
//! wlr-screencopy regions (`grim -g "$(slurp)"`) and region screencasts.

use smithay::{
    output::Output,
    utils::{Buffer as BufferCoords, Logical, Rectangle, Transform},
};

use super::output_capture_size;

/// The buffer-space rectangle of `output` a capture should copy out: the
/// full output, or `region` (logical, output-local, what slurp reports)
/// converted through the output's scale into the same upright coordinate
/// space as the offscreen capture target, then clamped to its bounds.
/// `None` when the output has no mode or the region does not intersect it.
pub(crate) fn output_capture_rect(
    output: &Output,
    region: Option<Rectangle<i32, Logical>>,
) -> Option<Rectangle<i32, BufferCoords>> {
    let full = output_capture_size(output)?;
    let full_rect = Rectangle::from_size(full);
    let rect = match region {
        None => full_rect,
        Some(logical) => {
            let scale = output.current_scale().fractional_scale();
            let logical_size = full.to_f64().to_logical(scale, Transform::Normal);
            logical
                .to_f64()
                .to_buffer(scale, Transform::Normal, &logical_size)
                .to_i32_round()
        }
    };
    full_rect.intersection(rect).filter(|rect| !rect.is_empty())
}

/// A screencast frame's pixels out of a full-output readback of `size`:
/// the rectangle `rect` (all of it for a monitor stream, a part for a
/// region stream) with every `excluded` rect (`block_capture` layers, in
/// full-output coordinates) blacked out. A region is copied straight out of
/// the readback, never the whole output first.
#[cfg(feature = "screencast")]
pub(super) fn screencast_pixels(
    pixels: &[u8],
    size: smithay::utils::Size<i32, BufferCoords>,
    rect: Rectangle<i32, BufferCoords>,
    excluded: &[Rectangle<i32, BufferCoords>],
) -> Option<Vec<u8>> {
    let mut owned = crop_frame(pixels, usize::try_from(size.w).ok()?, rect)?;
    let shifted: Vec<Rectangle<i32, BufferCoords>> = excluded
        .iter()
        .map(|excluded| Rectangle::new(excluded.loc - rect.loc, excluded.size))
        .collect();
    super::black_out_rects(
        &mut owned,
        rect.size,
        Rectangle::from_size(rect.size),
        &shifted,
    );
    Some(owned)
}

/// The rows of `rect` out of a tightly packed 4-byte-per-pixel image
/// `width` pixels wide. `None` when `rect` does not lie inside the image.
#[cfg(feature = "screencast")]
fn crop_frame(pixels: &[u8], width: usize, rect: Rectangle<i32, BufferCoords>) -> Option<Vec<u8>> {
    let stride = width.checked_mul(4)?;
    let x = usize::try_from(rect.loc.x).ok()?;
    let y = usize::try_from(rect.loc.y).ok()?;
    let row = usize::try_from(rect.size.w).ok()?.checked_mul(4)?;
    let rows = usize::try_from(rect.size.h).ok()?;
    if x.checked_mul(4)?.checked_add(row)? > stride {
        return None;
    }
    let end = y.checked_add(rows)?.checked_mul(stride)?;
    if end > pixels.len() {
        return None;
    }
    let mut cropped = Vec::with_capacity(row * rows);
    for line in pixels[y * stride..end].chunks_exact(stride) {
        cropped.extend_from_slice(&line[x * 4..x * 4 + row]);
    }
    Some(cropped)
}

#[cfg(test)]
#[path = "region_tests.rs"]
mod tests;
