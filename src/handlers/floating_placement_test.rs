//! Real xdg-shell first-map placement on two simulated outputs; no native seat.
use crate::{state::ClientState, Tide};
use smithay::{
    input::pointer::MotionEvent,
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::EventLoop,
        wayland_server::{Display, Resource},
    },
    utils::{Rectangle, SERIAL_COUNTER},
    wayland::compositor::CompositorClientState,
};
use std::{
    io::{Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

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
    pub(super) event_loop: EventLoop<'static, Tide>,
    pub(super) state: Tide,
    pub(super) peer: UnixStream,
    pub(super) next_id: u32,
}
impl Fixture {
    pub(super) fn request(&mut self, object: u32, opcode: u16, words: &[u32], tail: &[u8]) {
        let size = 8 + words.len() * 4 + tail.len();
        let mut bytes = object.to_ne_bytes().to_vec();
        bytes.extend_from_slice(&(((size as u32) << 16) | u32::from(opcode)).to_ne_bytes());
        for word in words {
            bytes.extend_from_slice(&word.to_ne_bytes());
        }
        bytes.extend_from_slice(tail);
        self.peer.write_all(&bytes).unwrap();
    }
    pub(super) fn dispatch(&mut self) -> Vec<(u32, u16, Vec<u8>)> {
        let events = self.dispatch_raw();
        for (object, opcode, body) in &events {
            assert_ne!((*object, *opcode), (1, 0), "protocol error: {body:?}");
        }
        events
    }
    /// Like `dispatch`, but returns a `wl_display.error` as an ordinary
    /// event for tests that expect the client to be killed.
    pub(super) fn dispatch_raw(&mut self) -> Vec<(u32, u16, Vec<u8>)> {
        self.event_loop
            .dispatch(Some(Duration::ZERO), &mut self.state)
            .unwrap();
        self.state.display_handle.flush_clients().unwrap();
        let mut bytes = Vec::new();
        let mut buffer = [0; 65536];
        loop {
            match self.peer.read(&mut buffer) {
                Ok(n) if n > 0 => bytes.extend_from_slice(&buffer[..n]),
                // Closed after a protocol error, which `dispatch` reports.
                Ok(0) => break,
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
            events.push((object, header as u16, body));
            offset += size;
        }
        events
    }
    pub(super) fn window(&mut self, app: &str, parent: Option<u32>, natural: (i32, i32)) -> u32 {
        self.window_with(app, parent, natural, |_, _| {})
    }
    /// `window`, with `before_commit(fixture, surface_id)` run after the
    /// role exists and before the initial commit (the toplevel is
    /// `surface_id + 2`), where a client sets dialog hints and parents.
    /// Ids the hook allocates come before the viewport and buffer, because
    /// Wayland new ids must be handed out in order; with no allocation the
    /// viewport is `surface_id + 3` and the buffer `surface_id + 4`.
    pub(super) fn window_with(
        &mut self,
        app: &str,
        parent: Option<u32>,
        natural: (i32, i32),
        before_commit: impl FnOnce(&mut Self, u32),
    ) -> u32 {
        let id = self.next_id;
        self.next_id += 3;
        self.request(3, 0, &[id], &[]); // wl_surface
        self.request(4, 2, &[id + 1, id], &[]); // xdg_surface
        self.request(id + 1, 1, &[id + 2], &[]); // toplevel
        self.request(id + 2, 3, &[], &string(app));
        if let Some(parent) = parent {
            self.request(id + 2, 1, &[parent + 2], &[]);
        }
        before_commit(self, id);
        let viewport = self.next_id;
        let buffer = viewport + 1;
        self.next_id += 2;
        self.request(6, 1, &[viewport, id], &[]); // viewport
        self.request(viewport, 2, &[natural.0 as u32, natural.1 as u32], &[]);
        self.request(id + 1, 3, &[0, 0, natural.0 as u32, natural.1 as u32], &[]);
        self.request(id, 6, &[], &[]); // initial empty commit
        let serial = self
            .dispatch()
            .into_iter()
            .find(|(object, op, _)| *object == id + 1 && *op == 0)
            .map(|(_, _, body)| u32::from_ne_bytes(body[..4].try_into().unwrap()))
            .unwrap();
        self.request(id + 1, 4, &[serial], &[]);
        self.request(5, 1, &[buffer, 0, 0, 0, u32::MAX], &[]); // single-pixel buffer
        self.request(id, 1, &[buffer, 0, 0], &[]);
        self.request(id, 6, &[], &[]);
        let events = self.dispatch();
        // Settle the real client's configured geometry before checking IPC/Space.
        let mut size = natural;
        let mut ack = None;
        for (object, opcode, body) in events {
            if object == id + 2 && opcode == 0 {
                let w = i32::from_ne_bytes(body[..4].try_into().unwrap());
                let h = i32::from_ne_bytes(body[4..8].try_into().unwrap());
                if w > 0 && h > 0 {
                    size = (w, h);
                }
            }
            if object == id + 1 && opcode == 0 {
                ack = Some(u32::from_ne_bytes(body[..4].try_into().unwrap()));
            }
        }
        if let Some(serial) = ack {
            self.request(id + 1, 4, &[serial], &[]);
            self.request(viewport, 2, &[size.0 as u32, size.1 as u32], &[]);
            self.request(id + 1, 3, &[0, 0, size.0 as u32, size.1 as u32], &[]);
            self.request(id, 6, &[], &[]);
            self.dispatch();
        }
        id
    }
    pub(super) fn surface(
        &self,
        id: u32,
    ) -> smithay::reexports::wayland_server::protocol::wl_surface::WlSurface {
        self.state
            .space
            .elements()
            .chain(self.state.unmapped_toplevels.values())
            .find_map(|w| {
                w.toplevel()
                    .map(|t| t.wl_surface().clone())
                    .filter(|s| s.id().protocol_id() == id)
            })
            .unwrap()
    }
    pub(super) fn pointer_on(&mut self, x: f64, y: f64) {
        let pointer = self.state.seat.get_pointer().unwrap();
        pointer.motion(
            &mut self.state,
            None,
            &MotionEvent {
                location: (x, y).into(),
                serial: SERIAL_COUNTER.next_serial(),
                time: smithay::backend::input::InputTime::from_millis(1),
            },
        );
        pointer.frame(&mut self.state);
    }
}

#[test]
fn first_map_floats_follow_focus_or_parent_and_keep_visible_geometry() {
    const CHILD: &str = "TIDEWM_FLOAT_PLACEMENT_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("tidewm-float-test-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(root.join("config/tidewm")).unwrap();
        std::fs::create_dir(root.join("runtime")).unwrap();
        std::fs::set_permissions(root.join("runtime"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        std::fs::write(
            root.join("config/tidewm/config.wave"),
            r#"engine = scroll
welcome_hint = false
water_effects = false
gaps = 12
input {
 focus_follows_mouse = true
}
animations {
 enabled = false
}
scroll {
 float_anchor = screen
 tile_proportion = 0.45
 center_focused = never
}
rule {
 app_id = anchor
 output = A
}
rule {
 app_id = floater
 float = true
 output = focused
}
rule {
 app_id = explicit
 float = true
 output = current
 position = "90x110"
 size = "420x300"
}
rule {
 app_id = offscreen
 float = true
 output = camera
 position = "3907x9000"
 size = "5000x4000"
}
rule {
 app_id = pin
 pin = true
 output = focused
}
rule {
 app_id = literal-pin
 float = true
 pin_output = focused
}
rule {
 app_id = edge
 float = true
 output = focused
 position = "0x0"
 size = "1200x900"
}
rule {
 app_id = override-parent
 output = B
}
rule {
 app_id = hidden
 float = true
 output = focused
 workspace = 3
}
"#,
        )
        .unwrap();
        let test_name = concat!(
            module_path!(),
            "::first_map_floats_follow_focus_or_parent_and_keep_visible_geometry"
        );
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                test_name.split_once("::").unwrap().1,
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_RUNTIME_DIR", root.join("runtime"))
            .env("XDG_STATE_HOME", root.join("state"))
            .env("XDG_CACHE_HOME", root.join("cache"))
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
        return;
    }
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
                peer: None,
            }),
        )
        .unwrap();
    peer.set_nonblocking(true).unwrap();
    let mut f = Fixture {
        event_loop,
        state,
        peer,
        next_id: 7,
    };
    let outputs: Vec<_> = ["A", "B"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| {
            let o = Output::new(
                name.into(),
                PhysicalProperties {
                    size: (0, 0).into(),
                    subpixel: Subpixel::Unknown,
                    make: "test".into(),
                    model: "test".into(),
                    serial_number: "test".into(),
                },
            );
            o.change_current_state(
                Some(Mode {
                    size: (1200, 900).into(),
                    refresh: 60_000,
                }),
                None,
                Some(Scale::Integer(1)),
                None,
            );
            o.create_global::<Tide>(&f.state.display_handle);
            f.state.space.map_output(&o, (i as i32 * 1200, 0));
            o
        })
        .collect();
    f.state.retile();
    assert!(f.state.config.input.focus_follows_mouse);
    f.request(1, 1, &[2], &[]);
    let globals = f.dispatch();
    for (interface, id) in [
        ("wl_compositor", 3u32),
        ("xdg_wm_base", 4),
        ("wp_single_pixel_buffer_manager_v1", 5),
        ("wp_viewporter", 6),
    ] {
        let name = globals
            .iter()
            .find_map(|(object, op, body)| {
                if (*object, *op) != (2, 0) {
                    return None;
                }
                let len = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
                (std::str::from_utf8(&body[8..8 + len - 1]).unwrap() == interface)
                    .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
            })
            .unwrap();
        let mut tail = string(interface);
        tail.extend_from_slice(
            &(if interface == "wl_compositor" {
                4u32
            } else {
                1u32
            })
            .to_ne_bytes(),
        );
        tail.extend_from_slice(&id.to_ne_bytes());
        f.request(2, 0, &[name], &tail);
    }
    f.dispatch();
    f.pointer_on(1700.0, 400.0);
    // No focused window: aliases must fall back to the existing primary policy.
    assert_eq!(
        f.state.initial_rule_output("focused"),
        f.state.primary_output()
    );
    let parent = f.window("anchor", None, (640, 480));
    let parent_surface = f.surface(parent);
    f.state.activate_toplevel(&parent_surface);
    assert_eq!(f.state.focused_output(), Some(outputs[0].clone()));
    assert_eq!(f.state.primary_output(), Some(outputs[1].clone()));
    for name in ["focused", "camera", "current"] {
        assert_eq!(f.state.initial_rule_output(name), Some(outputs[0].clone()));
    }
    let floater = f.window("floater", None, (640, 480));
    let surface = f.surface(floater);
    let tag = &f.state.spatial.workspaces.floating_workspace[&surface];
    assert_eq!(tag.output, "A");
    assert_eq!(
        tag.rect,
        Rectangle::new((280, 210).into(), (640, 480).into())
    );
    // Space (and therefore windows IPC geometry) agrees after configure/ack.
    assert_eq!(f.state.space.element_geometry(&tag.window), Some(tag.rect));
    let explicit = f.window("explicit", None, (700, 500));
    assert_eq!(
        f.state.spatial.workspaces.floating_workspace[&f.surface(explicit)].rect,
        Rectangle::new((90, 110).into(), (420, 300).into())
    );
    let offscreen = f.window("offscreen", None, (640, 480));
    assert_eq!(
        f.state.spatial.workspaces.floating_workspace[&f.surface(offscreen)].rect,
        Rectangle::new((0, 0).into(), (1200, 900).into())
    );
    let pin = f.window("pin", None, (400, 300));
    let pin_surface = f.surface(pin);
    assert!(f.state.window_is_pinned(&pin_surface));
    assert_eq!(
        f.state.spatial.workspaces.floating_workspace[&pin_surface].rect,
        Rectangle::new((400, 300).into(), (400, 300).into())
    );
    let edge = f.window("edge", None, (640, 480));
    assert_eq!(
        f.state.spatial.workspaces.floating_workspace[&f.surface(edge)].rect,
        Rectangle::new((0, 0).into(), (1200, 900).into())
    );
    let literal_pin = f.window("literal-pin", None, (400, 300));
    let literal_surface = f.surface(literal_pin);
    assert_eq!(
        f.state.spatial.workspaces.output_pins[&literal_surface],
        "focused"
    );
    assert_eq!(
        f.state.spatial.workspaces.floating_workspace[&literal_surface].output,
        "B"
    );
    // Focus a window on B, then open a child of the old A window.
    let other = f.window("override-parent", Some(parent), (320, 240));
    assert_eq!(
        f.state.spatial.workspaces.floating_workspace[&f.surface(other)].output,
        "B"
    );
    assert_eq!(f.state.focused_output(), Some(outputs[1].clone()));
    let child = f.window("dialog", Some(parent), (400, 300));
    assert_eq!(
        f.state.spatial.workspaces.floating_workspace[&f.surface(child)].output,
        "A"
    );
    // The dialog centers over its tiled parent, not over the output.
    let parent_tile = f
        .state
        .space
        .element_geometry(
            &f.state
                .spatial
                .workspaces
                .layout
                .window_of(&parent_surface)
                .unwrap(),
        )
        .unwrap();
    let dialog = f.state.spatial.workspaces.floating_workspace[&f.surface(child)].rect;
    assert_eq!(dialog.size, (400, 300).into());
    assert_eq!(
        dialog.loc,
        (
            parent_tile.loc.x + (parent_tile.size.w - 400) / 2,
            parent_tile.loc.y + (parent_tile.size.h - 300) / 2
        )
            .into(),
        "dialog {dialog:?} over parent {parent_tile:?}"
    );
    assert_ne!(dialog.loc, (400, 300).into(), "still output-centered");
    // Interactive untile retains the tile rect instead of centering it.
    let current = f
        .state
        .space
        .element_geometry(
            &f.state
                .spatial
                .workspaces
                .layout
                .window_of(&parent_surface)
                .unwrap(),
        )
        .unwrap();
    f.state.toggle_floating(&parent_surface);
    assert_eq!(
        f.state.spatial.workspaces.floating_workspace[&parent_surface].rect,
        current
    );
    f.pointer_on(900.0, 750.0);
    // layout=floating takes the same first-map placement path.
    f.state.spatial.workspaces.layout.set_algorithm(
        "A",
        1,
        crate::config::LayoutAlgorithm::Floating,
    );
    let layout = f.window("layout-float", None, (360, 260));
    assert_eq!(
        f.state.spatial.workspaces.floating_workspace[&f.surface(layout)].rect,
        Rectangle::new((420, 320).into(), (360, 260).into())
    );
    // A hidden workspace has no Space element; its durable rect still centers.
    f.window("hidden", None, (360, 260));
    let tag = f
        .state
        .spatial
        .workspaces
        .floating_workspace
        .values()
        .find(|t| t.workspace == 3)
        .unwrap();
    assert_eq!(tag.output, "A");
    assert_eq!(
        tag.rect,
        Rectangle::new((420, 320).into(), (360, 260).into())
    );
    assert!(f.state.space.element_geometry(&tag.window).is_none());
}

