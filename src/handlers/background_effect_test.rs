use super::*;
use crate::handlers::pointer_fixture::{run_isolated, Fixture, NEXT_ID, SURFACE};
use smithay::utils::Rectangle;
use smithay::wayland::compositor::{RectangleKind, RegionAttributes};

const MANAGER: u32 = NEXT_ID + 1;
// Client object ids are allocated in order: the effect object comes first.
const EFFECT: u32 = NEXT_ID + 2;
const REGION: u32 = NEXT_ID + 3;
const SECOND_REGION: u32 = NEXT_ID + 4;
const SECOND_EFFECT: u32 = NEXT_ID + 5;

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
    Rectangle::new((x, y).into(), (w, h).into())
}

/// `RectangleKind` has no `PartialEq`: compare as (is add, rect).
fn view(ops: &RegionOps) -> Vec<(bool, Rectangle<i32, Logical>)> {
    ops.iter()
        .map(|(kind, rect)| (matches!(kind, RectangleKind::Add), *rect))
        .collect()
}

fn region(rects: Vec<(RectangleKind, Rectangle<i32, Logical>)>) -> RegionAttributes {
    RegionAttributes { rects }
}

#[test]
fn sanitize_keeps_at_most_the_cap_in_order() {
    let attrs = region(
        (0..MAX_REGION_OPS as i32 + 40)
            .map(|index| (RectangleKind::Add, rect(index, 0, 1, 1)))
            .collect(),
    );
    let ops = sanitize_region(&attrs);
    assert_eq!(ops.len(), MAX_REGION_OPS);
    assert_eq!(ops[0].1.loc.x, 0);
    assert_eq!(ops[MAX_REGION_OPS - 1].1.loc.x, MAX_REGION_OPS as i32 - 1);
}

#[test]
fn sanitize_drops_empty_rects() {
    let attrs = region(vec![
        (RectangleKind::Add, rect(0, 0, 0, 10)),
        (RectangleKind::Add, rect(1, 2, 3, 4)),
    ]);
    assert_eq!(
        view(&sanitize_region(&attrs)),
        vec![(true, rect(1, 2, 3, 4))]
    );
}

#[test]
fn sanitize_clamps_extreme_coordinates_without_overflow() {
    let attrs = region(vec![(
        RectangleKind::Add,
        rect(i32::MIN, i32::MAX - 5, i32::MAX, i32::MAX),
    )]);
    let ops = sanitize_region(&attrs);
    assert_eq!(ops.len(), 1);
    let rect = ops[0].1;
    let limit = 1 << 20;
    assert!(rect.loc.x >= -limit && rect.loc.y <= limit);
    assert!(rect.size.w >= 0 && rect.size.h >= 0);
    // `loc + size` stays representable.
    assert!(rect.loc.x.checked_add(rect.size.w).is_some());
    assert!(rect.loc.y.checked_add(rect.size.h).is_some());
}

#[test]
fn a_region_with_only_subtracts_requests_no_blur() {
    let ops = sanitize_region(&region(vec![(RectangleKind::Subtract, rect(0, 0, 5, 5))]));
    assert!(!has_add(&ops));
    let ops = sanitize_region(&region(vec![(RectangleKind::Add, rect(0, 0, 5, 5))]));
    assert!(has_add(&ops));
}

/// The window's committed blur region.
fn committed(fixture: &Fixture) -> Option<RegionOps> {
    let window = fixture.state.space.elements().next().unwrap();
    committed_region(window.toplevel().unwrap().wl_surface())
}

fn read_u32(body: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(body[at..at + 4].try_into().unwrap())
}

/// Binds the manager and attaches an effect object to the test window.
fn attach(fixture: &mut Fixture) {
    fixture.bind_test_global("ext_background_effect_manager_v1");
    fixture.request(MANAGER, 1, &[EFFECT, SURFACE], &[]); // get_background_effect
}

