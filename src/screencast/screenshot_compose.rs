//! Joins per-output captures into the one picture a portal screenshot
//! returns. Pure pixel work: no DBus, no compositor state.
//!
//! The picture follows the desktop layout. Its scale is the highest output
//! scale, so a sharp output stays sharp; a lower-scale output is resampled up
//! to it. Gaps between outputs are black. A single output keeps its native
//! pixels exactly.

use image::{imageops, ImageBuffer, Rgba};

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
        let to_pixels = |logical: i64| (logical as f64 * scale).round() as u64;
        let x = to_pixels(i64::from(place.x) - i64::from(min_x));
        let y = to_pixels(i64::from(place.y) - i64::from(min_y));
        let (width, height) = if (place.scale - scale).abs() < 1e-6 {
            (frame.width, frame.height)
        } else {
            let size = |logical: i32| to_pixels(i64::from(logical)).clamp(1, MAX_EDGE) as u32;
            (size(place.width), size(place.height))
        };
        canvas_w = canvas_w.max(x + u64::from(width));
        canvas_h = canvas_h.max(y + u64::from(height));
        pieces.push(Piece {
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

/// Copies one piece into the picture, resampling it when it is not already
/// at the picture's scale.
fn blit(rgb: &mut [u8], canvas_w: usize, piece: &Piece) -> Result<(), String> {
    let mut rgba = frame_rgba(&piece.frame);
    let (width, height) = (piece.width as usize, piece.height as usize);
    if (piece.frame.width, piece.frame.height) != (piece.width, piece.height) {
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
    }
    for row in 0..height {
        let target = ((piece.y as usize + row) * canvas_w + piece.x as usize) * 3;
        let source = &rgba[row * width * 4..(row + 1) * width * 4];
        let out = rgb[target..target + width * 3].as_chunks_mut::<3>().0;
        for (pixel, out) in source.as_chunks::<4>().0.iter().zip(out) {
            out.copy_from_slice(&pixel[..3]);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "screenshot_compose_tests.rs"]
mod tests;
