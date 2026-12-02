//! Parser coverage for `input { track_layout = ... }`: per-window XKB
//! layout tracking, defaulting to the global behaviour.

use super::TrackLayout;

/// Evaluates a Wave config to its entry list, same helper shape as
/// `config::tests`.
fn wave_entries(s: &str) -> Vec<crate::waves::Entry> {
    crate::wave::evaluate(s, std::path::Path::new("test.wave")).expect("config should evaluate")
}

fn track_layout(config: &str) -> TrackLayout {
    super::lower_entries(&wave_entries(config))
        .input
        .track_layout
}

#[test]
fn track_layout_defaults_to_global_and_parses_window() {
    assert_eq!(
        track_layout("input {\n repeat_delay = 300\n}\n"),
        TrackLayout::Global
    );
    assert_eq!(
        track_layout("input {\n track_layout = window\n}\n"),
        TrackLayout::Window
    );
    assert_eq!(
        track_layout("input {\n track_layout = global\n}\n"),
        TrackLayout::Global
    );
    // An unknown value warns and keeps the default.
    assert_eq!(
        track_layout("input {\n track_layout = banana\n}\n"),
        TrackLayout::Global
    );
}
