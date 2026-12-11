//! One output's entry in the `tidectl perf` snapshot.

use serde_json::json;
use smithay::output::Output;

use super::state::Tide;

pub(crate) fn output_json(state: &Tide, output: &Output) -> serde_json::Value {
    let mode = output.current_mode();
    let refresh_mhz = mode.map(|m| m.refresh).unwrap_or(0);
    let logical = state.space.output_geometry(output);
    json!({
        "name": output.name(),
        "logical_width": logical.map(|g| g.size.w).unwrap_or(0),
        "logical_height": logical.map(|g| g.size.h).unwrap_or(0),
        "mode_width": mode.map(|m| m.size.w).unwrap_or(0),
        "mode_height": mode.map(|m| m.size.h).unwrap_or(0),
        "refresh_hz": if refresh_mhz > 0 { refresh_mhz as f64 / 1000.0 } else { 0.0 },
        "scale": output.current_scale().fractional_scale(),
        "transform": format!("{:?}", output.current_transform()),
        "native_render": state.render.motion.native_render_stats.get(output),
        // Cumulative redraw requests by source; on every backend.
        "redraw_sources": state
            .render
            .motion
            .redraw_requests
            .sources_for(output)
            .map(crate::redraw_sources::RedrawSources::to_map)
            .unwrap_or_default(),
    })
}
