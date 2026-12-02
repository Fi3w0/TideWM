//! Upkeep both backends run once per frame tick.

use super::Tide;

impl Tide {
    /// Drop dead popups, repair the popup grab and expire finished captures.
    pub(crate) fn upkeep_popups_and_capture(&mut self) {
        self.popups.cleanup();
        self.refresh_popup_grab();
        self.cleanup_capture();
    }
}
