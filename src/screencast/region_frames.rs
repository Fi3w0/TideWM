//! Queues a frame of a region stream on the compositor thread. The output
//! renders as for a monitor stream and the readback is cropped to the
//! region, so `block_capture` layers and the lock screen stay covered the
//! same way. Region streams use shared memory only (see
//! `dmabuf_caps::for_source`).

use super::{CastRegion, FrameTarget};
use crate::{
    capture::{output_capture_rect, CaptureCompletion, PendingCapture},
    state::Tide,
};

impl Tide {
    pub(super) fn queue_region_screencast_frame(
        &mut self,
        output_name: &str,
        region: CastRegion,
        target: FrameTarget,
    ) {
        let output = self
            .space
            .outputs()
            .find(|candidate| candidate.name() == output_name)
            .cloned();
        // The rect follows the output's current mode and scale; a new size
        // makes the stream renegotiate when the frame arrives.
        let rect = output
            .as_ref()
            .and_then(|output| output_capture_rect(output, Some(region.rect())));
        let (Some(output), Some(rect)) = (output, rect) else {
            // Off, unplugged, or the region is off the output now: keep the
            // stream and its last frame, like a monitor stream.
            target.skip();
            return;
        };
        if let Some(cast) = &self.screencast {
            cast.observe_target(&target);
        }
        self.update_region_cursor_slot(&target, &output, region);
        self.queue_capture(PendingCapture {
            client_id: None,
            output,
            window: None,
            draw_cursor: target.draw_cursor,
            region: Some(rect),
            completion: CaptureCompletion::Screencast(vec![target]),
        });
    }
}
