//! A pointer image as plain CPU pixels.
//!
//! The renderer keeps cursors as GPU-importable buffers; a PipeWire cursor
//! metadata stream needs the same image as bytes. `CursorBitmap` is that
//! copy: premultiplied BGRA (the memory order of `Fourcc::Argb8888` on a
//! little-endian machine, which is also what xcursor and `wl_shm` cursors
//! carry once their channels are swapped) plus the hotspot in bitmap pixels.

#[cfg(feature = "screencast")]
use std::sync::Arc;

use crate::cursor::{FALLBACK_SIZE, RADIUS};

/// Largest edge of a cursor bitmap accepted from a client or a theme.
/// Real cursors are well below this; anything bigger is treated as unusable
/// rather than copied or scaled.
pub(crate) const MAX_EDGE: u32 = 256;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CursorBitmap {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// The pointer position inside the bitmap, in bitmap pixels.
    pub(crate) hot_x: i32,
    pub(crate) hot_y: i32,
    /// Premultiplied BGRA rows, `width * 4` bytes each, no padding.
    pub(crate) bgra: Vec<u8>,
}

impl CursorBitmap {
    /// A bitmap from tightly packed BGRA pixels. `None` when the size is
    /// zero, above `MAX_EDGE`, or does not match the pixel count.
    pub(crate) fn new(
        width: u32,
        height: u32,
        hot_x: i32,
        hot_y: i32,
        bgra: Vec<u8>,
    ) -> Option<Self> {
        if width == 0 || height == 0 || width > MAX_EDGE || height > MAX_EDGE {
            return None;
        }
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        (bgra.len() == expected).then_some(Self {
            width,
            height,
            hot_x,
            hot_y,
            bgra,
        })
    }

    /// The "no cursor" image: one fully transparent pixel.
    #[cfg(feature = "screencast")]
    pub(crate) fn transparent() -> Arc<Self> {
        Arc::new(Self {
            width: 1,
            height: 1,
            hot_x: 0,
            hot_y: 0,
            bgra: vec![0; 4],
        })
    }

    /// The round dot drawn when no theme provides a pointer. The renderer
    /// places its top-left corner at the pointer, so the hotspot is `(0, 0)`.
    #[cfg_attr(not(feature = "screencast"), allow(dead_code))]
    pub(crate) fn fallback_glyph() -> Self {
        Self {
            width: FALLBACK_SIZE as u32,
            height: FALLBACK_SIZE as u32,
            hot_x: 0,
            hot_y: 0,
            bgra: fallback_glyph_pixels(),
        }
    }

    /// This image shrunk (nearest neighbour, aspect kept, hotspot scaled) so
    /// its pixels fit in `max_bytes`; the image itself when it already fits.
    /// `None` when not even one pixel fits.
    #[cfg(feature = "screencast")]
    pub(crate) fn fitted(self: &Arc<Self>, max_bytes: usize) -> Option<Arc<Self>> {
        let pixels = max_bytes / 4;
        if pixels == 0 {
            return None;
        }
        let full = u64::from(self.width) * u64::from(self.height);
        if full <= pixels as u64 {
            return Some(self.clone());
        }
        // Scale both edges by the same factor so that w * h <= pixels.
        let factor = (pixels as f64 / full as f64).sqrt();
        let mut width = ((f64::from(self.width) * factor) as u32).clamp(1, self.width);
        let mut height = ((f64::from(self.height) * factor) as u32).clamp(1, self.height);
        // Rounding down keeps the product within budget, but guard anyway.
        while u64::from(width) * u64::from(height) > pixels as u64 {
            if width >= height && width > 1 {
                width -= 1;
            } else if height > 1 {
                height -= 1;
            } else {
                return None;
            }
        }
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            let source_y = u64::from(y) * u64::from(self.height) / u64::from(height);
            for x in 0..width {
                let source_x = u64::from(x) * u64::from(self.width) / u64::from(width);
                let at = (source_y as usize * self.width as usize + source_x as usize) * 4;
                bgra.extend_from_slice(&self.bgra[at..at + 4]);
            }
        }
        let scale = |hot: i32, from: u32, to: u32| {
            (i64::from(hot) * i64::from(to) / i64::from(from)).clamp(0, i64::from(to) - 1) as i32
        };
        Some(Arc::new(Self {
            width,
            height,
            hot_x: scale(self.hot_x, self.width, width),
            hot_y: scale(self.hot_y, self.height, height),
            bgra,
        }))
    }
}

/// Pixels of the fallback dot: BGRA white whose alpha is the anti-aliased
/// coverage. Shared by the renderer buffer and this bitmap.
pub(crate) fn fallback_glyph_pixels() -> Vec<u8> {
    let mut pixels = vec![0u8; (FALLBACK_SIZE * FALLBACK_SIZE * 4) as usize];
    let center = FALLBACK_SIZE as f32 / 2.0;

    for y in 0..FALLBACK_SIZE {
        for x in 0..FALLBACK_SIZE {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let dist = ((fx - center).powi(2) + (fy - center).powi(2)).sqrt();
            let coverage = (RADIUS - dist + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let i = ((y * FALLBACK_SIZE + x) * 4) as usize;
            let a = (255.0 * coverage) as u8;
            // Fourcc::Argb8888 in memory (little-endian) is B, G, R, A.
            pixels[i] = 255;
            pixels[i + 1] = 255;
            pixels[i + 2] = 255;
            pixels[i + 3] = a;
        }
    }
    pixels
}

#[cfg(all(test, feature = "screencast"))]
#[path = "bitmap_tests.rs"]
mod tests;
