//! The handle a PipeWire stream and the compositor share for one stream's
//! frame requests: the latest frame, the cursor mode, and whether the stream
//! is still wanted.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use smithay::reexports::calloop::channel;

use super::{
    cursor_slot::CursorSlot, CursorMode, ScreencastEvent, ScreencastFrame, ScreencastSource,
};

#[derive(Clone)]
pub struct FrameTarget {
    pub(crate) frame: Arc<Mutex<Option<Arc<ScreencastFrame>>>>,
    pub(crate) draw_cursor: bool,
    /// The pointer published to a metadata stream; `None` for the other modes.
    pub(crate) cursor: Option<Arc<CursorSlot>>,
    pub(super) pending: Arc<AtomicBool>,
    pub(super) closed: Arc<AtomicBool>,
}

impl FrameTarget {
    pub(super) fn new(mode: CursorMode) -> Self {
        Self {
            frame: Arc::new(Mutex::new(None)),
            draw_cursor: mode.draws_cursor(),
            cursor: (mode == CursorMode::Metadata).then(|| Arc::new(CursorSlot::new())),
            pending: Arc::new(AtomicBool::new(false)),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) fn request(
        &self,
        sender: &channel::Sender<ScreencastEvent>,
        source: &ScreencastSource,
    ) {
        if !self.closed.load(Ordering::Acquire)
            && !self.pending.swap(true, Ordering::AcqRel)
            && sender
                .send(ScreencastEvent::FrameRequested {
                    source: source.clone(),
                    target: self.clone(),
                })
                .is_err()
        {
            self.pending.store(false, Ordering::Release);
        }
    }

    pub(crate) fn complete(&self, mut frame: Option<Arc<ScreencastFrame>>) {
        if self.closed.load(Ordering::Acquire) {
            frame = None;
        }
        *self.frame.lock().unwrap() = frame;
        self.pending.store(false, Ordering::Release);
    }

    /// Ends a request that produced no new frame while keeping the last one,
    /// so the stream holds its picture and the next request tries again.
    pub(crate) fn skip(&self) {
        self.pending.store(false, Ordering::Release);
    }

    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.complete(None);
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}
