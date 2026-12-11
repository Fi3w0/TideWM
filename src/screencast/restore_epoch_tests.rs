use std::ffi::OsString;
use std::ops::Deref;
use std::path::PathBuf;

use zbus::zvariant::{OwnedValue, StructureBuilder, Value};

use super::*;
use crate::screencast::restore::{decode_restore_data_at, MonitorIdentity, RestoreTarget};

fn window() -> RestoreTarget {
    RestoreTarget::window("vesktop").unwrap()
}

fn dict_of(token: &OwnedValue) -> Vec<(String, String)> {
    let Value::Structure(structure) = token.deref() else {
        panic!("not a structure");
    };
    let Value::Value(inner) = &structure.fields()[2] else {
        panic!("payload is not a variant");
    };
    let Value::Dict(dict) = inner.as_ref() else {
        panic!("payload is not a dict");
    };
    dict.iter()
        .map(|(key, value)| {
            let key = String::try_from(key.try_clone().unwrap()).unwrap();
            let value = match value {
                Value::Value(boxed) => boxed.as_ref(),
                other => other,
            };
            (key, String::try_from(value.try_clone().unwrap()).unwrap())
        })
        .collect()
}

#[test]
fn epoch_zero_tokens_carry_no_epoch_key() {
    let token = window().encode_at(0).unwrap();
    assert!(dict_of(&token).iter().all(|(key, _)| key != "epoch"));
    assert_eq!(decode_restore_data_at(&token, 0), Some(window()));
}

#[test]
fn a_forget_invalidates_older_tokens_only() {
    let old = window().encode_at(0).unwrap();
    let issued_at_two = window().encode_at(2).unwrap();
    assert!(dict_of(&issued_at_two).contains(&("epoch".into(), "2".into())));
    assert_eq!(decode_restore_data_at(&issued_at_two, 2), Some(window()));
    assert_eq!(decode_restore_data_at(&issued_at_two, 3), None);
    assert_eq!(decode_restore_data_at(&issued_at_two, 0), None);
    assert_eq!(decode_restore_data_at(&old, 1), None);
    // Every target kind goes through the same check.
    let monitor = RestoreTarget::Monitor(
        MonitorIdentity::from_raw("DP-4", "Dell", "U2720Q", Some("1")).unwrap(),
    );
    let token = monitor.encode_at(1).unwrap();
    assert_eq!(decode_restore_data_at(&token, 1), Some(monitor));
    assert_eq!(decode_restore_data_at(&token, 2), None);
    let virtual_token = RestoreTarget::Virtual.encode_at(1).unwrap();
    assert_eq!(decode_restore_data_at(&virtual_token, 2), None);
}

#[test]
fn a_non_numeric_epoch_is_rejected() {
    let mut dict = std::collections::HashMap::new();
    for (key, value) in [("kind", "window"), ("app_id", "vesktop"), ("epoch", "soon")] {
        dict.insert(
            key.to_string(),
            OwnedValue::try_from(Value::from(value.to_string())).unwrap(),
        );
    }
    let structure = StructureBuilder::new()
        .add_field("tidewm")
        .add_field(1u32)
        .add_field(Value::from(dict))
        .build()
        .unwrap();
    let token = OwnedValue::try_from(Value::Structure(structure)).unwrap();
    assert_eq!(decode_restore_data_at(&token, 0), None);
}

#[test]
fn state_path_prefers_an_absolute_xdg_state_home() {
    let path = |state: Option<&str>, home: Option<&str>| {
        state_path_from(state.map(OsString::from), home.map(OsString::from))
    };
    assert_eq!(
        path(Some("/s"), Some("/h")),
        Some(PathBuf::from("/s/tidewm/screencast-restore-epoch"))
    );
    assert_eq!(
        path(Some("rel"), Some("/h")),
        Some(PathBuf::from(
            "/h/.local/state/tidewm/screencast-restore-epoch"
        ))
    );
    assert_eq!(path(Some(""), None), None);
    assert_eq!(path(None, Some("rel")), None);
}

#[test]
fn the_epoch_file_round_trips_and_garbage_is_zero() {
    let dir = std::env::temp_dir().join(format!("tidewm-epoch-test-{}", std::process::id()));
    let path = dir.join("nested").join("screencast-restore-epoch");
    assert_eq!(read_epoch(&path), 0);
    write_epoch(&path, 7).unwrap();
    assert_eq!(read_epoch(&path), 7);
    write_epoch(&path, 8).unwrap();
    assert_eq!(read_epoch(&path), 8);
    std::fs::write(&path, "not a number").unwrap();
    assert_eq!(read_epoch(&path), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}
