//! A finger or pen already touching a window when the session locks, or
//! when a compositor modal opens, must not leave that window with a
//! sequence it never sees end. Smithay keeps each touch slot and each tool
//! bound to the surface it went down on, so without an explicit end the
//! lifted finger or the next pen tip would still reach the window behind
//! the lock. Fresh contacts must then reach the lock surface.

use super::pointer_fixture::{
    count, run_isolated, string, Fixture, TestMouse, TestTouchDown, TestTouchFrame, TestTouchUp,
    NEXT_ID, SURFACE,
};
use smithay::{
    backend::input::{
        InputEvent, InputTime, TabletToolCapabilities, TabletToolDescriptor, TabletToolType,
    },
    input::tablet::{
        tool::{DownEvent, ProximityInEvent},
        TabletDescriptor, TabletSeatTrait,
    },
    utils::SERIAL_COUNTER,
};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";

const WL_TOUCH_DOWN: u16 = 0;
const WL_TOUCH_UP: u16 = 1;
const WL_TOUCH_CANCEL: u16 = 4;
const TOOL_PROXIMITY_OUT: u16 = 7;
const TOOL_DOWN: u16 = 8;

/// Every global the compositor advertises, by interface, through a fresh
/// registry `registry`.
fn globals(fixture: &mut Fixture, registry: u32) -> Vec<(String, u32)> {
    fixture.request(1, 1, &[registry], &[]);
    fixture
        .dispatch()
        .into_iter()
        .filter_map(|(object, opcode, body)| {
            if (object, opcode) != (registry, 0) {
                return None;
            }
            let length = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
            Some((
                String::from_utf8(body[8..8 + length - 1].to_vec()).unwrap(),
                u32::from_ne_bytes(body[..4].try_into().unwrap()),
            ))
        })
        .collect()
}

/// Binds `interface` at `version` to the new client id `id`.
fn bind(
    fixture: &mut Fixture,
    registry: u32,
    globals: &[(String, u32)],
    interface: &str,
    version: u32,
    id: u32,
) {
    let name = globals
        .iter()
        .find(|(candidate, _)| candidate == interface)
        .unwrap_or_else(|| panic!("{interface} is advertised"))
        .1;
    let mut tail = string(interface);
    tail.extend_from_slice(&version.to_ne_bytes());
    tail.extend_from_slice(&id.to_ne_bytes());
    fixture.request(registry, 0, &[name], &tail);
}

fn touch(fixture: &mut Fixture, down: bool) -> Vec<(u32, u16, Vec<u8>)> {
    if down {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::TouchDown {
                event: TestTouchDown(0.5, 0.5),
            });
    } else {
        fixture
            .state
            .process_input_event(InputEvent::<TestMouse>::TouchUp { event: TestTouchUp });
    }
    fixture
        .state
        .process_input_event(InputEvent::<TestMouse>::TouchFrame {
            event: TestTouchFrame,
        });
    fixture.dispatch()
}

/// The `wl_surface` a `wl_touch.down` in `events` went to.
fn touch_down_surface(events: &[(u32, u16, Vec<u8>)], wl_touch: u32) -> Option<u32> {
    events.iter().find_map(|(object, opcode, body)| {
        ((*object, *opcode) == (wl_touch, WL_TOUCH_DOWN))
            .then(|| u32::from_ne_bytes(body[8..12].try_into().unwrap()))
    })
}

