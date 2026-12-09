//! The spread's title lines, kept between frames.
//!
//! A title is rasterised once for a title, a width and a colour, and drawn
//! from then on until one of them changes. The width is taken in steps (see
//! `Tide::overview_title_elements`), so a card that grows during the zoom
//! does not rasterise its title on every frame.

use std::collections::HashMap;

use smithay::{
    backend::renderer::element::memory::MemoryRenderBuffer,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};

struct Entry {
    title: String,
    width: i32,
    scale: u64,
    color: [u8; 3],
    /// `None` when the line could not be rasterised: the title is skipped.
    line: Option<(MemoryRenderBuffer, i32, i32)>,
}

/// One rasterised title line: its buffer and the buffer's size in pixels.
pub(crate) type Line<'a> = (&'a MemoryRenderBuffer, i32, i32);

#[derive(Default)]
pub(crate) struct TitleCache {
    #[allow(clippy::mutable_key_type)] // keyed by the client's surface handle
    entries: HashMap<WlSurface, Entry>,
    /// How many lines were rasterised, for tests.
    pub(crate) rasters: usize,
}

impl TitleCache {
    /// The line for `surface`'s `title`, `width` logical pixels wide, raster
    /// only when the title, width, scale or colour differ from last time.
    #[allow(clippy::mutable_key_type)]
    pub(crate) fn line(
        &mut self,
        surface: &WlSurface,
        title: &str,
        width: i32,
        scale: f64,
        color: [u8; 3],
    ) -> Option<Line<'_>> {
        let scale_bits = scale.to_bits();
        let fresh = self.entries.get(surface).is_some_and(|entry| {
            entry.title == title
                && entry.width == width
                && entry.scale == scale_bits
                && entry.color == color
        });
        if !fresh {
            self.rasters += 1;
            self.entries.insert(
                surface.clone(),
                Entry {
                    title: title.to_string(),
                    width,
                    scale: scale_bits,
                    color,
                    line: crate::overview_title::title_buffer(title, width, scale, color),
                },
            );
        }
        self.entries
            .get(surface)
            .and_then(|entry| entry.line.as_ref())
            .map(|(buffer, w, h)| (buffer, *w, *h))
    }

    /// Forgets the lines of cards that are gone.
    pub(crate) fn retain(&mut self, keep: impl Fn(&WlSurface) -> bool) {
        self.entries.retain(|surface, _| keep(surface));
    }
}
