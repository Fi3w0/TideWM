//! Fills a metadata stream's cursor slot on the compositor thread.
//!
//! Runs when a frame is requested: where the pointer is in the captured
//! output or window, and what it looks like. The image is read on the CPU
//! (themed xcursor frames are already parsed, client cursors are `wl_shm`
//! buffers), so there is no GL work and no readback, and it is rebuilt only
//! when it changes. A pointer outside the captured area, a hidden pointer and
//! a locked session all publish the transparent "no cursor" image.
//!
//! Limits: only the root surface of a client cursor is read, and a cursor
//! that is not a readable `wl_shm` buffer of at most `MAX_EDGE` pixels (a
//! DMA-BUF cursor, say) is replaced by the themed default pointer.

use std::sync::{Arc, OnceLock};

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    input::pointer::{CursorIcon, CursorImageStatus, CursorImageSurfaceData},
    output::Output,
    reexports::wayland_server::{
        protocol::{wl_shm::Format, wl_surface::WlSurface},
        Resource,
    },
    utils::{Logical, Point},
    wayland::{compositor::with_states, shm::with_buffer_contents},
};

use super::{
    cursor_shm::{bitmap_from_shm, ShmLayout},
    cursor_slot::{ImageKey, SurfaceVersion},
    CastRegion, FrameTarget,
};
use crate::{
    capture::{output_capture_rect, output_capture_size, window_capture_size},
    cursor::bitmap::CursorBitmap,
    state::SessionLock,
    Tide,
};

/// The stream pixel `local` (logical, relative to the captured area's
/// origin) lands on, or `None` outside `size`.
pub(super) fn stream_pixel(
    local: Point<f64, Logical>,
    scale: f64,
    size: (i32, i32),
) -> Option<(i32, i32)> {
    let x = (local.x * scale).round();
    let y = (local.y * scale).round();
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let inside = |value: f64, edge: i32| value >= 0.0 && value < f64::from(edge);
    (inside(x, size.0) && inside(y, size.1)).then_some((x as i32, y as i32))
}

fn fallback_bitmap() -> Arc<CursorBitmap> {
    static GLYPH: OnceLock<Arc<CursorBitmap>> = OnceLock::new();
    GLYPH
        .get_or_init(|| Arc::new(CursorBitmap::fallback_glyph()))
        .clone()
}

/// The hotspot a client declared for its cursor surface, in surface pixels.
fn surface_hotspot(surface: &WlSurface) -> Point<i32, Logical> {
    with_states(surface, |states| {
        states
            .data_map
            .get::<CursorImageSurfaceData>()
            .map(|data| data.lock().unwrap().hotspot)
            .unwrap_or_default()
    })
}

/// Copies a client's `wl_shm` cursor buffer. `None` when the surface has no
/// readable shm buffer of an accepted format and size.
fn read_surface_cursor(
    surface: &WlSurface,
    scale: i32,
    hotspot: Point<i32, Logical>,
) -> Option<CursorBitmap> {
    let buffer = with_renderer_surface_state(surface, |state| state.buffer().cloned())??;
    let hot = (hotspot.x.checked_mul(scale)?, hotspot.y.checked_mul(scale)?);
    with_buffer_contents(&buffer, |ptr, len, data| {
        let opaque = match data.format {
            Format::Argb8888 => false,
            Format::Xrgb8888 => true,
            _ => return None,
        };
        let layout = ShmLayout {
            offset: usize::try_from(data.offset).ok()?,
            width: usize::try_from(data.width).ok()?,
            height: usize::try_from(data.height).ok()?,
            stride: usize::try_from(data.stride).ok()?,
            opaque,
        };
        // SAFETY: smithay maps the pool for `len` bytes and keeps the mapping
        // valid for the duration of this callback (it guards the access
        // against a client truncating the pool). The slice does not outlive
        // the callback; `bitmap_from_shm` checks every client-provided
        // offset and size against `len` before indexing.
        let pool = unsafe { std::slice::from_raw_parts(ptr, len) };
        bitmap_from_shm(pool, layout, hot)
    })
    .ok()
    .flatten()
}

impl Tide {
    /// Publishes the pointer for a metadata stream's next frame. No-op for
    /// streams in any other cursor mode. `window` is the captured window, or
    /// `None` for a whole output.
    pub(crate) fn update_cursor_slot(
        &mut self,
        target: &FrameTarget,
        output: &Output,
        window: Option<&WlSurface>,
    ) {
        if target.cursor.is_some() {
            let position = self.pointer_in_stream(output, window);
            self.publish_cursor_slot(target, output, position);
        }
    }

    /// [`Self::update_cursor_slot`] for a stream of `region` of `output`.
    pub(crate) fn update_region_cursor_slot(
        &mut self,
        target: &FrameTarget,
        output: &Output,
        region: CastRegion,
    ) {
        if target.cursor.is_some() {
            let position = self.pointer_in_region(output, region);
            self.publish_cursor_slot(target, output, position);
        }
    }

