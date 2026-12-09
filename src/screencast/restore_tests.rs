use std::collections::HashMap;
use std::ops::Deref;

use zbus::zvariant::{OwnedValue, StructureBuilder, Value};

use super::*;
use crate::screencast::chooser::{MONITOR, VIRTUAL, WINDOW};
use crate::screencast::ScreencastSource;

fn monitor_choice(name: &str, make: &str, model: &str, serial: Option<&str>) -> SourceChoice {
    SourceChoice {
        source: ScreencastSource::Output(name.to_string()),
        source_type: MONITOR,
        width: 1920,
        height: 1080,
        refresh_mhz: None,
        label: format!("Monitor - {name}"),
        identity: MonitorIdentity::from_raw(name, make, model, serial).map(RestoreTarget::Monitor),
        remember: true,
    }
}

fn window_choice(id: u64, app_id: Option<&str>) -> SourceChoice {
    SourceChoice {
        source: ScreencastSource::Window(id),
        source_type: WINDOW,
        width: 1280,
        height: 720,
        refresh_mhz: None,
        label: format!("Window - {id}"),
        identity: app_id.and_then(RestoreTarget::window),
        remember: true,
    }
}

fn virtual_choice() -> SourceChoice {
    SourceChoice {
        source: ScreencastSource::Output("DP-1".to_string()),
        source_type: VIRTUAL,
        width: 1920,
        height: 1080,
        refresh_mhz: None,
        label: "Virtual display".to_string(),
        identity: Some(RestoreTarget::Virtual),
        remember: true,
    }
}

fn raw_token(vendor: &str, version: u32, dict: HashMap<String, OwnedValue>) -> OwnedValue {
    let payload = Value::from(dict);
    let structure = StructureBuilder::new()
        .add_field(vendor)
        .add_field(version)
        .add_field(payload)
        .build()
        .unwrap();
    OwnedValue::try_from(Value::Structure(structure)).unwrap()
}

fn str_val(s: &str) -> OwnedValue {
    OwnedValue::try_from(Value::from(s.to_string())).unwrap()
}

#[test]
fn round_trip_monitor_with_and_without_edid_window_and_virtual() {
    let full_monitor = RestoreTarget::Monitor(
        MonitorIdentity::from_raw("DP-1", "Dell Inc.", "DELL U2720Q", Some("8YJ0Q13")).unwrap(),
    );
    let encoded = full_monitor.encode().expect("encodes monitor with EDID");
    assert_eq!(encoded.value_signature().to_string(), "(suv)");
    assert_eq!(decode_restore_data(&encoded), Some(full_monitor));

    // Placeholders ("Unknown", empty, model == connector name) are omitted.
    let bare_monitor =
        MonitorIdentity::from_raw("HDMI-A-1", "Unknown", "HDMI-A-1", Some("Unknown")).unwrap();
    assert_eq!(bare_monitor.make, None);
    assert_eq!(bare_monitor.model, None);
    assert_eq!(bare_monitor.serial, None);
    let bare_target = RestoreTarget::Monitor(bare_monitor);
    let encoded_bare = bare_target.encode().expect("encodes bare monitor");
    assert_eq!(encoded_bare.value_signature().to_string(), "(suv)");
    if let Value::Structure(s) = encoded_bare.deref() {
        if let Value::Value(inner) = &s.fields()[2] {
            if let Value::Dict(dict) = inner.as_ref() {
                assert_eq!(
                    dict.iter().count(),
                    2,
                    "only kind and name should be stored"
                );
            } else {
                panic!("expected Dict inside variant");
            }
        } else {
            panic!("expected Variant as 3rd field");
        }
    } else {
        panic!("expected Structure");
    }
    assert_eq!(decode_restore_data(&encoded_bare), Some(bare_target));

    let window = RestoreTarget::window("org.mozilla.firefox").unwrap();
    let encoded_win = window.encode().expect("encodes window");
    assert_eq!(encoded_win.value_signature().to_string(), "(suv)");
    assert_eq!(decode_restore_data(&encoded_win), Some(window));

    let virt = RestoreTarget::Virtual;
    let encoded_virt = virt.encode().expect("encodes virtual");
    assert_eq!(encoded_virt.value_signature().to_string(), "(suv)");
    assert_eq!(decode_restore_data(&encoded_virt), Some(virt));
}

