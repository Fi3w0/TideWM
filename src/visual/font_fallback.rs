//! System-font fallback for compositor-drawn text.
//!
//! The bundled font covers Latin and little else, so a CJK window title would
//! draw as empty boxes. When a character is missing from the font in use,
//! `glyph` finds a system font that has it through fontconfig's `fc-match` and
//! draws just that glyph. Nothing is looked up for text the bundled font
//! covers, so Latin text is unchanged, and a machine without fontconfig keeps
//! the bundled font's own fallback glyph.
//!
//! Memory and time stay small on purpose. A CJK font is tens of megabytes and
//! `fontdue` would parse every glyph of it (over 200 MB), so the font file is
//! only read while one line of text is drawn (`release` ends that), glyphs are
//! read with `ttf-parser` and drawn by `outline_raster`, and drawn glyphs are
//! cached in a small table. A title already drawn costs no file read at all.
//! A font found for one character is kept as a path and tried first for the
//! next, so a whole title in one script costs one `fc-match` run; a character
//! no font has is remembered; and the runs per config epoch are capped. The
//! tables drop on a config reload with the other font caches
//! (`text::clear_font_cache`).

use fontdue::Metrics;
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use ttf_parser::Face;

/// System fonts remembered at once.
const MAX_SOURCES: usize = 4;
/// `fc-match` runs allowed between cache clears.
const MAX_LOOKUPS: u32 = 32;
/// Characters remembered as having no font.
const MAX_MISSING: usize = 512;
/// Drawn glyphs kept; the table starts over when full.
const MAX_GLYPHS: usize = 2048;
/// How long one `fc-match` run may take before it is killed.
const LOOKUP_TIMEOUT: Duration = Duration::from_millis(750);

/// A drawn glyph: placement and 8-bit coverage, as `fontdue` reports them.
pub(crate) type Glyph = (Metrics, Vec<u8>);

/// One face of a system font file.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Source {
    path: PathBuf,
    index: u32,
}

#[derive(Default)]
struct Fallbacks {
    /// Fonts that had a glyph the bundled one lacked, newest last.
    sources: Vec<Source>,
    missing: HashSet<char>,
    glyphs: HashMap<(char, u32), Glyph>,
    lookups: u32,
    /// `fc-match` could not be started; never try again until a reload.
    unavailable: bool,
    /// The file read for the line being drawn, until `release`.
    held: Option<(Source, Vec<u8>)>,
}

fn cache() -> &'static Mutex<Fallbacks> {
    static CACHE: OnceLock<Mutex<Fallbacks>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

