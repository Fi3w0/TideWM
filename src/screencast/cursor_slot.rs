//! The pointer state a metadata stream publishes, shared between threads.
//!
//! The compositor thread knows where the pointer is and what it looks like;
//! the PipeWire thread writes it into each buffer's `SPA_META_Cursor`. The
//! compositor fills this slot when a frame is requested and the PipeWire
//! thread reads a snapshot after the frame is ready, so the two never wait
//! on each other beyond one short lock.

use std::sync::{Arc, Mutex};

use smithay::backend::renderer::utils::CommitCounter;
use smithay::reexports::wayland_server::backend::ObjectId;

use crate::cursor::bitmap::CursorBitmap;

/// What identifies the pointer image, so an unchanged image is not rebuilt
/// or resent every frame.
#[derive(Clone, Debug)]
pub(crate) enum ImageKey {
    /// No pointer: the pointer is hidden or outside the captured area.
    Empty,
    /// The built-in dot used when no theme provides a pointer.
    Fallback,
    /// One prepared theme frame. The theme hands out the same `Arc` for the
    /// same frame, so identity is pointer equality.
    Frame(Arc<CursorBitmap>),
    /// A client cursor surface at one commit.
    Surface {
        surface: ObjectId,
        version: SurfaceVersion,
    },
}

/// What of a cursor surface changes its image: a new commit, a new buffer
/// scale or a new hotspot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SurfaceVersion {
    pub(crate) commit: CommitCounter,
    pub(crate) scale: i32,
    pub(crate) hotspot: (i32, i32),
}

impl PartialEq for ImageKey {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Empty, Self::Empty) | (Self::Fallback, Self::Fallback) => true,
            (Self::Frame(a), Self::Frame(b)) => Arc::ptr_eq(a, b),
            (
                Self::Surface {
                    surface: a,
                    version: version_a,
                },
                Self::Surface {
                    surface: b,
                    version: version_b,
                },
            ) => a == b && version_a == version_b,
            _ => false,
        }
    }
}

/// A consistent copy of the slot for one buffer.
#[derive(Clone, Debug)]
pub(crate) struct CursorSnapshot {
    /// Changes whenever the image does; never 0 once the slot has data.
    pub(crate) serial: u32,
    /// The pointer position in stream pixels (`(-1, -1)` when not shown).
    pub(crate) position: (i32, i32),
    pub(crate) bitmap: Arc<CursorBitmap>,
}

struct SlotState {
    key: Option<ImageKey>,
    serial: u32,
    position: (i32, i32),
    bitmap: Arc<CursorBitmap>,
}

pub(crate) struct CursorSlot {
    state: Mutex<SlotState>,
}

impl CursorSlot {
    pub(crate) fn new() -> Self {
        Self {
            state: Mutex::new(SlotState {
                key: None,
                serial: 0,
                position: (-1, -1),
                bitmap: CursorBitmap::transparent(),
            }),
        }
    }

    /// Whether `key` is already the published image, so the caller can skip
    /// building its bitmap.
    pub(crate) fn has_image(&self, key: &ImageKey) -> bool {
        self.state.lock().unwrap().key.as_ref() == Some(key)
    }

    /// Publishes the pointer position and, when `key` differs from the
    /// current image, the new `bitmap` under a new serial. A changed key
    /// without a bitmap is ignored (the caller checked `has_image`).
    pub(crate) fn update(
        &self,
        key: ImageKey,
        bitmap: Option<Arc<CursorBitmap>>,
        position: (i32, i32),
    ) {
        let mut state = self.state.lock().unwrap();
        state.position = position;
        if state.key.as_ref() == Some(&key) {
            return;
        }
        let Some(bitmap) = bitmap else {
            return;
        };
        state.key = Some(key);
        state.bitmap = bitmap;
        state.serial = next_serial(state.serial);
    }

    pub(crate) fn snapshot(&self) -> CursorSnapshot {
        let state = self.state.lock().unwrap();
        CursorSnapshot {
            serial: state.serial,
            position: state.position,
            bitmap: state.bitmap.clone(),
        }
    }
}

/// The serial after `serial`: wraps around and never lands on 0, which
/// means "no cursor data" to a consumer.
fn next_serial(serial: u32) -> u32 {
    serial.checked_add(1).unwrap_or(1)
}

#[cfg(test)]
#[path = "cursor_slot_tests.rs"]
mod tests;