    /// Publishes the pointer at stream pixel `position`, or the empty image
    /// when it is outside the stream or hidden.
    fn publish_cursor_slot(
        &mut self,
        target: &FrameTarget,
        output: &Output,
        position: Option<(i32, i32)>,
    ) {
        let Some(slot) = target.cursor.as_ref() else {
            return;
        };
        let status = if matches!(self.session_lock, SessionLock::Unlocked) {
            self.capture_cursor_status()
        } else {
            CursorImageStatus::Hidden
        };
        let position = position.filter(|_| !matches!(status, CursorImageStatus::Hidden));
        let Some(position) = position else {
            let bitmap = (!slot.has_image(&ImageKey::Empty)).then(CursorBitmap::transparent);
            slot.update(ImageKey::Empty, bitmap, (-1, -1));
            return;
        };
        let (key, bitmap) = match &status {
            CursorImageStatus::Surface(surface) => {
                self.client_cursor(surface, output, |key| slot.has_image(key))
            }
            CursorImageStatus::Named(icon) => self.themed_cursor(output, *icon),
            CursorImageStatus::Hidden => return,
        };
        slot.update(key, bitmap, position);
    }

    /// The pointer in stream pixels, or `None` when it is outside the
    /// captured output or window.
    fn pointer_in_stream(&self, output: &Output, window: Option<&WlSurface>) -> Option<(i32, i32)> {
        let pointer = self.seat.get_pointer()?.current_location();
        let scale = output.current_scale().fractional_scale();
        let (local, size) = match window {
            None => {
                let origin = self.space.output_geometry(output)?.loc;
                let size = output_capture_size(output)?;
                (pointer - origin.to_f64(), (size.w, size.h))
            }
            Some(surface) => {
                let window = self.mapped_toplevel_window(surface)?;
                let placement = self
                    .render_placements(output)?
                    .into_iter()
                    .find(|placement| placement.window == window)?;
                // The point in the window's root surface coordinates, as
                // pointer input resolves it; `None` off the window.
                let (local, _) = self.placement_local_point(&placement, pointer)?;
                let bbox = window.bbox_with_popups();
                let size = window_capture_size(bbox.size.w, bbox.size.h, scale)?;
                (local - bbox.loc.to_f64(), size)
            }
        };
        stream_pixel(local, scale, size)
    }

    /// The pointer in the pixels of a `region` stream of `output`.
    fn pointer_in_region(&self, output: &Output, region: CastRegion) -> Option<(i32, i32)> {
        let pointer = self.seat.get_pointer()?.current_location();
        let scale = output.current_scale().fractional_scale();
        let origin = self.space.output_geometry(output)?.loc.to_f64();
        let rect = output_capture_rect(output, Some(region.rect()))?;
        let corner = Point::from((f64::from(rect.loc.x), f64::from(rect.loc.y))).downscale(scale);
        stream_pixel(pointer - origin - corner, scale, (rect.size.w, rect.size.h))
    }

    /// A named theme pointer: the theme's frame, or the built-in dot when
    /// there is no theme. The bitmap is `Some` for a theme frame because the
    /// theme already owns it; the dot is shared.
    fn themed_cursor(
        &mut self,
        output: &Output,
        icon: CursorIcon,
    ) -> (ImageKey, Option<Arc<CursorBitmap>>) {
        let time = self.start_time.elapsed();
        let frame = self
            .input
            .cursor_theme
            .as_mut()
            .and_then(|theme| theme.bitmap(output.current_scale(), time, icon));
        match frame {
            Some(bitmap) => (ImageKey::Frame(bitmap.clone()), Some(bitmap)),
            None => (ImageKey::Fallback, Some(fallback_bitmap())),
        }
    }

    /// A client cursor surface. The bitmap is built only when `unchanged`
    /// says the published image is not already this commit.
    fn client_cursor(
        &mut self,
        surface: &WlSurface,
        output: &Output,
        unchanged: impl Fn(&ImageKey) -> bool,
    ) -> (ImageKey, Option<Arc<CursorBitmap>>) {
        let state = with_renderer_surface_state(surface, |state| {
            (state.current_commit(), state.buffer_scale())
        });
        let Some((commit, scale)) = state else {
            return self.themed_cursor(output, CursorIcon::Default);
        };
        let hotspot = surface_hotspot(surface);
        let key = ImageKey::Surface {
            surface: surface.id(),
            version: SurfaceVersion {
                commit,
                scale,
                hotspot: (hotspot.x, hotspot.y),
            },
        };
        if unchanged(&key) {
            return (key, None);
        }
        let bitmap = match read_surface_cursor(surface, scale, hotspot) {
            Some(bitmap) => Arc::new(bitmap),
            // Not a readable shm cursor: show the default pointer under this
            // key, so it is not retried every frame.
            None => self
                .themed_cursor(output, CursorIcon::Default)
                .1
                .unwrap_or_else(fallback_bitmap),
        };
        (key, Some(bitmap))
    }
}

#[cfg(test)]
#[path = "cursor_source_tests.rs"]
mod tests;
