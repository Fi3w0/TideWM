//! Joins per-output captures into the one picture a portal screenshot
//! returns. Pure pixel work: no DBus, no compositor state.
//!
//! The picture follows the desktop layout. Its scale is the highest output
//! scale, so a sharp output stays sharp; a lower-scale output is resampled up
//! to it. Gaps between outputs are black. A single output keeps its native
//! pixels exactly.

use image::{imageops, ImageBuffer, Rgba};

use super::screenshot_request::Crop;
use super::ScreencastFrame;

/// Longest edge of the picture, in pixels. Matches the window capture cap.
const MAX_EDGE: u64 = 16384;
/// Most pixels in the picture. Eight 4K outputs fit; the RGB buffer stays
/// below 300 MiB.
const MAX_PIXELS: u64 = 100_000_000;

/// Where one output sits in the logical layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Placement {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) scale: f64,
}

/// The finished picture: tightly packed RGB rows, top-down.
#[derive(Debug)]
pub(super) struct Canvas {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rgb: Vec<u8>,
}

struct Piece {
    frame: ScreencastFrame,
    /// The output is at the picture's scale.
    native: bool,
    /// Pixel position in the picture.
    x: u64,
    y: u64,
    /// Pixel size it fills there.
    width: u32,
    height: u32,
}

/// Whether `frame` holds `width * height` pixels at its stride.
fn frame_is_whole(frame: &ScreencastFrame) -> bool {
    let (width, height) = (u64::from(frame.width), u64::from(frame.height));
    let (stride, len) = (u64::from(frame.stride), frame.pixels.len() as u64);
    width > 0 && height > 0 && stride >= width * 4 && (height - 1) * stride + width * 4 <= len
}

/// The frame as straight RGBA, rows packed.
fn frame_rgba(frame: &ScreencastFrame) -> Vec<u8> {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let mut rgba = Vec::with_capacity(width * height * 4);
    for row in 0..height {
        let start = row * frame.stride as usize;
        for pixel in frame.pixels[start..start + width * 4].as_chunks::<4>().0 {
            // Argb8888 is B, G, R, A in memory.
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }
    rgba
}

/// The part `region` names of one output's frame, as a picture of its own
/// with the frame's pixels untouched. Fails when the frame is unusable or
/// does not hold the whole region (the output's mode changed meanwhile).
pub(super) fn crop(frame: &ScreencastFrame, region: Crop) -> Result<Canvas, String> {
    let (x, y) = (u64::try_from(region.x), u64::try_from(region.y));
    let (width, height) = (u64::try_from(region.width), u64::try_from(region.height));
    let (Ok(x), Ok(y), Ok(width), Ok(height)) = (x, y, width, height) else {
        return Err("the region is not inside the frame".into());
    };
    if !frame_is_whole(frame)
        || width == 0
        || height == 0
        || x + width > u64::from(frame.width)
        || y + height > u64::from(frame.height)
        || width > MAX_EDGE
        || height > MAX_EDGE
        || width * height > MAX_PIXELS
    {
        return Err("the region is not inside the frame".into());
    }
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for row in y..y + height {
        let start = (row * u64::from(frame.stride) + x * 4) as usize;
        let line = &frame.pixels[start..start + width as usize * 4];
        for pixel in line.as_chunks::<4>().0 {
            // Argb8888 is B, G, R, A in memory.
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    Ok(Canvas {
        width: width as u32,
        height: height as u32,
        rgb,
    })
}

/// Lays `shots` out into one picture, or says why that cannot be done.
pub(super) fn compose(shots: Vec<(ScreencastFrame, Placement)>) -> Result<Canvas, String> {
    if shots.is_empty() {
        return Err("no output to capture".into());
    }
    if shots.iter().any(|(frame, place)| {
        !frame_is_whole(frame)
            || place.width <= 0
            || place.height <= 0
            || !place.scale.is_finite()
            || place.scale <= 0.0
    }) {
        return Err("an output returned an unusable frame".into());
    }
    let scale = shots
        .iter()
        .map(|(_, place)| place.scale)
        .fold(f64::MIN, f64::max);
    let min_x = shots.iter().map(|(_, place)| place.x).min().unwrap_or(0);
    let min_y = shots.iter().map(|(_, place)| place.y).min().unwrap_or(0);

    let mut pieces = Vec::with_capacity(shots.len());
    let (mut canvas_w, mut canvas_h) = (0u64, 0u64);
    for (frame, place) in shots {
        // Each edge is rounded from its own logical position, so outputs that
        // touch in the layout share an edge here and leave no seam or overlap
        // even when `logical * scale` is fractional.
        let edge = |logical: i32, origin: i32| {
            ((i64::from(logical) - i64::from(origin)) as f64 * scale).round() as u64
        };
        let (x, y) = (edge(place.x, min_x), edge(place.y, min_y));
        let width = (edge(place.x + place.width, min_x) - x).clamp(1, MAX_EDGE) as u32;
        let height = (edge(place.y + place.height, min_y) - y).clamp(1, MAX_EDGE) as u32;
        canvas_w = canvas_w.max(x + u64::from(width));
        canvas_h = canvas_h.max(y + u64::from(height));
        pieces.push(Piece {
            native: (place.scale - scale).abs() < 1e-6,
            frame,
            x,
            y,
            width,
            height,
        });
    }
    if canvas_w > MAX_EDGE || canvas_h > MAX_EDGE || canvas_w * canvas_h > MAX_PIXELS {
        return Err(format!(
            "the combined screenshot ({canvas_w}x{canvas_h}) is larger than the limit"
        ));
    }

    let mut rgb = vec![0u8; (canvas_w * canvas_h * 3) as usize];
    for piece in pieces {
        blit(&mut rgb, canvas_w as usize, &piece)?;
    }
    Ok(Canvas {
        width: canvas_w as u32,
        height: canvas_h as u32,
        rgb,
    })
}

/// Copies one piece into the picture. A piece at the picture's scale keeps
/// its pixels: when the rounded layout rectangle is a pixel larger or smaller
/// than the frame, the last row or column is repeated or dropped. Any other
/// piece is resampled to the rectangle.
fn blit(rgb: &mut [u8], canvas_w: usize, piece: &Piece) -> Result<(), String> {
    let mut rgba = frame_rgba(&piece.frame);
    let (width, height) = (piece.width as usize, piece.height as usize);
    let (mut source_w, mut source_h) = (piece.frame.width as usize, piece.frame.height as usize);
    if !piece.native && (source_w, source_h) != (width, height) {
        let source = ImageBuffer::<Rgba<u8>, _>::from_raw(
            piece.frame.width,
            piece.frame.height,
            std::mem::take(&mut rgba),
        )
        .ok_or("an output returned an unusable frame")?;
        rgba = imageops::resize(
            &source,
            piece.width,
            piece.height,
            imageops::FilterType::Triangle,
        )
        .into_raw();
        (source_w, source_h) = (width, height);
    }
    for row in 0..height {
        let target = ((piece.y as usize + row) * canvas_w + piece.x as usize) * 3;
        let line = row.min(source_h - 1) * source_w * 4;
        let source = rgba[line..line + source_w * 4].as_chunks::<4>().0;
        let out = rgb[target..target + width * 3].as_chunks_mut::<3>().0;
        for (column, out) in out.iter_mut().enumerate() {
            out.copy_from_slice(&source[column.min(source_w - 1)][..3]);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "screenshot_compose_tests.rs"]
mod tests;