#[test]
fn tiled_fullscreen_round_trip_does_not_relock_surface_state() {
    const CHILD: &str = "TIDEWM_TILED_FULLSCREEN_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "tidewm-fullscreen-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(root.join("config/tidewm")).unwrap();
        std::fs::create_dir(root.join("runtime")).unwrap();
        std::fs::set_permissions(root.join("runtime"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        std::fs::write(root.join("config/tidewm/config.wave"), "engine = classic\nwelcome_hint = false\nwater_effects = false\nanimations {\n enabled = false\n}\n").unwrap();
        let log = std::fs::File::create(root.join("child.log")).unwrap();
        let test_name = concat!(
            module_path!(),
            "::tiled_fullscreen_round_trip_does_not_relock_surface_state"
        );
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                test_name.split_once("::").unwrap().1,
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_RUNTIME_DIR", root.join("runtime"))
            .env("XDG_STATE_HOME", root.join("state"))
            .env("XDG_CACHE_HOME", root.join("cache"))
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap();
        // A self-deadlock must fail this test instead of hanging the test suite.
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let output = std::fs::read_to_string(root.join("child.log")).unwrap();
        std::fs::remove_dir_all(root).unwrap();
        assert!(status.is_some(), "tiled unfullscreen deadlocked: {output}");
        assert!(status.unwrap().success(), "{output}");
        assert!(output.contains("running 1 test"), "{output}");
        return;
    }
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
                peer: None,
            }),
        )
        .unwrap();
    peer.set_nonblocking(true).unwrap();
    let mut f = Fixture {
        event_loop,
        state,
        peer,
        next_id: 7,
    };

    let output = Output::new(
        "fullscreen-output".into(),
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
            size: (1200, 900).into(),
            refresh: 60_000,
        }),
        None,
        Some(Scale::Integer(1)),
        None,
    );
    output.create_global::<Tide>(&f.state.display_handle);
    f.state.space.map_output(&output, (0, 0));
    f.request(1, 1, &[2], &[]);
    let globals = f.dispatch();
    for (interface, id) in [
        ("wl_compositor", 3u32),
        ("xdg_wm_base", 4),
        ("wp_single_pixel_buffer_manager_v1", 5),
        ("wp_viewporter", 6),
    ] {
        let name = globals
            .iter()
            .find_map(|(object, op, body)| {
                if (*object, *op) != (2, 0) {
                    return None;
                }
                let len = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
                (std::str::from_utf8(&body[8..8 + len - 1]).unwrap() == interface)
                    .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
            })
            .unwrap();
        let mut tail = string(interface);
        tail.extend_from_slice(
            &(if interface == "wl_compositor" {
                4u32
            } else {
                1u32
            })
            .to_ne_bytes(),
        );
        tail.extend_from_slice(&id.to_ne_bytes());
        f.request(2, 0, &[name], &tail);
    }
    f.dispatch();

    let ids = [
        f.window("tile-one", None, (400, 300)),
        f.window("tile-two", None, (400, 300)),
    ];
    for id in ids {
        let surface = f.surface(id);
        assert!(f.state.spatial.workspaces.layout.contains(&surface));
        f.state
            .focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
        let expected = f.state.tiled_rect_for_surface(&surface).unwrap().size;
        for client_request in [false, true] {
            if client_request {
                f.request(id + 2, 11, &[0], &[]); // xdg_toplevel.set_fullscreen
            } else {
                f.state.run_action(crate::config::Action::ToggleFullscreen);
            }
            f.dispatch();
            assert!(f.state.fullscreen.contains_key(&surface));
            if client_request {
                f.request(id + 2, 12, &[], &[]); // xdg_toplevel.unset_fullscreen
            } else {
                f.state.run_action(crate::config::Action::ToggleFullscreen);
            }
            let events = f.dispatch();
            assert!(!f.state.fullscreen.contains_key(&surface));
            assert!(f.state.spatial.workspaces.layout.contains(&surface));
            assert_eq!(f.state.focused_window_surface(), Some(surface.clone()));
            let configure = events
                .iter()
                .rev()
                .find(|(object, op, _)| (*object, *op) == (id + 2, 0))
                .unwrap();
            let width = i32::from_ne_bytes(configure.2[..4].try_into().unwrap());
            let height = i32::from_ne_bytes(configure.2[4..8].try_into().unwrap());
            assert_eq!((width, height), (expected.w, expected.h));
            let callback = f.next_id;
            f.next_id += 1;
            f.request(1, 0, &[callback], &[]); // round-trip after unfullscreen
            assert!(f
                .dispatch()
                .iter()
                .any(|(object, op, _)| (*object, *op) == (callback, 0)));
        }
    }

    // Closing the focused window returns to the previously used one (niri's
    // activate-previous-column), not to whatever is topmost in stacking order.
    let third = f.window("tile-three", None, (400, 300));
    let first = f.surface(ids[0]);
    let second = f.surface(ids[1]);
    f.state
        .focus_window(Some(first.clone()), SERIAL_COUNTER.next_serial());
    let closing = f.surface(third);
    f.state
        .focus_window(Some(closing), SERIAL_COUNTER.next_serial());
    f.request(third + 2, 0, &[], &[]); // xdg_toplevel.destroy
    f.request(third + 1, 0, &[], &[]); // xdg_surface.destroy
    f.request(third, 0, &[], &[]); // wl_surface.destroy
    f.dispatch();
    assert_eq!(f.state.focused_window_surface(), Some(first));
    assert_ne!(f.state.focused_window_surface(), Some(second));
}

