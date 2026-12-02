//! Parser coverage for the windowed (fake) fullscreen action: the client
//! believes it is fullscreen while TideWM keeps it in its tile or float.

use super::{parse_action, Action};

#[test]
fn toggle_windowed_fullscreen_parses_bare_only() {
    assert!(matches!(
        parse_action("toggle-windowed-fullscreen"),
        Some(Action::ToggleWindowedFullscreen)
    ));
    // The action takes no argument; a suffix must not parse.
    assert!(parse_action("toggle-windowed-fullscreen:1").is_none());
}
