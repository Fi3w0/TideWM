//! `tidectl perf` redraw attribution. The two perf snapshots carry cumulative
//! per-output `redraw_sources` counters; this turns them into what each output
//! was asked for during the sampled window.

use std::collections::BTreeMap;

use serde_json::{json, Value};

/// Sources shown per output in the text summary; the rest fold into a count.
const TEXT_TOP: usize = 8;

fn output_by_name<'a>(snapshot: &'a Value, name: &str) -> Option<&'a Value> {
    snapshot
        .get("outputs")?
        .as_array()?
        .iter()
        .find(|output| output.get("name").and_then(Value::as_str) == Some(name))
}

fn counters(output: Option<&Value>, key: &str) -> BTreeMap<String, u64> {
    output
        .and_then(|output| output.get(key))
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .filter_map(|(name, count)| Some((name.clone(), count.as_u64()?)))
                .collect()
        })
        .unwrap_or_default()
}

/// Requests per source on `name` between the two snapshots, largest first.
/// A source missing from `first` counts from zero; an output that reconnected
/// (counters went backwards) counts its whole second value.
pub fn window_delta(first: &Value, second: &Value, name: &str) -> Vec<(String, u64)> {
    let before = counters(output_by_name(first, name), "redraw_sources");
    let mut delta: Vec<(String, u64)> = counters(output_by_name(second, name), "redraw_sources")
        .into_iter()
        .filter_map(|(source, now)| {
            let was = before.get(&source).copied().unwrap_or(0);
            let count = if now >= was { now - was } else { now };
            (count > 0).then_some((source, count))
        })
        .collect();
    delta.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    delta
}

/// Adds `redraw_sources_window` (counts over the sampled window) to every
/// output of the second snapshot, beside the cumulative `redraw_sources`.
pub fn annotate_json(first: &Value, second: &mut Value) {
    let names: Vec<String> = second
        .get("outputs")
        .and_then(Value::as_array)
        .map(|outputs| {
            outputs
                .iter()
                .filter_map(|output| output.get("name").and_then(Value::as_str))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let windows: Vec<Vec<(String, u64)>> = names
        .iter()
        .map(|name| window_delta(first, second, name))
        .collect();
    let Some(outputs) = second.get_mut("outputs").and_then(Value::as_array_mut) else {
        return;
    };
    for (output, delta) in outputs.iter_mut().zip(windows) {
        let map: serde_json::Map<String, Value> = delta
            .into_iter()
            .map(|(source, count)| (source, json!(count)))
            .collect();
        if let Some(object) = output.as_object_mut() {
            object.insert("redraw_sources_window".into(), Value::Object(map));
        }
    }
}

/// Frames, redraw requests and empty frames per second on `name`, when the
/// output has native render counters.
fn render_rates(first: &Value, second: &Value, name: &str, secs: f64) -> Option<[f64; 3]> {
    let read = |snapshot: &Value, key: &str| {
        output_by_name(snapshot, name)?
            .get("native_render")?
            .get(key)?
            .as_u64()
    };
    let rate = |key: &str| {
        let now = read(second, key)?;
        let was = read(first, key).filter(|was| *was <= now).unwrap_or(0);
        Some((now - was) as f64 / secs)
    };
    Some([rate("frames")?, rate("redraw_requests")?, rate("empty")?])
}

/// Indented lines under an output: render rates and the busiest sources.
pub fn text_lines(first: &Value, second: &Value, name: &str, secs: f64) -> Vec<String> {
    let secs = secs.max(f64::EPSILON);
    let mut lines = Vec::new();
    if let Some([frames, requests, empty]) = render_rates(first, second, name, secs) {
        lines.push(format!(
            "    frames {frames:.1}/s  redraw requests {requests:.1}/s  empty {empty:.1}/s"
        ));
    }
    let delta = window_delta(first, second, name);
    if !delta.is_empty() {
        let shown: Vec<String> = delta
            .iter()
            .take(TEXT_TOP)
            .map(|(source, count)| format!("{source} {:.1}", *count as f64 / secs))
            .collect();
        let more = delta.len().saturating_sub(TEXT_TOP);
        let tail = if more > 0 {
            format!(", +{more} more")
        } else {
            String::new()
        };
        lines.push(format!("    redraw sources /s: {}{tail}", shown.join(", ")));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(sources: Value, frames: u64) -> Value {
        json!({ "outputs": [{
            "name": "DP-1",
            "native_render": { "frames": frames, "redraw_requests": frames * 2, "empty": 0 },
            "redraw_sources": sources,
        }]})
    }

    #[test]
    fn window_delta_subtracts_and_sorts() {
        let first = snapshot(json!({ "firefox": 10, "layer:panel": 5 }), 100);
        let second = snapshot(json!({ "firefox": 40, "layer:panel": 5, "mpv": 7 }), 200);
        assert_eq!(
            window_delta(&first, &second, "DP-1"),
            vec![("firefox".to_owned(), 30), ("mpv".to_owned(), 7)]
        );
        assert!(window_delta(&first, &second, "missing").is_empty());
    }

    #[test]
    fn json_gets_a_window_map_and_text_names_the_top_source() {
        let first = snapshot(json!({ "firefox": 10 }), 100);
        let mut second = snapshot(json!({ "firefox": 110 }), 280);
        annotate_json(&first, &mut second);
        assert_eq!(
            second["outputs"][0]["redraw_sources_window"]["firefox"],
            100
        );
        let lines = text_lines(&first, &second, "DP-1", 2.0);
        assert!(lines[0].contains("frames 90.0/s"), "{lines:?}");
        assert!(lines[1].contains("firefox 50.0"), "{lines:?}");
    }

    #[test]
    fn a_reconnected_output_counts_its_whole_second_value() {
        let first = snapshot(json!({ "firefox": 500 }), 1);
        let second = snapshot(json!({ "firefox": 3 }), 1);
        assert_eq!(
            window_delta(&first, &second, "DP-1"),
            vec![("firefox".to_owned(), 3)]
        );
    }
}
