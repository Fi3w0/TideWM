//! What `tidectl overview` and the `overview-changed` event report.

use std::time::Instant;

use super::Tide;
use serde_json::{json, Value};

impl Tide {
    /// The overview's state as the IPC query and event carry it.
    ///
    /// `open` is true from the moment the overview opens until its close zoom
    /// has landed; `phase` says which part of that it is in. `selected` is the
    /// window id the keyboard would pick, `rows` lists each workspace row with
    /// the ids of the windows its cards show.
    pub(crate) fn overview_report(&self) -> Value {
        if let Some(report) = self.ocean_overview_report() {
            return report;
        }
        let base = json!({
            "live": self.config.overview.live,
            "supported": self.live_overview_supported(),
            "schematic_open": self.overview.is_some(),
        });
        let (Some(overview), Value::Object(mut report)) = (self.live_overview.as_ref(), base)
        else {
            return json!({
                "open": false,
                "phase": "closed",
                "mode": null,
                "output": null,
                "workspace": null,
                "selected": null,
                "rows": [],
                "live": self.config.overview.live,
                "supported": self.live_overview_supported(),
                "schematic_open": self.overview.is_some(),
            });
        };
        let id_of = |surface: &_| self.foreign_toplevel_numeric_ids.get(surface).copied();
        let rows: Vec<Value> = self
            .output_by_name(&overview.output)
            .map(|output| {
                let output_geo = self.space.output_geometry(&output).unwrap_or_default();
                let area = self.output_tiling_area(&output).unwrap_or(output_geo);
                self.overview_workspaces(&overview.output)
                    .into_iter()
                    .map(|workspace| {
                        let mut previews = Vec::new();
                        self.append_overview_previews(
                            &overview.output,
                            workspace,
                            area,
                            output_geo,
                            None,
                            &mut previews,
                        );
                        let windows: Vec<Option<u64>> = previews
                            .iter()
                            .filter_map(|placement| placement.surface())
                            .map(id_of)
                            .collect();
                        // Depth Deck windows are in `windows` too, flagged here.
                        let parked: Vec<Option<u64>> = previews
                            .iter()
                            .filter(|placement| placement.parked)
                            .filter_map(|placement| placement.surface())
                            .map(id_of)
                            .collect();
                        json!({ "workspace": workspace, "windows": windows, "parked": parked })
                    })
                    .collect()
            })
            .unwrap_or_default();
        report.insert("open".into(), json!(true));
        report.insert("phase".into(), json!(overview.phase(Instant::now()).name()));
        report.insert(
            "mode".into(),
            json!(match overview.mode {
                crate::config::OverviewMode::Rows => "rows",
                crate::config::OverviewMode::Spread => "spread",
            }),
        );
        report.insert("output".into(), json!(overview.output));
        report.insert("workspace".into(), json!(overview.workspace));
        report.insert(
            "selected".into(),
            json!(overview
                .selected
                .as_ref()
                .and_then(|card| id_of(&card.surface))),
        );
        report.insert("rows".into(), json!(rows));
        Value::Object(report)
    }

    pub(crate) fn emit_overview_changed(&mut self) {
        self.emit_ipc_event(crate::ipc::IpcEvent::OverviewChanged);
    }
}
