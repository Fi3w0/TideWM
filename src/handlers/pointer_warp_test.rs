use crate::handlers::pointer_fixture::{
    absolute_motions, run_isolated, Fixture, TestMotion, TestMouse, NEXT_ID, SURFACE, WL_POINTER,
};
use smithay::backend::input::InputEvent;

#[test]
fn pointer_warp_requires_current_focus_bounds_and_enter_serial() {
    if run_isolated(
        "TIDE_TEST_POINTER_WARP",
        concat!(
            module_path!(),
            "::pointer_warp_requires_current_focus_bounds_and_enter_serial"
        ),
        "engine = classic\ngaps = 0\n",
    ) {
        return;
    }
    let (mut fixture, origin) = Fixture::with_window();
    let manager = fixture.bind_test_global("wp_pointer_warp_v1");
    let other = NEXT_ID + 2;
    fixture.request(3, 0, &[other], &[]);
    let pointer = fixture.state.seat.get_pointer().unwrap();
    let start = pointer.current_location();
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(
                f64::from(origin.x + 40) - start.x,
                f64::from(origin.y + 40) - start.y,
            ),
        });
    fixture.dispatch();
    let serial = u32::from(
        pointer
            .last_enter()
            .expect("pointer entered the mapped surface"),
    );

    let before = pointer.current_location();
    for (surface, x, enter) in [
        (other, 120 * 256, serial),
        (SURFACE, (-256_i32) as u32, serial),
        (SURFACE, 1000 * 256, serial),
        (SURFACE, 120 * 256, serial.wrapping_add(1)),
    ] {
        fixture.request(manager, 1, &[surface, WL_POINTER, x, 80 * 256, enter], &[]);
        let events = fixture.dispatch();
        assert!(absolute_motions(&events).is_empty(), "{events:?}");
        assert_eq!(pointer.current_location(), before);
    }

    fixture.request(
        manager,
        1,
        &[SURFACE, WL_POINTER, 120 * 256, 80 * 256, serial],
        &[],
    );
    assert_eq!(absolute_motions(&fixture.dispatch()), vec![(120.0, 80.0)]);
    assert_ne!(pointer.current_location(), before);
}
