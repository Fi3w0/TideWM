//! The compositor side of the picker's "Share part of a screen" button:
//! turns the region drag's answer into a region source for the picker.

use super::{chooser::offer::region_choice, CastRegion};
use crate::{state::Tide, tide_core::region_pick::PickedRegion};

impl Tide {
    /// The region drag the picker asked for ended: `picked` is the area,
    /// or `None` when it was cancelled. The picker shows again.
    pub(crate) fn screencast_region_picked(&mut self, picked: Option<PickedRegion>) {
        let choice = picked.and_then(|picked| {
            let picker = self.screencast_picker.as_ref()?;
            let monitor = picker.monitor_choice(&picked.output)?;
            let rect = picked.rect;
            let region = CastRegion::new(
                rect.loc.x.into(),
                rect.loc.y.into(),
                rect.size.w.into(),
                rect.size.h.into(),
            )?;
            region_choice(self, monitor, region)
        });
        if let Some(picker) = self.screencast_picker.as_mut() {
            picker.region_picked(choice);
        }
        self.request_redraw();
    }
}
