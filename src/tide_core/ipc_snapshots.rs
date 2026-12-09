//! Small read-only IPC snapshots: pointer position and layer-shell surfaces.

use serde_json::json;

use crate::state::Tide;

/// The pointer location in global logical coordinates and the output under
/// it, sharing `pointer_output`'s one rule for every engine. A locked
/// pointer reports its frozen location, which is where it is drawn.
pub(super) fn cursor_position_json(state: &Tide) -> serde_json::Value {
    let Some(pointer) = state.seat.get_pointer() else {
        return json!({ "ok": false, "error": "no pointer on the seat" });
    };
    let location = pointer.current_location();
    json!({ "ok": true, "data": {
        "x": location.x,
        "y": location.y,
        "output": state.pointer_output().map(|output| output.name()),
    } })
}

pub(super) fn layers_json(state: &Tide) -> serde_json::Value {
    let mut layers = Vec::new();
    for output in state.space.outputs() {
        let map = smithay::desktop::layer_map_for_output(output);
        for layer in map.layers() {
            let geometry = map.layer_geometry(layer);
            layers.push(json!({
                "namespace": layer.namespace(),
                "layer": format!("{:?}", layer.layer()).to_ascii_lowercase(),
                "output": output.name(),
                "geometry": geometry.map(|g| json!({
                    "x": g.loc.x, "y": g.loc.y, "width": g.size.w, "height": g.size.h,
                })),
                "pid": state.client_pid(layer.wl_surface()),
                "hidden": false,
            }));
        }
    }
    layers.extend(state.hidden_layer_entries());
    json!(layers)
}
