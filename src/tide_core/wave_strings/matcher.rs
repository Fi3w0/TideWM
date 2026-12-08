//! A port of the Lua 5.4 pattern matcher (`lstrlib.c`) that counts its work.
//! Lua runs `string.find` and friends in C, where the instruction hook cannot
//! interrupt them, so the sandbox runs this copy instead and stops it when a
//! call spends more than a [`Budget`] of steps. The control flow follows
//! the C code function by function (`match` is `do_match`) so the two agree
//! on every result and error message, which the differential tests check.

use super::budget::{error, Budget, Outcome};
use super::classes::match_class;

/// Most captures one pattern can hold (`LUA_MAXCAPTURES`).
pub(super) const MAX_CAPTURES: usize = 32;
/// Deepest recursion of `do_match` (`MAXCCALLS`), which also bounds the Rust
/// stack the matcher can use.
const MAX_DEPTH: usize = 200;
const CAP_UNFINISHED: isize = -1;
const CAP_POSITION: isize = -2;

#[derive(Clone, Copy)]
struct Capture {
    init: usize,
    len: isize,
}

/// One captured value as `push_onecapture` yields it.
pub(super) enum Captured<'a> {
    Text(&'a [u8]),
    /// A `()` capture: the 1-based position.
    Position(usize),
}

pub(super) struct Matcher<'a> {
    src: &'a [u8],
    pat: &'a [u8],
    depth: usize,
    level: usize,
    captures: [Capture; MAX_CAPTURES],
    budget: Budget,
}

impl<'a> Matcher<'a> {
    /// `pat` is the pattern without a leading anchor.
    pub(super) fn new(src: &'a [u8], pat: &'a [u8], budget: Budget) -> Self {
        Self {
            src,
            pat,
            depth: MAX_DEPTH,
            level: 0,
            captures: [Capture { init: 0, len: 0 }; MAX_CAPTURES],
            budget,
        }
    }

    /// Prepare for a new match attempt (`reprepstate`).
    pub(super) fn reset(&mut self) {
        self.level = 0;
        self.depth = MAX_DEPTH;
    }

