//! The `is_cast_target` window-rule criterion.
//!
//! Matches a window that a window cast (portal or Mutter `RecordWindow`) is
//! capturing right now. An output cast does not count, even though it shows
//! the window: it names no window, and a shell that wants to mark every
//! window on a cast output has `tidectl screencasts` and the `screencast-*`
//! events for that. Like `urgent` and `tag`, the match is live: starting,
//! stopping or retargeting a cast re-resolves the rules of the windows it
//! left and reached, so `rule { is_cast_target = true ... }` restyles the
//! shared window as it starts and puts it back as it stops. Builds without
//! the `screencast` feature never match.

use super::WindowRule;

impl WindowRule {
    /// Whether the window's cast state is the one `is_cast_target` wants.
    /// Only called when the rule sets it.
    pub(crate) fn matches_cast_target(&self, cast_target: bool) -> bool {
        self.is_cast_target.is_none_or(|want| want == cast_target)
    }
}

#[cfg(test)]
#[path = "cast_tests.rs"]
mod tests;
