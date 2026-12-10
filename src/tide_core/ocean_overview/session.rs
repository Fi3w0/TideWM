//! One open Ocean overview: which output, what was typed, what is selected,
//! and the camera to go back to.

use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

use crate::ocean::OceanCamera;

pub(crate) struct OceanOverview {
    pub(crate) output: String,
    pub(crate) query: String,
    /// The window Enter or a click would pick.
    pub(crate) selected: Option<WlSurface>,
    /// The window under the pointer.
    pub(crate) hovered: Option<WlSurface>,
    /// The windows that match the query, as of the last keystroke.
    pub(crate) matching: Vec<WlSurface>,
    /// The camera as it was when the overview opened. Escape returns to it,
    /// and an Enter frames the picked window at its zoom.
    pub(crate) restore: OceanCamera,
}

impl OceanOverview {
    pub(crate) fn new(output: String, restore: OceanCamera) -> Self {
        Self {
            output,
            query: String::new(),
            selected: None,
            hovered: None,
            matching: Vec::new(),
            restore,
        }
    }

    /// The line the query chip shows: a hint while nothing is typed, the
    /// query as typed, and a note when nothing matches it.
    pub(crate) fn chip_text(&self, matches: usize) -> String {
        if self.query.is_empty() {
            "Type to find a window".to_string()
        } else if matches == 0 {
            format!("{} (no match)", self.query)
        } else {
            self.query.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chip_hints_echoes_and_reports_no_match() {
        let mut overview = OceanOverview::new("out".into(), OceanCamera::default());
        assert_eq!(overview.chip_text(3), "Type to find a window");
        overview.query = "kit".into();
        assert_eq!(overview.chip_text(2), "kit");
        assert_eq!(overview.chip_text(0), "kit (no match)");
    }
}
