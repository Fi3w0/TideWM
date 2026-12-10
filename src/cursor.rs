//! Themed pointer glyphs for the udev backend, loaded from standard xcursor
//! environment settings with a process-stable fallback dot. Winit relies on
//! the host compositor's cursor and does not render these elements.

pub(crate) mod bitmap;
mod footprint;

use std::{collections::HashMap, sync::OnceLock, time::Duration};

use smithay::{
    backend::allocator::Fourcc,
    backend::renderer::element::{
        memory::{MemoryRenderBuffer, MemoryRenderBufferRenderElement},
        Kind,
    },
    backend::renderer::gles::GlesRenderer,
    input::pointer::CursorIcon,
    output::Scale as OutputScale,
    utils::{Physical, Point, Transform},
};
use xcursor::{
    parser::{parse_xcursor, Image},
    CursorTheme,
};

pub(crate) const FALLBACK_SIZE: i32 = 14;
const RADIUS: f32 = 5.0;

/// Process-stable fallback buffer, retaining lazy imports per renderer context.
fn fallback_glyph_buffer() -> &'static MemoryRenderBuffer {
    static BUFFER: OnceLock<MemoryRenderBuffer> = OnceLock::new();

    BUFFER.get_or_init(|| {
        let pixels = bitmap::fallback_glyph_pixels();

        MemoryRenderBuffer::from_slice(
            &pixels,
            Fourcc::Argb8888,
            (FALLBACK_SIZE, FALLBACK_SIZE),
            1,
            Transform::Normal,
            None,
        )
    })
}

pub fn fallback_glyph_element(
    renderer: &mut GlesRenderer,
    location: (f64, f64),
) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
    MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        location,
        fallback_glyph_buffer(),
        None,
        None,
        None,
        Kind::Cursor,
    )
    .ok()
}

/// Lazily loaded xcursor theme. Missing icon results are cached by canonical
/// name; prepared buffers are cached separately by live integer asset scale.
pub struct Theme {
    theme: CursorTheme,
    size: u32,
    cache: HashMap<&'static str, Option<Vec<Image>>>,
    prepared: PreparedCache,
}

struct PreparedFrame {
    buffer: MemoryRenderBuffer,
    /// The same pixels on the CPU for screencast cursor metadata; `None`
    /// for a frame above `bitmap::MAX_EDGE`, which only the renderer draws.
    #[cfg_attr(not(feature = "screencast"), allow(dead_code))]
    bitmap: Option<std::sync::Arc<bitmap::CursorBitmap>>,
    xhot: u32,
    yhot: u32,
    delay: u32,
}

struct PreparedCursor {
    asset_scale: i32,
    frames: Vec<PreparedFrame>,
    total_delay: u128,
}

impl PreparedCursor {
    fn new(frames: &[Image], size: u32, asset_scale: i32) -> Option<Self> {
        let scale = u64::try_from(asset_scale).ok().filter(|scale| *scale > 0)?;
        let target = u64::from(size) * scale;
        let nearest = frames
            .iter()
            .min_by_key(|image| target.abs_diff(u64::from(image.size)))?;

        let frames: Vec<PreparedFrame> = frames
            .iter()
            .filter(|image| image.width == nearest.width && image.height == nearest.height)
            .filter_map(|image| {
                let width = i32::try_from(image.width).ok()?;
                let height = i32::try_from(image.height).ok()?;
                // Fourcc::Argb8888 is B,G,R,A per pixel in memory
                // (little-endian); xcursor gives R,G,B,A, so convert once
                // before the stable buffer enters the renderer cache.
                let mut bgra = image.pixels_rgba.clone();
                for pixel in bgra.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                let buffer = MemoryRenderBuffer::from_slice(
                    &bgra,
                    Fourcc::Argb8888,
                    (width, height),
                    asset_scale,
                    Transform::Normal,
                    None,
                );
                let bitmap = bitmap::CursorBitmap::new(
                    image.width,
                    image.height,
                    i32::try_from(image.xhot).ok()?,
                    i32::try_from(image.yhot).ok()?,
                    bgra,
                )
                .map(std::sync::Arc::new);
                Some(PreparedFrame {
                    buffer,
                    bitmap,
                    xhot: image.xhot,
                    yhot: image.yhot,
                    delay: image.delay.max(1),
                })
            })
            .collect();
        if frames.is_empty() {
            return None;
        }
        let total_delay = frames.iter().map(|frame| u128::from(frame.delay)).sum();
        Some(Self {
            asset_scale,
            frames,
            total_delay,
        })
    }

    fn frame(&self, time: Duration) -> &PreparedFrame {
        let mut millis = time.as_millis() % self.total_delay;
        for frame in &self.frames {
            let delay = u128::from(frame.delay);
            if millis < delay {
                return frame;
            }
            millis -= delay;
        }
        &self.frames[0]
    }
}

