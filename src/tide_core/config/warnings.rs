//! Collects the warnings config lowering logs, so `config_warnings` (IPC,
//! `tidectl doctor`, the warning panel) sees every one of them and not
//! only the session log.
//!
//! The section parsers report bad values with `tracing::warn!` at a few
//! hundred call sites. Instead of threading a list through all of them,
//! [`capture`] runs the lowering under a scoped dispatcher that forwards
//! every span and event to the active subscriber unchanged (the log looks
//! the same) and also keeps a copy of each WARN or ERROR event whose target
//! is inside `config`. Keybind parsing already pushes its own worded
//! warnings, so `config::actions` is left out to avoid listing them twice.

use std::sync::{Arc, Mutex};
use std::{cell::RefCell, collections::HashSet, fmt::Write as _};

use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::subscriber::{Interest, Subscriber};
use tracing::{span, Dispatch, Event, Level, Metadata};

/// Most messages one load keeps. Generous, so a long config still lists
/// every distinct mistake, but a generated config that repeats mistakes
/// thousands of times cannot grow the list without bound.
const MAX_CAPTURED: usize = 512;

use super::{
    closest_match,
    waves::{Entry, SourcePosition},
};

mod late_sources;
pub(super) use late_sources::LateSources;

thread_local! {
    static SOURCE: RefCell<Option<SourcePosition>> = const { RefCell::new(None) };
}

/// Keeps the current entry's location available to lowering helpers and the
/// tracing collector. Nested blocks restore their parent's location on exit.
pub(super) struct SourceScope(Option<SourcePosition>);

impl Drop for SourceScope {
    fn drop(&mut self) {
        SOURCE.with(|source| source.replace(self.0.take()));
    }
}

pub(super) fn at(source: Option<&SourcePosition>) -> SourceScope {
    SourceScope(SOURCE.with(|current| current.replace(source.cloned())))
}

pub(super) fn position() -> Option<SourcePosition> {
    SOURCE.with(|source| source.borrow().clone())
}

pub(super) fn located(entries: &[Entry]) -> impl Iterator<Item = (&Entry, SourceScope)> {
    entries
        .iter()
        .map(|entry| (entry.kind(), at(entry.source())))
}

pub(super) fn located_message(message: String) -> String {
    SOURCE.with(|source| match source.borrow().as_ref() {
        Some(source) => format!("{source}: {message}"),
        None => message,
    })
}

pub(super) fn suggestion(name: &str, candidates: &[&str]) -> String {
    closest_match(name, candidates)
        .map(|guess| format!(" (did you mean \"{guess}\"?)"))
        .unwrap_or_default()
}

pub(super) fn unknown_name(name: &str, candidates: &[&str], kind: &str, section: &str) {
    let hint = suggestion(name, candidates);
    tracing::warn!("Unknown {kind} {name:?} in `{section}`{hint}, ignoring");
}

/// Keep suggestions in sync with the match arms that actually accept names.
macro_rules! match_names {
    ($name:expr, $kind:literal, $section:literal, {
        $( $($known:literal)|+ => $body:expr, )*
    }) => {{
        match $name {
            $( $($known)|+ => $body, )*
            other => warnings::unknown_name(
                other, &[$($($known),+),*], $kind, $section,
            ),
        }
    }};
}
pub(super) use match_names;

pub(super) fn unexpected_entry(entry: &Entry, section: &str, blocks: &[&str]) {
    if let Entry::Block(name, ..) = entry {
        unknown_name(name, blocks, "block", section);
    } else {
        tracing::warn!("Unexpected entry in `{section}` block, ignoring");
    }
}

/// Log target for warnings a lowering step both logs and lists itself with
/// [`report`]. It sits beside the `config` modules, not inside them, so
/// [`capture`] does not list the same message a second time.
const REPORTED_TARGET: &str = "TideWM::config_report";

/// Logs `message` at WARN and adds it to `list`, the lowering's own
/// worded diagnostics for the panel. Unlike a plain `tracing::warn!` in a
/// `config` module this is never captured again.
pub(super) fn report(list: &mut Vec<String>, message: String) {
    let message = located_message(message);
    tracing::warn!(target: REPORTED_TARGET, "{message}");
    list.push(message);
}

pub(super) fn report_at(list: &mut Vec<String>, source: Option<&SourcePosition>, message: String) {
    let _source = at(source);
    report(list, message);
}

pub(super) fn push(list: &mut Vec<String>, message: String) {
    list.push(located_message(message));
}

/// Runs `f` and returns what it produced plus the config warnings it
/// logged, in order, without duplicates.
pub(super) fn capture<T>(f: impl FnOnce() -> T) -> (T, Vec<String>) {
    let inner = tracing::dispatcher::get_default(Dispatch::clone);
    let sink = Arc::new(Mutex::new(WarningList::default()));
    // Declared before `tee` so it drops after it, on return or unwind.
    let _restore = RestoreInterest;
    let tee = Dispatch::new(Tee {
        inner,
        sink: Arc::clone(&sink),
    });
    let value = tracing::dispatcher::with_default(&tee, f);
    drop(tee);
    let warnings = std::mem::take(&mut sink.lock().unwrap_or_else(|e| e.into_inner()).lines);
    (value, warnings)
}

