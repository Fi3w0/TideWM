//! Where each PipeWire buffer keeps its `SPA_META_Cursor` bytes.
//!
//! A stream that offered the Meta param gets buffers with a cursor meta when
//! the consumer asked for one; a consumer that did not (OBS without cursor
//! support, for instance) gets buffers without it and nothing is written.
//! The regions are found once in `add_buffer` and handed out as byte slices
//! in `process`, keyed like the rest of `BufferPool` by the first data fd.

use std::collections::HashMap;
use std::ptr::NonNull;

use pipewire::{spa, sys::pw_buffer};

/// `sizeof(struct spa_meta_cursor)`: smaller metas cannot hold a cursor.
const MIN_CURSOR_META: usize = 28;

/// The memory of one buffer's cursor meta.
struct MetaRegion {
    data: NonNull<u8>,
    len: usize,
}

#[derive(Default)]
pub(super) struct CursorMetas {
    regions: HashMap<i64, MetaRegion>,
}

impl CursorMetas {
    /// Remembers the cursor meta of `buffer` under `key`, if it has one big
    /// enough to be useful.
    ///
    /// # Safety
    /// `buffer` must be the live `pw_buffer` of an `add_buffer` callback.
    pub(super) unsafe fn record(&mut self, key: i64, buffer: *mut pw_buffer) {
        // SAFETY: the caller passes the buffer PipeWire is adding; its
        // `spa_buffer` and the `n_metas` meta entries stay valid until the
        // matching `remove_buffer`. Null pointers are rejected first.
        let metas = unsafe {
            let Some(spa_buffer) = buffer.as_ref().and_then(|buffer| buffer.buffer.as_ref()) else {
                return;
            };
            if spa_buffer.metas.is_null() || spa_buffer.n_metas == 0 {
                return;
            }
            std::slice::from_raw_parts(spa_buffer.metas, spa_buffer.n_metas as usize)
        };
        let Some(meta) = metas
            .iter()
            .find(|meta| meta.type_ == spa::sys::SPA_META_Cursor)
        else {
            return;
        };
        let len = meta.size as usize;
        if len < MIN_CURSOR_META {
            return;
        }
        if let Some(data) = NonNull::new(meta.data.cast::<u8>()) {
            self.regions.insert(key, MetaRegion { data, len });
        }
    }

    pub(super) fn forget(&mut self, key: i64) {
        self.regions.remove(&key);
    }

    /// The cursor meta bytes of the buffer under `key`.
    pub(super) fn get_mut(&mut self, key: i64) -> Option<&mut [u8]> {
        let region = self.regions.get_mut(&key)?;
        // SAFETY: `record` took this pointer and the length from the meta of
        // a buffer that stays alive until `remove_buffer`, which `forget`s
        // the entry first. Only this thread writes the memory, and the
        // exclusive borrow of `self` keeps two slices from existing at once.
        Some(unsafe { std::slice::from_raw_parts_mut(region.data.as_ptr(), region.len) })
    }
}