#[test]
fn unmapped_fullscreen_request_defers_eviction_until_map() {
    const CHILD: &str = "TIDEWM_UNMAPPED_FULLSCREEN_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "tidewm-unmapped-fs-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(root.join("config/tidewm")).unwrap();
        std::fs::create_dir(root.join("runtime")).unwrap();
        std::fs::set_permissions(root.join("runtime"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        std::fs::write(
            root.join("config/tidewm/config.wave"),
            "engine = classic\nwelcome_hint = false\nwater_effects = false\nanimations {\n enabled = false\n}\n",
        )
        .unwrap();
        let name = concat!(
            module_path!(),
            "::unmapped_fullscreen_request_defers_eviction_until_map"
        );
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1")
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
        return;
    }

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
                peer: None,
            }),
        )
        .unwrap();
    peer.set_nonblocking(true).unwrap();
    let mut f = Fixture {
        event_loop,
        state,
        peer,
        next_id: 7,
    };

    let output = Output::new(
        "fs-output".into(),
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
            size: (1200, 900).into(),
            refresh: 60_000,
        }),
        None,
        Some(Scale::Integer(1)),
        None,
    );
    output.create_global::<Tide>(&f.state.display_handle);
    f.state.space.map_output(&output, (0, 0));

    f.request(1, 1, &[2], &[]);
    let globals = f.dispatch();
    for (interface, id) in [
        ("wl_compositor", 3u32),
        ("xdg_wm_base", 4),
        ("wp_single_pixel_buffer_manager_v1", 5),
        ("wp_viewporter", 6),
    ] {
        let name = globals
            .iter()
            .find_map(|(object, op, body)| {
                if (*object, *op) != (2, 0) {
                    return None;
                }
                let len = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
                (std::str::from_utf8(&body[8..8 + len - 1]).unwrap() == interface)
                    .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
            })
            .unwrap();
        let mut tail = string(interface);
        tail.extend_from_slice(
            &(if interface == "wl_compositor" {
                4u32
            } else {
                1u32
            })
            .to_ne_bytes(),
        );
        tail.extend_from_slice(&id.to_ne_bytes());
        f.request(2, 0, &[name], &tail);
    }
    f.dispatch();

    // Test 1: Map W1 and fullscreen it; an unmapped W2 requesting fullscreen
    // must not evict W1 or enter `state.fullscreen`.
    let w1 = f.window("w1", None, (400, 300));
    let s1 = f.surface(w1);
    f.state
        .focus_window(Some(s1.clone()), SERIAL_COUNTER.next_serial());
    f.state.run_action(crate::config::Action::ToggleFullscreen);
    f.dispatch();
    assert!(f.state.fullscreen.contains_key(&s1));

    let w2 = f.next_id;
    f.next_id += 5;
    f.request(3, 0, &[w2], &[]);
    f.request(4, 2, &[w2 + 1, w2], &[]);
    f.request(w2 + 1, 1, &[w2 + 2], &[]);
    f.request(w2 + 2, 11, &[0], &[]); // xdg_toplevel.set_fullscreen before map
                                      // Wayland new ids are handed out in order, so create W2's viewport and
                                      // buffer now and only attach and commit them at map time below.
    f.request(6, 1, &[w2 + 3, w2], &[]);
    f.request(w2 + 3, 2, &[1200, 900], &[]);
    f.request(5, 1, &[w2 + 4, 0, 0, 0, u32::MAX], &[]);
    f.request(w2, 6, &[], &[]); // initial empty commit
    let events = f.dispatch();

    assert!(f.state.fullscreen.contains_key(&s1));
    assert_eq!(f.state.fullscreen.len(), 1);
    assert!(
        !events
            .iter()
            .any(|(object, op, _)| (*object, *op) == (w1 + 2, 0)),
        "W1 must not receive an unfullscreen configure before W2 maps"
    );
    let w2_serial = events
        .iter()
        .find_map(|(object, op, body)| {
            (*object == w2 + 1 && *op == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();

    // Test 3: An unmapped W3 that requests fullscreen and disconnects without
    // ever mapping leaves W1 untouched and `fullscreen.len() == 1`.
    let w3 = f.next_id;
    f.next_id += 3;
    f.request(3, 0, &[w3], &[]);
    f.request(4, 2, &[w3 + 1, w3], &[]);
    f.request(w3 + 1, 1, &[w3 + 2], &[]);
    f.request(w3 + 2, 11, &[0], &[]);
    f.request(w3, 6, &[], &[]);
    f.dispatch();
    f.request(w3 + 2, 0, &[], &[]); // xdg_toplevel.destroy
    f.request(w3 + 1, 0, &[], &[]); // xdg_surface.destroy
    f.request(w3, 0, &[], &[]); // wl_surface.destroy
    f.dispatch();
    assert!(f.state.fullscreen.contains_key(&s1));
    assert_eq!(f.state.fullscreen.len(), 1);

    // Test 2: Committing a buffer for W2 maps it and hands fullscreen over
    // from W1 to W2 at map time.
    f.request(w2 + 1, 4, &[w2_serial], &[]);
    f.request(w2, 1, &[w2 + 4, 0, 0], &[]);
    f.request(w2, 6, &[], &[]);
    let events = f.dispatch();

    let s2 = f.surface(w2);
    assert!(f.state.fullscreen.contains_key(&s2));
    assert!(!f.state.fullscreen.contains_key(&s1));
    assert_eq!(f.state.fullscreen.len(), 1);
    // Every configure W2 got at map time is the full output: no tile-sized
    // configure while its state already says fullscreen.
    let w2_configures = toplevel_configures(&events, w2 + 2);
    assert!(!w2_configures.is_empty());
    for (size, fullscreen) in &w2_configures {
        assert!(*fullscreen, "W2 left fullscreen at map: {w2_configures:?}");
        assert_eq!(*size, (1200, 900), "W2 map configures: {w2_configures:?}");
    }

    // Test 4: fullscreen requested and cancelled before map leaves no
    // fullscreen size behind in the windowed configure.
    let w4 = f.next_id;
    f.next_id += 3;
    f.request(3, 0, &[w4], &[]);
    f.request(4, 2, &[w4 + 1, w4], &[]);
    f.request(w4 + 1, 1, &[w4 + 2], &[]);
    f.request(w4 + 2, 11, &[0], &[]); // set_fullscreen
    f.request(w4 + 2, 12, &[], &[]); // unset_fullscreen
    f.request(w4, 6, &[], &[]); // initial empty commit
    let events = f.dispatch();
    let w4_configures = toplevel_configures(&events, w4 + 2);
    let last = *w4_configures.last().expect("W4 is configured");
    assert!(!last.1, "W4 is not fullscreen: {w4_configures:?}");
    assert_ne!(last.0, (1200, 900), "W4 kept the fullscreen size");
}

/// `(size, fullscreen)` of every `xdg_toplevel.configure` sent to `toplevel`.
fn toplevel_configures(events: &[(u32, u16, Vec<u8>)], toplevel: u32) -> Vec<((i32, i32), bool)> {
    events
        .iter()
        .filter(|(object, op, _)| (*object, *op) == (toplevel, 0))
        .map(|(_, _, body)| {
            let word = |i: usize| u32::from_ne_bytes(body[i * 4..i * 4 + 4].try_into().unwrap());
            let states = (word(2) / 4) as usize;
            let fullscreen = (0..states).any(|i| word(3 + i) == 2);
            ((word(0) as i32, word(1) as i32), fullscreen)
        })
        .collect()
}

#[cfg(feature = "screencast")]
#[test]
fn destroy_mapped_toplevel_refreshes_screencast_windows() {
    const CHILD: &str = "TIDEWM_SCREENCAST_DESTROY_TEST_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "tidewm-screencast-destroy-test-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(root.join("config/tidewm")).unwrap();
        std::fs::create_dir(root.join("runtime")).unwrap();
        std::fs::set_permissions(root.join("runtime"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        std::fs::write(
            root.join("config/tidewm/config.wave"),
            "engine = classic\nwelcome_hint = false\nwater_effects = false\nanimations {\n enabled = false\n}\n",
        )
        .unwrap();
        let name = concat!(
            module_path!(),
            "::destroy_mapped_toplevel_refreshes_screencast_windows"
        );
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name.split_once("::").unwrap().1, "--nocapture"])
            .env(CHILD, "1")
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
        return;
    }

    let mut event_loop = EventLoop::try_new().unwrap();
    let mut state = Tide::new(&mut event_loop, Display::new().unwrap(), "winit");
    state.screencast = Some(crate::screencast::ScreencastState::new_for_test());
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
                peer: None,
            }),
        )
        .unwrap();
    peer.set_nonblocking(true).unwrap();
    let mut f = Fixture {
        event_loop,
        state,
        peer,
        next_id: 7,
    };

    let output = Output::new(
        "cast-output".into(),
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
            size: (1200, 900).into(),
            refresh: 60_000,
        }),
        None,
        Some(Scale::Integer(1)),
        None,
    );
    output.create_global::<Tide>(&f.state.display_handle);
    f.state.space.map_output(&output, (0, 0));

    f.request(1, 1, &[2], &[]);
    let globals = f.dispatch();
    for (interface, id) in [
        ("wl_compositor", 3u32),
        ("xdg_wm_base", 4),
        ("wp_single_pixel_buffer_manager_v1", 5),
        ("wp_viewporter", 6),
    ] {
        let name = globals
            .iter()
            .find_map(|(object, op, body)| {
                if (*object, *op) != (2, 0) {
                    return None;
                }
                let len = u32::from_ne_bytes(body[4..8].try_into().unwrap()) as usize;
                (std::str::from_utf8(&body[8..8 + len - 1]).unwrap() == interface)
                    .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
            })
            .unwrap();
        let mut tail = string(interface);
        tail.extend_from_slice(
            &(if interface == "wl_compositor" {
                4u32
            } else {
                1u32
            })
            .to_ne_bytes(),
        );
        tail.extend_from_slice(&id.to_ne_bytes());
        f.request(2, 0, &[name], &tail);
    }
    f.dispatch();

    let w = f.window("cast-app", None, (400, 300));
    let surface = f.surface(w);
    let numeric_id = f.state.foreign_toplevel_numeric_ids[&surface];
    assert!(
        f.state.screencast.as_ref().unwrap().has_window(numeric_id),
        "mapped window must be present in screencast snapshot"
    );

    // The snapshot a portal negotiates must be the buffer a capture fills:
    // the window with its shadow margins and popups, not its geometry.
    let capture_size = |f: &Fixture| {
        let (_, size) = f.state.window_capture_target(&surface).unwrap();
        Some((size.w as u32, size.h as u32))
    };
    let snapshot = |f: &Fixture| f.state.screencast.as_ref().unwrap().window_size(numeric_id);
    f.request(w + 1, 3, &[10, 10, 300, 200], &[]); // set_window_geometry inside the buffer
    f.request(w, 6, &[], &[]);
    f.dispatch();
    let geometry = f.state.mapped_toplevel_window(&surface).unwrap().geometry();
    assert_eq!(geometry.size, (300, 200).into());
    assert_ne!(capture_size(&f), Some((300, 200)));
    assert_eq!(snapshot(&f), capture_size(&f), "CSD margins");

    // A popup hanging past the window's bottom-right corner grows the
    // capture; its own commit must refresh the snapshot.
    let before = capture_size(&f);
    let positioner = f.next_id;
    let (popup, popup_xdg, popup_role, viewport, buffer) = (
        positioner + 1,
        positioner + 2,
        positioner + 3,
        positioner + 4,
        positioner + 5,
    );
    f.next_id += 6;
    f.request(4, 1, &[positioner], &[]); // xdg_wm_base.create_positioner
    f.request(positioner, 1, &[100, 100], &[]); // set_size
                                                // Near the buffer's corner, past the 300x200 geometry, which TideWM
                                                // accepts like most compositors.
    f.request(positioner, 2, &[1170, 870, 1, 1], &[]); // set_anchor_rect
    f.request(positioner, 3, &[8], &[]); // anchor bottom_right
    f.request(positioner, 4, &[8], &[]); // gravity bottom_right
    f.request(3, 0, &[popup], &[]);
    f.request(4, 2, &[popup_xdg, popup], &[]);
    f.request(popup_xdg, 2, &[popup_role, w + 1, positioner], &[]); // get_popup
    f.request(popup, 6, &[], &[]);
    let serial = f
        .dispatch()
        .into_iter()
        .find_map(|(object, op, body)| {
            (object == popup_xdg && op == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .expect("the popup is configured");
    f.request(popup_xdg, 4, &[serial], &[]);
    f.request(6, 1, &[viewport, popup], &[]);
    f.request(viewport, 2, &[100, 100], &[]);
    f.request(5, 1, &[buffer, 0, 0, 0, u32::MAX], &[]);
    f.request(popup, 1, &[buffer, 0, 0], &[]);
    f.request(popup, 6, &[], &[]);
    f.dispatch();
    assert_ne!(capture_size(&f), before, "the popup grows the capture");
    assert_eq!(snapshot(&f), capture_size(&f), "popup commit");

    // Destroy directly without a null-buffer commit.
    f.request(w + 2, 0, &[], &[]);
    f.request(w + 1, 0, &[], &[]);
    f.request(w, 0, &[], &[]);
    f.dispatch();
    assert!(
        !f.state.screencast.as_ref().unwrap().has_window(numeric_id),
        "destroyed window must be removed from screencast snapshot"
    );
}
