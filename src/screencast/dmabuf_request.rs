//! Queues a render straight into a stream's own DMA-BUF on the compositor
//! thread. Mirrors the shared-memory request: a missing monitor keeps the
//! stream, a gone window or a new `block_capture` layer rule ends it so the
//! session restarts with a fitting stream, and a source that now has another
//! size than the stream negotiated asks the stream to renegotiate.

use std::sync::mpsc;

use smithay::backend::allocator::{dmabuf::Dmabuf, Buffer};

use super::{retarget::Retarget, DmabufOutcome, FrameTarget, ScreencastSource};
use crate::{
    capture::{CaptureCompletion, PendingCapture},
    state::Tide,
};

impl Tide {
    pub(super) fn queue_screencast_dmabuf(
        &mut self,
        source: ScreencastSource,
        dmabuf: Dmabuf,
        target: FrameTarget,
        done: mpsc::SyncSender<DmabufOutcome>,
    ) {
        let requested = source.clone();
        let found = match source {
            ScreencastSource::Output(name) => {
                let output = self
                    .space
                    .outputs()
                    .find(|output| output.name() == name)
                    .cloned();
                let Some(output) = output else {
                    // Off or unplugged: hold the last frame until it returns.
                    let _ = done.send(DmabufOutcome::Failed);
                    return;
                };
                let size = crate::capture::output_capture_size(&output);
                Some((output, None, size))
            }
            ScreencastSource::Window(id) => self
                .foreign_toplevel_numeric_ids
                .iter()
                .find_map(|(surface, candidate)| (*candidate == id).then(|| surface.clone()))
                .and_then(|surface| {
                    self.window_capture_target(&surface)
                        .map(|(output, size)| (output, Some(surface), Some(size)))
                }),
            // Region streams never offer DMA-BUF (`dmabuf_caps::for_source`).
            ScreencastSource::Region { .. } => None,
        };
        let Some((output, window, size)) = found else {
            target.close();
            let _ = done.send(DmabufOutcome::Failed);
            return;
        };
        let excluded = window.is_none() && self.config.has_layer_capture_exclusions();
        let Some(size) = size.filter(|_| !excluded) else {
            target.close();
            let _ = done.send(DmabufOutcome::Failed);
            return;
        };
        if size != dmabuf.size() {
            if let (Ok(width), Ok(height)) = (u32::try_from(size.w), u32::try_from(size.h)) {
                target.post_resize(Retarget {
                    source: requested,
                    width,
                    height,
                });
            }
            let _ = done.send(DmabufOutcome::Resized);
            return;
        }
        if let Some(cast) = &self.screencast {
            cast.observe_target(&target);
        }
        self.update_cursor_slot(&target, &output, window.as_ref());
        self.queue_capture(PendingCapture {
            client_id: None,
            output,
            draw_cursor: window.is_none() && target.draw_cursor,
            window,
            region: None,
            completion: CaptureCompletion::PipewireDmabuf { dmabuf, done },
        });
    }
}
