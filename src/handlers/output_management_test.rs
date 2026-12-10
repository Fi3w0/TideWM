//! wlr-output-management against a raw Wayland client: heads list every
//! mode with current and preferred marked, `test` changes nothing, a stale
//! serial or a vanished head cancels, a failing `apply` rolls every output
//! back, and a good `apply` switches modes and enables and disables heads.
//!
//! A fake DRM backend stands in for the udev one: it owns the physical
//! heads, goes through the same `connect_output`/`disconnect_output`
//! lifecycle as hotplug, and can reject one mode the way a kernel
//! modeset test can.

use std::{cell::RefCell, collections::HashMap, os::unix::net::UnixStream, rc::Rc, sync::Arc};

use smithay::{
    output::{Mode, Output, PhysicalProperties, Scale, Subpixel},
    reexports::{
        calloop::EventLoop,
        wayland_server::{backend::GlobalId, Display},
    },
    utils::Transform,
    wayland::compositor::CompositorClientState,
};

use super::pointer_fixture::{run_isolated, Fixture};
use crate::{
    output_layout::{logical_output_size, resolve_output_position},
    state::{
        output_heads::{
            head_modes, mark_serial_unknown, set_output_modes, DisabledHead, HeadMode,
            OutputBackend, OutputSetup,
        },
        ClientState,
    },
    Tide,
};

type Events = Vec<(u32, u16, Vec<u8>)>;

const MANAGER: u32 = 3;

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\nvirtual_output TV {\n mode = 1280x720@30\n}\n";

fn mode(width: i32, height: i32) -> Mode {
    Mode {
        size: (width, height).into(),
        refresh: 60_000,
    }
}

fn string(value: &str) -> Vec<u8> {
    let mut bytes = ((value.len() + 1) as u32).to_ne_bytes().to_vec();
    bytes.extend_from_slice(value.as_bytes());
    bytes.push(0);
    while !bytes.len().is_multiple_of(4) {
        bytes.push(0);
    }
    bytes
}

fn word(body: &[u8], index: usize) -> u32 {
    u32::from_ne_bytes(body[index * 4..index * 4 + 4].try_into().unwrap())
}

fn read_string(body: &[u8]) -> String {
    let length = word(body, 0) as usize;
    String::from_utf8(body[4..4 + length - 1].to_vec()).unwrap()
}

#[derive(Default)]
struct FakeDrm {
    /// Every connected connector and its modes.
    catalogue: HashMap<String, Vec<HeadMode>>,
    /// Enabled connectors.
    globals: HashMap<String, GlobalId>,
    /// A mode the fake kernel refuses to modeset.
    reject: Option<Mode>,
    /// Every `set_mode` call: output, mode, accepted.
    set_modes: Vec<(String, Mode, bool)>,
}

struct FakeBackend(Rc<RefCell<FakeDrm>>);

fn publish(drm: &Rc<RefCell<FakeDrm>>, state: &mut Tide) {
    let mut heads: Vec<DisabledHead> = {
        let drm = drm.borrow();
        drm.catalogue
            .iter()
            .filter(|(name, _)| !drm.globals.contains_key(*name))
            .map(|(name, modes)| DisabledHead {
                name: name.clone(),
                make: "test".into(),
                model: "test".into(),
                // REAL-3 stands for a monitor whose EDID has no serial.
                serial_number: (name != "REAL-3").then(|| name.clone()),
                physical_size: (0, 0),
                modes: modes.clone(),
            })
            .collect()
    };
    heads.sort_by(|a, b| a.name.cmp(&b.name));
    state.set_disabled_heads(heads);
}

impl OutputBackend for FakeBackend {
    fn test_mode(&mut self, _output: &Output, _mode: Mode) -> Result<(), String> {
        // Like a real test, this cannot promise that apply works.
        Ok(())
    }

