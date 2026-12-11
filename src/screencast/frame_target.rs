//! The handle a PipeWire stream and the compositor share for one stream's
//! frame requests: the latest frame, the cursor mode, and whether the stream
//! is still wanted.

use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc, Mutex,
};

use smithay::reexports::calloop::channel;

use super::{
    cursor_slot::CursorSlot,
    retarget::{Change, Retarget, RetargetSlot},
    CursorMode, ScreencastEvent, ScreencastFrame, ScreencastSource,
};

/// The `request_gen` of a handle no request was made through: never stale.
const UNVERSIONED: u32 = u32::MAX;

#[derive(Clone)]
pub struct FrameTarget {
    pub(crate) frame: Arc<Mutex<Option<Arc<ScreencastFrame>>>>,
    pub(crate) draw_cursor: bool,
    /// The pointer published to a metadata stream; `None` for the other modes.
    pub(crate) cursor: Option<Arc<CursorSlot>>,
    pub(super) pending: Arc<AtomicBool>,
    pub(super) closed: Arc<AtomicBool>,
    /// Requests to change what the stream captures; see `retarget`.
    retarget: Arc<Mutex<RetargetSlot>>,
    /// Counts retargets. A frame requested before the latest one belongs to
    /// the old source and is dropped when it completes.
    generation: Arc<AtomicU32>,
    /// The generation this copy was requested in.
    request_gen: u32,
}

impl FrameTarget {
    pub(crate) fn new(mode: CursorMode) -> Self {
        Self {
            frame: Arc::new(Mutex::new(None)),
            draw_cursor: mode.draws_cursor(),
            cursor: (mode == CursorMode::Metadata).then(|| Arc::new(CursorSlot::new())),
            pending: Arc::new(AtomicBool::new(false)),
            closed: Arc::new(AtomicBool::new(false)),
            retarget: Arc::default(),
            generation: Arc::default(),
            request_gen: UNVERSIONED,
        }
    }

    /// A copy for one request, stamped with the current source generation so
    /// its completion is dropped if the stream was retargeted meanwhile.
    pub(super) fn for_request(&self) -> Self {
        Self {
            request_gen: self.generation.load(Ordering::Acquire),
            ..self.clone()
        }
    }

    /// Whether this copy was requested from a source the stream has left.
    fn is_stale(&self) -> bool {
        self.request_gen != UNVERSIONED
            && self.request_gen != self.generation.load(Ordering::Acquire)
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
                    target: self.for_request(),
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
        {
            // The staleness check and the store share the frame lock that
            // `switch_source` holds while it bumps the generation, so a
            // frame of the old source cannot land after the switch.
            let mut slot = self.frame.lock().unwrap();
            if !self.is_stale() {
                *slot = frame;
            }
        }
        self.pending.store(false, Ordering::Release);
    }

    /// Ends a request that produced no new frame while keeping the last one,
    /// so the stream holds its picture and the next request tries again.
    pub(crate) fn skip(&self) {
        self.pending.store(false, Ordering::Release);
    }

    pub(crate) fn close(&self) {
        if self.is_stale() {
            // The source this request was made for is gone, the stream's
            // current one is not.
            self.pending.store(false, Ordering::Release);
            return;
        }
        self.closed.store(true, Ordering::Release);
        self.complete(None);
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Asks the stream to capture `request.source` at the given size,
    /// renegotiating its format when the size differs.
    pub(crate) fn post_retarget(&self, request: Retarget) {
        self.retarget.lock().unwrap().post_retarget(request);
    }

    /// Reports that `request.source` now produces frames of another size.
    pub(crate) fn post_resize(&self, request: Retarget) {
        self.retarget.lock().unwrap().post_resize(request);
    }

    /// The worker's next change for a stream capturing `current`.
    pub(crate) fn take_change(
        &self,
        current: &ScreencastSource,
        allow_resize: bool,
    ) -> Option<Change> {
        self.retarget.lock().unwrap().take(current, allow_resize)
    }

    /// Marks the source as changed: frames requested so far are dropped on
    /// completion and the held frame goes.
    pub(super) fn switch_source(&self) {
        let mut slot = self.frame.lock().unwrap();
        self.generation.fetch_add(1, Ordering::AcqRel);
        *slot = None;
    }
}

#[cfg(test)]
#[path = "frame_target_tests.rs"]
mod tests;
