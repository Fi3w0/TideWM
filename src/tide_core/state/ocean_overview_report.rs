//! What `tidectl overview` and the `overview-changed` event report while the
//! Ocean overview is up.

use serde_json::{json, Value};

use super::Tide;

impl Tide {
    /// The overview report for an open Ocean overview, `None` otherwise. It
    /// has the rows overview's keys (`open`, `phase`, `mode`, `output`,
    /// `selected`, `rows`) with `mode` `ocean`, plus the typed `query` and
    /// the ids of the windows that `matches` it.
    pub(super) fn ocean_overview_report(&self) -> Option<Value> {
        let overview = self.ocean_overview.as_ref()?;
        let id_of = |surface: &_| self.foreign_toplevel_numeric_ids.get(surface).copied();
        let matches: Vec<Option<u64>> = overview.matching.iter().map(id_of).collect();
        Some(json!({
            "open": true,
            "phase": "open",
            "mode": "ocean",
            "output": overview.output,
            "workspace": null,
            "selected": overview.selected.as_ref().and_then(id_of),
            "query": overview.query,
            "matches": matches,
            "rows": [],
            "live": self.config.overview.live,
            "supported": self.live_overview_supported(),
            "schematic_open": self.overview.is_some(),
        }))
    }
}
