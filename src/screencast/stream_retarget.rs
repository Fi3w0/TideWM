//! Applies a retarget to a live stream on its PipeWire thread: swaps the
//! source the producer asks frames for and, when the new source has another
//! size, offers the formats again at that size so the consumer renegotiates
//! on the same node.
//!
//! A consumer that follows format changes (OBS, Chromium and Firefox do)
//! sees one new format and new buffers; the node id never changes. Resizes
//! the source causes by itself (a window resized, an output mode change)
//! take the same path, at most once per `RESIZE_INTERVAL` so an interactive
//! resize does not renegotiate on every frame.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use pipewire::stream::Stream;

use super::{
    dmabuf_caps,
    ipc::ExitSlot,
    retarget::{Change, Retarget},
    stream_buffers::BufferPool,
    stream_format::{self, StreamShape},
    FrameTarget, ScreencastSource,
};

/// The shortest time between two size changes the source caused itself.
const RESIZE_INTERVAL: Duration = Duration::from_millis(250);

pub(super) struct Retargeter {
    source: Rc<RefCell<ScreencastSource>>,
    shape: Rc<Cell<StreamShape>>,
    pool: Rc<RefCell<BufferPool>>,
    target: FrameTarget,
    registry: ExitSlot,
    last_resize: Instant,
}

impl Retargeter {
    pub(super) fn new(
        source: Rc<RefCell<ScreencastSource>>,
        shape: Rc<Cell<StreamShape>>,
        pool: Rc<RefCell<BufferPool>>,
        target: FrameTarget,
        registry: ExitSlot,
    ) -> Self {
        Self {
            source,
            shape,
            pool,
            target,
            registry,
            last_resize: Instant::now() - RESIZE_INTERVAL,
        }
    }

    /// Applies the request waiting for this stream, if any.
    pub(super) fn poll(&mut self, stream: &Stream) {
        let allow_resize = self.last_resize.elapsed() >= RESIZE_INTERVAL;
        let change = self.target.take_change(&self.source.borrow(), allow_resize);
        match change {
            Some(Change::Retarget(request)) => self.apply(stream, request, false),
            Some(Change::Resize(request)) => self.apply(stream, request, true),
            None => {}
        }
    }

    fn apply(&mut self, stream: &Stream, request: Retarget, announce: bool) {
        let old = self.shape.get();
        let resized = (old.width, old.height) != (request.width, request.height);
        let moved = *self.source.borrow() != request.source;
        if !resized && !moved {
            return;
        }
        let window = matches!(request.source, ScreencastSource::Window(_));
        *self.source.borrow_mut() = request.source;
        self.target.switch_source();
        let renegotiate = {
            let mut pool = self.pool.borrow_mut();
            // An output cast with `block_capture` layers needs the CPU
            // readback that blacks them out, so DMA-BUF goes with a move
            // onto such an output.
            let dmabuf_lost =
                dmabuf_caps::current(window).is_none() && !pool.modifiers().is_empty();
            if dmabuf_lost {
                pool.disable_dmabuf("the new source needs shared memory");
            }
            if resized {
                pool.resize(request.width, request.height);
            }
            resized || dmabuf_lost
        };
        if !renegotiate {
            return;
        }
        let shape = StreamShape {
            width: request.width,
            height: request.height,
            ..old
        };
        self.shape.set(shape);
        let modifiers = self.pool.borrow().modifiers().to_vec();
        stream_format::offer_again(stream, shape, &modifiers);
        if resized {
            self.last_resize = Instant::now();
            if announce {
                self.registry.notify_resized(request.width, request.height);
            }
        }
        tracing::debug!(
            width = request.width,
            height = request.height,
            "Screencast stream renegotiating for a new source size"
        );
    }
}
