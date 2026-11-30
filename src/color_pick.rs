//! `pick-color`: the composited pixel under the next click.
//!
//! The waiting request, its timeout and its cancel rules are the shared pick
//! flow in `state/ipc.rs`. When the left click comes, this module turns the
//! pointer's logical position into one pixel on the output under it, at the
//! output's real scale, and queues an ordinary output capture through
//! `capture.rs` with a one-pixel region. The backend renders that capture
//! like any screenshot (same composition, session lock and `block_capture`
//! handling), and only that single pixel is read back from the GPU.

use serde_json::{json, Value};
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            gles::{GlesRenderer, GlesTarget},
            ExportMem,
        },
    },
    desktop::layer_map_for_output,
    output::Output,
    utils::{Buffer as BufferCoords, Logical, Physical, Point, Rectangle, Size, Transform},
};

use crate::{
    capture::{CaptureCompletion, PendingCapture},
    ipc::WindowPick,
    state::SessionLock,
    Smallvil,
};

/// Opaque black, what capture shows in place of `block_capture` content.
const BLOCKED: [u8; 4] = [0, 0, 0, 255];

/// A clicked `pick-color` on its way through the capture queue. It owns the
/// waiting IPC reply, so every way the capture ends answers the client.
pub struct ColorSample {
    pick: WindowPick,
    output: String,
    position: Point<f64, Logical>,
    pixel: Point<i32, BufferCoords>,
}

impl ColorSample {
    /// The one-pixel capture region this sample reads.
    pub(crate) fn region(&self) -> Rectangle<i32, BufferCoords> {
        Rectangle::new(self.pixel, Size::from((1, 1)))
    }

    /// Answers with the pixel's straight RGBA bytes.
    pub(crate) fn complete(self, [r, g, b, a]: [u8; 4]) {
        let data = json!({
            "output": self.output,
            "x": self.position.x,
            "y": self.position.y,
            "physical_x": self.pixel.x,
            "physical_y": self.pixel.y,
            "r": r,
            "g": g,
            "b": b,
            "a": a,
            "hex": format!("#{r:02x}{g:02x}{b:02x}"),
        });
        self.pick.reply(Ok(data));
    }

    pub(crate) fn fail(self) {
        self.pick.reply(Err("could not read the pixel"));
    }

    /// The output went away before it rendered the capture.
    pub(crate) fn output_unavailable(self) {
        self.pick.reply(Ok(Value::Null));
    }
}

/// The pixel at output-local logical `local`, in the output's upright pixel
/// space: the coordinates a screenshot of that output shows, at its real
/// (possibly fractional) scale. A rotated output swaps the axes of its mode,
/// so bounds come from the transformed mode size, not the scanout one.
/// `None` for a point outside the output or a degenerate scale or mode.
pub(crate) fn output_pixel(
    local: Point<f64, Logical>,
    scale: f64,
    transform: Transform,
    mode_size: Size<i32, Physical>,
) -> Option<Point<i32, BufferCoords>> {
    let upright = transform.transform_size(mode_size);
    if !scale.is_finite() || scale <= 0.0 || upright.w <= 0 || upright.h <= 0 {
        return None;
    }
    if !local.x.is_finite() || !local.y.is_finite() || local.x < 0.0 || local.y < 0.0 {
        return None;
    }
    let x = (local.x * scale).floor();
    let y = (local.y * scale).floor();
    // The logical size is the mode divided by the scale, rounded, so the
    // last logical column can land a fraction past the last pixel.
    let slack = scale.ceil();
    if x >= f64::from(upright.w) + slack || y >= f64::from(upright.h) + slack {
        return None;
    }
    Some(Point::from((
        (x as i32).min(upright.w - 1),
        (y as i32).min(upright.h - 1),
    )))
}

/// Reads one pixel of a rendered capture and answers the sample. A pixel
/// inside a `block_capture` layer reads as black, as it does in capture.
pub(crate) fn read_sample(
    renderer: &mut GlesRenderer,
    target: GlesTarget<'_>,
    pixel: Rectangle<i32, BufferCoords>,
    excluded: &[Rectangle<i32, BufferCoords>],
    sample: ColorSample,
) {
    // One pixel, not the whole frame: the readback region is the crop.
    let mapping = match renderer.copy_framebuffer(&target, pixel, Fourcc::Argb8888) {
        Ok(mapping) => mapping,
        Err(err) => {
            tracing::warn!(%err, "Failed to read back the picked pixel");
            sample.fail();
            return;
        }
    };
    drop(target);
    let bytes = match renderer.map_texture(&mapping) {
        Ok(bytes) => bytes,
        Err(err) => {
            tracing::warn!(%err, "Failed to map the picked pixel");
            sample.fail();
            return;
        }
    };
    // Argb8888 is B, G, R, A in memory, top-down like every capture readback.
    let Some(&[b, g, r, a]) = bytes.first_chunk::<4>() else {
        sample.fail();
        return;
    };
    if excluded.iter().any(|rect| rect.overlaps(pixel)) {
        sample.complete(BLOCKED);
    } else {
        sample.complete([r, g, b, a]);
    }
}

