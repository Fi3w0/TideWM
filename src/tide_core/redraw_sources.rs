//! Redraw attribution: which client, layer, surface role or internal caller
//! asked for frames on each output. One bounded counter map per output, read
//! through `tidectl perf` so two snapshots name what drives an output's
//! frames. Recording never allocates once a key exists.

use std::{collections::BTreeMap, panic::Location};

use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    wayland::{compositor::with_states, shell::xdg::XdgToplevelSurfaceData},
};

/// Distinct keys one output keeps before further sources fold into `other`.
const MAX_SOURCES: usize = 32;
/// Key folded sources are counted under.
const OTHER: &str = "other";

/// Who asked for a redraw. Borrowed so the commit path resolves it lazily.
pub(crate) enum RedrawSource<'a> {
    /// A commit on a mapped window, keyed by app_id, then title.
    Window(&'a WlSurface),
    /// A commit on a layer surface, keyed by namespace.
    Layer(&'a str),
    /// A commit on any other surface role (cursor, popup, lock, dnd icon...).
    Role(&'static str),
    /// An internal `request_redraw` call site.
    Caller(&'static Location<'static>),
}

/// A source with its window name already read out of the surface.
#[derive(Clone, Copy)]
pub(crate) enum SourceLabel<'a> {
    Window(&'a str),
    Layer(&'a str),
    Role(&'static str),
    Caller(&'static Location<'static>),
}

enum Key {
    Window(Box<str>),
    Layer(Box<str>),
    Role(&'static str),
    Caller(&'static Location<'static>),
}

impl Key {
    fn matches(&self, label: SourceLabel<'_>) -> bool {
        match (self, label) {
            (Key::Window(a), SourceLabel::Window(b)) => **a == *b,
            (Key::Layer(a), SourceLabel::Layer(b)) => **a == *b,
            (Key::Role(a), SourceLabel::Role(b)) => *a == b,
            (Key::Caller(a), SourceLabel::Caller(b)) => {
                a.file() == b.file() && a.line() == b.line() && a.column() == b.column()
            }
            _ => false,
        }
    }

    fn from_label(label: SourceLabel<'_>) -> Self {
        match label {
            SourceLabel::Window(name) => Key::Window(name.into()),
            SourceLabel::Layer(name) => Key::Layer(name.into()),
            SourceLabel::Role(role) => Key::Role(role),
            SourceLabel::Caller(location) => Key::Caller(location),
        }
    }

    fn name(&self) -> String {
        match self {
            Key::Window(name) => name.to_string(),
            Key::Layer(name) => format!("layer:{name}"),
            Key::Role(role) => format!("role:{role}"),
            Key::Caller(location) => format!("call:{}:{}", location.file(), location.line()),
        }
    }
}

/// Redraw requests by source for one output. Linear search: at most
/// `MAX_SOURCES` entries, so lookups are a few string compares.
#[derive(Default)]
pub(crate) struct RedrawSources {
    entries: Vec<(Key, u64)>,
    other: u64,
}

impl RedrawSources {
    pub(crate) fn record(&mut self, source: &RedrawSource<'_>) {
        match *source {
            RedrawSource::Window(surface) => {
                with_states(surface, |states| {
                    let guard = states
                        .data_map
                        .get::<XdgToplevelSurfaceData>()
                        .and_then(|data| data.lock().ok());
                    let name = guard
                        .as_ref()
                        .and_then(|data| {
                            data.app_id
                                .as_deref()
                                .filter(|name| !name.is_empty())
                                .or(data.title.as_deref().filter(|name| !name.is_empty()))
                        })
                        .unwrap_or("unknown");
                    self.record_label(SourceLabel::Window(name));
                });
            }
            RedrawSource::Layer(namespace) => self.record_label(SourceLabel::Layer(namespace)),
            RedrawSource::Role(role) => self.record_label(SourceLabel::Role(role)),
            RedrawSource::Caller(location) => self.record_label(SourceLabel::Caller(location)),
        }
    }

    pub(crate) fn record_label(&mut self, label: SourceLabel<'_>) {
        if let Some((_, count)) = self.entries.iter_mut().find(|(key, _)| key.matches(label)) {
            *count = count.saturating_add(1);
        } else if self.entries.len() < MAX_SOURCES {
            self.entries.push((Key::from_label(label), 1));
        } else {
            self.other = self.other.saturating_add(1);
        }
    }

    /// Counts by display key. Keys that print alike (two call sites on one
    /// line) and the `other` bucket add together.
    pub(crate) fn to_map(&self) -> BTreeMap<String, u64> {
        let mut map = BTreeMap::new();
        for (key, count) in &self.entries {
            let total = map.entry(key.name()).or_insert(0u64);
            *total = total.saturating_add(*count);
        }
        if self.other > 0 {
            let total = map.entry(OTHER.to_owned()).or_insert(0u64);
            *total = total.saturating_add(self.other);
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_by_source_and_folds_overflow_into_other() {
        let mut sources = RedrawSources::default();
        for _ in 0..3 {
            sources.record_label(SourceLabel::Window("firefox"));
        }
        sources.record_label(SourceLabel::Layer("panel"));
        sources.record_label(SourceLabel::Role("cursor_image"));
        sources.record_label(SourceLabel::Caller(Location::caller()));
        let map = sources.to_map();
        assert_eq!(map["firefox"], 3);
        assert_eq!(map["layer:panel"], 1);
        assert_eq!(map["role:cursor_image"], 1);
        assert!(map.keys().any(|key| key.starts_with("call:")));
        assert!(!map.contains_key("other"));

        // Four keys exist; 28 more fill the map, the other 72 fold.
        for index in 0..100 {
            sources.record_label(SourceLabel::Window(&format!("app-{index}")));
        }
        assert_eq!(sources.entries.len(), MAX_SOURCES);
        // Known keys keep counting after the map is full.
        sources.record_label(SourceLabel::Window("firefox"));
        let map = sources.to_map();
        assert_eq!(map["firefox"], 4);
        assert_eq!(map["other"], 72);
        assert_eq!(map.values().sum::<u64>(), 3 + 1 + 1 + 1 + 100 + 1);
    }

    #[test]
    fn same_name_in_different_kinds_stays_apart() {
        let mut sources = RedrawSources::default();
        sources.record_label(SourceLabel::Window("panel"));
        sources.record_label(SourceLabel::Layer("panel"));
        assert_eq!(sources.entries.len(), 2);
    }
}
