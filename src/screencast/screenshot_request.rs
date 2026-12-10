//! The compositor-thread half of the Screenshot portal backend: what the
//! DBus thread asks for, and how each ask turns into existing capture and
//! pick machinery.
//!
//! A screenshot is one ordinary output capture per output, queued through
//! `capture.rs` with the same frame target a monitor screencast uses, so the
//! session lock and `block_capture` handling are the shared ones. The DBus
//! thread waits for the frames and joins them (`screenshot_compose`).
//! `PickColor` is the `pick-color` flow in `state/ipc.rs`, with a socket pair
//! standing in for the IPC client.

use std::os::unix::net::UnixStream;
use std::sync::mpsc;

use super::screenshot_compose::Placement;
use super::{CursorMode, FrameTarget};
use crate::state::Tide;

/// One output's capture: the target its frame lands in and where the output
/// sits in the layout.
pub(crate) struct Shot {
    pub(super) target: FrameTarget,
    pub(super) placement: Placement,
}

pub(crate) enum ScreenshotRequest {
    /// Capture every powered output. The answer lists one `Shot` per output, or why
    /// nothing can be captured.
    Capture {
        reply: mpsc::SyncSender<Result<Vec<Shot>, &'static str>>,
    },
    /// Wait for a click and write the pixel under it, as an IPC `pick-color`
    /// reply line, to `stream`.
    PickColor { stream: UnixStream },
    /// The caller gave up on a `PickColor`; clear it if its socket is gone.
    PickClosed,
}

impl Tide {
    pub(crate) fn handle_screenshot_request(&mut self, request: ScreenshotRequest) {
        match request {
            ScreenshotRequest::Capture { reply } => {
                let _ = reply.send(self.queue_screenshot_captures());
            }
            ScreenshotRequest::PickColor { stream } => {
                self.begin_pick(
                    crate::ipc::PickKind::Color,
                    stream,
                    crate::ipc::ConnectionLease::detached(),
                    None,
                );
                // The caller may have closed the request before this event
                // ran, so its `PickClosed` came first and found nothing to
                // clear. A pick whose socket is already gone ends here.
                self.pick_waiting();
            }
            ScreenshotRequest::PickClosed => {
                // Drops the pick when its client is gone and puts the pointer
                // back to normal; a pick from someone still connected stays.
                self.pick_waiting();
            }
        }
    }

    fn queue_screenshot_captures(&mut self) -> Result<Vec<Shot>, &'static str> {
        if !matches!(self.session_lock, crate::state::SessionLock::Unlocked) {
            return Err("the session is locked");
        }
        let outputs: Vec<_> = self.space.outputs().cloned().collect();
        let mut shots = Vec::with_capacity(outputs.len());
        for output in outputs {
            // A powered-off output has nothing to capture: its captures are
            // closed, so it is left out rather than failing the screenshot.
            let (Some(geometry), Some(_mode)) =
                (self.space.output_geometry(&output), output.current_mode())
            else {
                continue;
            };
            if !self.wlr_output_power_management_state.is_on(&output) {
                continue;
            }
            let target = FrameTarget::new(CursorMode::Hidden);
            // `complete` clears this when the frame (or its failure) lands.
            target
                .pending
                .store(true, std::sync::atomic::Ordering::Release);
            shots.push(Shot {
                target: target.clone(),
                placement: Placement {
                    x: geometry.loc.x,
                    y: geometry.loc.y,
                    width: geometry.size.w,
                    height: geometry.size.h,
                    scale: output.current_scale().fractional_scale(),
                },
            });
            self.queue_screencast_frame(output, target);
        }
        if shots.is_empty() {
            Err("no output to capture")
        } else {
            Ok(shots)
        }
    }
}
