//! Text output for `tidectl keyboard-layouts` and `tidectl devices`.

use serde_json::Value;

pub(crate) fn print_keyboard_layouts(data: &Value) {
    let current = data.get("current_idx").and_then(Value::as_u64).unwrap_or(0) as usize;
    let names = data.get("names").and_then(Value::as_array);
    let codes = data.get("codes").and_then(Value::as_array);
    let count = names.map(|n| n.len()).unwrap_or(0);
    let pick = |list: Option<&Vec<Value>>| {
        list.and_then(|values| values.get(current))
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string()
    };
    let code = match codes {
        Some(_) => pick(codes),
        None => pick(names),
    };
    println!(
        "{}/{} {} ({})",
        current + 1,
        count.max(1),
        code,
        pick(names)
    );
}

pub(crate) fn print_devices(data: &Value) {
    for device in data.as_array().into_iter().flatten() {
        let name = device["name"].as_str().unwrap_or("?");
        let kind = device["type"].as_str().unwrap_or("?");
        print!("{kind} {name:?}");
        if let Some(id) = device["id"].as_str() {
            let vendor = device["vendor_id"].as_u64().unwrap_or(0);
            let product = device["product_id"].as_u64().unwrap_or(0);
            let enabled = if device["enabled"] == true {
                "enabled"
            } else {
                "disabled"
            };
            print!(" ({id}, {vendor:04x}:{product:04x}, {enabled})");
        }
        if let Some(output) = device["mapped_output"].as_str() {
            print!("  output={output:?}");
        }
        println!();
    }
}