#[test]
fn decode_rejects_foreign_malformed_oversize_and_wrong_types() {
    let mut valid_dict = HashMap::new();
    valid_dict.insert("kind".to_string(), str_val("virtual"));

    // Foreign vendor.
    assert_eq!(
        decode_restore_data(&raw_token("GNOME", 1, valid_dict.clone())),
        None
    );
    assert_eq!(
        decode_restore_data(&raw_token("KDE", 1, valid_dict.clone())),
        None
    );

    // Unsupported version.
    assert_eq!(
        decode_restore_data(&raw_token("tidewm", 2, valid_dict.clone())),
        None
    );
    assert_eq!(
        decode_restore_data(&raw_token("tidewm", 0, valid_dict.clone())),
        None
    );

    // Wrong outer shape (not a struct).
    assert_eq!(decode_restore_data(&str_val("tidewm")), None);

    // Wrong field count.
    let short = StructureBuilder::new()
        .add_field("tidewm")
        .add_field(1u32)
        .build()
        .unwrap();
    assert_eq!(
        decode_restore_data(&OwnedValue::try_from(Value::Structure(short)).unwrap()),
        None
    );

    // Wrong variant payload shape (not a dict).
    let bad_payload = StructureBuilder::new()
        .add_field("tidewm")
        .add_field(1u32)
        .add_field(Value::Value(Box::new(Value::from("not-a-dict"))))
        .build()
        .unwrap();
    assert_eq!(
        decode_restore_data(&OwnedValue::try_from(Value::Structure(bad_payload)).unwrap()),
        None
    );

    // Doubly-nested variant in dict value (no recursion).
    let mut nested = HashMap::new();
    nested.insert("kind".to_string(), str_val("window"));
    let inner_v = Value::Value(Box::new(Value::from("firefox")));
    nested.insert(
        "app_id".to_string(),
        OwnedValue::try_from(Value::Value(Box::new(inner_v))).unwrap(),
    );
    assert_eq!(decode_restore_data(&raw_token("tidewm", 1, nested)), None);

    // Unknown kind and missing keys.
    let mut unknown_kind = HashMap::new();
    unknown_kind.insert("kind".to_string(), str_val("area"));
    assert_eq!(
        decode_restore_data(&raw_token("tidewm", 1, unknown_kind)),
        None
    );

    let mut missing_name = HashMap::new();
    missing_name.insert("kind".to_string(), str_val("monitor"));
    assert_eq!(
        decode_restore_data(&raw_token("tidewm", 1, missing_name)),
        None
    );

    let mut empty_app = HashMap::new();
    empty_app.insert("kind".to_string(), str_val("window"));
    empty_app.insert("app_id".to_string(), str_val(""));
    assert_eq!(
        decode_restore_data(&raw_token("tidewm", 1, empty_app)),
        None
    );

    // Oversize string (> 256 bytes).
    let long_str = "a".repeat(MAX_STRING_BYTES + 1);
    let mut oversize_val = HashMap::new();
    oversize_val.insert("kind".to_string(), str_val("window"));
    oversize_val.insert("app_id".to_string(), str_val(&long_str));
    assert_eq!(
        decode_restore_data(&raw_token("tidewm", 1, oversize_val)),
        None
    );

    let mut oversize_key = HashMap::new();
    oversize_key.insert("kind".to_string(), str_val("virtual"));
    oversize_key.insert(long_str, str_val("x"));
    assert_eq!(
        decode_restore_data(&raw_token("tidewm", 1, oversize_key)),
        None
    );

    // Too many dict entries (> 16).
    let mut too_many = HashMap::new();
    too_many.insert("kind".to_string(), str_val("virtual"));
    for i in 0..MAX_DICT_ENTRIES {
        too_many.insert(format!("k{i}"), str_val("v"));
    }
    assert_eq!(decode_restore_data(&raw_token("tidewm", 1, too_many)), None);

    // Dict value of wrong type (u32 instead of string).
    let mut bad_type = HashMap::new();
    bad_type.insert("kind".to_string(), str_val("monitor"));
    bad_type.insert("name".to_string(), OwnedValue::from(42u32));
    assert_eq!(decode_restore_data(&raw_token("tidewm", 1, bad_type)), None);
}

