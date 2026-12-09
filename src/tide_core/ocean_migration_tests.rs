//! Engine-migration tests for `OceanSpace`: reefs and floaters pushed in from
//! Classic must also seed the app-slot order.
use super::test_protocol::ProtocolFixture;
use super::*;

#[test]
fn migrated_reefs_round_trip_through_drain_for_classic() {
    let mut ocean = OceanSpace::default();
    let rect = Rectangle::new((0, 0).into(), (1200, 800).into());
    ocean.push_migrated_reef("ws-1".to_string(), rect, BspLayout::default(), "main");
    ocean.set_camera_origin("left", OceanPoint { x: 0.0, y: 0.0 });

    let (reefs, floating, cameras, entries, pins) = ocean.drain_for_classic();
    assert_eq!(reefs.len(), 1);
    assert_eq!(reefs[0].0, "ws-1");
    assert_eq!(reefs[0].1, rect);
    assert!(floating.is_empty());
    assert_eq!(cameras.get("left"), Some(&OceanCamera::default()));
    assert!(entries.is_empty());
    assert!(pins.is_empty());
    // Everything was cleared for the destination engine.
    assert!(ocean.reefs.is_empty());
    assert!(ocean.cameras.is_empty());
    assert!(ocean.bookmarks.is_empty());
}

#[test]
fn migrated_reef_windows_seed_the_app_slot_order() {
    let mut protocol = ProtocolFixture::new();
    let first = protocol.window();
    let second = protocol.window();
    let first_surface = first.toplevel().unwrap().wl_surface().clone();
    let second_surface = second.toplevel().unwrap().wl_surface().clone();

    let mut layout = BspLayout::default();
    layout.insert(first, None);
    layout.insert(second, None);

    let mut ocean = OceanSpace::default();
    let rect = Rectangle::new((0, 0).into(), (1200, 800).into());
    ocean.push_migrated_reef("ws-1".to_string(), rect, layout, "main");

    assert!(ocean.has_open_apps());
    assert_eq!(ocean.app_slot_on_output("main", 1), Some(&first_surface));
    assert_eq!(ocean.app_slot_on_output("main", 2), Some(&second_surface));
    assert!(ocean.app_slot_on_output("main", 3).is_none());

    ocean.record_app_opened(first_surface);
    assert_eq!(ocean.app_order.len(), 2);
}

#[test]
fn migrated_floating_windows_seed_the_app_slot_order() {
    let mut protocol = ProtocolFixture::new();
    let window = protocol.window();
    let surface = window.toplevel().unwrap().wl_surface().clone();

    let mut ocean = OceanSpace::default();
    let rect = Rectangle::new((100, 100).into(), (600, 400).into());
    ocean.push_migrated_floating(surface.clone(), window, rect, "main");

    assert!(ocean.has_open_apps());
    assert_eq!(ocean.app_slot_on_output("main", 1), Some(&surface));

    let _ = ocean.drain_for_classic();
    assert!(!ocean.has_open_apps());
}
