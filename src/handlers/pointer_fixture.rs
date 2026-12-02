//! Shared real-protocol fixture for pointer tests: a raw Wayland client on a
//! socket pair, a minimal mouse input backend, and one mapped toplevel that
//! binds `wl_pointer`, `zwp_relative_pointer_v1` and pointer constraints.

use crate::{state::ClientState, Tide};
use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisRelativeDirection, AxisSource, ButtonState, Device,
        DeviceCapability, Event, GestureBeginEvent, GestureSwipeBeginEvent,
        GestureSwipeUpdateEvent, InputBackend, InputTime, KeyState, KeyboardKeyEvent, Keycode,
        PointerAxisEvent, PointerButtonEvent, PointerMotionEvent, TouchDownEvent, TouchEvent,
        TouchFrameEvent, TouchSlot, TouchUpEvent, UnusedEvent,
    },
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{calloop::EventLoop, wayland_server::Display},
    utils::{Logical, Point},
    wayland::compositor::CompositorClientState,
};
use std::{
    collections::HashMap,
    io::{Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub(super) const BTN_LEFT: u32 = 0x110;
pub(super) const BTN_RIGHT: u32 = 0x111;
pub(super) const WL_POINTER: u32 = 10;
pub(super) const WL_POINTER_MOTION: u16 = 2;
pub(super) const WL_POINTER_BUTTON: u16 = 3;
pub(super) const WL_POINTER_AXIS: u16 = 4;
pub(super) const RELATIVE_POINTER: u32 = 11;
pub(super) const POINTER_CONSTRAINTS: u32 = 8;
/// The mapped toplevel's `wl_surface`.
pub(super) const SURFACE: u32 = 12;
/// First client object id free for a test's own requests.
pub(super) const NEXT_ID: u32 = 17;

/// A minimal mouse: relative motion, buttons and a wheel.
#[derive(Debug)]
pub(super) struct TestMouse;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct TestMouseDevice;

impl Device for TestMouseDevice {
    fn id(&self) -> String {
        "test-mouse".into()
    }
    fn name(&self) -> String {
        "test mouse".into()
    }
    fn has_capability(&self, capability: DeviceCapability) -> bool {
        matches!(capability, DeviceCapability::Pointer)
    }
    fn usb_id(&self) -> Option<(u32, u32)> {
        None
    }
    fn syspath(&self) -> Option<PathBuf> {
        None
    }
}

impl crate::tide_core::input::MappedInputDevice for TestMouseDevice {
    fn configured_output(
        &self,
        _mappings: &HashMap<smithay::reexports::input::Device, Output>,
    ) -> Option<Output> {
        None
    }
}

pub(super) struct TestMotion(pub f64, pub f64);
pub(super) struct TestButton(pub u32, pub ButtonState);
/// One wheel notch: `+1` scrolls down, `-1` up.
pub(super) struct TestWheel(pub i32);
pub(super) struct TestKey(pub u32, pub KeyState);
pub(super) struct TestTouchDown(pub f64, pub f64);
/// Lifts the finger in slot 0.
pub(super) struct TestTouchUp;
/// Ends one group of touch events.
pub(super) struct TestTouchFrame;
pub(super) struct TestSwipeBegin(pub u32);
pub(super) struct TestSwipeUpdate(pub f64, pub f64);

impl Event<TestMouse> for TestKey {
    fn time(&self) -> InputTime {
        InputTime::from_millis(4)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl KeyboardKeyEvent<TestMouse> for TestKey {
    fn key_code(&self) -> Keycode {
        Keycode::new(self.0 + 8)
    }
    fn state(&self) -> KeyState {
        self.1
    }
    fn count(&self) -> u32 {
        u32::from(self.1 == KeyState::Pressed)
    }
}

impl Event<TestMouse> for TestTouchDown {
    fn time(&self) -> InputTime {
        InputTime::from_millis(5)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl TouchEvent<TestMouse> for TestTouchDown {
    fn slot(&self) -> TouchSlot {
        TouchSlot::from(Some(0))
    }
}

impl AbsolutePositionEvent<TestMouse> for TestTouchDown {
    fn x(&self) -> f64 {
        self.0
    }
    fn y(&self) -> f64 {
        self.1
    }
    fn x_transformed(&self, width: i32) -> f64 {
        self.0 * f64::from(width)
    }
    fn y_transformed(&self, height: i32) -> f64 {
        self.1 * f64::from(height)
    }
}

impl TouchDownEvent<TestMouse> for TestTouchDown {}

impl Event<TestMouse> for TestTouchUp {
    fn time(&self) -> InputTime {
        InputTime::from_millis(8)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl TouchEvent<TestMouse> for TestTouchUp {
    fn slot(&self) -> TouchSlot {
        TouchSlot::from(Some(0))
    }
}

impl TouchUpEvent<TestMouse> for TestTouchUp {}

impl Event<TestMouse> for TestTouchFrame {
    fn time(&self) -> InputTime {
        InputTime::from_millis(9)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl TouchFrameEvent<TestMouse> for TestTouchFrame {}

impl Event<TestMouse> for TestSwipeBegin {
    fn time(&self) -> InputTime {
        InputTime::from_millis(6)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl GestureBeginEvent<TestMouse> for TestSwipeBegin {
    fn fingers(&self) -> u32 {
        self.0
    }
}

impl GestureSwipeBeginEvent<TestMouse> for TestSwipeBegin {}

impl Event<TestMouse> for TestSwipeUpdate {
    fn time(&self) -> InputTime {
        InputTime::from_millis(7)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl GestureSwipeUpdateEvent<TestMouse> for TestSwipeUpdate {
    fn delta_x(&self) -> f64 {
        self.0
    }
    fn delta_y(&self) -> f64 {
        self.1
    }
}

impl Event<TestMouse> for TestMotion {
    fn time(&self) -> InputTime {
        InputTime::from_millis(1)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl PointerMotionEvent<TestMouse> for TestMotion {
    fn delta_x(&self) -> f64 {
        self.0
    }
    fn delta_y(&self) -> f64 {
        self.1
    }
    fn delta_x_unaccel(&self) -> f64 {
        self.0
    }
    fn delta_y_unaccel(&self) -> f64 {
        self.1
    }
}

impl Event<TestMouse> for TestButton {
    fn time(&self) -> InputTime {
        InputTime::from_millis(2)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl PointerButtonEvent<TestMouse> for TestButton {
    fn button_code(&self) -> u32 {
        self.0
    }
    fn state(&self) -> ButtonState {
        self.1
    }
}

impl Event<TestMouse> for TestWheel {
    fn time(&self) -> InputTime {
        InputTime::from_millis(3)
    }
    fn device(&self) -> TestMouseDevice {
        TestMouseDevice
    }
}

impl PointerAxisEvent<TestMouse> for TestWheel {
    fn amount(&self, axis: Axis) -> Option<f64> {
        (axis == Axis::Vertical).then_some(f64::from(self.0) * 15.0)
    }
    fn amount_v120(&self, axis: Axis) -> Option<f64> {
        (axis == Axis::Vertical).then_some(f64::from(self.0) * 120.0)
    }
    fn source(&self) -> AxisSource {
        AxisSource::Wheel
    }
    fn relative_direction(&self, _axis: Axis) -> AxisRelativeDirection {
        AxisRelativeDirection::Identical
    }
}

impl InputBackend for TestMouse {
    type Device = TestMouseDevice;
    type KeyboardKeyEvent = TestKey;
    type PointerAxisEvent = TestWheel;
    type PointerButtonEvent = TestButton;
    type PointerMotionEvent = TestMotion;
    type PointerMotionAbsoluteEvent = UnusedEvent;
    type GestureSwipeBeginEvent = TestSwipeBegin;
    type GestureSwipeUpdateEvent = TestSwipeUpdate;
    type GestureSwipeEndEvent = UnusedEvent;
    type GesturePinchBeginEvent = UnusedEvent;
    type GesturePinchUpdateEvent = UnusedEvent;
    type GesturePinchEndEvent = UnusedEvent;
    type GestureHoldBeginEvent = UnusedEvent;
    type GestureHoldEndEvent = UnusedEvent;
    type TouchDownEvent = TestTouchDown;
    type TouchUpEvent = TestTouchUp;
    type TouchMotionEvent = UnusedEvent;
    type TouchCancelEvent = UnusedEvent;
    type TouchFrameEvent = TestTouchFrame;
    type TabletToolAxisEvent = UnusedEvent;
    type TabletToolProximityEvent = UnusedEvent;
    type TabletToolTipEvent = UnusedEvent;
    type TabletToolButtonEvent = UnusedEvent;
    type SwitchToggleEvent = UnusedEvent;
    type SpecialEvent = ();
}

pub(super) fn string(value: &str) -> Vec<u8> {
    let mut bytes = ((value.len() + 1) as u32).to_ne_bytes().to_vec();
    bytes.extend_from_slice(value.as_bytes());
    bytes.push(0);
    while !bytes.len().is_multiple_of(4) {
        bytes.push(0);
    }
    bytes
}

pub(super) struct Fixture {
    pub event_loop: EventLoop<'static, Tide>,
    pub state: Tide,
    pub peer: UnixStream,
}

impl Fixture {
    pub fn request(&mut self, object: u32, opcode: u16, words: &[u32], tail: &[u8]) {
        let size = 8 + words.len() * 4 + tail.len();
        let mut bytes = object.to_ne_bytes().to_vec();
        bytes.extend_from_slice(&(((size as u32) << 16) | u32::from(opcode)).to_ne_bytes());
        for word in words {
            bytes.extend_from_slice(&word.to_ne_bytes());
        }
        bytes.extend_from_slice(tail);
        self.peer.write_all(&bytes).unwrap();
    }

    pub fn dispatch(&mut self) -> Vec<(u32, u16, Vec<u8>)> {
        self.event_loop
            .dispatch(Some(Duration::ZERO), &mut self.state)
            .unwrap();
        self.state.display_handle.flush_clients().unwrap();
        let mut bytes = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            match self.peer.read(&mut buffer) {
                Ok(n) if n > 0 => bytes.extend_from_slice(&buffer[..n]),
                Ok(0) if !bytes.is_empty() => break,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                other => panic!("unexpected Wayland read: {other:?}"),
            }
        }
        let mut events = Vec::new();
        let mut offset = 0;
        while offset < bytes.len() {
            let object = u32::from_ne_bytes(bytes[offset..offset + 4].try_into().unwrap());
            let header = u32::from_ne_bytes(bytes[offset + 4..offset + 8].try_into().unwrap());
            let size = (header >> 16) as usize;
            assert!(size >= 8 && offset + size <= bytes.len());
            let body = bytes[offset + 8..offset + size].to_vec();
            assert_ne!((object, header as u16), (1, 0), "protocol error: {body:?}");
            events.push((object, header as u16, body));
            offset += size;
        }
        events
    }

    pub fn bind_test_global(&mut self, interface: &str) -> u32 {
        let globals = self.registry_globals(NEXT_ID);
        self.bind_global(NEXT_ID, &globals, interface, NEXT_ID + 1, 1);
        NEXT_ID + 1
    }

    pub(super) fn registry_globals(&mut self, registry: u32) -> Vec<(String, u32)> {
        self.request(1, 1, &[registry], &[]);
        self.dispatch()
            .into_iter()
            .filter(|(object, opcode, _)| (*object, *opcode) == (registry, 0))
            .map(|(_, _, body)| {
                let name = u32::from_ne_bytes(body[..4].try_into().unwrap());
                let length = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
                (
                    String::from_utf8(body[8..8 + length - 1].to_vec()).unwrap(),
                    name,
                )
            })
            .collect()
    }

    fn bind_global(
        &mut self,
        registry: u32,
        globals: &[(String, u32)],
        interface: &str,
        id: u32,
        version: u32,
    ) {
        let name = globals
            .iter()
            .find(|(candidate, _)| candidate == interface)
            .unwrap_or_else(|| panic!("{interface} not advertised"))
            .1;
        let mut tail = string(interface);
        tail.extend_from_slice(&version.to_ne_bytes());
        tail.extend_from_slice(&id.to_ne_bytes());
        self.request(registry, 0, &[name], &tail);
    }

    /// A compositor with one 1000x600 output and one client whose single
    /// toplevel (`SURFACE`) fills it. The client holds `wl_pointer`
    /// (`WL_POINTER`) with a relative pointer (`RELATIVE_POINTER`), like
    /// Xwayland behind xwayland-satellite. Returns the window's location.
    pub fn with_window() -> (Self, Point<i32, Logical>) {
        Self::with_window_xdg(1)
    }

    /// [`Self::with_window`] with `xdg_wm_base` bound at `xdg_version`,
    /// for tests of states newer than version 1 (`suspended` needs 6).
    pub fn with_window_xdg(xdg_version: u32) -> (Self, Point<i32, Logical>) {
        let mut event_loop = EventLoop::try_new().unwrap();
        let state = Tide::new(&mut event_loop, Display::new().unwrap(), "winit");
        let (server, peer) = UnixStream::pair().unwrap();
        state
            .display_handle
            .clone()
            .insert_client(
                server,
                Arc::new(ClientState {
                    compositor_state: CompositorClientState::default(),
                    security_context: None,
                    disconnect_sender: None,
                }),
            )
            .unwrap();
        peer.set_nonblocking(true).unwrap();
        let mut fixture = Fixture {
            event_loop,
            state,
            peer,
        };
        let output = Output::new(
            "pointer-output".into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "test".into(),
                model: "test".into(),
                serial_number: "test".into(),
            },
        );
        output.change_current_state(
            Some(Mode {
                size: (1000, 600).into(),
                refresh: 60_000,
            }),
            None,
            Some(Scale::Integer(1)),
            None,
        );
        fixture.state.space.map_output(&output, (0, 0));

        let globals = fixture.registry_globals(2);
        for (interface, id, version) in [
            ("wl_compositor", 3_u32, 4_u32),
            ("xdg_wm_base", 4, xdg_version),
            ("wp_single_pixel_buffer_manager_v1", 5, 1),
            ("wp_viewporter", 6, 1),
            ("wl_seat", 7, 5),
            ("zwp_pointer_constraints_v1", POINTER_CONSTRAINTS, 1),
            ("zwp_relative_pointer_manager_v1", 9, 1),
        ] {
            fixture.bind_global(2, &globals, interface, id, version);
        }
        fixture.request(7, 0, &[WL_POINTER], &[]); // wl_seat.get_pointer
        fixture.request(9, 1, &[RELATIVE_POINTER, WL_POINTER], &[]); // get_relative_pointer
        fixture.dispatch();

        // One mapped toplevel (surface 12, xdg_surface 13, toplevel 14,
        // viewport 15, buffer 16). Client object ids must be allocated in order.
        let surface = SURFACE;
        fixture.request(3, 0, &[surface], &[]);
        fixture.request(4, 2, &[surface + 1, surface], &[]);
        fixture.request(surface + 1, 1, &[surface + 2], &[]);
        fixture.request(6, 1, &[surface + 3, surface], &[]);
        fixture.request(surface + 3, 2, &[1000, 600], &[]);
        fixture.request(surface, 6, &[], &[]);
        let serial = fixture
            .dispatch()
            .into_iter()
            .find_map(|(object, opcode, body)| {
                (object == surface + 1 && opcode == 0)
                    .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
            })
            .unwrap();
        fixture.request(surface + 1, 4, &[serial], &[]);
        fixture.request(5, 1, &[surface + 4, u32::MAX, 0, 0, u32::MAX], &[]);
        fixture.request(surface, 1, &[surface + 4, 0, 0], &[]);
        fixture.request(surface, 6, &[], &[]);
        fixture.dispatch();
        let window = fixture.state.space.elements().next().cloned().unwrap();
        let location = fixture.state.space.element_location(&window).unwrap();
        (fixture, location)
    }
}

/// The surface-local positions of every `wl_pointer.motion` in `events`.
pub(super) fn absolute_motions(events: &[(u32, u16, Vec<u8>)]) -> Vec<(f64, f64)> {
    events
        .iter()
        .filter(|(object, opcode, _)| (*object, *opcode) == (WL_POINTER, WL_POINTER_MOTION))
        .map(|(_, _, body)| {
            (
                f64::from(i32::from_ne_bytes(body[4..8].try_into().unwrap())) / 256.0,
                f64::from(i32::from_ne_bytes(body[8..12].try_into().unwrap())) / 256.0,
            )
        })
        .collect()
}

pub(super) fn count(events: &[(u32, u16, Vec<u8>)], object: u32, opcode: u16) -> usize {
    events
        .iter()
        .filter(|(o, op, _)| (*o, *op) == (object, opcode))
        .count()
}

/// Run `name` in a child process with its own config directory, because the
/// compositor reads its config from `XDG_CONFIG_HOME` once at startup.
/// Returns `true` in the parent (the child already ran the test body).
pub(super) fn run_isolated(child_var: &str, name: &str, config: &str) -> bool {
    if std::env::var_os(child_var).is_some() {
        return false;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "tidewm-pointer-test-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(root.join("config/tidewm")).unwrap();
    std::fs::create_dir(root.join("runtime")).unwrap();
    std::fs::set_permissions(root.join("runtime"), std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(root.join("config/tidewm/config.wave"), config).unwrap();
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1, "--nocapture"])
        .env(child_var, "1")
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("XDG_RUNTIME_DIR", root.join("runtime"))
        .output()
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert!(String::from_utf8_lossy(&result.stdout).contains("running 1 test"));
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    true
}
