//! DRM side of monitor mirroring.
//!
//! A mirror target keeps its scanout surface but no longer belongs to the
//! desktop, so it draws nothing of its own: only the newest frame of its
//! source, fitted and centred on black (`Tide::mirror_frame_elements`). The
//! source feeds it from its own render: each frame it draws, it also renders
//! the picture its targets show (`feed_targets`), through the capture path.

use std::time::Duration;

use smithay::{
    backend::{
        drm::compositor::{FrameError, FrameFlags, PrimaryPlaneElement},
        renderer::gles::GlesRenderer,
    },
    output::Output,
};

use super::{animation_pacing, output_refresh_period, OutputRenderElements, SurfaceData};
use crate::Tide;

/// Black behind the bars around the picture.
const BARS: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Renders the frame the targets of `source` show. Runs at the start of
/// the source's own render, so the targets follow the source's frame rate.
pub(super) fn feed_targets(state: &mut Tide, source: &Output, renderer: &mut GlesRenderer) {
    if state.mirror_targets_of(source).is_empty() {
        return;
    }
    state.queue_mirror_frames_for(source, false);
    state.render_pending_captures(renderer, source, true);
}

/// Draws and queues one frame of a mirror target. Returns a retry delay
/// when the frame failed and nothing else will wake this surface.
pub(super) fn render(
    state: &mut Tide,
    surface: &mut SurfaceData,
    renderer: &mut GlesRenderer,
) -> Option<Duration> {
    surface.dirty = false;
    surface.async_state.prepare_for_compositor_frame();
    let elements = state.mirror_frame_elements(renderer, &surface.output);
    let rendered = surface.compositor.render_frame::<_, OutputRenderElements>(
        renderer,
        &elements,
        BARS,
        FrameFlags::empty(),
    );
    let failed = match rendered {
        Ok(frame) => {
            if frame.needs_sync() {
                if let PrimaryPlaneElement::Swapchain(element) = &frame.primary_element {
                    if let Err(error) = element.sync.wait() {
                        tracing::error!(%error, "GPU fence wait failed on a mirror frame");
                    }
                }
            }
            match surface.compositor.queue_frame(None) {
                Ok(()) => {
                    surface.async_state.note_sync_scanout_queued(None);
                    surface.pending = true;
                    surface.empty_frame_retry_pending = None;
                    false
                }
                // The picture did not change: nothing to show, no VBlank.
                Err(FrameError::EmptyFrame) => {
                    surface.async_state.clear_pending_arm();
                    false
                }
                Err(error) => {
                    surface.async_state.clear_pending_arm();
                    tracing::warn!(%error, "Failed to queue a mirror frame");
                    true
                }
            }
        }
        Err(error) => {
            tracing::warn!(%error, "Failed to render a mirror frame");
            true
        }
    };
    if failed {
        surface.dirty = true;
        surface.failed_frames = surface.failed_frames.saturating_add(1);
        return Some(animation_pacing::failed_frame_retry(
            output_refresh_period(&surface.output),
            surface.failed_frames,
        ));
    }
    surface.failed_frames = 0;
    None
}
