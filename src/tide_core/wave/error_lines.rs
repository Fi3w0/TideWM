//! Rewrites Lua chunk positions in an error message back to Wave source
//! positions.
//!
//! Every compiled chunk is loaded as `=tidewm-wave-N` (or
//! `=tidewm-wave-N-onK` for the K-th `on` handler of chunk N). Short names
//! cannot be truncated by Lua's 60-byte chunk id limit, so a message
//! position is unambiguous: `tidewm-wave-3:12:` is chunk 3, compiled line
//! 12, which the emitter's line table maps to a Wave line.

use std::sync::atomic::{AtomicUsize, Ordering};

pub(super) const CHUNK_PREFIX: &str = "tidewm-wave-";

static NEXT_CHUNK: AtomicUsize = AtomicUsize::new(1);

/// A fresh chunk name. Process-wide so that handler chunks kept in the
/// session Lua across reloads never share a name with a newer chunk.
pub(super) fn next_chunk_name() -> String {
    format!(
        "={CHUNK_PREFIX}{}",
        NEXT_CHUNK.fetch_add(1, Ordering::Relaxed)
    )
}

/// The chunk name of the `ordinal`-th `on` handler compiled into `parent`.
pub(super) fn handler_chunk_name(parent: &str, ordinal: usize) -> String {
    format!("{parent}-on{ordinal}")
}

/// Length of the chunk id at the start of `text` (`tidewm-wave-3` or
/// `tidewm-wave-3-on1`), or `None` when `text` does not start with one.
fn id_len(text: &str) -> Option<usize> {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let mut len = CHUNK_PREFIX.len();
    let n = digits(&text[len..]);
    if n == 0 {
        return None;
    }
    len += n;
    if let Some(rest) = text[len..].strip_prefix("-on") {
        let k = digits(rest);
        if k > 0 {
            len += 3 + k;
        }
    }
    Some(len)
}

/// Replaces every `tidewm-wave-N:LINE` in `text` with
/// `[string "PATH"]:SOURCE_LINE` when `lookup(chunk id, LINE)` knows the
/// chunk. Unknown chunks and everything else are left untouched.
pub(super) fn rewrite(
    text: &str,
    lookup: impl Fn(&str, usize) -> Option<(String, usize)>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(CHUNK_PREFIX) {
        let (before, tail) = rest.split_at(at);
        out.push_str(before);
        let standalone = !before
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '-');
        let mapped = standalone
            .then(|| id_len(tail))
            .flatten()
            .and_then(|id_len| {
                let (id, after) = tail.split_at(id_len);
                let digits = after.strip_prefix(':')?;
                let n = digits.bytes().take_while(u8::is_ascii_digit).count();
                let line: usize = digits[..n].parse().ok()?;
                let (path, source_line) = lookup(id, line)?;
                Some((format!("[string \"{path}\"]:{source_line}"), id_len + 1 + n))
            });
        match mapped {
            Some((text, consumed)) => {
                out.push_str(&text);
                rest = &tail[consumed..];
            }
            None => {
                out.push_str(CHUNK_PREFIX);
                rest = &tail[CHUNK_PREFIX.len()..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(id: &str, line: usize) -> Option<(String, usize)> {
        (id == "tidewm-wave-3" || id == "tidewm-wave-3-on1")
            .then(|| ("/a/b.wave".into(), line * 10))
    }

    #[test]
    fn rewrites_error_and_traceback_positions() {
        let text = "syntax error: tidewm-wave-3:2: boom\n\ttidewm-wave-3-on1:4: in main chunk\n\tin function <tidewm-wave-3:7>";
        assert_eq!(
            rewrite(text, lookup),
            "syntax error: [string \"/a/b.wave\"]:20: boom\n\t[string \"/a/b.wave\"]:40: in main chunk\n\tin function <[string \"/a/b.wave\"]:70>"
        );
    }

    #[test]
    fn leaves_unknown_chunks_and_lookalikes_alone() {
        let text = "tidewm-wave-9:2: x, mytidewm-wave-3:2: y, tidewm-wave-:3: z";
        assert_eq!(rewrite(text, lookup), text);
    }
}
