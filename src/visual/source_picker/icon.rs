//! An application icon for the picker: decoded from PNG bytes, bounded in
//! size, and sampled into whatever box the painter asks for.
//!
//! Finding the file (desktop entry, icon theme) is the compositor's job;
//! this only turns bytes it found into pixels. Icon files come from the
//! user's system, so their dimensions and sizes are checked before any
//! allocation that depends on them.

use std::io::Cursor;

/// Largest icon file read, and largest side decoded.
pub(crate) const MAX_FILE: u64 = 2 * 1024 * 1024;
const MAX_SIDE: u32 = 1024;
/// Icons are kept at most this many pixels on a side once loaded: the
/// picker never draws one bigger than 44 logical pixels.
const KEEP_SIDE: u32 = 128;

/// An icon's pixels: premultiplied RGBA8, row-major.
pub(crate) struct AppIcon {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl AppIcon {
    /// Decodes a PNG. `None` when it is malformed, too large, or empty.
    pub(crate) fn from_png(bytes: &[u8]) -> Option<Self> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = decoder.read_info().ok()?;
        let header = reader.info();
        if header.width == 0
            || header.height == 0
            || header.width > MAX_SIDE
            || header.height > MAX_SIDE
        {
            return None;
        }
        let mut data = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut data).ok()?;
        let channels = match info.color_type {
            png::ColorType::Rgba => 4,
            png::ColorType::Rgb => 3,
            png::ColorType::GrayscaleAlpha => 2,
            png::ColorType::Grayscale => 1,
            png::ColorType::Indexed => return None,
        };
        let (width, height) = (info.width, info.height);
        let stride = info.line_size;
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height as usize {
            let row = data.get(y * stride..y * stride + width as usize * channels)?;
            for pixel in row.chunks_exact(channels) {
                let [r, g, b, a] = match *pixel {
                    [r, g, b, a] => [r, g, b, a],
                    [r, g, b] => [r, g, b, 255],
                    [l, a] => [l, l, l, a],
                    [l] => [l, l, l, 255],
                    _ => return None,
                };
                rgba.extend_from_slice(&[r, g, b, a]);
            }
        }
        Some(Self::from_rgba(width, height, &rgba))
    }

    /// Takes straight RGBA8 pixels, shrinking them to the kept size.
    pub(crate) fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Self {
        let premultiplied: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let a = f32::from(p[3]) / 255.0;
                let scale = |value: u8| (f32::from(value) * a).round() as u8;
                [scale(p[0]), scale(p[1]), scale(p[2]), p[3]]
            })
            .collect();
        let full = Self {
            width,
            height,
            pixels: premultiplied,
        };
        let side = width.max(height);
        if side <= KEEP_SIDE {
            return full;
        }
        let (w, h) = (
            (width * KEEP_SIDE / side).max(1),
            (height * KEEP_SIDE / side).max(1),
        );
        let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let color = full.sample((x, y), (w as i32, h as i32));
                pixels.extend(color.map(|value| (value * 255.0).round() as u8));
            }
        }
        Self {
            width: w,
            height: h,
            pixels,
        }
    }

    /// The premultiplied color of pixel `at` when the icon is drawn
    /// `size` pixels big: an area average when shrinking, bilinear when
    /// growing.
    pub(crate) fn sample(&self, at: (i32, i32), size: (i32, i32)) -> [f32; 4] {
        let (sw, sh) = (self.width as f32, self.height as f32);
        let (dw, dh) = (size.0.max(1) as f32, size.1.max(1) as f32);
        let (fx, fy) = (sw / dw, sh / dh);
        if fx <= 1.0 && fy <= 1.0 {
            let u = ((at.0 as f32 + 0.5) * fx - 0.5).clamp(0.0, sw - 1.0);
            let v = ((at.1 as f32 + 0.5) * fy - 0.5).clamp(0.0, sh - 1.0);
            let (x0, y0) = (u.floor() as u32, v.floor() as u32);
            let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
            let (tx, ty) = (u - x0 as f32, v - y0 as f32);
            let mut out = [0.0; 4];
            for (x, y, weight) in [
                (x0, y0, (1.0 - tx) * (1.0 - ty)),
                (x1, y0, tx * (1.0 - ty)),
                (x0, y1, (1.0 - tx) * ty),
                (x1, y1, tx * ty),
            ] {
                let pixel = self.pixel(x, y);
                for (channel, value) in out.iter_mut().zip(pixel) {
                    *channel += value * weight;
                }
            }
            return out;
        }
        let (x0, y0) = (at.0 as f32 * fx, at.1 as f32 * fy);
        let span = |start: f32, factor: f32, limit: u32| {
            let first = start.floor() as u32;
            let last = ((start + factor).ceil() as u32).clamp(first + 1, limit);
            first.min(limit - 1)..last
        };
        let mut out = [0.0; 4];
        let mut count = 0.0;
        for y in span(y0, fy, self.height) {
            for x in span(x0, fx, self.width) {
                for (channel, value) in out.iter_mut().zip(self.pixel(x, y)) {
                    *channel += value;
                }
                count += 1.0;
            }
        }
        out.map(|value| value / f32::max(count, 1.0))
    }

    fn pixel(&self, x: u32, y: u32) -> [f32; 4] {
        let i = (y as usize * self.width as usize + x as usize) * 4;
        self.pixels.get(i..i + 4).map_or([0.0; 4], |p| {
            [p[0], p[1], p[2], p[3]].map(|value| f32::from(value) / 255.0)
        })
    }
}

/// Up to three initials of `name`, for the tile shown without an icon.
pub(crate) fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c == '.' || c == '-' || c == '_')
        .filter(|word| word.chars().next().is_some_and(char::is_alphanumeric))
        .collect();
    let letters: String = words
        .iter()
        .take(3)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        "?".to_string()
    } else {
        letters
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(rgba).unwrap();
        drop(writer);
        bytes
    }

    #[test]
    fn decodes_and_samples_a_png() {
        let red = [255, 0, 0, 255].repeat(4 * 4);
        let icon = AppIcon::from_png(&encode(4, 4, &red)).unwrap();
        let [r, g, b, a] = icon.sample((1, 1), (2, 2));
        assert!((r - 1.0).abs() < 1e-3 && g == 0.0 && b == 0.0 && (a - 1.0).abs() < 1e-3);
        let [r, .., a] = icon.sample((5, 5), (8, 8));
        assert!((r - 1.0).abs() < 1e-3 && (a - 1.0).abs() < 1e-3);
    }

    #[test]
    fn rejects_garbage_and_shrinks_big_icons() {
        assert!(AppIcon::from_png(b"not a png").is_none());
        let big = AppIcon::from_rgba(512, 256, &[0, 0, 255, 128].repeat(512 * 256));
        assert_eq!((big.width, big.height), (KEEP_SIDE, KEEP_SIDE / 2));
        let [.., b, a] = big.sample((0, 0), (10, 5));
        assert!((a - 128.0 / 255.0).abs() < 0.01 && (b - a).abs() < 0.01);
    }

    #[test]
    fn initials_take_up_to_three_words() {
        assert_eq!(initials("OBS Studio"), "OS");
        assert_eq!(initials("com.obsproject.Studio"), "COS");
        assert_eq!(initials("kitty"), "K");
        assert_eq!(initials("a b c d"), "ABC");
        assert_eq!(initials("  "), "?");
    }
}