#[test]
fn monitor_restore_handles_name_edid_rename_and_mismatch() {
    let dp1 = monitor_choice("DP-1", "Dell", "U2720Q", Some("SN-1"));
    let dp2 = monitor_choice("DP-2", "LG", "27GL850", Some("SN-2"));

    // Restore by EDID after connector rename (stored as DP-1, now on DP-3).
    let renamed = monitor_choice("DP-3", "Dell", "U2720Q", Some("SN-1"));
    let stored_dp1 = dp1.identity.clone().unwrap();
    let live = [dp2.clone(), renamed.clone()];
    let found = resolve_choice(&live, &stored_dp1).expect("matches by EDID after rename");
    assert_eq!(found.source, ScreencastSource::Output("DP-3".to_string()));

    // EDID mismatch on the same connector name (different monitor now on DP-1).
    let swapped = monitor_choice("DP-1", "LG", "27GL850", Some("SN-OTHER"));
    assert!(resolve_choice(&[swapped], &stored_dp1).is_none());

    // Stored serial falls back to connector name only when live output has no
    // serial AND its known make/model do not contradict.
    let live_no_edid = monitor_choice("DP-1", "Unknown", "DP-1", None);
    let live = [live_no_edid];
    let found = resolve_choice(&live, &stored_dp1)
        .expect("falls back to name when live output has no EDID");
    assert_eq!(found.source, ScreencastSource::Output("DP-1".to_string()));

    let live_no_serial_wrong_make = monitor_choice("DP-1", "LG", "27GL850", None);
    assert!(resolve_choice(&[live_no_serial_wrong_make], &stored_dp1).is_none());

    // Duplicate EDID across two outputs is ambiguous -> no restore.
    let dup_a = monitor_choice("DP-1", "Dell", "U2720Q", Some("SN-1"));
    let dup_b = monitor_choice("DP-2", "Dell", "U2720Q", Some("SN-1"));
    assert!(resolve_choice(&[dup_a, dup_b], &stored_dp1).is_none());

    // Monitor without stored serial: matches by name unless make/model differ.
    let no_serial =
        RestoreTarget::Monitor(MonitorIdentity::from_raw("DP-1", "Dell", "U2720Q", None).unwrap());
    let same_name_same_model = monitor_choice("DP-1", "Dell", "U2720Q", Some("SN-NEW"));
    assert!(resolve_choice(&[same_name_same_model], &no_serial).is_some());

    let same_name_diff_model = monitor_choice("DP-1", "Dell", "P2419H", None);
    assert!(resolve_choice(&[same_name_diff_model], &no_serial).is_none());

    let same_name_no_edid = monitor_choice("DP-1", "Unknown", "DP-1", None);
    assert!(resolve_choice(&[same_name_no_edid], &no_serial).is_some());
}

#[test]
fn window_restore_requires_unique_match_and_never_widens() {
    let monitor = monitor_choice("DP-1", "Dell", "U2720Q", Some("SN-1"));
    let virt = virtual_choice();
    let win1 = window_choice(10, Some("firefox"));
    let win2 = window_choice(11, Some("firefox"));
    let other = window_choice(12, Some("kitty"));
    let anon = window_choice(13, None);

    let firefox_token = RestoreTarget::window("firefox").unwrap();

    // 0 matches -> None (never widens to monitor or virtual).
    assert!(resolve_choice(
        &[monitor.clone(), virt.clone(), other.clone(), anon.clone()],
        &firefox_token
    )
    .is_none());

    // 1 match -> resolves to that window.
    let live = [monitor.clone(), win1.clone(), other.clone(), virt.clone()];
    let found = resolve_choice(&live, &firefox_token).expect("unique window restores");
    assert_eq!(found.source, ScreencastSource::Window(10));

    // Case sensitive.
    let upper_token = RestoreTarget::window("Firefox").unwrap();
    assert!(resolve_choice(std::slice::from_ref(&win1), &upper_token).is_none());

    // 2 matches -> ambiguous, returns None so picker opens.
    assert!(resolve_choice(&[monitor.clone(), win1.clone(), win2], &firefox_token).is_none());

    // Monitor token never resolves to a window or virtual choice.
    let monitor_token = monitor.identity.clone().unwrap();
    assert!(resolve_choice(&[win1.clone(), virt.clone()], &monitor_token).is_none());

    // Virtual token resolves only to virtual choice.
    assert!(resolve_choice(&[monitor.clone(), win1], &RestoreTarget::Virtual).is_none());
    let live = [monitor, virt];
    let found_virt = resolve_choice(&live, &RestoreTarget::Virtual).expect("virtual restores");
    assert_eq!(found_virt.source_type, VIRTUAL);
}

