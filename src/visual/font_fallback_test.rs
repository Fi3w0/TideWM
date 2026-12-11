//! The fallback tables and `fc-match` parsing, with fake system fonts.

use super::*;
use std::cell::Cell;

const FONT: &[u8] = include_bytes!("../../assets/fonts/AdwaitaSans-Regular.ttf");

/// A fake system whose one font is the bundled font file.
struct Fake {
    finds: Cell<u32>,
    reads: Cell<u32>,
    answer: fn() -> Found,
}

impl Fake {
    fn serving_bundled() -> Self {
        Fake {
            finds: Cell::new(0),
            reads: Cell::new(0),
            answer: || Found::Source(source("/bundled.ttf", 0)),
        }
    }

    fn answering(answer: fn() -> Found) -> Self {
        Fake {
            answer,
            ..Self::serving_bundled()
        }
    }
}

impl Fonts for Fake {
    fn find(&self, _: char) -> Found {
        self.finds.set(self.finds.get() + 1);
        (self.answer)()
    }

    fn read(&self, _: &Source) -> Option<Vec<u8>> {
        self.reads.set(self.reads.get() + 1);
        Some(FONT.to_vec())
    }
}

fn source(path: &str, index: u32) -> Source {
    Source {
        path: path.into(),
        index,
    }
}

#[test]
fn fc_match_output_gives_a_path_and_a_face_index() {
    assert_eq!(
        parse_fc_match("/usr/share/fonts/a.ttc\n1\n"),
        Some(source("/usr/share/fonts/a.ttc", 1))
    );
    // Variable-font instances live in the high bits of the index.
    assert_eq!(parse_fc_match("/f.ttf\n65536\n"), Some(source("/f.ttf", 0)));
    for bad in ["", "\n", "relative.ttf\n0\n", "/f.ttf\n", "/f.ttf\nx\n"] {
        assert_eq!(parse_fc_match(bad), None, "{bad:?}");
    }
}

#[test]
fn invisible_characters_never_cost_a_lookup() {
    for c in ['\n', ' ', '\u{200d}', '\u{0301}', '\u{feff}', '\u{fe0f}'] {
        assert!(needs_no_glyph(c), "{c:?}");
    }
    for c in ['a', '日', 'é', '\u{2026}'] {
        assert!(!needs_no_glyph(c), "{c:?}");
    }
}

#[test]
fn a_found_font_serves_later_characters_and_lines_without_another_run() {
    let fonts = Fake::serving_bundled();
    let mut cache = Fallbacks::default();
    let (metrics, bitmap) = resolve(&mut cache, 'a', 13.0, &fonts).expect("drawn");
    assert_eq!(bitmap.len(), metrics.width * metrics.height);
    assert!(bitmap.iter().any(|&c| c > 0));
    resolve(&mut cache, 'b', 13.0, &fonts).expect("drawn from the kept font");
    assert_eq!(fonts.finds.get(), 1, "one fc-match run for the pair");
    assert_eq!(fonts.reads.get(), 1, "one file read for the line");

    // The next line reads the file again for a new glyph, not for an old one.
    cache.held = None;
    resolve(&mut cache, 'a', 13.0, &fonts).expect("cached");
    assert_eq!(fonts.reads.get(), 1);
    resolve(&mut cache, 'c', 13.0, &fonts).expect("drawn");
    assert_eq!((fonts.reads.get(), fonts.finds.get()), (2, 1));
}

#[test]
fn a_character_no_font_has_is_looked_up_once() {
    let fonts = Fake::answering(|| Found::Absent);
    let mut cache = Fallbacks::default();
    assert!(resolve(&mut cache, '日', 13.0, &fonts).is_none());
    assert!(resolve(&mut cache, '日', 13.0, &fonts).is_none());
    assert_eq!(fonts.finds.get(), 1);
}

#[test]
fn a_named_font_without_the_glyph_counts_as_not_found() {
    let fonts = Fake::serving_bundled();
    let mut cache = Fallbacks::default();
    // The bundled font has no CJK ideographs, whatever fontconfig claimed.
    assert!(resolve(&mut cache, '日', 13.0, &fonts).is_none());
    assert!(cache.sources.is_empty());
    assert!(cache.missing.contains(&'日'));
}

#[test]
fn missing_fc_match_stops_all_later_lookups() {
    let fonts = Fake::answering(|| Found::Unavailable);
    let mut cache = Fallbacks::default();
    assert!(resolve(&mut cache, '日', 13.0, &fonts).is_none());
    assert!(resolve(&mut cache, '本', 13.0, &fonts).is_none());
    assert_eq!(fonts.finds.get(), 1);
}

#[test]
fn lookups_are_capped() {
    let fonts = Fake::answering(|| Found::Absent);
    let mut cache = Fallbacks::default();
    for n in 0..MAX_LOOKUPS + 10 {
        let c = char::from_u32(0x4e00 + n).unwrap();
        let _ = resolve(&mut cache, c, 13.0, &fonts);
    }
    assert_eq!(fonts.finds.get(), MAX_LOOKUPS);
}

#[test]
fn the_glyph_table_starts_over_when_full() {
    let fonts = Fake::serving_bundled();
    let mut cache = Fallbacks::default();
    for n in 0..MAX_GLYPHS {
        cache
            .glyphs
            .insert(('x', n as u32), (Metrics::default(), vec![]));
    }
    resolve(&mut cache, 'a', 13.0, &fonts).expect("drawn");
    assert_eq!(cache.glyphs.len(), 1);
}
