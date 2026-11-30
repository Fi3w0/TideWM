//! ext-image-copy-capture-v1 (screenshot) protocol handling.
//!
//! Uses Smithay's `image_copy_capture` + `image_capture_source` modules,
//! which cover the protocol boilerplate including buffer validation against
//! the advertised constraints. TideWM's own work is the actual capture: a
//! frame request is validated, queued as a `PendingCapture` (see
//! `src/capture.rs`), and drained by a backend render loop where a GL
//! renderer is available. Output and foreign-toplevel sources share the
//! same bounded render/readback queue.

use smithay::{
    output::{Output, WeakOutput},
    reexports::wayland_server::{protocol::wl_shm, Resource},
    utils::IsAlive,
    wayland::{
        image_capture_source::{
            ImageCaptureSource, ImageCaptureSourceHandler, OutputCaptureSourceHandler,
            OutputCaptureSourceState, ToplevelCaptureSourceHandler, ToplevelCaptureSourceState,
        },
        image_copy_capture::{
            BufferConstraints, CaptureFailureReason, Frame, ImageCopyCaptureHandler,
            ImageCopyCaptureState, Session, SessionRef,
        },
    },
};

use crate::{
    capture::{CaptureCompletion, PendingCapture},
    Smallvil,
};

/// Bounds compositor-owned session handles even if a client creates them
/// faster than the normal protocol cleanup tick can prune dead sessions.
const MAX_CAPTURE_SESSIONS: usize = 64;

impl ImageCaptureSourceHandler for Smallvil {
    fn source_destroyed(&mut self, _source: ImageCaptureSource) {
        // Sources only carry a WeakOutput (see `output_source_created`), so
        // there is nothing to tear down: capture of a destroyed output
        // already fails through the weak reference, at constraint time or
        // in `cleanup_capture`.
    }
}

impl OutputCaptureSourceHandler for Smallvil {
    fn output_capture_source_state(&mut self) -> &mut OutputCaptureSourceState {
        &mut self.output_capture_source_state
    }

    fn output_source_created(&mut self, source: ImageCaptureSource, output: &Output) {
        source.user_data().insert_if_missing(|| output.downgrade());
    }
}

impl ToplevelCaptureSourceHandler for Smallvil {
    fn toplevel_capture_source_state(&mut self) -> &mut ToplevelCaptureSourceState {
        &mut self.toplevel_capture_source_state
    }

    fn toplevel_source_created(
        &mut self,
        source: ImageCaptureSource,
        toplevel: smithay::wayland::foreign_toplevel_list::ForeignToplevelHandle,
    ) {
        let identifier = toplevel.identifier();
        if let Some(surface) = self.foreign_toplevels.iter().find_map(|(surface, handle)| {
            (handle.identifier() == identifier).then(|| surface.clone())
        }) {
            source.user_data().insert_if_missing(|| surface);
        }
    }
}

impl ImageCopyCaptureHandler for Smallvil {
    fn image_copy_capture_state(&mut self) -> &mut ImageCopyCaptureState {
        &mut self.image_copy_capture_state
    }

    fn capture_constraints(&mut self, source: &ImageCaptureSource) -> Option<BufferConstraints> {
        if let Some(surface) = source
            .user_data()
            .get::<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>(
        ) {
            let (_, size) = self.window_capture_target(surface)?;
            return Some(BufferConstraints {
                size,
                shm: vec![wl_shm::Format::Argb8888, wl_shm::Format::Xrgb8888],
                dma: None,
            });
        }
        let weak_output = source.user_data().get::<WeakOutput>()?;
        let output = weak_output.upgrade()?;
        Some(BufferConstraints {
            size: crate::capture::output_capture_size(&output)?,
            shm: vec![wl_shm::Format::Argb8888, wl_shm::Format::Xrgb8888],
            dma: None,
        })
    }

