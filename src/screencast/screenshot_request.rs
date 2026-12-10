//! The compositor-thread half of the Screenshot portal backend: what the
//! DBus thread asks for, and how each ask turns into existing capture and
//! pick machinery.
//!
//! A screenshot is one ordinary output capture per output, queued through
//! `capture.rs` with the same frame target a monitor screencast uses, so the
//! session lock and `block_capture` handling are the shared ones. The DBus
//! thread waits for the frames and joins them (`screenshot_compose`).
//! `PickColor` is the `pick-color` flow in `state/ipc.rs`, with a socket pair
//! standing in for the IPC client. An interactive screenshot is the
//! `pick-region` drag the same way, then one capture of the picked output
//! that the DBus thread crops to the rectangle.

use std::os::unix::net::UnixStream;
use std::sync::mpsc;

use smithay::{
    output::Output,
    utils::{Logical, Rectangle},
};

use super::screenshot_compose::Placement;
use super::{CursorMode, FrameTarget};
use crate::state::Tide;

/// One output's capture: the target its frame lands in and where the output
/// sits in the layout.
pub(crate) struct Shot {
    pub(super) target: FrameTarget,
    pub(super) placement: Placement,
    /// The part of the frame a region screenshot keeps, in the frame's
    /// pixels. `None` keeps all of it.
    pub(super) crop: Option<Crop>,
}

/// A rectangle of a frame in its pixels: left, top, width, height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Crop {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

pub(crate) enum ScreenshotRequest {
    /// Capture every powered output. The answer lists one `Shot` per output, or why
    /// nothing can be captured.
    Capture {
        reply: mpsc::SyncSender<Result<Vec<Shot>, &'static str>>,
    },
    /// Capture the part of one output a picked region covers. The region
    /// is in logical pixels from the output's top-left corner, as
    /// `pick-region` reports it. The answer is one `Shot` with its crop.
    CaptureRegion {
        output: String,
        region: Rectangle<i32, Logical>,
        reply: mpsc::SyncSender<Result<Vec<Shot>, &'static str>>,
    },
    /// Run the `pick-region` drag and write its reply line, the IPC one, to
    /// `stream`. The drag is the user's consent to the screenshot, so it
    /// never replaces a pick that runs, and `caption` is shown on every
    /// output to say which app asked.
    PickRegion { stream: UnixStream, caption: String },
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
            ScreenshotRequest::CaptureRegion {
                output,
                region,
                reply,
            } => {
                let _ = reply.send(self.queue_region_capture(&output, region));
            }
            ScreenshotRequest::PickRegion { stream, caption } => {
                self.begin_portal_region_pick(stream, caption);
                // Closed before this event ran: its `PickClosed` found nothing.
                self.region_pick_alive();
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
                self.region_pick_alive();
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
            shots.push(self.queue_output_shot(output, geometry, None));
        }
        if shots.is_empty() {
            Err("no output to capture")
        } else {
            Ok(shots)
        }
    }

    /// One capture of the output `name`, with the crop its part of the
    /// frame `region` covers.
    fn queue_region_capture(
        &mut self,
        name: &str,
        region: Rectangle<i32, Logical>,
    ) -> Result<Vec<Shot>, &'static str> {
        if !matches!(self.session_lock, crate::state::SessionLock::Unlocked) {
            return Err("the session is locked");
        }
        let output = self.output_by_name(name).ok_or("the output went away")?;
        let (Some(geometry), Some(_mode)) =
            (self.space.output_geometry(&output), output.current_mode())
        else {
            return Err("the output went away");
        };
        if !self.wlr_output_power_management_state.is_on(&output) {
            return Err("the output is switched off");
        }
        let crop = crate::capture::output_capture_rect(&output, Some(region))
            .map(|rect| Crop {
                x: rect.loc.x,
                y: rect.loc.y,
                width: rect.size.w,
                height: rect.size.h,
            })
            .ok_or("the region is not on the output")?;
        Ok(vec![self.queue_output_shot(output, geometry, Some(crop))])
    }

    /// Queues one frame of `output` and the shot that waits for it.
    fn queue_output_shot(
        &mut self,
        output: Output,
        geometry: Rectangle<i32, Logical>,
        crop: Option<Crop>,
    ) -> Shot {
        let target = FrameTarget::new(CursorMode::Hidden);
        // `complete` clears this when the frame (or its failure) lands.
        target
            .pending
            .store(true, std::sync::atomic::Ordering::Release);
        let shot = Shot {
            target: target.clone(),
            placement: Placement {
                x: geometry.loc.x,
                y: geometry.loc.y,
                width: geometry.size.w,
                height: geometry.size.h,
                scale: output.current_scale().fractional_scale(),
            },
            crop,
        };
        self.queue_screencast_frame(output, target);
        shot
    }
}
