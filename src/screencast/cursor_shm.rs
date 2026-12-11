//! Turns a client's `wl_shm` cursor buffer into a `CursorBitmap`.
//!
//! Pure byte handling: the caller maps the pool and hands over the slice.
//! Every size and offset comes from a Wayland client, so each one is checked
//! against the slice before it is used.

use crate::cursor::bitmap::CursorBitmap;

/// The part of an shm buffer description this conversion needs.
#[derive(Clone, Copy, Debug)]
pub(super) struct ShmLayout {
    pub(super) offset: usize,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) stride: usize,
    /// `Xrgb8888`: the padding byte is not alpha, so every pixel is opaque.
    pub(super) opaque: bool,
}

/// Copies the buffer into a tight BGRA bitmap with hotspot `hot`. `None`
/// when the layout is empty, larger than a bitmap may be, or reaches outside
/// `pool`.
pub(super) fn bitmap_from_shm(
    pool: &[u8],
    layout: ShmLayout,
    hot: (i32, i32),
) -> Option<CursorBitmap> {
    let ShmLayout {
        offset,
        width,
        height,
        stride,
        opaque,
    } = layout;
    let edge = crate::cursor::bitmap::MAX_EDGE as usize;
    if width == 0 || height == 0 || width > edge || height > edge {
        return None;
    }
    let row = width.checked_mul(4)?;
    if stride < row {
        return None;
    }
    // The last row only needs `row` bytes, not a whole stride.
    let end = (height - 1)
        .checked_mul(stride)?
        .checked_add(row)?
        .checked_add(offset)?;
    if end > pool.len() {
        return None;
    }
    let mut bgra = Vec::with_capacity(row * height);
    for y in 0..height {
        let start = offset + y * stride;
        bgra.extend_from_slice(&pool[start..start + row]);
    }
    if opaque {
        for pixel in bgra.as_chunks_mut::<4>().0 {
            pixel[3] = 0xff;
        }
    }
    // A hotspot outside the image would put the pointer off its own bitmap.
    let hot = (
        hot.0.clamp(0, width as i32 - 1),
        hot.1.clamp(0, height as i32 - 1),
    );
    CursorBitmap::new(width as u32, height as u32, hot.0, hot.1, bgra)
}

#[cfg(test)]
#[path = "cursor_shm_tests.rs"]
mod tests;