#[derive(Default)]
struct PreparedCache(HashMap<(&'static str, i32), PreparedCursor>);

impl PreparedCache {
    #[cfg(test)]
    fn get_or_insert_with(
        &mut self,
        key: (&'static str, i32),
        prepare: impl FnOnce() -> Option<PreparedCursor>,
    ) -> Option<&PreparedCursor> {
        if let std::collections::hash_map::Entry::Vacant(entry) = self.0.entry(key) {
            entry.insert(prepare()?);
        }
        self.0.get(&key)
    }

    fn retain_scales(&mut self, mut is_live: impl FnMut(i32) -> bool) {
        self.0.retain(|(_, scale), _| is_live(*scale));
    }
}

impl Theme {
    pub fn load() -> Option<Theme> {
        let name = crate::session_env::get("XCURSOR_THEME").unwrap_or_else(|| "default".into());
        let size = crate::session_env::get("XCURSOR_SIZE")
            .and_then(|s| s.parse().ok())
            .unwrap_or(24);

        let mut theme = Theme {
            theme: CursorTheme::load(&name),
            size,
            cache: HashMap::new(),
            prepared: PreparedCache::default(),
        };
        // A usable theme must provide its default cursor.
        theme.frames(CursorIcon::Default)?;
        Some(theme)
    }

    /// Loads and caches frames, trying legacy xcursor aliases after the CSS name.
    fn frames(&mut self, icon: CursorIcon) -> Option<&[Image]> {
        if !self.cache.contains_key(icon.name()) {
            let loaded = std::iter::once(icon.name())
                .chain(icon.alt_names().iter().copied())
                .find_map(|name| {
                    let path = self.theme.load_icon(name)?;
                    let data = std::fs::read(path).ok()?;
                    parse_xcursor(&data)
                });
            self.cache.insert(icon.name(), loaded);
        }
        self.cache.get(icon.name())?.as_deref()
    }

    /// Releases prepared frames for scales no live output uses. Parsed theme
    /// images stay lazy-cached per icon; the heavier BGRA buffers and their
    /// per-renderer textures are bounded by the live output-scale set.
    pub fn retain_scales(&mut self, is_live: impl FnMut(i32) -> bool) {
        self.prepared.retain_scales(is_live);
    }

    /// The prepared frame for `icon` at `output_scale` and animation time
    /// `time`, with the integer asset scale it was prepared at. An icon the
    /// theme lacks resolves to the default pointer.
    fn prepared_frame(
        &mut self,
        output_scale: OutputScale,
        time: Duration,
        icon: CursorIcon,
    ) -> Option<(i32, &PreparedFrame)> {
        let asset_scale = output_scale.integer_scale();
        if asset_scale <= 0 {
            return None;
        }
        // Resolve in two steps to release the first mutable borrow before
        // loading the visible fallback cursor.
        let icon = if self.frames(icon).is_some() {
            icon
        } else {
            CursorIcon::Default
        };
        let key = (icon.name(), asset_scale);
        if !self.prepared.0.contains_key(&key) {
            let size = self.size;
            let prepared = {
                let frames = self.frames(icon)?;
                PreparedCursor::new(frames, size, asset_scale)?
            };
            self.prepared.0.insert(key, prepared);
        }
        let cursor = self.prepared.0.get(&key)?;
        Some((cursor.asset_scale, cursor.frame(time)))
    }

    /// The CPU copy of the pointer image `render_element` would draw, for
    /// screencast cursor metadata. `None` when the frame is too large for a
    /// bitmap; callers then use another image.
    #[cfg(feature = "screencast")]
    pub fn bitmap(
        &mut self,
        output_scale: OutputScale,
        time: Duration,
        icon: CursorIcon,
    ) -> Option<std::sync::Arc<bitmap::CursorBitmap>> {
        self.prepared_frame(output_scale, time, icon)?
            .1
            .bitmap
            .clone()
    }

    /// `local` is the pointer's output-local physical position (hotspot not
    /// yet subtracted -- the chosen frame's own `xhot`/`yhot` is what gets
    /// subtracted here, since it's specific to that frame's bitmap).
    pub fn render_element(
        &mut self,
        renderer: &mut GlesRenderer,
        local: Point<f64, Physical>,
        output_scale: OutputScale,
        time: Duration,
        icon: CursorIcon,
    ) -> Option<MemoryRenderBufferRenderElement<GlesRenderer>> {
        let fractional_scale = output_scale.fractional_scale();
        if !fractional_scale.is_finite() || fractional_scale <= 0.0 {
            return None;
        }
        let (asset_scale, frame) = self.prepared_frame(output_scale, time, icon)?;
        // The selected xcursor bitmap is tagged with its integer asset scale,
        // while pointer placement stays at the output's precise fractional
        // scale. Convert the bitmap-pixel hotspot through logical space before
        // subtracting it from the already-physical pointer coordinate.
        let hotspot_scale = fractional_scale / f64::from(asset_scale);
        let location = (
            local.x - f64::from(frame.xhot) * hotspot_scale,
            local.y - f64::from(frame.yhot) * hotspot_scale,
        );
        MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            location,
            &frame.buffer,
            None,
            None,
            None,
            Kind::Cursor,
        )
        .ok()
    }
}

#[cfg(test)]
mod tests;
