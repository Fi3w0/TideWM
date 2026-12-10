//! Where a portal screenshot is written, and how it is named for the caller.
//!
//! Files go to `$XDG_CACHE_HOME/tidewm/screenshots` (`~/.cache` when unset,
//! `$XDG_RUNTIME_DIR` when neither exists), private to the user. The newest
//! few are kept so an application that is still reading the previous one is
//! not cut off; older ones are removed on the next screenshot.

use std::ffi::OsStr;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use super::screenshot_compose::Canvas;

/// Screenshots kept after a new one is written.
const KEEP: usize = 16;
const PREFIX: &str = "screenshot-";
const SUFFIX: &str = ".png";

/// The directory screenshots are written to, from the environment.
pub(super) fn screenshot_dir() -> Option<PathBuf> {
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let base = absolute("XDG_CACHE_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".cache")))
        .or_else(|| absolute("XDG_RUNTIME_DIR"))?;
    Some(base.join("tidewm").join("screenshots"))
}

/// A name that sorts by time and is unique within this process and across
/// compositors sharing a directory.
fn file_name(millis: u128, pid: u32, sequence: u32) -> String {
    format!("{PREFIX}{millis:016}-{pid}-{sequence}{SUFFIX}")
}

/// Encodes `canvas` as a PNG into a new file in `dir` and returns its path.
pub(super) fn save_png(dir: &Path, canvas: &Canvas) -> io::Result<PathBuf> {
    static SEQUENCE: AtomicU32 = AtomicU32::new(0);
    DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let path = dir.join(file_name(
        millis,
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed),
    ));
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    let written = write_png(BufWriter::new(file), canvas);
    if let Err(err) = written {
        let _ = fs::remove_file(&path);
        return Err(err);
    }
    prune(dir, KEEP);
    Ok(path)
}

fn write_png(mut out: BufWriter<fs::File>, canvas: &Canvas) -> io::Result<()> {
    let mut encoder = png::Encoder::new(&mut out, canvas.width, canvas.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(io::Error::other)?;
    writer
        .write_image_data(&canvas.rgb)
        .map_err(io::Error::other)?;
    writer.finish().map_err(io::Error::other)?;
    out.flush()
}

/// Removes all but the `keep` newest screenshots TideWM wrote to `dir`.
fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .filter(|name| is_screenshot_name(name))
        .collect();
    names.sort();
    let excess = names.len().saturating_sub(keep);
    for name in names.into_iter().take(excess) {
        let _ = fs::remove_file(dir.join(name));
    }
}

fn is_screenshot_name(name: &OsStr) -> bool {
    let bytes = name.as_bytes();
    bytes.starts_with(PREFIX.as_bytes()) && bytes.ends_with(SUFFIX.as_bytes())
}

/// The `file://` URI of an absolute path, percent-encoding every byte that
/// is not unreserved or a path separator.
pub(super) fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                uri.push(char::from(byte));
            }
            other => uri.push_str(&format!("%{other:02X}")),
        }
    }
    uri
}

#[cfg(test)]
#[path = "screenshot_file_tests.rs"]
mod tests;
