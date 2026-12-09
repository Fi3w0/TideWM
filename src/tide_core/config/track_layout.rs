//! Per-window XKB layout tracking setting.

/// Per-window XKB layout tracking (`input { track_layout = global|window }`).
/// `Global` (the default) is today's behaviour: one layout for the whole
/// session, `switch-layout` and `layout-changed` stay global. `Window`
/// stores the active layout group in each window's surface data when focus
/// leaves it and restores the new window's group when focus arrives (niri's
/// `track-layout "window"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackLayout {
    #[default]
    Global,
    Window,
}