#[test]
fn persist_mode_and_restore_config_gate_options_and_start_results() {
    let target = RestoreTarget::window("obs").unwrap();
    let encoded = target.encode().unwrap();

    // persist_mode absent -> 0, supplied restore_data ignored.
    let mut opts = HashMap::new();
    opts.insert("restore_data".to_string(), encoded.clone());
    assert_eq!(
        SessionRestore::from_options(&opts),
        SessionRestore {
            persist_mode: 0,
            target: None,
        }
    );

    // persist_mode = 0 or > 2 -> treated as 0, restore_data ignored.
    for mode in [0u32, 3, 99] {
        let mut opts = HashMap::new();
        opts.insert("persist_mode".to_string(), OwnedValue::from(mode));
        opts.insert("restore_data".to_string(), encoded.clone());
        assert_eq!(
            SessionRestore::from_options(&opts),
            SessionRestore {
                persist_mode: 0,
                target: None,
            }
        );
    }

    // persist_mode = 1 or 2 -> keeps mode and decodes restore_data.
    for mode in [1u32, 2] {
        let mut opts = HashMap::new();
        opts.insert("persist_mode".to_string(), OwnedValue::from(mode));
        opts.insert("restore_data".to_string(), encoded.clone());
        assert_eq!(
            SessionRestore::from_options(&opts),
            SessionRestore {
                persist_mode: mode,
                target: Some(target.clone()),
            }
        );
    }

    // start_results gating.
    let mut choice = window_choice(7, Some("obs"));
    assert!(start_results(&choice, 0, true).is_empty());
    assert!(start_results(&choice, 3, true).is_empty());
    assert!(start_results(&choice, 2, false).is_empty());

    choice.remember = false;
    assert!(start_results(&choice, 2, true).is_empty());

    choice.remember = true;
    let results = start_results(&choice, 2, true);
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].0, "persist_mode");
    assert_eq!(u32::try_from(&results[0].1).unwrap(), 2);
    assert_eq!(results[1].0, "restore_data");
    assert_eq!(results[1].1.value_signature().to_string(), "(suv)");
    assert_eq!(decode_restore_data(&results[1].1), Some(target.clone()));

    choice.identity = None;
    assert!(start_results(&choice, 2, true).is_empty());

    // take_restored_choice honours restore_enabled and preserves remember=true.
    let mut unremembered = window_choice(7, Some("obs"));
    unremembered.remember = false;
    assert!(take_restored_choice(&[unremembered.clone()], Some(&target), false).is_none());
    let restored =
        take_restored_choice(&[unremembered], Some(&target), true).expect("restores when enabled");
    assert!(restored.remember);
}

#[test]
fn token_survives_a_d_bus_wire_round_trip_as_a_single_variant() {
    let target = RestoreTarget::window("obs").unwrap();
    let encoded = target.encode().unwrap();
    let ctx = zbus::zvariant::serialized::Context::new_dbus(zbus::zvariant::LE, 0);
    let bytes = zbus::zvariant::to_bytes(ctx, &*encoded).unwrap();
    let (decoded, _): (OwnedValue, usize) = bytes.deserialize().unwrap();
    assert_eq!(decoded.value_signature().to_string(), "(suv)");
    assert_eq!(decode_restore_data(&decoded), Some(target));
}
