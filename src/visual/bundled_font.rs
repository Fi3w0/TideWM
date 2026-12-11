//! The bundled UI font, parsed once for the whole compositor.

use fontdue::Font;
use std::sync::{Arc, OnceLock};

const FONT_BYTES: &[u8] = include_bytes!("../../assets/fonts/AdwaitaSans-Regular.ttf");

fn bundled_font_arc() -> &'static Arc<Font> {
    static FONT: OnceLock<Arc<Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        Arc::new(
            Font::from_bytes(FONT_BYTES, fontdue::FontSettings::default())
                .expect("bundled font is valid"),
        )
    })
}

/// The bundled font, shared.
pub(crate) fn bundled_font() -> Arc<Font> {
    bundled_font_arc().clone()
}

/// Borrows the same parsed copy of the bundled font as `bundled_font()`.
pub(crate) fn bundled_font_ref() -> &'static Font {
    bundled_font_arc()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_font_is_one_shared_parse() {
        assert!(std::ptr::eq(bundled_font_ref(), &*bundled_font()));
        assert!(std::ptr::eq(crate::toast::font(), bundled_font_ref()));
        assert!(std::ptr::eq(
            &*crate::text::bundled_font(),
            bundled_font_ref()
        ));
    }
}
