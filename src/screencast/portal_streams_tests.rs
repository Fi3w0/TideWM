use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, Value};

use super::*;
use crate::screencast::{CastRegion, ScreencastSource};

fn options(entries: &[(&str, OwnedValue)]) -> HashMap<String, OwnedValue> {
    entries
        .iter()
        .map(|(key, value)| (key.to_string(), value.try_clone().unwrap()))
        .collect()
}

fn choice(source: ScreencastSource, source_type: u32) -> SourceChoice {
    SourceChoice {
        source,
        source_type,
        width: 640,
        height: 480,
        refresh_mhz: None,
        label: String::new(),
        identity: None,
        remember: false,
    }
}

#[test]
fn select_sources_defaults_to_one_monitor() {
    assert_eq!(
        SourceRequest::from_options(&HashMap::new()),
        Some(SourceRequest {
            types: SOURCE_TYPE_MONITOR,
            multiple: false,
        })
    );
}

#[test]
fn select_sources_reads_multiple_and_masks_types() {
    let request = SourceRequest::from_options(&options(&[
        ("types", OwnedValue::from(SOURCE_TYPE_WINDOW | 8 | 64)),
        ("multiple", OwnedValue::from(true)),
    ]));
    assert_eq!(
        request,
        Some(SourceRequest {
            types: SOURCE_TYPE_WINDOW,
            multiple: true,
        })
    );
    // Only unknown types: nothing to offer.
    assert_eq!(
        SourceRequest::from_options(&options(&[("types", OwnedValue::from(8u32))])),
        None
    );
}

#[test]
fn a_mistyped_multiple_counts_as_false() {
    let request =
        SourceRequest::from_options(&options(&[("multiple", OwnedValue::from(1u32))])).unwrap();
    assert!(!request.multiple);
}

#[test]
fn stream_entries_carry_version_five_and_six_properties() {
    let (node, props) = stream_entry(
        42,
        Some(9001),
        &choice(ScreencastSource::Output("DP-1".into()), SOURCE_TYPE_MONITOR),
    );
    assert_eq!(node, 42);
    assert_eq!(u32::try_from(&props["source_type"]).unwrap(), 1);
    assert_eq!(u64::try_from(&props["pipewire-serial"]).unwrap(), 9001);
    assert_eq!(props["pipewire-serial"].value_signature().to_string(), "t");
    assert_eq!(
        <&str>::try_from(&props["mapping_id"]).unwrap(),
        "tidewm-DP-1"
    );
    let Value::Structure(size) = &*props["size"] else {
        panic!("size is a tuple");
    };
    assert_eq!(
        size.fields(),
        &[Value::from(640i32), Value::from(480i32)][..]
    );

    // No serial from the daemon: the key is left out, not zero.
    let (_, props) = stream_entry(
        7,
        None,
        &choice(ScreencastSource::Window(3), SOURCE_TYPE_WINDOW),
    );
    assert!(!props.contains_key("pipewire-serial"));
}

#[test]
fn mapping_ids_differ_per_source() {
    let region = CastRegion::new(10, 20, 300, 200).unwrap();
    let ids = [
        mapping_id(&choice(
            ScreencastSource::Output("DP-1".into()),
            SOURCE_TYPE_MONITOR,
        )),
        mapping_id(&choice(ScreencastSource::Window(5), SOURCE_TYPE_WINDOW)),
        mapping_id(&choice(
            ScreencastSource::Region {
                output: "DP-1".into(),
                region,
            },
            SOURCE_TYPE_MONITOR,
        )),
        // The virtual display mirrors an output today but is its own source.
        mapping_id(&choice(
            ScreencastSource::Output("DP-1".into()),
            SOURCE_TYPE_VIRTUAL,
        )),
    ];
    assert_eq!(
        ids,
        [
            "tidewm-DP-1",
            "tidewm-window-5",
            "tidewm-DP-1-300x200+10+20",
            "tidewm-virtual",
        ]
    );
}
