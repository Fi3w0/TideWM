//! The title line under a spread card: one line of text, ellipsized to the
//! card's width, on a transparent buffer.
//!
//! The text goes through the same bounded raster the popups and the tab strip
//! use (`text::draw_line`), which gives every glyph at least one pixel of
//! advance, so a title full of zero-width characters can neither stall the
//! pen nor draw outside the buffer. Glyphs the bundled font lacks (CJK) are
//! drawn from a system font found through fontconfig, like everywhere else
//! (`font_fallback`); with none installed they come out as its fallback glyph.

use smithay::{
    backend::{allocator::Fourcc, renderer::element::memory::MemoryRenderBuffer},
    utils::Transform,
};

/// Height of the title line, logical pixels.
pub(crate) const TITLE_HEIGHT: i32 = 18;
/// Space between a card and its title line, logical pixels.
pub(crate) const TITLE_GAP: i32 = 4;
/// What a card's slot keeps free under it for the title.
pub(crate) const TITLE_ROOM: i32 = TITLE_HEIGHT + TITLE_GAP;
const FONT_SIZE: f32 = 13.0;
/// Titles come from clients: only this many bytes are looked at.
const MAX_TITLE_BYTES: usize = 1024;

/// The title as premultiplied ARGB8888 pixels and the buffer's size, for a line `width` logical pixels wide at `scale`. The
/// text is centred. `None` when the size is empty or absurd.
pub(crate) fn title_pixels(
    title: &str,
    width: i32,
    scale: f64,
    color: [u8; 3],
) -> Option<(Vec<u8>, i32, i32)> {
    let scale = scale.clamp(0.25, 8.0);
    let w = (f64::from(width) * scale).ceil() as i32;
    let h = (f64::from(TITLE_HEIGHT) * scale).ceil() as i32;
    let len = crate::text::checked_argb_len(w, h)?;
    if w > 16_384 {
        return None;
    }
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(len).ok()?;
    pixels.resize(len, 0);
    let text = crate::text::bounded_text(title, MAX_TITLE_BYTES);
    let font = crate::text::bundled_font();
    let size = FONT_SIZE * scale as f32;
    let used = crate::text::line_width(&font, &text, size, w);
    let pad = ((w - used) / 2).max(0);
    crate::text::draw_line(
        &mut pixels,
        w,
        h,
        &font,
        &text,
        size,
        (0, 0, w, h),
        pad,
        [
            f32::from(color[0]) / 255.0,
            f32::from(color[1]) / 255.0,
            f32::from(color[2]) / 255.0,
            1.0,
        ],
    );
    Some((pixels, w, h))
}

/// The same line as a buffer the renderer can draw, with its size in pixels.
pub(crate) fn title_buffer(
    title: &str,
    width: i32,
    scale: f64,
    color: [u8; 3],
) -> Option<(MemoryRenderBuffer, i32, i32)> {
    let (pixels, w, h) = title_pixels(title, width, scale, color)?;
    let buffer = MemoryRenderBuffer::from_slice(
        &pixels,
        Fourcc::Argb8888,
        (w, h),
        1,
        Transform::Normal,
        None,
    );
    Some((buffer, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The columns that hold any ink, as `(first, last)`.
    fn ink(pixels: &[u8], w: i32, h: i32) -> Option<(i32, i32)> {
        let columns: Vec<i32> = (0..w)
            .filter(|x| (0..h).any(|y| pixels[((y * w + x) * 4 + 3) as usize] != 0))
            .collect();
        Some((*columns.first()?, *columns.last()?))
    }

    const WHITE: [u8; 3] = [255, 255, 255];

    #[test]
    fn a_short_title_is_centred() {
        let (pixels, w, h) = title_pixels("Files", 200, 1.0, WHITE).unwrap();
        assert_eq!((w, h), (200, TITLE_HEIGHT));
        let (first, last) = ink(&pixels, w, h).expect("the title has ink");
        let left = first;
        let right = w - 1 - last;
        assert!((left - right).abs() <= 6, "left {left}, right {right}");
    }

    #[test]
    fn a_long_title_is_cut_with_an_ellipsis_inside_the_width() {
        let long = "w".repeat(500);
        let (pixels, w, h) = title_pixels(&long, 120, 1.0, WHITE).unwrap();
        let (first, last) = ink(&pixels, w, h).unwrap();
        assert!(
            first <= 8 && last >= w - 20 && last < w,
            "{first}..{last} of {w}"
        );
    }

    #[test]
    fn an_empty_title_and_zero_width_characters_draw_nothing_stray() {
        let (pixels, w, h) = title_pixels("", 100, 1.0, WHITE).unwrap();
        assert!(ink(&pixels, w, h).is_none());
        // A title of joiners and combining marks stays on one line, in bounds.
        let (pixels, w, h) =
            title_pixels(&"\u{200d}\u{200b}\u{0301}".repeat(400), 100, 1.0, WHITE).unwrap();
        assert_eq!(pixels.len() as i32, w * h * 4);
    }

    #[test]
    fn cjk_titles_stay_inside_the_buffer() {
        let (pixels, w, h) = title_pixels("日本語のタイトル ウィンドウ", 160, 1.0, WHITE).unwrap();
        if let Some((first, last)) = ink(&pixels, w, h) {
            assert!(first >= 0 && last < w);
        }
    }

    /// With a system CJK font installed, different ideographs draw different
    /// shapes; the bundled font's single fallback box would make them equal.
    #[test]
    fn cjk_titles_use_a_system_font_when_one_is_installed() {
        let bundled = crate::text::bundled_font();
        if crate::visual::font_fallback::glyph_if_missing(&bundled, '日', 13.0).is_none() {
            println!("no system font with CJK glyphs, skipped");
            return;
        }
        let (sun, w, h) = title_pixels("日", 40, 1.0, WHITE).unwrap();
        let (book, _, _) = title_pixels("本", 40, 1.0, WHITE).unwrap();
        assert!(ink(&sun, w, h).is_some());
        assert_ne!(sun, book);
    }

    #[test]
    fn the_buffer_follows_the_output_scale_and_refuses_nonsense() {
        let (_, w, h) = title_pixels("x", 100, 1.5, WHITE).unwrap();
        assert_eq!((w, h), (150, 27));
        assert!(title_pixels("x", 0, 1.0, WHITE).is_none());
        assert!(title_pixels("x", -4, 1.0, WHITE).is_none());
        assert!(title_pixels("x", 1_000_000, 1.0, WHITE).is_none());
    }

    #[test]
    fn a_huge_title_is_bounded_before_it_is_looked_at() {
        let huge = "a".repeat(8 * 1024 * 1024);
        let (pixels, w, h) = title_pixels(&huge, 200, 1.0, WHITE).unwrap();
        assert_eq!(pixels.len() as i32, w * h * 4);
    }
}