    fn set_mode(&mut self, output: &Output, mode: Mode) -> Result<(), String> {
        let mut drm = self.0.borrow_mut();
        let accepted = drm.reject != Some(mode);
        drm.set_modes.push((output.name(), mode, accepted));
        if accepted {
            Ok(())
        } else {
            Err("the fake kernel rejected the mode".into())
        }
    }

    fn test_enable(&mut self, name: &str, mode: Mode) -> Result<(), String> {
        let drm = self.0.borrow();
        drm.catalogue
            .get(name)
            .is_some_and(|modes| modes.iter().any(|entry| entry.mode == mode))
            .then_some(())
            .ok_or_else(|| "mode not offered".into())
    }

    fn enable(&mut self, state: &mut Tide, name: &str, setup: OutputSetup) -> Result<(), String> {
        let modes = self
            .0
            .borrow()
            .catalogue
            .get(name)
            .cloned()
            .ok_or("unknown connector")?;
        let output = Output::new(
            name.into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "test".into(),
                model: "test".into(),
                serial_number: name.into(),
            },
        );
        set_output_modes(&output, modes);
        // Place the head the way the udev backend's `create_surface` does:
        // against the outputs as they are now, falling back to automatic
        // placement when the requested spot does not fit yet.
        let size = logical_output_size(setup.mode.size, setup.transform, setup.scale)
            .ok_or("mode does not fit")?;
        let (position, _) = resolve_output_position(
            state
                .space
                .outputs()
                .filter_map(|output| state.space.output_geometry(output)),
            Some(setup.position),
            size,
        )
        .ok_or("no room for the output")?;
        if name == "REAL-2" {
            mark_serial_unknown(&output);
        }
        output.change_current_state(
            Some(setup.mode),
            Some(setup.transform),
            Some(Scale::Fractional(setup.scale)),
            Some(position),
        );
        let global = state.connect_output(&output, position);
        self.0.borrow_mut().globals.insert(name.into(), global);
        publish(&self.0, state);
        Ok(())
    }

    fn disable(&mut self, state: &mut Tide, output: &Output) -> Result<(), String> {
        let global = self
            .0
            .borrow_mut()
            .globals
            .remove(&output.name())
            .ok_or("not enabled")?;
        state.disconnect_output(output);
        state.retract_output_global(global);
        publish(&self.0, state);
        Ok(())
    }
}

#[derive(Debug, Default, Clone)]
struct ClientHead {
    name: String,
    enabled: Option<bool>,
    current: Option<u32>,
    position: Option<(i32, i32)>,
    scale: Option<f64>,
    finished: bool,
    serial_number: Option<String>,
}

#[derive(Debug, Default, Clone)]
struct ClientMode {
    head: u32,
    size: (i32, i32),
    refresh: Option<i32>,
    preferred: bool,
    finished: bool,
}

/// What a client knows after reading every event so far.
#[derive(Default)]
struct Model {
    heads: HashMap<u32, ClientHead>,
    modes: HashMap<u32, ClientMode>,
    serial: Option<u32>,
}

impl Model {
    fn read(&mut self, events: &Events) {
        for (object, opcode, body) in events {
            let (object, opcode) = (*object, *opcode);
            if object == MANAGER {
                match opcode {
                    0 => {
                        self.heads.insert(word(body, 0), ClientHead::default());
                    }
                    1 => self.serial = Some(word(body, 0)),
                    _ => {}
                }
            } else if let Some(head) = self.heads.get_mut(&object) {
                match opcode {
                    0 => head.name = read_string(body),
                    3 => {
                        self.modes.insert(
                            word(body, 0),
                            ClientMode {
                                head: object,
                                ..ClientMode::default()
                            },
                        );
                    }
                    4 => head.enabled = Some(word(body, 0) != 0),
                    5 => head.current = Some(word(body, 0)),
                    6 => head.position = Some((word(body, 0) as i32, word(body, 1) as i32)),
                    8 => head.scale = Some(f64::from(word(body, 0) as i32) / 256.0),
                    9 => head.finished = true,
                    12 => head.serial_number = Some(read_string(body)),
                    _ => {}
                }
            } else if let Some(mode) = self.modes.get_mut(&object) {
                match opcode {
                    0 => mode.size = (word(body, 0) as i32, word(body, 1) as i32),
                    1 => mode.refresh = Some(word(body, 0) as i32),
                    2 => mode.preferred = true,
                    3 => mode.finished = true,
                    _ => {}
                }
            }
        }
    }

