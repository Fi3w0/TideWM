//! How `tidectl` prints the answers of the pick requests.

use serde_json::Value;

/// `#1e2030  rgba(30, 32, 48, 255)  HDMI-A-2 @ 1234,567`: hex, the channels,
/// and the output with the physical pixel that was read.
pub(crate) fn picked_color_line(data: &Value) -> String {
    if data.is_null() {
        return "(no color picked)".into();
    }
    let channel = |name: &str| data[name].as_u64().unwrap_or(0);
    format!(
        "{}  rgba({}, {}, {}, {})  {} @ {},{}",
        data["hex"].as_str().unwrap_or("?"),
        channel("r"),
        channel("g"),
        channel("b"),
        channel("a"),
        data["output"].as_str().unwrap_or("?"),
        data["physical_x"],
        data["physical_y"],
    )
}

/// `OUTPUT X Y W H` for `pick-region`: output-local logical pixels, the
/// way scripts read it.
pub(crate) fn picked_region_line(data: &Value) -> String {
    let field = |key| {
        data[key]
            .as_str()
            .map_or(data[key].to_string(), str::to_string)
    };
    ["output", "x", "y", "width", "height"].map(field).join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_region_prints_as_one_line() {
        let data = serde_json::json!({
            "output": "HDMI-A-2", "x": 40, "y": 30, "width": 320, "height": 200,
            "layout_x": 2600, "layout_y": 30,
        });
        assert_eq!(picked_region_line(&data), "HDMI-A-2 40 30 320 200");
    }
}
