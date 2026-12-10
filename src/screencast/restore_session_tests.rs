use std::collections::HashMap;

use zbus::zvariant::{OwnedValue, StructureBuilder, Value};

use super::*;
use crate::screencast::chooser::{MONITOR, WINDOW};
use crate::screencast::restore::{decode_restore_data, MonitorIdentity};
use crate::screencast::ScreencastSource;

fn window_choice(id: u64, app_id: &str) -> SourceChoice {
    SourceChoice {
        source: ScreencastSource::Window(id),
        source_type: WINDOW,
        width: 1280,
        height: 720,
        refresh_mhz: None,
        label: format!("Window - {id}"),
        identity: RestoreTarget::window(app_id),
        remember: true,
    }
}

fn monitor_choice(name: &str) -> SourceChoice {
    SourceChoice {
        source: ScreencastSource::Output(name.to_string()),
        source_type: MONITOR,
        width: 1920,
        height: 1080,
        refresh_mhz: None,
        label: format!("Monitor - {name}"),
        identity: MonitorIdentity::from_raw(name, "Example", "Panel", Some(&format!("S-{name}")))
            .map(RestoreTarget::Monitor),
        remember: true,
    }
}

fn monitor_identity(name: &str) -> MonitorIdentity {
    MonitorIdentity::from_raw(name, "Example", "Panel", Some(&format!("S-{name}"))).unwrap()
}

/// A stand-in for `offer::region_choice` without a compositor.
fn region_of(monitor: &SourceChoice, region: CastRegion) -> Option<SourceChoice> {
    let ScreencastSource::Output(name) = &monitor.source else {
        return None;
    };
    let Some(RestoreTarget::Monitor(identity)) = &monitor.identity else {
        return None;
    };
    Some(SourceChoice {
        source: ScreencastSource::Region {
            output: name.clone(),
            region,
        },
        width: region.width as u32,
        height: region.height as u32,
        identity: Some(RestoreTarget::Region {
            monitor: identity.clone(),
            region,
        }),
        ..monitor.clone()
    })
}

fn options(mode: u32, token: &OwnedValue) -> HashMap<String, OwnedValue> {
    HashMap::from([
        ("persist_mode".to_string(), OwnedValue::from(mode)),
        ("restore_data".to_string(), token.try_clone().unwrap()),
    ])
}

#[test]
fn persist_mode_gates_restore_data() {
    let target = RestoreTarget::window("obs").unwrap();
    let encoded = target.encode().unwrap();

    // persist_mode absent -> 0, supplied restore_data ignored.
    let mut opts = HashMap::new();
    opts.insert("restore_data".to_string(), encoded.clone());
    assert_eq!(
        SessionRestore::from_options(&opts),
        SessionRestore::default()
    );

    // persist_mode = 0 or > 2 -> treated as 0, restore_data ignored.
    for mode in [0u32, 3, 99] {
        assert_eq!(
            SessionRestore::from_options(&options(mode, &encoded)),
            SessionRestore::default()
        );
    }

    // persist_mode = 1 or 2 -> keeps mode and decodes restore_data.
    for mode in [1u32, 2] {
        assert_eq!(
            SessionRestore::from_options(&options(mode, &encoded)),
            SessionRestore {
                persist_mode: mode,
                targets: vec![target.clone()],
            }
        );
    }
}

#[test]
fn start_results_gate_on_mode_remember_and_identity() {
    let target = RestoreTarget::window("obs").unwrap();
    let mut choice = window_choice(7, "obs");
    assert!(start_results(std::slice::from_ref(&choice), 0, true).is_empty());
    assert!(start_results(std::slice::from_ref(&choice), 3, true).is_empty());
    assert!(start_results(std::slice::from_ref(&choice), 2, false).is_empty());
    assert!(start_results(&[], 2, true).is_empty());

    choice.remember = false;
    assert!(start_results(std::slice::from_ref(&choice), 2, true).is_empty());

    choice.remember = true;
    let results = start_results(std::slice::from_ref(&choice), 2, true);
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].0, "persist_mode");
    assert_eq!(u32::try_from(&results[0].1).unwrap(), 2);
    assert_eq!(results[1].0, "restore_data");
    assert_eq!(results[1].1.value_signature().to_string(), "(suv)");
    // One source keeps the format 1 token OBS already stores.
    assert_eq!(decode_restore_data(&results[1].1), Some(target));

    choice.identity = None;
    assert!(start_results(&[choice], 2, true).is_empty());
}

#[test]
fn several_sources_round_trip_through_a_list_token() {
    let chosen = [window_choice(7, "obs"), monitor_choice("DP-1")];
    let results = start_results(&chosen, 2, true);
    let token = &results[1].1;
    assert_eq!(token.value_signature().to_string(), "(suv)");
    // A format 1 reader does not mistake it for one source.
    assert_eq!(decode_restore_data(token), None);
    let targets = SessionRestore::from_options(&options(2, token)).targets;
    assert_eq!(
        targets,
        vec![
            chosen[0].identity.clone().unwrap(),
            chosen[1].identity.clone().unwrap()
        ]
    );

    // A forgotten one in the list spoils it, and a mixed-up list too.
    let mut one_missing = chosen.clone();
    one_missing[1].identity = None;
    assert!(start_results(&one_missing, 2, true).is_empty());
    let mut one_unremembered = chosen.clone();
    one_unremembered[0].remember = false;
    assert!(start_results(&one_unremembered, 2, true).is_empty());
}