    fn head(&self, name: &str) -> u32 {
        *self
            .heads
            .iter()
            .find(|(_, head)| head.name == name && !head.finished)
            .unwrap_or_else(|| panic!("no live head {name}"))
            .0
    }

    fn live_modes(&self, head: u32) -> Vec<(u32, &ClientMode)> {
        let mut modes: Vec<(u32, &ClientMode)> = self
            .modes
            .iter()
            .filter(|(_, mode)| mode.head == head && !mode.finished)
            .map(|(id, mode)| (*id, mode))
            .collect();
        modes.sort_by_key(|(id, _)| *id);
        modes
    }

    fn mode(&self, head: u32, size: (i32, i32)) -> u32 {
        self.live_modes(head)
            .into_iter()
            .find(|(_, mode)| mode.size == size)
            .unwrap_or_else(|| panic!("head {head} has no {size:?} mode"))
            .0
    }

    fn current_size(&self, name: &str) -> (i32, i32) {
        let head = &self.heads[&self.head(name)];
        self.modes[&head.current.expect("current mode")].size
    }
}

/// One head's part of a configuration: `None` disables it, otherwise the
/// configuration-head requests to send as `(opcode, args)`.
type HeadPlan = (u32, Option<Vec<(u16, Vec<u32>)>>);

struct Client {
    fixture: Fixture,
    model: Model,
    next_id: u32,
}

impl Client {
    fn dispatch(&mut self) -> Events {
        let events = self.fixture.dispatch();
        self.model.read(&events);
        events
    }

    /// Sends a whole configuration and returns the reply opcode
    /// (0 succeeded, 1 failed, 2 cancelled) with every event it caused.
    fn configure(&mut self, serial: u32, heads: &[HeadPlan], apply: bool) -> (u16, Events) {
        let config = self.next_id;
        self.next_id += 1;
        self.fixture.request(MANAGER, 0, &[config, serial], &[]);
        for (head, plan) in heads {
            match plan {
                None => self.fixture.request(config, 1, &[*head], &[]),
                Some(requests) => {
                    let config_head = self.next_id;
                    self.next_id += 1;
                    self.fixture.request(config, 0, &[config_head, *head], &[]);
                    for (opcode, args) in requests {
                        self.fixture.request(config_head, *opcode, args, &[]);
                    }
                }
            }
        }
        self.fixture
            .request(config, if apply { 2 } else { 3 }, &[], &[]);
        let events = self.dispatch();
        let reply = events
            .iter()
            .find(|(object, _, _)| *object == config)
            .map(|(_, opcode, _)| *opcode)
            .expect("the configuration got no reply");
        self.fixture.request(config, 4, &[], &[]); // destroy
        (reply, events)
    }

    fn serial(&self) -> u32 {
        self.model.serial.expect("a done event")
    }
}

fn fixed(value: f64) -> u32 {
    (value * 256.0).round() as i32 as u32
}

fn setup(mode: Mode, x: i32) -> OutputSetup {
    OutputSetup {
        mode,
        transform: Transform::Normal,
        scale: 1.0,
        position: (x, 0).into(),
    }
}

