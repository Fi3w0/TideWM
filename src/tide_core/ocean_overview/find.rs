//! Type-to-find over the windows of an Ocean overview, pure.
//!
//! A query is split into words. A window matches when every word is a
//! case-insensitive substring of its title or its app id. Matches rank by how
//! near the start of a name each word lands, and the best one is selected.
//! Arrow keys move the selection among matches by where they sit in the
//! world, not by their order in the list.

use smithay::utils::{Logical, Rectangle};

use crate::config::Direction;

/// The longest query kept, in characters.
pub(crate) const MAX_QUERY_CHARS: usize = 64;
/// Titles and app ids come from clients: only this many bytes are compared.
pub(crate) const MAX_NAME_BYTES: usize = 1024;

/// What the finder knows about one window.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Entry {
    pub(crate) title: String,
    pub(crate) app_id: String,
    /// Where the window sits in the world; `None` for a window pinned to
    /// the screen, which arrow keys never move to.
    pub(crate) rect: Option<Rectangle<i32, Logical>>,
}

/// `text` cut to `MAX_NAME_BYTES` on a character boundary.
pub(crate) fn bounded(text: &str) -> &str {
    if text.len() <= MAX_NAME_BYTES {
        return text;
    }
    let mut end = MAX_NAME_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Appends a typed character. Control characters are dropped, and the query
/// stops growing at `MAX_QUERY_CHARS`.
pub(crate) fn push_char(query: &mut String, ch: char) {
    if !ch.is_control() && query.chars().count() < MAX_QUERY_CHARS {
        query.push(ch);
    }
}

/// How well one word lands in `name` (already lowercase): `0` at the start of
/// the name, `1` at the start of a word inside it, `2` anywhere else.
fn word_rank(name: &str, word: &str) -> Option<u32> {
    let at = name.find(word)?;
    if at == 0 {
        return Some(0);
    }
    let before = name[..at].chars().next_back()?;
    Some(if before.is_alphanumeric() { 2 } else { 1 })
}

/// The rank of a window for `query`: `None` when it does not match, and lower
/// is better. An empty query matches everything alike. A word found in the
/// app id counts one step worse than in the title, so a window named after
/// what you typed beats one that merely runs the app.
pub(crate) fn rank(query: &str, entry: &Entry) -> Option<u32> {
    let title = bounded(&entry.title).to_lowercase();
    let app_id = bounded(&entry.app_id).to_lowercase();
    let mut total = 0;
    for word in query.split_whitespace() {
        let word = word.to_lowercase();
        let in_title = word_rank(&title, &word);
        let in_app = word_rank(&app_id, &word).map(|rank| rank + 1);
        total += in_title.into_iter().chain(in_app).min()?;
    }
    Some(total)
}

/// `rank` for every entry, in order.
pub(crate) fn ranks(query: &str, entries: &[Entry]) -> Vec<Option<u32>> {
    entries.iter().map(|entry| rank(query, entry)).collect()
}

/// The entry to select: the best rank. Among equals the `current` one stays,
/// then the earliest in the list (frontmost) wins, so typing never makes the
/// selection jump between windows that match equally well.
pub(crate) fn best(ranks: &[Option<u32>], current: Option<usize>) -> Option<usize> {
    ranks
        .iter()
        .enumerate()
        .filter_map(|(index, rank)| rank.map(|rank| (rank, Some(index) != current, index)))
        .min()
        .map(|(_, _, index)| index)
}

/// The matching entries from best to worst, ties in list order.
pub(crate) fn ordered(ranks: &[Option<u32>]) -> Vec<usize> {
    let mut matches: Vec<(u32, usize)> = ranks
        .iter()
        .enumerate()
        .filter_map(|(index, rank)| rank.map(|rank| (rank, index)))
        .collect();
    matches.sort_unstable();
    matches.into_iter().map(|(_, index)| index).collect()
}

/// The next match after `current` in `ordered` order (or the one before, with
/// `backwards`), wrapping. With nothing selected it starts at the best.
pub(crate) fn cycle(
    ranks: &[Option<u32>],
    current: Option<usize>,
    backwards: bool,
) -> Option<usize> {
    let order = ordered(ranks);
    let at = current.and_then(|current| order.iter().position(|index| *index == current));
    match at {
        None => order.first().copied(),
        Some(at) if backwards => Some(order[(at + order.len() - 1) % order.len()]),
        Some(at) => Some(order[(at + 1) % order.len()]),
    }
}

/// The matching window nearest to `from` in `direction`, or `None` when
/// nothing matching lies that way. Only windows with a world position count.
pub(crate) fn step(
    entries: &[Entry],
    ranks: &[Option<u32>],
    from: usize,
    direction: Direction,
) -> Option<usize> {
    let origin = entries.get(from)?.rect?;
    entries
        .iter()
        .zip(ranks)
        .enumerate()
        .filter(|(index, (_, rank))| *index != from && rank.is_some())
        .filter_map(|(index, (entry, _))| {
            let score = crate::state::directional_score(origin, entry.rect?, direction)?;
            Some((index, score))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(index, _)| index)
}

#[cfg(test)]
#[path = "find_tests.rs"]
mod tests;
