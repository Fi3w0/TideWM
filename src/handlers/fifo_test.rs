use crate::{
    config::Action,
    handlers::pointer_fixture::{run_isolated, Fixture, NEXT_ID, SURFACE},
};
use smithay::{
    backend::renderer::element::{
        Id, RenderElementPresentationState, RenderElementState, RenderElementStates,
    },
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::SERIAL_COUNTER,
    wayland::compositor::{with_states, SurfaceAttributes},
};

#[test]
fn fifo_waits_for_the_presented_frame_and_releases_when_hidden() {
    if run_isolated(
        "TIDE_TEST_FIFO",
        concat!(
            module_path!(),
            "::fifo_waits_for_the_presented_frame_and_releases_when_hidden"
        ),
        "engine = classic\nanimations { enabled = false }\n",
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    let manager = fixture.bind_test_global("wp_fifo_manager_v1");
    let fifo = NEXT_ID + 2;
    fixture.request(manager, 1, &[fifo, SURFACE], &[]);
    let window = fixture.state.space.elements().next().unwrap();
    let surface = window.toplevel().unwrap().wl_surface().clone();
    let output = fixture.state.space.outputs().next().unwrap().clone();

    block_next_commit(&mut fixture, fifo, NEXT_ID + 3);
    assert_eq!(frame_requests(&surface), 0);
    fixture.state.finish_fifo_frame(&output);
    assert_eq!(
        frame_requests(&surface),
        0,
        "an older frame cannot release this barrier"
    );

    let presented = RenderElementStates {
        states: [(
            Id::from_wayland_resource(&surface),
            RenderElementState {
                visible_area: 10,
                needs_capture: false,
                presentation_state: RenderElementPresentationState::Rendering { reason: None },
            },
        )]
        .into(),
    };
    assert!(fixture.state.queue_fifo_frame(&output, &presented));
    assert_eq!(frame_requests(&surface), 0, "queuing is not presentation");
    fixture.state.finish_fifo_frame(&output);
    assert_eq!(frame_requests(&surface), 1);

    block_next_commit(&mut fixture, fifo, NEXT_ID + 4);
    assert!(fixture.state.queue_fifo_frame(&output, &presented));
    fixture.state.native_fifo_tick(|_| None);
    assert_eq!(
        frame_requests(&surface),
        2,
        "a powered-off output cannot finish the frame"
    );

    // Keep an output mapped but hide the surface. The next frame tick sees
    // no visible element to associate with its barrier.
    fixture
        .state
        .focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
    fixture.state.run_action(Action::MoveToScratchpad(None));
    fixture.dispatch();
    assert!(!fixture.state.window_is_visible(&surface));
    block_next_commit(&mut fixture, fifo, NEXT_ID + 5);
    assert_eq!(frame_requests(&surface), 2);
    assert!(!fixture
        .state
        .queue_fifo_frame(&output, &RenderElementStates::default()));
    fixture.state.native_fifo_tick(|_| None);
    assert_eq!(
        frame_requests(&surface),
        3,
        "hidden surface must make progress"
    );

    block_next_commit(&mut fixture, fifo, NEXT_ID + 6);
    assert_eq!(frame_requests(&surface), 3);
    fixture.state.nested_fifo_tick();
    assert_eq!(frame_requests(&surface), 4);
}

fn block_next_commit(fixture: &mut Fixture, fifo: u32, callback: u32) {
    fixture.request(fifo, 0, &[], &[]); // set_barrier
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.request(fifo, 1, &[], &[]); // wait_barrier
    fixture.request(SURFACE, 3, &[callback], &[]); // wl_surface.frame
    fixture.request(SURFACE, 6, &[], &[]);
    fixture.dispatch();
}

fn frame_requests(surface: &WlSurface) -> usize {
    with_states(surface, |state| {
        state
            .cached_state
            .get::<SurfaceAttributes>()
            .current()
            .frame_callbacks
            .len()
    })
}