#[test]
fn output_configurations_are_transactions() {
    if run_isolated(
        "TIDEWM_OUTPUT_MANAGEMENT_TEST_CHILD",
        concat!(module_path!(), "::output_configurations_are_transactions"),
        CONFIG,
    ) {
        return;
    }

    let mut event_loop = EventLoop::try_new().unwrap();
    let mut state = Tide::new(&mut event_loop, Display::new().unwrap(), "winit");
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

    // Three connected monitors: two enabled, one disabled.
    let drm = Rc::new(RefCell::new(FakeDrm::default()));
    {
        let mut fake = drm.borrow_mut();
        fake.catalogue.insert(
            "REAL-1".into(),
            head_modes([
                (mode(1000, 600), true),
                (mode(800, 600), false),
                (mode(640, 480), false),
            ]),
        );
        fake.catalogue.insert(
            "REAL-2".into(),
            head_modes([(mode(1200, 800), true), (mode(1024, 768), false)]),
        );
        fake.catalogue
            .insert("REAL-3".into(), head_modes([(mode(1920, 1080), true)]));
    }
    publish(&drm, &mut state);
    state.install_output_backend(Box::new(FakeBackend(Rc::clone(&drm))));
    for (name, mode, x) in [
        ("REAL-1", mode(1000, 600), 0),
        ("REAL-2", mode(1200, 800), 1000),
    ] {
        state
            .with_output_backend(|backend, state| backend.enable(state, name, setup(mode, x)))
            .unwrap()
            .unwrap();
    }
    state.reconcile_config_virtual_outputs();

    let mut client = Client {
        fixture: Fixture {
            event_loop,
            state,
            peer,
        },
        model: Model::default(),
        // Client ids are sequential: display 1, registry 2, manager 3.
        next_id: 4,
    };

    // Bind the manager.
    client.fixture.request(1, 1, &[2], &[]);
    let name = client
        .fixture
        .dispatch()
        .into_iter()
        .find(|(object, opcode, body)| {
            (*object, *opcode) == (2, 0) && read_string(&body[4..]) == "zwlr_output_manager_v1"
        })
        .map(|(_, _, body)| word(&body, 0))
        .expect("the manager global is visible to a trusted client");
    let mut tail = string("zwlr_output_manager_v1");
    tail.extend_from_slice(&3_u32.to_ne_bytes());
    tail.extend_from_slice(&MANAGER.to_ne_bytes());
    client.fixture.request(2, 0, &[name], &tail);
    client.dispatch();

    // Every head and every mode, current and preferred marked.
    let real1 = client.model.head("REAL-1");
    let real2 = client.model.head("REAL-2");
    let real3 = client.model.head("REAL-3");
    let tv = client.model.head("TV");
    let modes = client.model.live_modes(real1);
    assert_eq!(
        modes.iter().map(|(_, mode)| mode.size).collect::<Vec<_>>(),
        vec![(1000, 600), (800, 600), (640, 480)]
    );
    assert_eq!(
        modes
            .iter()
            .filter(|(_, mode)| mode.preferred)
            .map(|(_, mode)| mode.size)
            .collect::<Vec<_>>(),
        vec![(1000, 600)]
    );
    assert!(modes.iter().all(|(_, mode)| mode.refresh == Some(60_000)));
    assert_eq!(client.model.current_size("REAL-1"), (1000, 600));
    assert_eq!(client.model.heads[&real1].enabled, Some(true));
    assert_eq!(client.model.heads[&real3].enabled, Some(false));
    assert_eq!(client.model.heads[&real3].current, None);
    assert_eq!(client.model.live_modes(real3).len(), 1);
    let tv_modes = client.model.live_modes(tv);
    assert_eq!(tv_modes.len(), 1, "a virtual output has its one mode");
    assert_eq!(tv_modes[0].1.size, (1280, 720));
    assert_eq!(tv_modes[0].1.refresh, Some(30_000));
    assert_eq!(client.model.current_size("TV"), (1280, 720));
    // The optional serial_number event is left out when it is unknown.
    assert_eq!(
        client.model.heads[&real1].serial_number.as_deref(),
        Some("REAL-1")
    );
    assert_eq!(client.model.heads[&real2].serial_number, None);
    assert_eq!(client.model.heads[&real3].serial_number, None);

    let keep = |head: u32| -> HeadPlan { (head, Some(Vec::new())) };
    let serial = client.serial();

    // `test` validates and changes nothing.
    let to_800 = client.model.mode(real1, (800, 600));
    let (reply, events) = client.configure(
        serial,
        &[
            (real1, Some(vec![(0, vec![to_800]), (4, vec![fixed(2.0)])])),
            keep(real2),
            keep(tv),
            (real3, None),
        ],
        false,
    );
    assert_eq!(reply, 0, "test succeeded");
    assert!(events.iter().all(|(object, _, _)| *object != MANAGER));
    let output = client.fixture.state.output_by_name("REAL-1").unwrap();
    assert_eq!(output.current_mode(), Some(mode(1000, 600)));
    assert_eq!(output.current_scale().fractional_scale(), 1.0);
    assert!(drm.borrow().set_modes.is_empty());

    // A stale serial is cancelled.
    let (reply, _) = client.configure(serial.wrapping_sub(1), &[], true);
    assert_eq!(reply, 2, "stale serial cancelled");

    // A mode the kernel rejects fails the whole apply and rolls the
    // modeset that already happened back.
    drm.borrow_mut().reject = Some(mode(1024, 768));
    let to_1024 = client.model.mode(real2, (1024, 768));
    let (reply, events) = client.configure(
        serial,
        &[
            (real1, Some(vec![(0, vec![to_800]), (4, vec![fixed(2.0)])])),
            (real2, Some(vec![(0, vec![to_1024])])),
            keep(tv),
            (real3, None),
        ],
        true,
    );
    assert_eq!(reply, 1, "apply failed");
    assert_eq!(
        drm.borrow().set_modes,
        vec![
            ("REAL-1".into(), mode(800, 600), true),
            ("REAL-2".into(), mode(1024, 768), false),
            ("REAL-1".into(), mode(1000, 600), true),
        ],
        "the first output's mode was restored"
    );
    let output = client.fixture.state.output_by_name("REAL-1").unwrap();
    assert_eq!(output.current_mode(), Some(mode(1000, 600)));
    assert_eq!(output.current_scale().fractional_scale(), 1.0);
    assert_eq!(
        client
            .fixture
            .state
            .output_by_name("REAL-2")
            .unwrap()
            .current_mode(),
        Some(mode(1200, 800))
    );
    assert!(
        events.iter().all(|(object, _, _)| *object != MANAGER),
        "a rolled back apply leaves the heads as they were"
    );

    // One apply switches a mode by size, resizes a virtual output, turns a
    // monitor off and another on.
    drm.borrow_mut().reject = None;
    let config = client.next_id;
    let (reply, events) = client.configure(
        serial,
        &[
            (real1, Some(vec![(1, vec![640, 480, 0]), (2, vec![0, 0])])),
            (real2, None),
            (tv, Some(vec![(1, vec![1920, 1080, 0])])),
            (real3, Some(vec![(2, vec![640, 0])])),
        ],
        true,
    );
    assert_eq!(reply, 0, "apply succeeded");
    let succeeded_at = events
        .iter()
        .position(|(object, _, _)| *object == config)
        .unwrap();
    let done_at = events
        .iter()
        .position(|(object, opcode, _)| (*object, *opcode) == (MANAGER, 1))
        .expect("the new state ends with done");
    assert!(
        succeeded_at < done_at,
        "succeeded comes before the new state"
    );
    let state = &client.fixture.state;
    assert_eq!(
        state.output_by_name("REAL-1").unwrap().current_mode(),
        Some(mode(640, 480))
    );
    assert!(
        state.output_by_name("REAL-2").is_none(),
        "REAL-2 was disabled"
    );
    let real3_output = state.output_by_name("REAL-3").expect("REAL-3 was enabled");
    assert_eq!(real3_output.current_mode(), Some(mode(1920, 1080)));
    assert_eq!(
        state.space.output_geometry(&real3_output).unwrap().loc,
        (640, 0).into()
    );
    assert_eq!(
        state
            .output_by_name("TV")
            .unwrap()
            .current_mode()
            .unwrap()
            .size,
        (1920, 1080).into()
    );
    assert_eq!(client.model.current_size("REAL-1"), (640, 480));
    assert_eq!(client.model.heads[&real2].enabled, Some(false));
    assert_eq!(client.model.heads[&real3].enabled, Some(true));
    assert_eq!(client.model.current_size("REAL-3"), (1920, 1080));
    assert_eq!(client.model.current_size("TV"), (1920, 1080));
    assert_eq!(
        client.model.live_modes(tv).len(),
        1,
        "the old virtual mode was finished"
    );
    let serial = client.serial();

    // A head enabled in the same apply that moves another one ends up where
    // the client asked, even when the other head's old position kept the
    // backend from placing it there at first. Park REAL-3 at the far right
    // edge of the coordinate domain, then bring it back while enabling
    // REAL-2 left of the origin: until REAL-3 moves, the requested spot
    // would make the desktop wider than `i32`.
    let far_x = i32::MAX - 1920 - 10;
    let (reply, _) = client.configure(
        serial,
        &[
            keep(real1),
            (real2, None),
            keep(tv),
            (real3, Some(vec![(2, vec![far_x as u32, 0])])),
        ],
        true,
    );
    assert_eq!(reply, 0, "REAL-3 moved to the far edge");
    let serial = client.serial();
    let real2 = client.model.head("REAL-2");
    let (reply, _) = client.configure(
        serial,
        &[
            keep(real1),
            (real2, Some(vec![(2, vec![(-1300_i32) as u32, 0])])),
            keep(tv),
            (real3, Some(vec![(2, vec![640, 0])])),
        ],
        true,
    );
    assert_eq!(reply, 0, "move and enable in one apply");
    let state = &client.fixture.state;
    let real2_output = state.output_by_name("REAL-2").expect("REAL-2 was enabled");
    assert_eq!(
        state.space.output_geometry(&real2_output).unwrap().loc,
        (-1300, 0).into(),
        "the enabled head took its requested position"
    );
    let real3_output = state.output_by_name("REAL-3").unwrap();
    assert_eq!(
        state.space.output_geometry(&real3_output).unwrap().loc,
        (640, 0).into()
    );
    let serial = client.serial();

    // Limits still hold: a virtual output past its edge cap, and turning
    // every monitor off.
    let (reply, _) = client.configure(
        serial,
        &[
            keep(real1),
            (real2, None),
            (tv, Some(vec![(1, vec![20_000, 100, 0])])),
            keep(real3),
        ],
        true,
    );
    assert_eq!(reply, 1, "virtual output size cap");
    let (reply, _) = client.configure(
        serial,
        &[(real1, None), (real2, None), keep(tv), (real3, None)],
        true,
    );
    assert_eq!(reply, 1, "the last monitor stays on");
    assert!(client.fixture.state.output_by_name("REAL-1").is_some());

    // A head that is unplugged while a configuration names it cancels the
    // configuration; the configuration never kept the output alive.
    let config = client.next_id;
    client.next_id += 2;
    client.fixture.request(MANAGER, 0, &[config, serial], &[]);
    client.fixture.request(config, 0, &[config + 1, real3], &[]);
    client.dispatch();
    let real3_output = client.fixture.state.output_by_name("REAL-3").unwrap();
    client
        .fixture
        .state
        .with_output_backend(|backend, state| backend.disable(state, &real3_output))
        .unwrap()
        .unwrap();
    drm.borrow_mut().catalogue.remove("REAL-3");
    publish(&drm, &mut client.fixture.state);
    client.dispatch();
    assert!(
        client.model.heads[&real3].finished,
        "unplugged head finished"
    );
    client.fixture.request(config, 2, &[], &[]);
    let events = client.dispatch();
    assert!(
        events
            .iter()
            .any(|(object, opcode, _)| (*object, *opcode) == (config, 2)),
        "a configuration naming an unplugged head is cancelled"
    );
}