    fn new_session(&mut self, session: Session) {
        // The owned `Session` stops itself on drop, so it must be kept as
        // long as the client wants it. Dead sessions are filtered out on
        // the backend cleanup ticks (`cleanup_capture`).
        self.capture_sessions.retain(|session| session.alive());
        if self.capture_sessions.len() >= MAX_CAPTURE_SESSIONS {
            tracing::warn!(
                limit = MAX_CAPTURE_SESSIONS,
                "Capture session limit reached; stopping new session"
            );
            session.stop();
        } else {
            self.capture_sessions.push(session);
        }
    }

    fn frame(&mut self, session: &SessionRef, frame: Frame) {
        let source = session.source();
        let Some(client_id) = frame.buffer().client().map(|client| client.id()) else {
            frame.fail(CaptureFailureReason::Unknown);
            return;
        };
        if let Some(surface) = source
            .user_data()
            .get::<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>()
            .cloned()
        {
            match self.capture_output_for_screencast(&surface) {
                Some(output) => self.queue_capture(PendingCapture {
                    client_id: Some(client_id),
                    output,
                    window: Some(surface),
                    draw_cursor: false,
                    region: None,
                    completion: CaptureCompletion::Ext(frame),
                }),
                None => frame.fail(CaptureFailureReason::Unknown),
            }
            return;
        }
        let output = source
            .user_data()
            .get::<WeakOutput>()
            .and_then(WeakOutput::upgrade);
        match output {
            Some(output) => {
                self.queue_capture(PendingCapture {
                    client_id: Some(client_id),
                    output,
                    window: None,
                    draw_cursor: session.draw_cursor(),
                    region: None,
                    completion: CaptureCompletion::Ext(frame),
                });
            }
            None => frame.fail(CaptureFailureReason::Unknown),
        }
    }
}

impl Smallvil {
    pub(crate) fn capture_output_for_screencast(
        &self,
        surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    ) -> Option<Output> {
        self.rendered_output_for_surface(surface)
    }

    /// The output a window capture renders through and the buffer size it
    /// produces: the window with its popups, at that output's scale. The
    /// same numbers `render_one_capture` uses, so every per-window protocol
    /// advertises exactly the buffer it will fill.
    pub(crate) fn window_capture_target(
        &self,
        surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    ) -> Option<(Output, smithay::utils::Size<i32, smithay::utils::Buffer>)> {
        let window = self.mapped_toplevel_window(surface)?;
        let output = self.capture_output_for_screencast(surface)?;
        let scale = output.current_scale().fractional_scale();
        let geometry = window.bbox_with_popups();
        let size = window_capture_size(geometry.size.w, geometry.size.h, scale)?;
        Some((output, size.into()))
    }
}

/// Largest window capture edge in buffer pixels. A client controls its own
/// bounding box (viewport destinations, subsurface offsets), so the size is
/// capped where `w * h * 4` still fits the `i32` sizes the capture protocols
/// and PipeWire carry.
const MAX_WINDOW_CAPTURE_EDGE: i32 = 16384;

/// The buffer size of a window capture at `scale`, or `None` when the window
/// is larger than any capture TideWM will allocate.
fn window_capture_size(width: i32, height: i32, scale: f64) -> Option<(i32, i32)> {
    let edge = |logical: i32| {
        let pixels = (f64::from(logical) * scale).round().max(1.0);
        (pixels <= f64::from(MAX_WINDOW_CAPTURE_EDGE)).then_some(pixels as i32)
    };
    Some((edge(width)?, edge(height)?))
}

#[cfg(test)]
mod window_capture_size_tests {
    use super::{window_capture_size, MAX_WINDOW_CAPTURE_EDGE};

    #[test]
    fn window_captures_are_scaled_and_bounded() {
        assert_eq!(window_capture_size(800, 600, 1.25), Some((1000, 750)));
        assert_eq!(window_capture_size(0, 0, 1.0), Some((1, 1)));
        assert_eq!(
            window_capture_size(MAX_WINDOW_CAPTURE_EDGE, 10, 1.0),
            Some((MAX_WINDOW_CAPTURE_EDGE, 10))
        );
        assert_eq!(window_capture_size(1_000_000, 1_000_000, 1.0), None);
        assert_eq!(window_capture_size(14_000, 100, 1.25), None);
        assert_eq!(window_capture_size(i32::MAX, 1, 2.0), None);
    }
}