#[test]
fn a_list_token_restores_only_when_every_source_does() {
    let live = [
        window_choice(7, "obs"),
        monitor_choice("DP-1"),
        monitor_choice("HDMI-A-1"),
    ];
    let targets = vec![
        RestoreTarget::window("obs").unwrap(),
        RestoreTarget::Monitor(monitor_identity("HDMI-A-1")),
    ];
    let restored = take_restored_choices(&live, &targets, true, true, region_of).unwrap();
    assert_eq!(restored[0].source, ScreencastSource::Window(7));
    assert_eq!(
        restored[1].source,
        ScreencastSource::Output("HDMI-A-1".into())
    );
    assert!(restored.iter().all(|choice| choice.remember));

    // A list for a one-source request, restore off, or a missing source.
    assert!(take_restored_choices(&live, &targets, true, false, region_of).is_none());
    assert!(take_restored_choices(&live, &targets, false, true, region_of).is_none());
    assert!(take_restored_choices(&live[1..], &targets, true, true, region_of).is_none());
    // The same source twice is not two streams.
    let twice = vec![targets[0].clone(), targets[0].clone()];
    assert!(take_restored_choices(&live, &twice, true, true, region_of).is_none());
    assert!(take_restored_choices(&live, &[], true, true, region_of).is_none());
}

#[test]
fn one_source_restores_whatever_multiple_says() {
    let mut unremembered = window_choice(7, "obs");
    unremembered.remember = false;
    let target = [RestoreTarget::window("obs").unwrap()];
    for multiple in [false, true] {
        let restored =
            take_restored_choices(&[unremembered.clone()], &target, true, multiple, region_of)
                .expect("restores when enabled");
        assert_eq!(restored.len(), 1);
        assert!(restored[0].remember);
    }
}

#[test]
fn a_region_token_restores_the_region_of_its_monitor() {
    let region = CastRegion::new(100, 50, 800, 600).unwrap();
    let target = RestoreTarget::Region {
        monitor: monitor_identity("DP-1"),
        region,
    };
    let token = target.encode().unwrap();
    assert_eq!(decode_restore_data(&token), Some(target.clone()));

    let live = [monitor_choice("DP-1"), window_choice(3, "kitty")];
    let restored =
        take_restored_choices(&live, std::slice::from_ref(&target), true, false, region_of)
            .unwrap();
    assert_eq!(
        restored[0].source,
        ScreencastSource::Region {
            output: "DP-1".into(),
            region,
        }
    );
    // Its monitor is gone: the picker opens.
    assert!(take_restored_choices(&live[1..], &[target], true, false, region_of).is_none());
}

#[test]
fn a_region_token_with_a_bad_rect_is_ignored() {
    let target = RestoreTarget::Region {
        monitor: monitor_identity("DP-1"),
        region: CastRegion::new(0, 0, 10, 10).unwrap(),
    };
    let Some(mut dict) = target.to_dict(0) else {
        panic!("region encodes");
    };
    dict.insert(
        "width".to_string(),
        OwnedValue::try_from(Value::from("0".to_string())).unwrap(),
    );
    let structure = StructureBuilder::new()
        .add_field("tidewm")
        .add_field(1u32)
        .add_field(Value::from(dict))
        .build()
        .unwrap();
    let token = OwnedValue::try_from(Value::Structure(structure)).unwrap();
    assert_eq!(decode_restore_data(&token), None);
}

#[test]
fn list_tokens_are_bounded_and_checked_per_entry() {
    let window = RestoreTarget::window("obs").unwrap();
    let too_many = vec![window.clone(); MAX_SELECTIONS + 1];
    assert!(encode_targets_at(&too_many, 0).is_none());

    let list = |dicts: Vec<HashMap<String, OwnedValue>>| {
        let structure = StructureBuilder::new()
            .add_field("tidewm")
            .add_field(LIST_FORMAT_VERSION)
            .add_field(Value::from(dicts))
            .build()
            .unwrap();
        OwnedValue::try_from(Value::Structure(structure)).unwrap()
    };
    let good = window.to_dict(0).unwrap();
    let mut bad = good.clone();
    bad.insert(
        "kind".to_string(),
        OwnedValue::try_from(Value::from("nope".to_string())).unwrap(),
    );
    assert_eq!(decode_targets_at(&list(vec![good.clone(), bad]), 0), vec![]);
    assert_eq!(
        decode_targets_at(&list(vec![good.clone(); MAX_SELECTIONS + 1]), 0),
        vec![]
    );
    // A one-entry list is not a format TideWM writes.
    assert_eq!(decode_targets_at(&list(vec![good.clone()]), 0), vec![]);
    assert_eq!(
        decode_targets_at(&list(vec![good.clone(), good]), 0),
        vec![window.clone(), window]
    );
}

#[test]
fn list_tokens_follow_the_restore_epoch() {
    let targets = [
        RestoreTarget::window("obs").unwrap(),
        RestoreTarget::Monitor(monitor_identity("DP-1")),
    ];
    let token = encode_targets_at(&targets, 3).unwrap();
    assert_eq!(decode_targets_at(&token, 3), targets.to_vec());
    assert_eq!(decode_targets_at(&token, 4), vec![]);
}

#[test]
fn a_list_token_survives_a_d_bus_wire_round_trip() {
    let targets = [
        RestoreTarget::window("obs").unwrap(),
        RestoreTarget::Region {
            monitor: monitor_identity("DP-1"),
            region: CastRegion::new(-5, 10, 640, 480).unwrap(),
        },
    ];
    let encoded = encode_targets_at(&targets, 0).unwrap();
    let ctx = zbus::zvariant::serialized::Context::new_dbus(zbus::zvariant::LE, 0);
    let bytes = zbus::zvariant::to_bytes(ctx, &*encoded).unwrap();
    let (decoded, _): (OwnedValue, usize) = bytes.deserialize().unwrap();
    assert_eq!(decoded.value_signature().to_string(), "(suv)");
    assert_eq!(decode_targets_at(&decoded, 0), targets.to_vec());
}