#[test]
fn blur_region_is_double_buffered_copied_and_cleared_on_destroy() {
    if run_isolated(
        "TIDE_TEST_BG_EFFECT",
        concat!(
            module_path!(),
            "::blur_region_is_double_buffered_copied_and_cleared_on_destroy"
        ),
        "welcome_hint = false\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    attach(&mut fixture);
    // The capabilities event arrives on bind.
    let events = fixture.dispatch();
    let capabilities: Vec<_> = events
        .iter()
        .filter(|(object, opcode, _)| (*object, *opcode) == (MANAGER, 0))
        .collect();
    assert_eq!(capabilities.len(), 1);
    assert_eq!(read_u32(&capabilities[0].2, 0), 1, "blur capability bit");

    // wl_compositor.create_region, wl_region.add(0, 0, 100, 50).
    fixture.request(3, 1, &[REGION], &[]);
    fixture.request(REGION, 1, &[0, 0, 100, 50], &[]);
    fixture.request(EFFECT, 1, &[REGION], &[]); // set_blur_region
    fixture.request(REGION, 0, &[], &[]); // destroyed at once: copy semantics
    fixture.dispatch();
    assert!(committed(&fixture).is_none(), "applies on the next commit");
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
    assert_eq!(
        view(&committed(&fixture).unwrap()),
        vec![(true, rect(0, 0, 100, 50))]
    );

    // A new pending region does not touch the committed one until commit.
    fixture.request(3, 1, &[SECOND_REGION], &[]);
    fixture.request(SECOND_REGION, 1, &[10, 10, 20, 20], &[]);
    fixture.request(EFFECT, 1, &[SECOND_REGION], &[]);
    fixture.dispatch();
    assert_eq!(committed(&fixture).unwrap()[0].1, rect(0, 0, 100, 50));
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
    assert_eq!(committed(&fixture).unwrap()[0].1, rect(10, 10, 20, 20));

    // A null region removes the effect on the next commit.
    fixture.request(EFFECT, 1, &[0], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
    assert!(committed(&fixture).is_none());

    // Destroying the object clears a region that was set again, on commit,
    // and frees the slot for a new object.
    fixture.request(EFFECT, 1, &[SECOND_REGION], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
    assert!(committed(&fixture).is_some());
    fixture.request(EFFECT, 0, &[], &[]); // destroy
    fixture.dispatch();
    assert!(committed(&fixture).is_some(), "removed on the next commit");
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
    assert!(committed(&fixture).is_none());
    fixture.request(MANAGER, 1, &[SECOND_EFFECT, SURFACE], &[]);
    fixture.dispatch();
}

#[test]
fn a_second_effect_object_for_one_surface_is_a_protocol_error() {
    if run_isolated(
        "TIDE_TEST_BG_EFFECT_EXISTS",
        concat!(
            module_path!(),
            "::a_second_effect_object_for_one_surface_is_a_protocol_error"
        ),
        "welcome_hint = false\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    attach(&mut fixture);
    fixture.dispatch();
    fixture.request(MANAGER, 1, &[REGION, SURFACE], &[]);
    let events = fixture.dispatch_raw();
    // wl_display.error(object, code, message): code 0 is background_effect_exists.
    let error = events
        .iter()
        .find(|(object, opcode, _)| (*object, *opcode) == (1, 0))
        .expect("protocol error posted");
    assert_eq!(read_u32(&error.2, 0), MANAGER);
    assert_eq!(read_u32(&error.2, 4), 0);
}

#[test]
fn setting_a_region_after_the_surface_died_is_a_protocol_error() {
    if run_isolated(
        "TIDE_TEST_BG_EFFECT_DEAD",
        concat!(
            module_path!(),
            "::setting_a_region_after_the_surface_died_is_a_protocol_error"
        ),
        "welcome_hint = false\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    attach(&mut fixture);
    fixture.dispatch();
    fixture.request(3, 1, &[REGION], &[]);
    fixture.request(REGION, 1, &[0, 0, 10, 10], &[]);
    fixture.request(SURFACE + 3, 0, &[], &[]); // wp_viewport.destroy
    fixture.request(SURFACE + 2, 0, &[], &[]); // xdg_toplevel.destroy
    fixture.request(SURFACE + 1, 0, &[], &[]); // xdg_surface.destroy
    fixture.request(SURFACE, 0, &[], &[]); // wl_surface.destroy
    fixture.request(EFFECT, 1, &[REGION], &[]);
    let events = fixture.dispatch_raw();
    let error = events
        .iter()
        .find(|(object, opcode, _)| (*object, *opcode) == (1, 0))
        .expect("surface_destroyed error posted");
    assert_eq!(read_u32(&error.2, 0), EFFECT);
    assert_eq!(read_u32(&error.2, 4), 0);
}

#[test]
fn an_oversized_region_is_capped_at_the_client_boundary() {
    if run_isolated(
        "TIDE_TEST_BG_EFFECT_CAP",
        concat!(
            module_path!(),
            "::an_oversized_region_is_capped_at_the_client_boundary"
        ),
        "welcome_hint = false\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    attach(&mut fixture);
    fixture.request(3, 1, &[REGION], &[]);
    for index in 0..200 {
        fixture.request(REGION, 1, &[index, 0, 1, 1], &[]);
    }
    fixture.request(EFFECT, 1, &[REGION], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    // The request stream is larger than one socket read.
    for _ in 0..4 {
        fixture.dispatch();
    }
    assert_eq!(committed(&fixture).unwrap().len(), MAX_REGION_OPS);
}

#[test]
fn the_global_follows_the_config_switch() {
    if run_isolated(
        "TIDE_TEST_BG_EFFECT_OFF",
        concat!(module_path!(), "::the_global_follows_the_config_switch"),
        "welcome_hint = false\nbackground_effect = false\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let globals = fixture.registry_globals(NEXT_ID);
    assert!(
        globals
            .iter()
            .all(|(interface, _)| interface != "ext_background_effect_manager_v1"),
        "{globals:?}"
    );
    assert!(!fixture.state.background_effect_active());
    assert!(!fixture.state.background_effect.advertised());
}

#[test]
fn the_global_is_advertised_by_default() {
    if run_isolated(
        "TIDE_TEST_BG_EFFECT_ON",
        concat!(module_path!(), "::the_global_is_advertised_by_default"),
        "welcome_hint = false\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let globals = fixture.registry_globals(NEXT_ID);
    assert!(globals
        .iter()
        .any(|(interface, _)| interface == "ext_background_effect_manager_v1"));
    assert!(fixture.state.background_effect_active());
}
