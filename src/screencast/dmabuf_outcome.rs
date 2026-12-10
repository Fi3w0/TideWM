//! How a DMA-BUF frame request ended, and whether a buffer may be asked for
//! one at all.

/// The compositor's answer to one DMA-BUF frame request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DmabufOutcome {
    /// The frame was drawn into the buffer.
    Rendered,
    /// The renderer could not draw it; repeated failures switch the stream
    /// to shared memory.
    Failed,
    /// The source has another size now and a renegotiation was requested.
    /// Not a renderer fault, so it never counts toward the fallback.
    Resized,
}

impl DmabufOutcome {
    /// What to tell the buffer pool's failure counter: `None` when the
    /// outcome says nothing about the renderer.
    pub(super) fn render_result(self) -> Option<bool> {
        match self {
            Self::Rendered => Some(true),
            Self::Failed => Some(false),
            Self::Resized => None,
        }
    }
}

/// Whether a DMA-BUF of `buffer` size may be rendered into for a stream of
/// `shape` size. Not while the consumer still holds buffers of the size
/// before a retarget, nor while DMA-BUF is withdrawn (no modifiers offered)
/// and the consumer has yet to renegotiate to shared memory.
pub(super) fn buffer_usable(buffer: (i32, i32), shape: (u32, u32), dmabuf_offered: bool) -> bool {
    dmabuf_offered
        && (i64::from(buffer.0), i64::from(buffer.1)) == (i64::from(shape.0), i64::from(shape.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screencast::stream_buffers::BufferPool;

    #[test]
    fn a_resize_does_not_count_toward_the_shared_memory_fallback() {
        assert_eq!(DmabufOutcome::Rendered.render_result(), Some(true));
        assert_eq!(DmabufOutcome::Failed.render_result(), Some(false));
        assert_eq!(DmabufOutcome::Resized.render_result(), None);
    }

    #[test]
    fn a_drag_resize_never_reaches_the_failure_limit() {
        let mut pool = BufferPool::new(None, 4, 2);
        for _ in 0..100 {
            if let Some(rendered) = DmabufOutcome::Resized.render_result() {
                assert!(!pool.note_dmabuf_render(rendered));
            }
        }
        // The first real failure after the drag starts the count from zero.
        assert!(!pool.note_dmabuf_render(false));
    }

    #[test]
    fn buffers_of_another_size_or_without_dmabuf_offered_are_skipped() {
        assert!(buffer_usable((1274, 735), (1274, 735), true));
        assert!(!buffer_usable((1274, 735), (1375, 900), true));
        assert!(
            !buffer_usable((1274, 735), (1274, 735), false),
            "withdrawn DMA-BUF waits for the renegotiation"
        );
    }
}
