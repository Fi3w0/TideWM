//! Queues a render straight into a stream's own DMA-BUF on the compositor
//! thread. Mirrors the shared-memory request: a missing monitor keeps the
//! stream, while a gone window, a size the stream did not negotiate or a
//! new `block_capture` layer rule ends it so the session restarts with a
//! fitting stream.

use std::sync::mpsc;

use smithay::backend::allocator::{dmabuf::Dmabuf, Buffer};

use super::{FrameTarget, ScreencastSource};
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
        done: mpsc::SyncSender<bool>,
    ) {
        let found = match source {
            ScreencastSource::Output(name) => {
                let output = self
                    .space
                    .outputs()
                    .find(|output| output.name() == name)
                    .cloned();
                let Some(output) = output else {
                    // Off or unplugged: hold the last frame until it returns.
                    let _ = done.send(false);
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
        };
        let Some((output, window, size)) = found else {
            target.close();
            let _ = done.send(false);
            return;
        };
        let excluded = window.is_none() && self.config.has_layer_capture_exclusions();
        if excluded || size != Some(dmabuf.size()) {
            target.close();
            let _ = done.send(false);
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
