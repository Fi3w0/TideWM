//! The picture a mirror target shows.
//!
//! Each time the source output renders, the backend drains a
//! `CaptureCompletion::Mirror` capture for every target of that source: the
//! same offscreen composition a screenshot uses (windows, layers, wallpaper,
//! cursor), rendered into a texture at the source's own pixel size. The
//! target's own render pass then draws that texture scaled to fit, centred,
//! on black. The texture is sampled by the target's compositor, so differing
//! modes, refresh rates and scales need no special cases.

use std::collections::HashMap;

use smithay::{
    backend::renderer::{
        element::{
            texture::{TextureBuffer, TextureRenderElement},
            Kind,
        },
        gles::{GlesRenderer, GlesTexture},
    },
    output::Output,
    utils::{Buffer as BufferCoords, Logical, Physical, Point, Rectangle, Size, Transform},
};

use crate::{
    backend::udev::OutputRenderElements,
    capture::{CaptureCompletion, PendingCapture},
    state::Tide,
};

/// The newest source frame for one target.
pub(crate) struct MirrorFrame {
    texture: GlesTexture,
    size: Size<i32, BufferCoords>,
}

/// Newest frame per target output.
#[derive(Default)]
pub(crate) struct MirrorFrames {
    frames: HashMap<Output, MirrorFrame>,
}

impl MirrorFrames {
    pub(crate) fn forget(&mut self, target: &Output) {
        self.frames.remove(target);
    }

    /// The previous frame's texture when it has the size the next frame
    /// needs, so a steady mirror allocates nothing per frame.
    pub(crate) fn reusable(
        &self,
        target: &Output,
        size: Size<i32, BufferCoords>,
    ) -> Option<GlesTexture> {
        self.frames
            .get(target)
            .filter(|frame| frame.size == size)
            .map(|frame| frame.texture.clone())
    }
}

/// Where `content` lands on a `canvas` of physical pixels: the largest
/// rectangle with the content's aspect that fits, centred. Returns its
/// top-left corner and size, both in physical pixels.
pub(crate) fn letterbox(
    canvas: Size<i32, Physical>,
    content: Size<i32, BufferCoords>,
) -> Option<(Point<f64, Physical>, Size<f64, Physical>)> {
    if canvas.w <= 0 || canvas.h <= 0 || content.w <= 0 || content.h <= 0 {
        return None;
    }
    let fit = (f64::from(canvas.w) / f64::from(content.w))
        .min(f64::from(canvas.h) / f64::from(content.h));
    let size =
        Size::<f64, Physical>::from((f64::from(content.w) * fit, f64::from(content.h) * fit));
    let loc = Point::<f64, Physical>::from((
        ((f64::from(canvas.w) - size.w) / 2.0).round(),
        ((f64::from(canvas.h) - size.h) / 2.0).round(),
    ));
    Some((loc, size))
}

impl Tide {
    /// Queues a source-frame capture for every target of `source` that has
    /// none waiting. `wake` asks the backend for a redraw of `source` so it
    /// gets drained; the render loop calling this is already awake.
    pub(crate) fn queue_mirror_frames_for(&mut self, source: &Output, wake: bool) {
        for target in self.mirror_targets_of(source) {
            let waiting = self.pending_captures.iter().any(|capture| {
                matches!(&capture.completion, CaptureCompletion::Mirror { target: queued } if queued == &target)
            });
            if waiting {
                continue;
            }
            self.pending_captures.push(PendingCapture {
                client_id: None,
                output: source.clone(),
                window: None,
                draw_cursor: true,
                region: None,
                completion: CaptureCompletion::Mirror { target },
            });
        }
        if wake {
            self.request_output_redraw(source);
        }
    }

    /// Virtual sources never draw on a vblank, so a redraw request is their
    /// frame: queue the picture their targets show.
    pub(crate) fn queue_virtual_mirror_sources(&mut self, redraw: &crate::redraw::RedrawRequests) {
        let sources: Vec<Output> = self
            .mirrored_outputs()
            .map(|(_, source)| source)
            .filter(|source| self.is_virtual_output(source) && redraw.includes(source))
            .cloned()
            .collect();
        for source in sources {
            self.queue_mirror_frames_for(&source, false);
        }
    }

    /// A finished source frame: remember it and redraw the target.
    pub(crate) fn finish_mirror_capture(
        &mut self,
        texture: GlesTexture,
        size: Size<i32, BufferCoords>,
        target: &Output,
    ) {
        if !self.is_mirror_target(target) {
            return;
        }
        self.output_heads
            .mirrors
            .frames
            .frames
            .insert(target.clone(), MirrorFrame { texture, size });
        // The target is out of the space, so the scoped request would skip it.
        self.request_output_redraw_uncounted(target);
    }

    /// Everything a mirror target draws: the newest source frame fitted to
    /// the target's pixels. Empty (black) until the first frame arrives.
    pub(crate) fn mirror_frame_elements(
        &self,
        renderer: &GlesRenderer,
        target: &Output,
    ) -> Vec<OutputRenderElements> {
        let Some(frame) = self.output_heads.mirrors.frames.frames.get(target) else {
            return Vec::new();
        };
        let Some(mode) = target.current_mode() else {
            return Vec::new();
        };
        let canvas = target.current_transform().transform_size(mode.size);
        let canvas = Size::<i32, Physical>::from((canvas.w, canvas.h));
        let Some((loc, size)) = letterbox(canvas, frame.size) else {
            return Vec::new();
        };
        let scale = target.current_scale().fractional_scale();
        let logical = Size::<i32, Logical>::from((
            (size.w / scale).round().max(1.0) as i32,
            (size.h / scale).round().max(1.0) as i32,
        ));
        // The whole texture, named explicitly: without a source the
        // element would sample only a destination-sized corner of it.
        let source = Rectangle::<f64, Logical>::from_size(Size::<f64, Logical>::from((
            f64::from(frame.size.w),
            f64::from(frame.size.h),
        )));
        // A new buffer id each time marks the whole picture damaged, which
        // is right: the source rendered, so something changed.
        let buffer = TextureBuffer::from_texture(
            renderer,
            frame.texture.clone(),
            1,
            Transform::Normal,
            None,
        );
        vec![OutputRenderElements::Wallpaper(
            TextureRenderElement::from_texture_buffer(
                loc,
                &buffer,
                None,
                Some(source),
                Some(logical),
                Kind::Unspecified,
            ),
        )]
    }
}

#[cfg(test)]
#[path = "frames_tests.rs"]
mod tests;