fn lock_ends_touch_and_pen_sequences() {
    let (mut fixture, _) = Fixture::with_window();
    let output = fixture.state.space.outputs().next().cloned().unwrap();
    output.create_global::<crate::Tide>(&fixture.state.display_handle);

    // Client ids, handed out in order.
    let wl_touch = NEXT_ID;
    let (registry, wl_output, lock_manager, tablet_manager, tablet_seat) = (
        NEXT_ID + 1,
        NEXT_ID + 2,
        NEXT_ID + 3,
        NEXT_ID + 4,
        NEXT_ID + 5,
    );
    let (session_lock, lock_surface, lock_role, viewport, buffer) = (
        NEXT_ID + 6,
        NEXT_ID + 7,
        NEXT_ID + 8,
        NEXT_ID + 9,
        NEXT_ID + 10,
    );
    fixture.request(7, 2, &[wl_touch], &[]); // wl_seat.get_touch
    let globals = globals(&mut fixture, registry);
    bind(&mut fixture, registry, &globals, "wl_output", 1, wl_output);
    let lock = "ext_session_lock_manager_v1";
    bind(&mut fixture, registry, &globals, lock, 1, lock_manager);
    let tablets = "zwp_tablet_manager_v2";
    bind(&mut fixture, registry, &globals, tablets, 1, tablet_manager);
    fixture.request(tablet_manager, 0, &[tablet_seat, 7], &[]); // get_tablet_seat
    fixture.dispatch();

    // A pen hovers over the window and a finger is down on it.
    let dh = fixture.state.display_handle.clone();
    let tablet = fixture.state.seat.tablet_seat().add_wp_tablet(
        &dh,
        &TabletDescriptor {
            name: "test tablet".into(),
            usb_id: None,
            syspath: None,
        },
    );
    let tool = fixture.state.seat.tablet_seat().add_wp_tool(
        &mut fixture.state,
        &dh,
        &TabletToolDescriptor {
            tool_type: TabletToolType::Pen,
            hardware_serial: 1,
            hardware_id_wacom: 0,
            capabilities: TabletToolCapabilities::empty(),
        },
    );
    let tool_id = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            ((object, opcode) == (tablet_seat, 1))
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("the client hears about the pen");
    let window = fixture.state.space.elements().next().cloned().unwrap();
    let window_surface = window.toplevel().unwrap().wl_surface().clone();
    tool.proximity_in(
        &mut fixture.state,
        Some((window_surface, (0.0, 0.0).into())),
        tablet,
        &ProximityInEvent {
            location: (300.0, 200.0).into(),
            axis: None,
            serial: SERIAL_COUNTER.next_serial(),
            time: InputTime::from_millis(10),
        },
    );
    tool.frame(&mut fixture.state, InputTime::from_millis(10));
    fixture.dispatch();
    let events = touch(&mut fixture, true);
    assert_eq!(touch_down_surface(&events, wl_touch), Some(SURFACE));

    // Lock the session.
    fixture.request(lock_manager, 1, &[session_lock], &[]);
    let events = fixture.dispatch();
    assert_eq!(
        count(&events, wl_touch, WL_TOUCH_CANCEL),
        1,
        "locking must cancel the finger on the window: {events:?}"
    );
    assert_eq!(
        count(&events, tool_id, TOOL_PROXIMITY_OUT),
        1,
        "locking must take the pen out of the window: {events:?}"
    );

    // The lifted finger and the next pen tip stay away from the window.
    let mut events = touch(&mut fixture, false);
    tool.down(
        &mut fixture.state,
        &DownEvent {
            serial: SERIAL_COUNTER.next_serial(),
            time: InputTime::from_millis(11),
        },
    );
    tool.frame(&mut fixture.state, InputTime::from_millis(11));
    events.extend(fixture.dispatch());
    assert_eq!(count(&events, wl_touch, WL_TOUCH_UP), 0, "{events:?}");
    assert_eq!(count(&events, tool_id, TOOL_DOWN), 0, "{events:?}");

    // A lock surface appears; a fresh finger reaches it.
    fixture.request(3, 0, &[lock_surface], &[]);
    fixture.request(session_lock, 1, &[lock_role, lock_surface, wl_output], &[]);
    let serial = fixture
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            ((object, opcode) == (lock_role, 0))
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("the lock surface is configured");
    fixture.request(lock_role, 1, &[serial], &[]);
    fixture.request(6, 1, &[viewport, lock_surface], &[]);
    fixture.request(viewport, 2, &[1000, 600], &[]);
    fixture.request(5, 1, &[buffer, 0, 0, 0, u32::MAX], &[]);
    fixture.request(lock_surface, 1, &[buffer, 0, 0], &[]);
    fixture.request(lock_surface, 6, &[], &[]);
    fixture.dispatch();
    let events = touch(&mut fixture, true);
    assert_eq!(
        touch_down_surface(&events, wl_touch),
        Some(lock_surface),
        "a fresh finger must reach the lock surface: {events:?}"
    );
    println!("lock input sequences checked");
}

#[test]
fn locking_ends_touch_and_pen_sequences_on_windows() {
    if run_isolated(
        "TIDEWM_LOCK_INPUT_SEQUENCE_CHILD",
        concat!(
            module_path!(),
            "::locking_ends_touch_and_pen_sequences_on_windows"
        ),
        CONFIG,
    ) {
        return;
    }
    lock_ends_touch_and_pen_sequences();
}

/// Opening the screencast picker while a finger is on the window ends that
/// finger's sequence there; its later release, which the picker swallows,
/// would otherwise never arrive.
#[cfg(feature = "screencast")]
fn picker_ends_the_touch_sequence() {
    let (mut fixture, _) = Fixture::with_window();
    let wl_touch = NEXT_ID;
    fixture.request(7, 2, &[wl_touch], &[]); // wl_seat.get_touch
    fixture.dispatch();
    let events = touch(&mut fixture, true);
    assert_eq!(touch_down_surface(&events, wl_touch), Some(SURFACE));

    // Monitor plus window gives two choices, so the picker stays open.
    let (tx, _rx) = std::sync::mpsc::sync_channel(1);
    fixture
        .state
        .open_screencast_picker(3, Default::default(), Vec::new(), tx);
    assert!(fixture.state.screencast_picker.is_some());
    let events = fixture.dispatch();
    assert_eq!(
        count(&events, wl_touch, WL_TOUCH_CANCEL),
        1,
        "opening the picker must cancel the finger on the window: {events:?}"
    );
    let events = touch(&mut fixture, false);
    assert_eq!(count(&events, wl_touch, WL_TOUCH_UP), 0, "{events:?}");
    println!("picker input sequence checked");
}

#[cfg(feature = "screencast")]
#[test]
fn opening_the_picker_ends_a_touch_sequence_on_a_window() {
    if run_isolated(
        "TIDEWM_PICKER_INPUT_SEQUENCE_CHILD",
        concat!(
            module_path!(),
            "::opening_the_picker_ends_a_touch_sequence_on_a_window"
        ),
        CONFIG,
    ) {
        return;
    }
    picker_ends_the_touch_sequence();
}
