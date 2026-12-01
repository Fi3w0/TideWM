//! Parser coverage for the small bindable actions added together in this
//! batch: `center-window`, the explicit monitor power actions, and the two
//! previous-target focus actions.

use super::*;

#[test]
fn center_window_parses_only_without_arguments() {
    assert!(matches!(
        parse_action("center-window"),
        Some(Action::CenterWindow)
    ));
    assert!(parse_action("center-window:1").is_none());
    assert!(parse_action("center-window:").is_none());
}
