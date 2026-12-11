//! Applies a negotiation step to a live PipeWire stream: answers a chosen
//! format with the matching params, or renegotiates on shared memory.

use std::cell::RefCell;

use pipewire::{spa::pod::Pod, stream::Stream};

use super::{
    stream_buffers::{BufferPool, Negotiated},
    stream_negotiation::{format_step, FormatStep},
    stream_pods::{self, BufferKind},
    stream_rate::StreamRate,
};

/// The size and rate a stream was started with.
#[derive(Clone, Copy)]
pub(super) struct StreamShape {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rate: StreamRate,
    /// Ask for a `SPA_META_Cursor` in every buffer (metadata cursor mode).
    pub(super) cursor_meta: bool,
}

impl StreamShape {
    /// The params that follow a chosen buffer type: its `Buffers` layout,
    /// plus the cursor meta when this stream carries the pointer.
    /// `update_params` replaces the whole set, so they go out together.
    fn buffer_params(self, kind: BufferKind) -> Vec<pipewire::spa::pod::Object> {
        let mut params = vec![stream_pods::buffers_param(kind, self.width, self.height)];
        if self.cursor_meta {
            params.push(stream_pods::cursor_meta_param());
        }
        params
    }

    fn offered_formats(
        self,
        modifiers: &[smithay::backend::allocator::Modifier],
    ) -> Vec<pipewire::spa::pod::Object> {
        stream_pods::offered_formats(self.width, self.height, self.rate, modifiers)
    }
}

/// Answers the format the consumer chose: fixates a DMA-BUF modifier, sets
/// the buffer type for `add_buffer`, or falls back to shared memory.
pub(super) fn format_changed(
    stream: &Stream,
    pool: &RefCell<BufferPool>,
    format: &Pod,
    shape: StreamShape,
) {
    let offer = stream_pods::modifier_offer(format);
    let params = {
        let mut pool = pool.borrow_mut();
        let fixated = pool.fixated;
        let step = format_step(offer.as_ref(), fixated, |modifiers| {
            pool.test_allocation(modifiers)
        });
        match step {
            FormatStep::Fixate(allocation) => {
                pool.fixated = Some(allocation);
                let mut formats = vec![stream_pods::video_format(
                    shape.width,
                    shape.height,
                    shape.rate,
                    &[allocation.modifier],
                )];
                formats.extend(shape.offered_formats(pool.modifiers()));
                formats
            }
            FormatStep::DmaBuf(allocation) => {
                pool.negotiate(Negotiated::DmaBuf(allocation.modifier));
                let kind = BufferKind::DmaBuf {
                    planes: allocation.planes,
                };
                shape.buffer_params(kind)
            }
            FormatStep::MemFd => {
                pool.negotiate(Negotiated::MemFd);
                shape.buffer_params(BufferKind::MemFd)
            }
            FormatStep::FallBack => {
                pool.disable_dmabuf("no buffer could be allocated in the chosen modifier");
                shape.offered_formats(&[])
            }
        }
    };
    update_params(stream, params);
}

/// Drops DMA-BUF from a stream after a failed allocation and offers shared
/// memory only, which makes PipeWire renegotiate the format.
pub(super) fn fall_back(
    stream: &Stream,
    pool: &RefCell<BufferPool>,
    shape: StreamShape,
    reason: &str,
) {
    pool.borrow_mut().disable_dmabuf(reason);
    update_params(stream, shape.offered_formats(&[]));
}

/// Offers the formats of `shape` again, in `modifiers` (none for shared
/// memory only). A new size or a lost DMA-BUF path makes the consumer pick a
/// format again, and the stream reallocates its buffers for it.
pub(super) fn offer_again(
    stream: &Stream,
    shape: StreamShape,
    modifiers: &[smithay::backend::allocator::Modifier],
) {
    update_params(stream, shape.offered_formats(modifiers));
}

fn update_params(stream: &Stream, params: Vec<pipewire::spa::pod::Object>) {
    let bytes = stream_pods::serialize_all(params);
    let mut pods = stream_pods::as_pods(&bytes);
    if pods.is_empty() {
        tracing::warn!("Failed to serialize screencast stream params");
        return;
    }
    if let Err(err) = stream.update_params(&mut pods) {
        tracing::warn!(%err, "Failed to update screencast stream params");
    }
}
