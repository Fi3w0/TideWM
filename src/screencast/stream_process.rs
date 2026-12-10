//! What a stream does each time PipeWire wants a buffer: ask the compositor
//! for a frame, publish it in the dequeued buffer, and for a metadata stream
//! write the pointer into the buffer's cursor meta.
//!
//! A DMA-BUF is rendered into by the compositor and answered after the GL
//! fence; a memfd copies the newest owned BGRA readback. Runs on the
//! stream's PipeWire thread only.

use std::{cell::RefCell, rc::Rc, sync::mpsc, time::Duration};

use pipewire::stream::Stream;

use super::{
    cursor_meta::{clear_cursor, CursorWriter},
    shm_copy::copy_shm_frame,
    stream_buffers::BufferPool,
    stream_format::{self, StreamShape},
    FrameTarget, ScreencastEvent, ScreencastSource,
};

pub(super) struct FrameProducer {
    source: ScreencastSource,
    target: FrameTarget,
    compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
    pool: Rc<RefCell<BufferPool>>,
    shape: StreamShape,
    cursor: CursorWriter,
}

impl FrameProducer {
    pub(super) fn new(
        source: ScreencastSource,
        target: FrameTarget,
        compositor: smithay::reexports::calloop::channel::Sender<ScreencastEvent>,
        pool: Rc<RefCell<BufferPool>>,
        shape: StreamShape,
    ) -> Self {
        Self {
            source,
            target,
            compositor,
            pool,
            shape,
            cursor: CursorWriter::default(),
        }
    }

    /// Writes the pointer into the buffer `fd` after a frame was published.
    fn publish_cursor(&mut self, fd: i64) {
        let Some(slot) = &self.target.cursor else {
            return;
        };
        let snapshot = slot.snapshot();
        let mut pool = self.pool.borrow_mut();
        if let Some(meta) = pool.cursor_meta_mut(fd) {
            self.cursor.write(meta, &snapshot);
        }
    }

    /// Marks the buffer's cursor meta empty, so a frame that never renders
    /// does not carry the pointer of an older use of the buffer.
    fn clear_cursor(&self, fd: i64) {
        if self.target.cursor.is_none() {
            return;
        }
        if let Some(meta) = self.pool.borrow_mut().cursor_meta_mut(fd) {
            clear_cursor(meta);
        }
    }

    pub(super) fn process(&mut self, stream: &Stream) {
        let (width, height) = (self.shape.width, self.shape.height);
        let Some(mut buffer) = stream.dequeue_buffer() else {
            return;
        };
        let datas = buffer.datas_mut();
        let Some(data) = datas.first_mut() else {
            return;
        };
        // PipeWire reuses buffers and their chunk metadata. Mark this
        // one empty before any fallible branch; only a completed DMA-BUF
        // render or SHM copy below publishes a non-zero size.
        *data.chunk_mut().size_mut() = 0;
        let fd = data.as_raw().fd;
        self.clear_cursor(fd);

        let dmabuf = self.pool.borrow().dmabuf(fd).cloned();
        if let Some(dmabuf) = dmabuf {
            let (done_tx, done_rx) = mpsc::sync_channel(1);
            let sent = self
                .compositor
                .send(ScreencastEvent::DmabufFrameRequested {
                    source: self.source.clone(),
                    dmabuf: dmabuf.clone(),
                    target: self.target.clone(),
                    done: done_tx,
                })
                .is_ok();
            let rendered = sent && done_rx.recv_timeout(Duration::from_millis(100)) == Ok(true);
            if rendered {
                let planes = dmabuf.offsets().zip(dmabuf.strides());
                for (data, (offset, stride)) in datas.iter_mut().zip(planes) {
                    let chunk = data.chunk_mut();
                    *chunk.offset_mut() = offset;
                    *chunk.stride_mut() = stride as i32;
                    *chunk.size_mut() = stride.saturating_mul(height);
                }
                self.publish_cursor(fd);
            }
            // Queue the buffer back before renegotiating.
            drop(buffer);
            if self.pool.borrow_mut().note_dmabuf_render(rendered) {
                stream_format::fall_back(
                    stream,
                    &self.pool,
                    self.shape,
                    "the renderer could not draw into the negotiated DMA-BUF",
                );
            }
            return;
        }

        self.target.request(&self.compositor, &self.source);
        let expected_stride = width as usize * 4;
        // Clone only the Arc while holding the cross-thread lock; copying
        // a full frame must never stall the compositor's replacement of
        // the latest slot.
        let frame = self.target.frame.lock().unwrap().clone();
        if frame
            .as_ref()
            .is_some_and(|frame| frame.width != width || frame.height != height)
        {
            // PipeWire negotiated a fixed size for this node. Continuing
            // after an output modeset would produce an endless black
            // stream and request needless captures forever; disconnect
            // this node so the session can be started again at the fresh
            // dimensions.
            self.target.close();
        }
        let written = {
            let mut pool = self.pool.borrow_mut();
            let Some(destination) = pool.memfd_mut(fd) else {
                return;
            };
            copy_shm_frame(frame.as_deref(), width, height, destination)
        };
        let chunk = data.chunk_mut();
        *chunk.offset_mut() = 0;
        *chunk.stride_mut() = expected_stride as i32;
        *chunk.size_mut() = written as u32;
        if written > 0 {
            self.publish_cursor(fd);
        }
    }
}