fn locked() -> std::sync::MutexGuard<'static, Fallbacks> {
    cache().lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Forgets every fallback font and drawn glyph, so a config reload (or a
/// newly installed font) is noticed.
pub(crate) fn clear() {
    *locked() = Fallbacks::default();
}

/// Drops the font file read for the line just drawn.
pub(crate) fn release() {
    locked().held = None;
}

/// Characters that draw nothing or attach to a neighbour. The bundled font
/// lacks most of them on purpose; they must not cost a lookup.
fn needs_no_glyph(c: char) -> bool {
    c.is_control()
        || c.is_whitespace()
        || matches!(c,
            '\u{0300}'..='\u{036f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}')
}

/// `c` drawn at `px` pixels per em from a system font, when `font` has no
/// glyph for it and a system font does.
pub(crate) fn glyph_if_missing(font: &fontdue::Font, c: char, px: f32) -> Option<Glyph> {
    if font.lookup_glyph_index(c) != 0 || needs_no_glyph(c) || !px.is_finite() {
        return None;
    }
    resolve(&mut locked(), c, px, &SystemFonts)
}

/// Where fallback fonts come from; replaced in tests.
trait Fonts {
    /// The font file the system would use for `c`, or why there is none.
    fn find(&self, c: char) -> Found;
    fn read(&self, source: &Source) -> Option<Vec<u8>>;
}

enum Found {
    Source(Source),
    Absent,
    /// There is no `fc-match` to ask.
    Unavailable,
}

fn resolve(cache: &mut Fallbacks, c: char, px: f32, fonts: &dyn Fonts) -> Option<Glyph> {
    let key = (c, px.to_bits());
    if let Some(glyph) = cache.glyphs.get(&key) {
        return Some(glyph.clone());
    }
    if cache.missing.contains(&c) {
        return None;
    }
    // Fonts that already served this session first, newest first.
    let known: Vec<Source> = cache.sources.iter().rev().cloned().collect();
    for source in known {
        if let Some(glyph) = draw(cache, &source, c, px, fonts) {
            return Some(store(cache, key, glyph));
        }
    }
    if cache.unavailable || cache.lookups >= MAX_LOOKUPS {
        return None;
    }
    cache.lookups += 1;
    let found = match fonts.find(c) {
        Found::Source(source) if !cache.sources.contains(&source) => Some(source),
        Found::Unavailable => {
            cache.unavailable = true;
            None
        }
        _ => None,
    };
    if let Some(source) = found {
        if let Some(glyph) = draw(cache, &source, c, px, fonts) {
            if cache.sources.len() >= MAX_SOURCES {
                cache.sources.remove(0);
            }
            cache.sources.push(source);
            return Some(store(cache, key, glyph));
        }
    }
    if cache.missing.len() < MAX_MISSING {
        cache.missing.insert(c);
    }
    None
}

fn store(cache: &mut Fallbacks, key: (char, u32), glyph: Glyph) -> Glyph {
    if cache.glyphs.len() >= MAX_GLYPHS {
        cache.glyphs.clear();
    }
    cache.glyphs.insert(key, glyph.clone());
    glyph
}

/// `c` from `source`, when that face has it. Keeps the file read until
/// `release`, so the characters of one line share a single read.
fn draw(
    cache: &mut Fallbacks,
    source: &Source,
    c: char,
    px: f32,
    fonts: &dyn Fonts,
) -> Option<Glyph> {
    if cache.held.as_ref().is_none_or(|(held, _)| held != source) {
        cache.held = Some((source.clone(), fonts.read(source)?));
    }
    let (_, bytes) = cache.held.as_ref()?;
    let face = Face::parse(bytes, source.index).ok()?;
    let id = face.glyph_index(c)?;
    super::outline_raster::rasterize(&face, id, px)
}

struct SystemFonts;

impl Fonts for SystemFonts {
    fn find(&self, c: char) -> Found {
        let pattern = format!(":charset={:x}", u32::from(c));
        match run_fc_match(&pattern) {
            Ok(output) => parse_fc_match(&output).map_or(Found::Absent, Found::Source),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                tracing::debug!("fc-match not found, no system font fallback for text");
                Found::Unavailable
            }
            Err(error) => {
                tracing::debug!(%error, "fc-match failed, no fallback font for this character");
                Found::Absent
            }
        }
    }

    fn read(&self, source: &Source) -> Option<Vec<u8>> {
        super::text::read_font_file(&source.path)
    }
}

/// Runs `fc-match` for `pattern`, answering `<file>\n<index>\n`, within
/// `LOOKUP_TIMEOUT`.
fn run_fc_match(pattern: &str) -> std::io::Result<String> {
    let mut child = Command::new("fc-match")
        .args(["-f", "%{file}\n%{index}\n", pattern])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let started = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if started.elapsed() > LOOKUP_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    // A path and an index: far below this, so a runaway child cannot grow it.
    let mut text = String::new();
    if let Some(stdout) = child.stdout.take() {
        stdout.take(4096).read_to_string(&mut text)?;
    }
    Ok(text)
}

/// `<file>\n<index>\n` from `fc-match -f '%{file}\n%{index}\n'`. The index is
/// the face inside a font collection (0 for a plain font file); fontconfig
/// may pack other values into its high bits, which a face number never uses.
fn parse_fc_match(output: &str) -> Option<Source> {
    let mut lines = output.lines();
    let path = lines.next()?.trim();
    if !path.starts_with('/') {
        return None;
    }
    let index = lines.next()?.trim().parse::<u32>().ok()? & 0xffff;
    Some(Source {
        path: PathBuf::from(path),
        index,
    })
}

#[cfg(test)]
#[path = "font_fallback_test.rs"]
mod tests;
