use std::time::{Duration, Instant};

use crate::handlers::pointer_fixture::{run_isolated, Fixture, NEXT_ID, SURFACE};
use smithay::wayland::compositor::{with_states, SurfaceAttributes};

#[test]
fn commit_timing_holds_a_wire_commit_until_its_deadline() {
    if run_isolated(
        "TIDE_TEST_COMMIT_TIMING",
        concat!(
            module_path!(),
            "::commit_timing_holds_a_wire_commit_until_its_deadline"
        ),
        "",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let manager = fixture.bind_test_global("wp_commit_timing_manager_v1");
    let timer = NEXT_ID + 2;
    let callback = NEXT_ID + 3;
    fixture.request(manager, 1, &[timer, SURFACE], &[]);

    let delay = Duration::from_millis(200);
    let target = Duration::from(fixture.state.clock.now()) + delay;
    fixture.request(
        timer,
        0,
        &[
            (target.as_secs() >> 32) as u32,
            target.as_secs() as u32,
            target.subsec_nanos(),
        ],
        &[],
    );
    fixture.request(SURFACE, 3, &[callback], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();

    let window = fixture.state.space.elements().next().unwrap();
    let surface = window.toplevel().unwrap().wl_surface().clone();
    let committed = || {
        with_states(&surface, |state| {
            !state
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .frame_callbacks
                .is_empty()
        })
    };
    assert!(!committed(), "the timed commit applied early");

    // With no backend rendering or mapped output, the timer must still wake
    // Smithay's ordered client transaction queue.
    let output = fixture.state.space.outputs().next().unwrap().clone();
    fixture.state.space.unmap_output(&output);
    let timeout = Instant::now() + Duration::from_secs(2);
    while !committed() && Instant::now() < timeout {
        fixture
            .event_loop
            .dispatch(Some(delay), &mut fixture.state)
            .unwrap();
    }
    assert!(committed(), "the timed commit never applied");
    assert!(Duration::from(fixture.state.clock.now()) >= target);

    // A target far in the future is ignored: the commit applies at once.
    let far = Duration::from(fixture.state.clock.now()) + Duration::from_secs(3600);
    let far_callback = NEXT_ID + 4;
    fixture.request(
        timer,
        0,
        &[
            (far.as_secs() >> 32) as u32,
            far.as_secs() as u32,
            far.subsec_nanos(),
        ],
        &[],
    );
    fixture.request(SURFACE, 3, &[far_callback], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
    assert_eq!(frame_requests(&surface), 2, "a far target held the commit");

    // A malformed timestamp is a protocol error naming the surface.
    fixture.request(timer, 0, &[0, 0, 1_000_000_000], &[]);
    fixture.request(SURFACE, 6, &[], &[]);
    let errors = fixture.dispatch();
    assert!(
        errors.iter().any(|(object, opcode, body)| {
            *object == 1 && *opcode == 0 && body.starts_with(&SURFACE.to_ne_bytes())
        }),
        "missing protocol error: {errors:?}"
    );
}

fn frame_requests(surface: &smithay::reexports::wayland_server::protocol::wl_surface::WlSurface) -> usize {
    with_states(surface, |state| {
        state
            .cached_state
            .get::<SurfaceAttributes>()
            .current()
            .frame_callbacks
            .len()
    })
}