/// Creating the tee widens the process-wide callsite interest and max
/// level to WARN for config targets; dropping it does not narrow them
/// back. Rebuilding after the tee is gone restores what the session
/// subscriber asked for, so `RUST_LOG=error` stays error-only.
struct RestoreInterest;

impl Drop for RestoreInterest {
    fn drop(&mut self) {
        tracing::callsite::rebuild_interest_cache();
    }
}

/// The target prefix of this module's parent: `<crate>::tide_core::config`.
fn config_target() -> &'static str {
    module_path!()
        .rsplit_once("::")
        .map_or(module_path!(), |(parent, _)| parent)
}

fn is_config_warning(meta: &Metadata<'_>) -> bool {
    meta.is_event() && *meta.level() <= Level::WARN && is_config_target(meta.target())
}

fn is_config_target(target: &str) -> bool {
    let Some(rest) = target.strip_prefix(config_target()) else {
        return false;
    };
    (rest.is_empty() || rest.starts_with("::")) && rest != "::actions"
}

#[derive(Default)]
struct WarningList {
    seen: HashSet<String>,
    lines: Vec<String>,
}

struct Tee {
    inner: Dispatch,
    sink: Arc<Mutex<WarningList>>,
}

impl Subscriber for Tee {
    fn register_callsite(&self, meta: &'static Metadata<'static>) -> Interest {
        // The session subscriber registers its own interest; this only adds
        // config warnings, checked per event through `enabled`.
        if is_config_warning(meta) {
            Interest::sometimes()
        } else {
            self.inner.register_callsite(meta)
        }
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        // The session subscriber contributes its own hint; tracing takes
        // the most verbose of all live dispatchers.
        Some(LevelFilter::WARN)
    }

    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        is_config_warning(meta) || self.inner.enabled(meta)
    }

    fn event(&self, event: &Event<'_>) {
        if is_config_warning(event.metadata()) {
            let mut line = Line::default();
            event.record(&mut line);
            let text = located_message(line.finish());
            let mut sink = self.sink.lock().unwrap_or_else(|e| e.into_inner());
            if sink.lines.len() < MAX_CAPTURED && sink.seen.insert(text.clone()) {
                sink.lines.push(text);
            }
        }
        if self.inner.enabled(event.metadata()) {
            self.inner.event(event);
        }
    }

    fn new_span(&self, attrs: &span::Attributes<'_>) -> span::Id {
        self.inner.new_span(attrs)
    }

    fn record(&self, span: &span::Id, values: &span::Record<'_>) {
        self.inner.record(span, values);
    }

    fn record_follows_from(&self, span: &span::Id, follows: &span::Id) {
        self.inner.record_follows_from(span, follows);
    }

    fn enter(&self, span: &span::Id) {
        self.inner.enter(span);
    }

    fn exit(&self, span: &span::Id) {
        self.inner.exit(span);
    }

    fn clone_span(&self, id: &span::Id) -> span::Id {
        self.inner.clone_span(id)
    }

    fn try_close(&self, id: span::Id) -> bool {
        self.inner.try_close(id)
    }
}

/// `message (key=value, ...)`, the event's own wording first.
#[derive(Default)]
struct Line {
    message: String,
    fields: String,
}

impl Line {
    fn finish(self) -> String {
        if self.fields.is_empty() {
            self.message
        } else {
            format!("{} ({})", self.message, self.fields)
        }
    }
}

impl Visit for Line {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.push_field(field, format_args!("{value}"));
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.push_field(field, format_args!("{value:?}"));
        }
    }
}

impl Line {
    fn push_field(&mut self, field: &Field, value: std::fmt::Arguments<'_>) {
        if !self.fields.is_empty() {
            self.fields.push_str(", ");
        }
        let _ = write!(self.fields, "{}={value}", field.name());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_config_warnings_with_their_fields() {
        let ((), warnings) = capture(|| {
            tracing::warn!(value = "0", "Expected a shadow RGBA color, ignoring");
            tracing::warn!(value = "0", "Expected a shadow RGBA color, ignoring");
            tracing::error!(keys = "max_tier", "old keys ignored");
            tracing::info!("not a warning");
        });
        assert_eq!(
            warnings,
            [
                "Expected a shadow RGBA color, ignoring (value=0)",
                "old keys ignored (keys=max_tier)",
            ]
        );
    }

    #[test]
    fn only_config_modules_count() {
        let config = config_target();
        assert!(config.ends_with("::tide_core::config"));
        assert!(is_config_target(config));
        assert!(is_config_target(&format!("{config}::decoration")));
        assert!(!is_config_target(&format!("{config}::actions")));
        assert!(!is_config_target(&format!("{config}uration")));
        assert!(!is_config_target(config.trim_end_matches("::config")));
    }

    #[test]
    fn reported_messages_are_listed_once() {
        let mut own = Vec::new();
        let ((), captured) = capture(|| report(&mut own, "Unknown config key \"x\"".into()));
        assert_eq!(own, ["Unknown config key \"x\""]);
        assert!(captured.is_empty());
        assert!(!is_config_target(REPORTED_TARGET));
        assert!(REPORTED_TARGET.starts_with(config_target().split("::").next().unwrap()));
    }

    #[test]
    fn keeps_more_than_sixty_four_distinct_warnings() {
        let ((), warnings) = capture(|| {
            for i in 0..74 {
                tracing::warn!(i, "bad value");
            }
        });
        assert_eq!(warnings.len(), 74);
    }
}
