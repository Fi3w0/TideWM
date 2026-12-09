use super::*;

#[test]
fn portal_accepts_exactly_one_advertised_bit() {
    assert_eq!(CursorMode::from_portal_bits(1), Some(CursorMode::Hidden));
    assert_eq!(CursorMode::from_portal_bits(2), Some(CursorMode::Embedded));
    assert_eq!(CursorMode::from_portal_bits(4), Some(CursorMode::Metadata));
    for rejected in [0, 3, 5, 6, 7, 8, 16, u32::MAX] {
        assert_eq!(CursorMode::from_portal_bits(rejected), None, "{rejected}");
    }
}

fn options(value: Option<u32>) -> HashMap<String, OwnedValue> {
    let mut options = HashMap::new();
    if let Some(value) = value {
        options.insert("cursor_mode".to_string(), OwnedValue::from(value));
    }
    options
}

#[test]
fn an_absent_portal_option_means_hidden_and_a_bad_one_is_rejected() {
    assert_eq!(
        CursorMode::from_portal_options(&options(None)),
        Some(CursorMode::Hidden)
    );
    assert_eq!(
        CursorMode::from_portal_options(&options(Some(4))),
        Some(CursorMode::Metadata)
    );
    assert_eq!(CursorMode::from_portal_options(&options(Some(3))), None);
    // A value of the wrong type is not a mode either.
    let mut wrong = HashMap::new();
    wrong.insert(
        "cursor_mode".to_string(),
        OwnedValue::try_from(zbus::zvariant::Value::from("embedded")).unwrap(),
    );
    assert_eq!(CursorMode::from_portal_options(&wrong), None);
}

#[test]
fn every_advertised_portal_bit_maps_to_a_mode() {
    let mut mask = 0;
    for bit in [1, 2, 4] {
        assert!(CursorMode::from_portal_bits(bit).is_some());
        mask |= bit;
    }
    assert_eq!(mask, PORTAL_MODES);
}

#[test]
fn mutter_values_round_trip_and_reject_unknown() {
    for mode in [
        CursorMode::Hidden,
        CursorMode::Embedded,
        CursorMode::Metadata,
    ] {
        assert_eq!(CursorMode::from_mutter(mode.mutter_value()), Some(mode));
    }
    assert_eq!(CursorMode::from_mutter(3), None);
    assert_eq!(CursorMode::from_mutter(u32::MAX), None);
}

#[test]
fn names_and_drawing_follow_the_mode() {
    assert_eq!(CursorMode::Hidden.as_str(), "hidden");
    assert_eq!(CursorMode::Embedded.as_str(), "embedded");
    assert_eq!(CursorMode::Metadata.as_str(), "metadata");
    assert!(!CursorMode::Hidden.draws_cursor());
    assert!(CursorMode::Embedded.draws_cursor());
    assert!(!CursorMode::Metadata.draws_cursor());
}
