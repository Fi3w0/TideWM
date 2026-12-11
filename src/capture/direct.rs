//! Completion of captures that were rendered straight into a DMA-BUF
//! (wlr-screencopy DMA-BUF frames and PipeWire DMA-BUF screencasts), and the
//! panic guard around one capture render.
//!
//! Output and window captures share this path: the render fence has to be
//! observed before a consumer may read the buffer, and a render that panics
//! must not end the session.

use std::{cell::RefCell, rc::Rc, time::Instant};

use smithay::{
    backend::renderer::sync::SyncPoint,
    reexports::calloop::{generic::Generic, Interest, Mode, PostAction},
    utils::{Buffer as BufferCoords, Rectangle},
    wayland::image_copy_capture::CaptureFailureReason,
};

use super::CaptureCompletion;
use crate::Tide;

pub(crate) fn is_direct_dmabuf_completion(completion: &CaptureCompletion) -> bool {
    #[cfg(feature = "screencast")]
    {
        matches!(
            completion,
            CaptureCompletion::WlrDmabuf { .. } | CaptureCompletion::PipewireDmabuf { .. }
        )
    }
    #[cfg(not(feature = "screencast"))]
    {
        matches!(completion, CaptureCompletion::WlrDmabuf { .. })
    }
}

pub(crate) fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

pub(crate) fn run_guarded<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .map_err(|payload| panic_message(payload.as_ref()))
}

/// Hands a directly-rendered DMA-BUF capture back to its consumer once the
/// render fence is known signaled. Split out so it can run either inline
/// (fence already reached) or later, from a calloop callback watching the
/// exported fence FD -- see the `direct_completion` branch of
/// `render_one_capture`, M-03 in `report.md`.
fn complete_dmabuf_capture(
    start_time: Instant,
    rect: Rectangle<i32, BufferCoords>,
    completion: CaptureCompletion,
) {
    match completion {
        CaptureCompletion::WlrDmabuf {
            frame,
            report_damage,
            ..
        } => {
            if report_damage {
                frame.damage(0, 0, rect.size.w as u32, rect.size.h as u32);
            }
            let elapsed = start_time.elapsed();
            let secs = elapsed.as_secs();
            frame.ready(
                (secs >> 32) as u32,
                (secs & 0xFFFF_FFFF) as u32,
                elapsed.subsec_nanos(),
            );
        }
        #[cfg(feature = "screencast")]
        CaptureCompletion::PipewireDmabuf { done, .. } => {
            let _ = done.send(crate::screencast::DmabufOutcome::Rendered);
        }
        _ => unreachable!(),
    }
}

impl Tide {
    pub(crate) fn submit_direct_completion(
        &mut self,
        sync: SyncPoint,
        rect: Rectangle<i32, BufferCoords>,
        completion: CaptureCompletion,
    ) {
        // `ready` transfers the buffer back to the client. Unlike the
        // SHM readback path below, no map/copy operation implicitly
        // waits for GL, so the render fence must be observed before a
        // consumer may read/reuse the DMA-BUF. Blocking this thread on
        // it stalls input and every other client's protocol dispatch
        // for as long as a slow or wedged GPU takes to signal, so the
        // fence is exported and watched from the event loop instead of
        // waited on synchronously -- the same non-blocking completion
        // niri's screencopy/PipeWire cast paths use for this exact
        // problem (`Screencopy::submit_after_sync`,
        // `Cast::queue_after_sync`).
        if sync.is_reached() {
            complete_dmabuf_capture(self.start_time, rect, completion);
            return;
        }
        match sync.export() {
            Some(sync_fd) => {
                let start_time = self.start_time;
                // `insert_source` only returns the source, not the
                // callback, on failure, so `completion` is parked in a
                // shared cell rather than moved by value -- the failure
                // branch below can still recover and complete it
                // instead of silently dropping a client's request.
                let completion_cell = Rc::new(RefCell::new(Some(completion)));
                let callback_cell = Rc::clone(&completion_cell);
                let result = self.loop_handle.insert_source(
                    Generic::new(sync_fd, Interest::READ, Mode::OneShot),
                    move |_, _, _state: &mut Tide| {
                        if let Some(completion) = callback_cell.borrow_mut().take() {
                            complete_dmabuf_capture(start_time, rect, completion);
                        }
                        Ok(PostAction::Remove)
                    },
                );
                if let Err(err) = result {
                    tracing::warn!(
                        %err,
                        "Failed to watch DMA-BUF capture fence; completing without waiting for it"
                    );
                    if let Some(completion) = completion_cell.borrow_mut().take() {
                        complete_dmabuf_capture(start_time, rect, completion);
                    }
                }
            }
            None => {
                // The fence exists but this driver can't export it as a
                // native fence FD (pre-EGL_ANDROID_native_fence_sync),
                // outside this project's declared platform scope
                // (recent kernel/Mesa). Fall back to a blocking wait
                // rather than hand back a buffer the GPU may not have
                // finished writing.
                if let Err(err) = sync.wait() {
                    tracing::warn!(%err, "DMA-BUF capture fence wait failed");
                    completion.fail(CaptureFailureReason::Unknown);
                    return;
                }
                complete_dmabuf_capture(self.start_time, rect, completion);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_message_extracts_string_payloads_and_falls_back() {
        assert_eq!(panic_message(&"boom"), "boom");
        assert_eq!(panic_message(&String::from("owned boom")), "owned boom");
        assert_eq!(panic_message(&42u32), "non-string panic payload");
    }

    #[test]
    fn run_guarded_returns_value_or_converts_panic() {
        assert_eq!(run_guarded(|| 7), Ok(7));
        assert_eq!(
            run_guarded::<()>(|| panic!("capture exploded")),
            Err("capture exploded".to_string())
        );
        let code = 42;
        assert_eq!(
            run_guarded::<()>(|| panic!("code {code}")),
            Err("code 42".to_string())
        );
        assert_eq!(
            run_guarded::<()>(|| std::panic::panic_any(42u32)),
            Err("non-string panic payload".to_string())
        );
    }
}