impl Smallvil {
    /// Answers a clicked `pick-color` at global logical `position`: null off
    /// every output, black over `block_capture` content, otherwise the pixel
    /// from a one-pixel capture of the output under the pointer.
    pub(crate) fn answer_color_pick(&mut self, pick: WindowPick, position: Point<f64, Logical>) {
        if !matches!(self.session_lock, SessionLock::Unlocked) {
            pick.reply(Err("the session is locked"));
            return;
        }
        let Some((sample, output)) = self.color_sample_at(pick, position) else {
            return;
        };
        if self.color_pick_blocked(&output, position) {
            sample.complete(BLOCKED);
            return;
        }
        let region = sample.region();
        self.queue_capture(PendingCapture {
            client_id: None,
            output,
            window: None,
            draw_cursor: false,
            region: Some(region),
            completion: CaptureCompletion::ColorPick(sample),
        });
    }

    /// Resolves the output and pixel under `position`, or answers null.
    fn color_sample_at(
        &self,
        pick: WindowPick,
        position: Point<f64, Logical>,
    ) -> Option<(ColorSample, Output)> {
        let located = self.output_for_point(position).and_then(|output| {
            let origin = self.space.output_geometry(&output)?.loc.to_f64();
            let mode = output.current_mode()?;
            let pixel = output_pixel(
                position - origin,
                output.current_scale().fractional_scale(),
                output.current_transform(),
                mode.size,
            )?;
            Some((output, pixel))
        });
        let Some((output, pixel)) = located else {
            pick.reply(Ok(Value::Null));
            return None;
        };
        let sample = ColorSample {
            pick,
            output: output.name(),
            position,
            pixel,
        };
        Some((sample, output))
    }

    /// Whether the pixel at `position` belongs to `block_capture` content: a
    /// window whose rules block capture, or a layer surface that does. Capture
    /// would show either as black, so the sample does too without rendering.
    fn color_pick_blocked(&self, output: &Output, position: Point<f64, Logical>) -> bool {
        let window_blocked = self
            .window_under(position)
            .and_then(|(window, _)| {
                window
                    .toplevel()
                    .map(|toplevel| toplevel.wl_surface().clone())
            })
            .is_some_and(|surface| self.resolve_window_rules_for(&surface).block_capture);
        if window_blocked {
            return true;
        }
        if !self.config.has_layer_capture_exclusions() {
            return false;
        }
        let origin = self
            .space
            .output_geometry(output)
            .map(|geo| geo.loc)
            .unwrap_or_default();
        let layer_map = layer_map_for_output(output);
        let blocked = layer_map
            .layers()
            .filter(|layer| self.config.layer_blocks_capture(layer.namespace()))
            .filter_map(|layer| layer_map.layer_geometry(layer))
            .any(|geo| {
                Rectangle::new(geo.loc + origin, geo.size)
                    .to_f64()
                    .contains(position)
            });
        blocked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(x: f64, y: f64, scale: f64, transform: Transform) -> Option<(i32, i32)> {
        output_pixel(
            Point::from((x, y)),
            scale,
            transform,
            Size::from((2560, 1440)),
        )
        .map(|point| (point.x, point.y))
    }

    #[test]
    fn logical_points_land_on_the_physical_pixel_at_fractional_scale() {
        // 2560x1440 at 1.25 is a 2048x1152 logical output.
        assert_eq!(pixel(0.0, 0.0, 1.25, Transform::Normal), Some((0, 0)));
        assert_eq!(pixel(0.79, 0.79, 1.25, Transform::Normal), Some((0, 0)));
        assert_eq!(pixel(0.8, 0.8, 1.25, Transform::Normal), Some((1, 1)));
        assert_eq!(
            pixel(1000.4, 600.2, 1.25, Transform::Normal),
            Some((1250, 750))
        );
        assert_eq!(
            pixel(2047.99, 1151.99, 1.25, Transform::Normal),
            Some((2559, 1439))
        );
        // Integer scale is the plain product.
        assert_eq!(pixel(10.5, 20.5, 2.0, Transform::Normal), Some((21, 41)));
    }

    #[test]
    fn a_rotated_output_bounds_the_pixel_by_its_upright_size() {
        // Rotated a quarter turn the same panel is 1152x2048 logical and
        // 1440x2560 upright pixels, so a point low on the screen is valid
        // even though its y is far past the scanout mode's height.
        for transform in [Transform::_90, Transform::_270, Transform::Flipped90] {
            assert_eq!(pixel(100.0, 2000.0, 1.25, transform), Some((125, 2500)));
            assert_eq!(pixel(1151.99, 2047.99, 1.25, transform), Some((1439, 2559)));
        }
        assert_eq!(pixel(100.0, 2000.0, 1.25, Transform::Normal), None);
        // Half turns keep the axes.
        assert_eq!(
            pixel(2047.99, 1151.99, 1.25, Transform::_180),
            Some((2559, 1439))
        );
    }

    #[test]
    fn points_off_the_output_or_degenerate_outputs_have_no_pixel() {
        assert_eq!(pixel(-0.1, 5.0, 1.25, Transform::Normal), None);
        assert_eq!(pixel(5.0, f64::NAN, 1.25, Transform::Normal), None);
        assert_eq!(pixel(5000.0, 5.0, 1.25, Transform::Normal), None);
        assert_eq!(pixel(5.0, 5.0, 0.0, Transform::Normal), None);
        assert_eq!(pixel(5.0, 5.0, f64::INFINITY, Transform::Normal), None);
        assert_eq!(
            output_pixel(
                Point::from((0.0, 0.0)),
                1.0,
                Transform::Normal,
                Size::from((0, 0))
            ),
            None
        );
    }
}
