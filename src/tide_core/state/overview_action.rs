//! `toggle-overview:<mode>` and `overview-open:<mode>`.
//!
//! Keybinds and `tidectl` both land here, through the one action path. The
//! bare `toggle-overview` and `overview-open` keep opening the rows.

use super::Tide;
use crate::config::{OverviewMode, OverviewRequest};

impl Tide {
    /// Runs one overview action. `Err` is the reason an open was refused.
    pub(crate) fn overview_request(
        &mut self,
        request: OverviewRequest,
    ) -> Result<(), &'static str> {
        match request {
            // The rows' own toggle, whatever it does today.
            OverviewRequest::Toggle(OverviewMode::Rows) => self.toggle_overview(),
            OverviewRequest::Toggle(OverviewMode::Spread) => {
                // An overview that is up closes whatever mode it is in.
                let up = self.live_overview.as_ref().is_some_and(|o| !o.closing);
                if up || self.overview.is_some() {
                    self.toggle_overview();
                } else {
                    return self.open_overview_as(OverviewMode::Spread);
                }
            }
            OverviewRequest::Open(mode) => return self.open_overview_as(mode),
        }
        Ok(())
    }
}
