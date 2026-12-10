//! The pointer image a capture shows.

use smithay::input::pointer::{CursorIcon, CursorImageStatus};

use crate::Tide;

impl Tide {
    /// What a capture should show for the pointer right now: the seat's
    /// cursor, unless the idle timeout or a pointer lock hides it, with the
    /// `cursor_always_visible` override for a client that hid it. Shared by
    /// the embedded cursor drawn into frames and the cursor metadata sent
    /// beside them, so both agree.
    pub(crate) fn capture_cursor_status(&self) -> CursorImageStatus {
        let idle_hidden = self.config.cursor_hide_after_ms > 0
            && self.input.last_pointer_motion.elapsed()
                >= std::time::Duration::from_millis(self.config.cursor_hide_after_ms as u64);
        // Pointer-lock coordinates are stale; never capture a frozen glyph.
        if idle_hidden || self.pointer_is_locked() {
            CursorImageStatus::Hidden
        } else if matches!(self.input.cursor_status, CursorImageStatus::Hidden)
            && self.config.cursor_always_visible
        {
            CursorImageStatus::Named(CursorIcon::Default)
        } else {
            self.input.cursor_status.clone()
        }
    }
}
