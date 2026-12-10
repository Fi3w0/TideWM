//! Packs the pointer into a buffer's `SPA_META_Cursor` bytes.
//!
//! Works on a plain byte slice with fixed offsets, so there are no pointer
//! casts and no alignment assumptions; the caller owns turning PipeWire's
//! meta memory into that slice. Layout (`spa/buffer/meta.h`, all fields
//! native endian):
//!
//! ```text
//! spa_meta_cursor  0   u32 id        0 means "no cursor data"
//!                  4   u32 flags
//!                  8   i32 position.x, position.y   (stream pixels)
//!                  16  i32 hotspot.x, hotspot.y      (bitmap pixels)
//!                  24  u32 bitmap_offset   0 means "no new bitmap"
//! spa_meta_bitmap  28  u32 format   (SPA_VIDEO_FORMAT_*)
//!                  32  u32 width, height
//!                  40  i32 stride
//!                  44  u32 offset   pixels, from the start of this struct
//! pixels           48  height * stride bytes
//! ```

use std::sync::Arc;

use pipewire::spa::param::video::VideoFormat;

use super::cursor_slot::CursorSnapshot;
use crate::cursor::bitmap::{CursorBitmap, MAX_EDGE};

/// `sizeof(struct spa_meta_cursor)`.
const CURSOR_SIZE: usize = 28;
/// `sizeof(struct spa_meta_bitmap)`.
const BITMAP_SIZE: usize = 20;
/// Bytes before the first bitmap pixel.
const HEADER_SIZE: usize = CURSOR_SIZE + BITMAP_SIZE;
/// A bitmap is resent at least this often even when it did not change, so a
/// consumer that missed the buffer carrying it recovers.
const REFRESH_FRAMES: u32 = 60;

/// The meta size a consumer would need for a `width` x `height` cursor.
pub(super) fn meta_size(width: u32, height: u32) -> usize {
    (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4)
        .saturating_add(HEADER_SIZE)
}

/// The `SPA_PARAM_META_size` range a stream offers: a 64x64 default, enough
/// for any ordinary pointer, up to `MAX_EDGE` square for large themes.
pub(super) fn offered_sizes() -> (usize, usize, usize) {
    (
        meta_size(64, 64),
        meta_size(1, 1),
        meta_size(MAX_EDGE, MAX_EDGE),
    )
}

fn put(dst: &mut [u8], offset: usize, value: [u8; 4]) {
    dst[offset..offset + 4].copy_from_slice(&value);
}

/// Marks the meta as carrying no cursor, so a frame that did not render
/// never shows a stale pointer. Writes nothing when `dst` is too small.
pub(super) fn clear_cursor(dst: &mut [u8]) {
    if dst.len() < CURSOR_SIZE {
        return;
    }
    put(dst, 0, 0u32.to_ne_bytes());
    put(dst, 24, 0u32.to_ne_bytes());
}

/// Writes one cursor update. `bitmap` is included (and `bitmap_offset` set)
/// only when it is `Some` and fits in `dst`. Writes nothing when `dst` cannot
/// hold the fixed `spa_meta_cursor`.
fn pack(
    dst: &mut [u8],
    id: u32,
    position: (i32, i32),
    bitmap: Option<&CursorBitmap>,
    hotspot: (i32, i32),
) {
    if dst.len() < CURSOR_SIZE {
        return;
    }
    let pixels = bitmap.filter(|bitmap| {
        HEADER_SIZE
            .checked_add(bitmap.bgra.len())
            .is_some_and(|total| total <= dst.len())
    });
    put(dst, 0, id.to_ne_bytes());
    put(dst, 4, 0u32.to_ne_bytes());
    put(dst, 8, position.0.to_ne_bytes());
    put(dst, 12, position.1.to_ne_bytes());
    put(dst, 16, hotspot.0.to_ne_bytes());
    put(dst, 20, hotspot.1.to_ne_bytes());
    let Some(bitmap) = pixels else {
        put(dst, 24, 0u32.to_ne_bytes());
        return;
    };
    put(dst, 24, (CURSOR_SIZE as u32).to_ne_bytes());
    put(dst, 28, VideoFormat::BGRA.as_raw().to_ne_bytes());
    put(dst, 32, bitmap.width.to_ne_bytes());
    put(dst, 36, bitmap.height.to_ne_bytes());
    put(dst, 40, ((bitmap.width * 4) as i32).to_ne_bytes());
    put(dst, 44, (BITMAP_SIZE as u32).to_ne_bytes());
    dst[HEADER_SIZE..HEADER_SIZE + bitmap.bgra.len()].copy_from_slice(&bitmap.bgra);
}

/// Decides per buffer whether the bitmap rides along, and keeps the copy
/// shrunk to the negotiated meta size. One per stream, PipeWire thread only.
#[derive(Default)]
pub(super) struct CursorWriter {
    sent_serial: u32,
    frames_since_bitmap: u32,
    /// `(serial, capacity, image)`: the snapshot image fitted to `capacity`.
    fitted: Option<(u32, usize, Option<Arc<CursorBitmap>>)>,
}

impl CursorWriter {
    pub(super) fn write(&mut self, dst: &mut [u8], snapshot: &CursorSnapshot) {
        if dst.len() < CURSOR_SIZE {
            return;
        }
        if snapshot.serial == 0 {
            clear_cursor(dst);
            return;
        }
        let capacity = dst.len().saturating_sub(HEADER_SIZE);
        let image = match &self.fitted {
            Some((serial, cap, image)) if *serial == snapshot.serial && *cap == capacity => {
                image.clone()
            }
            _ => {
                let image = snapshot.bitmap.fitted(capacity);
                self.fitted = Some((snapshot.serial, capacity, image.clone()));
                image
            }
        };
        let send =
            snapshot.serial != self.sent_serial || self.frames_since_bitmap >= REFRESH_FRAMES;
        let hotspot = image
            .as_ref()
            .map_or((0, 0), |image| (image.hot_x, image.hot_y));
        pack(
            dst,
            snapshot.serial,
            snapshot.position,
            image.as_deref().filter(|_| send),
            hotspot,
        );
        if send {
            self.sent_serial = snapshot.serial;
            self.frames_since_bitmap = 0;
        } else {
            self.frames_since_bitmap += 1;
        }
    }
}

#[cfg(test)]
#[path = "cursor_meta_tests.rs"]
mod tests;