    /// The subject being matched.
    pub(super) fn source(&self) -> &'a [u8] {
        self.src
    }

    fn src_at(&self, index: usize) -> u8 {
        self.src.get(index).copied().unwrap_or(0)
    }

    fn pat_at(&self, index: usize) -> u8 {
        self.pat.get(index).copied().unwrap_or(0)
    }

    fn check_capture(&self, l: u8) -> Outcome<usize> {
        let l = i32::from(l) - i32::from(b'1');
        if l < 0 || l as usize >= self.level || self.captures[l as usize].len == CAP_UNFINISHED {
            return error(format!("invalid capture index %{}", l + 1));
        }
        Ok(l as usize)
    }

    fn capture_to_close(&self) -> Outcome<usize> {
        for level in (0..self.level).rev() {
            if self.captures[level].len == CAP_UNFINISHED {
                return Ok(level);
            }
        }
        error("invalid pattern capture")
    }

    fn class_end(&self, mut p: usize) -> Outcome<usize> {
        let c = self.pat_at(p);
        p += 1;
        match c {
            b'%' => {
                if p == self.pat.len() {
                    return error("malformed pattern (ends with '%')");
                }
                Ok(p + 1)
            }
            b'[' => {
                if self.pat_at(p) == b'^' {
                    p += 1;
                }
                loop {
                    if p == self.pat.len() {
                        return error("malformed pattern (missing ']')");
                    }
                    let escape = self.pat_at(p) == b'%';
                    p += 1;
                    if escape && p < self.pat.len() {
                        p += 1;
                    }
                    if self.pat_at(p) == b']' {
                        return Ok(p + 1);
                    }
                }
            }
            _ => Ok(p),
        }
    }

    fn bracket_class(&self, c: u8, mut p: usize, ec: usize) -> bool {
        let mut sig = true;
        if self.pat_at(p + 1) == b'^' {
            sig = false;
            p += 1;
        }
        loop {
            p += 1;
            if p >= ec {
                break;
            }
            if self.pat_at(p) == b'%' {
                p += 1;
                if match_class(c, self.pat_at(p)) {
                    return sig;
                }
            } else if self.pat_at(p + 1) == b'-' && p + 2 < ec {
                p += 2;
                if self.pat_at(p - 2) <= c && c <= self.pat_at(p) {
                    return sig;
                }
            } else if self.pat_at(p) == c {
                return sig;
            }
        }
        !sig
    }

    fn single_match(&self, s: usize, p: usize, ep: usize) -> bool {
        if s >= self.src.len() {
            return false;
        }
        let c = self.src[s];
        match self.pat_at(p) {
            b'.' => true,
            b'%' => match_class(c, self.pat_at(p + 1)),
            b'[' => self.bracket_class(c, p, ep - 1),
            literal => literal == c,
        }
    }

    fn match_balance(&mut self, mut s: usize, p: usize) -> Outcome<Option<usize>> {
        if p + 1 >= self.pat.len() {
            return error("malformed pattern (missing arguments to '%b')");
        }
        if self.src_at(s) != self.pat_at(p) {
            return Ok(None);
        }
        let (open, close) = (self.pat_at(p), self.pat_at(p + 1));
        let mut depth = 1;
        loop {
            s += 1;
            if s >= self.src.len() {
                return Ok(None);
            }
            self.budget.charge(1)?;
            if self.src[s] == close {
                depth -= 1;
                if depth == 0 {
                    return Ok(Some(s + 1));
                }
            } else if self.src[s] == open {
                depth += 1;
            }
        }
    }

    fn max_expand(&mut self, s: usize, p: usize, ep: usize) -> Outcome<Option<usize>> {
        let mut i = 0;
        while self.single_match(s + i, p, ep) {
            i += 1;
            self.budget.charge(1)?;
        }
        loop {
            if let Some(end) = self.do_match(s + i, ep + 1)? {
                return Ok(Some(end));
            }
            if i == 0 {
                return Ok(None);
            }
            i -= 1;
        }
    }

    fn min_expand(&mut self, mut s: usize, p: usize, ep: usize) -> Outcome<Option<usize>> {
        loop {
            if let Some(end) = self.do_match(s, ep + 1)? {
                return Ok(Some(end));
            }
            if !self.single_match(s, p, ep) {
                return Ok(None);
            }
            s += 1;
            self.budget.charge(1)?;
        }
    }

    fn start_capture(&mut self, s: usize, p: usize, what: isize) -> Outcome<Option<usize>> {
        let level = self.level;
        if level >= MAX_CAPTURES {
            return error("too many captures");
        }
        self.captures[level] = Capture { init: s, len: what };
        self.level = level + 1;
        let result = self.do_match(s, p)?;
        if result.is_none() {
            self.level -= 1;
        }
        Ok(result)
    }

    fn end_capture(&mut self, s: usize, p: usize) -> Outcome<Option<usize>> {
        let l = self.capture_to_close()?;
        self.captures[l].len = (s - self.captures[l].init) as isize;
        let result = self.do_match(s, p)?;
        if result.is_none() {
            self.captures[l].len = CAP_UNFINISHED;
        }
        Ok(result)
    }

    fn match_capture(&self, s: usize, l: u8) -> Outcome<Option<usize>> {
        let l = self.check_capture(l)?;
        let Capture { init, len } = self.captures[l];
        // lstrlib compares as size_t, so a position capture never matches.
        let Ok(len) = usize::try_from(len) else {
            return Ok(None);
        };
        if self.src.len() - s >= len && self.src[init..init + len] == self.src[s..s + len] {
            Ok(Some(s + len))
        } else {
            Ok(None)
        }
    }

    /// Match `pat[p..]` at `src[s..]` and return where the match ends
    /// (`match` in lstrlib).
    pub(super) fn do_match(&mut self, s: usize, p: usize) -> Outcome<Option<usize>> {
        if self.depth == 0 {
            return error("pattern too complex");
        }
        self.depth -= 1;
        self.budget.charge(1)?;
        let result = self.match_here(s, p);
        self.depth += 1;
        result
    }

    fn match_here(&mut self, mut s: usize, mut p: usize) -> Outcome<Option<usize>> {
        loop {
            if p == self.pat.len() {
                return Ok(Some(s));
            }
            match self.pat[p] {
                b'(' => {
                    return if self.pat_at(p + 1) == b')' {
                        self.start_capture(s, p + 2, CAP_POSITION)
                    } else {
                        self.start_capture(s, p + 1, CAP_UNFINISHED)
                    };
                }
                b')' => return self.end_capture(s, p + 1),
                b'$' if p + 1 == self.pat.len() => {
                    return Ok((s == self.src.len()).then_some(s));
                }
                b'%' => match self.pat_at(p + 1) {
                    b'b' => match self.match_balance(s, p + 2)? {
                        Some(end) => {
                            s = end;
                            p += 4;
                            continue;
                        }
                        None => return Ok(None),
                    },
                    b'f' => {
                        p += 2;
                        if self.pat_at(p) != b'[' {
                            return error("missing '[' after '%f' in pattern");
                        }
                        let ep = self.class_end(p)?;
                        let previous = if s == 0 { 0 } else { self.src[s - 1] };
                        if !self.bracket_class(previous, p, ep - 1)
                            && self.bracket_class(self.src_at(s), p, ep - 1)
                        {
                            p = ep;
                            continue;
                        }
                        return Ok(None);
                    }
                    b'0'..=b'9' => match self.match_capture(s, self.pat_at(p + 1))? {
                        Some(end) => {
                            s = end;
                            p += 2;
                            continue;
                        }
                        None => return Ok(None),
                    },
                    _ => {}
                },
                _ => {}
            }
            // A single-character class with an optional suffix.
            let ep = self.class_end(p)?;
            let suffix = self.pat_at(ep);
            if !self.single_match(s, p, ep) {
                if matches!(suffix, b'*' | b'?' | b'-') {
                    p = ep + 1;
                    continue;
                }
                return Ok(None);
            }
            match suffix {
                b'?' => {
                    if let Some(end) = self.do_match(s + 1, ep + 1)? {
                        return Ok(Some(end));
                    }
                    p = ep + 1;
                }
                b'+' => return self.max_expand(s + 1, p, ep),
                b'*' => return self.max_expand(s, p, ep),
                b'-' => return self.min_expand(s, p, ep),
                _ => {
                    s += 1;
                    p = ep;
                }
            }
        }
    }

    /// Capture `i` of the last match, or the whole match `s..e` when the
    /// pattern has no captures and `i` is 0 (`get_onecapture`).
    pub(super) fn capture(&self, i: usize, s: usize, e: usize) -> Outcome<Captured<'a>> {
        if i >= self.level {
            if i != 0 {
                return error(format!("invalid capture index %{}", i + 1));
            }
            return Ok(Captured::Text(&self.src[s..e]));
        }
        let Capture { init, len } = self.captures[i];
        match len {
            CAP_UNFINISHED => error("unfinished capture"),
            CAP_POSITION => Ok(Captured::Position(init + 1)),
            _ => Ok(Captured::Text(&self.src[init..init + len as usize])),
        }
    }

    /// How many values `push_captures` yields: the captures, or the whole
    /// match when there are none and a match start is given.
    pub(super) fn capture_count(&self, whole_match: bool) -> usize {
        if self.level == 0 && whole_match {
            1
        } else {
            self.level
        }
    }
}
