//! `rule { max_fps }` while a layer-shell surface holds the keyboard. The
//! window focus came from stays "the focused window" for the cap, so a
//! launcher or bar taking the keyboard never throttles the app underneath it.
//! Two windows and an exclusive overlay layer over the real protocol.

use super::frame_cap_test::{render, CONFIG, RULE, TICK};
use super::pointer_fixture::{count, run_isolated, string, Fixture, NEXT_ID, SURFACE};
use smithay::{
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::SERIAL_COUNTER,
};
use std::time::{Duration, Instant};

/// One client surface that repaints on every frame callback.
struct Client {
    surface: u32,
    outstanding: Option<u32>,
    dones: usize,
}

/// Painters for several surfaces sharing one client-side id counter, since
/// the protocol wants new object ids in order.
struct Scene {
    next: u32,
    clients: Vec<Client>,
}

impl Scene {
    fn take(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    fn add(&mut self, f: &mut Fixture, surface: u32) -> usize {
        self.clients.push(Client {
            surface,
            outstanding: None,
            dones: 0,
        });
        let index = self.clients.len() - 1;
        self.request(f, index);
        index
    }

    fn request(&mut self, f: &mut Fixture, index: usize) {
        let callback = self.take();
        let surface = self.clients[index].surface;
        f.request(surface, 3, &[callback], &[]);
        f.request(surface, 6, &[], &[]);
        self.clients[index].outstanding = Some(callback);
    }

    fn absorb(&mut self, f: &mut Fixture, events: &[(u32, u16, Vec<u8>)]) {
        for index in 0..self.clients.len() {
            if self.clients[index]
                .outstanding
                .is_some_and(|callback| count(events, callback, 0) > 0)
            {
                self.clients[index].dones += 1;
                self.request(f, index);
            }
        }
    }

    /// Renders at ~180 Hz for `span`; returns the render count. The
    /// callback counts restart from zero.
    fn run(&mut self, f: &mut Fixture, span: Duration) -> usize {
        for client in &mut self.clients {
            client.dones = 0;
        }
        let end = Instant::now() + span;
        let mut renders = 0;
        while Instant::now() < end {
            std::thread::sleep(TICK);
            let events = f.dispatch();
            self.absorb(f, &events);
            let events = render(f);
            self.absorb(f, &events);
            renders += 1;
        }
        renders
    }

    fn free(&self, index: usize, renders: usize) -> bool {
        self.clients[index].dones + 2 >= renders
    }

    fn capped(&self, index: usize, renders: usize) -> bool {
        self.clients[index].dones < renders / 3
    }
}

/// Maps a second toplevel with surface id `s` (xdg_surface `s + 1`,
/// toplevel `s + 2`, buffer `s + 3`).
fn map_toplevel(f: &mut Fixture, s: u32) {
    f.request(3, 0, &[s], &[]);
    f.request(4, 2, &[s + 1, s], &[]);
    f.request(s + 1, 1, &[s + 2], &[]);
    f.request(s, 6, &[], &[]);
    let serial = f
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            (object == s + 1 && opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();
    f.request(s + 1, 4, &[serial], &[]);
    f.request(5, 1, &[s + 3, u32::MAX, 0, 0, u32::MAX], &[]);
    f.request(s, 1, &[s + 3, 0, 0], &[]);
    f.request(s, 6, &[], &[]);
    f.dispatch();
}

/// Maps an overlay layer with exclusive keyboard interactivity and returns
/// its wl_surface and layer surface ids.
fn map_exclusive_layer(f: &mut Fixture, scene: &mut Scene, shell: u32) -> (u32, u32) {
    let s = scene.take();
    let layer = scene.take();
    let buffer = scene.take();
    f.request(3, 0, &[s], &[]);
    f.request(shell, 0, &[layer, s, 0, 3], &string("osd"));
    f.request(layer, 1, &[15], &[]); // set_anchor, all edges
    f.request(layer, 4, &[1], &[]); // set_keyboard_interactivity(exclusive)
    f.request(s, 6, &[], &[]);
    let serial = f
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            (object == layer && opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();
    f.request(layer, 6, &[serial], &[]); // ack_configure
    f.request(5, 1, &[buffer, u32::MAX, 0, 0, u32::MAX], &[]);
    f.request(s, 1, &[buffer, 0, 0], &[]);
    f.request(s, 6, &[], &[]);
    f.dispatch();
    (s, layer)
}

fn wl_surface(f: &Fixture, id: u32) -> WlSurface {
    f.state
        .space
        .elements()
        .filter_map(|window| window.toplevel())
        .map(|toplevel| toplevel.wl_surface().clone())
        .find(|surface| surface.id().protocol_id() == id)
        .unwrap_or_else(|| panic!("no mapped window with surface {id}"))
}

fn focus_on(f: &mut Fixture, id: u32) {
    let surface = wl_surface(f, id);
    f.state
        .focus_window(Some(surface), SERIAL_COUNTER.next_serial());
    f.dispatch();
}

const REGISTRY: u32 = NEXT_ID;
const SHELL: u32 = NEXT_ID + 1;
const WINDOW_B: u32 = NEXT_ID + 2;
/// First client id after the shell and the second window.
const CLIENT_IDS: u32 = WINDOW_B + 4;

fn layer_focus_keeps_the_last_window_uncapped() {
    let (mut f, _) = Fixture::with_window();
    let globals = f.registry_globals(REGISTRY);
    f.bind_global(REGISTRY, &globals, "zwlr_layer_shell_v1", SHELL, 1);
    f.dispatch();
    map_toplevel(&mut f, WINDOW_B);
    let mut scene = Scene {
        next: CLIENT_IDS,
        clients: Vec::new(),
    };
    let a = scene.add(&mut f, SURFACE);
    let b = scene.add(&mut f, WINDOW_B);
    f.dispatch();

    // A holds focus: A is free, B is capped.
    focus_on(&mut f, SURFACE);
    let renders = scene.run(&mut f, Duration::from_millis(500));
    assert!(
        scene.free(a, renders),
        "A: {}/{renders}",
        scene.clients[a].dones
    );
    assert!(
        scene.capped(b, renders),
        "B: {}/{renders}",
        scene.clients[b].dones
    );

    // A launcher takes the keyboard. No window has keyboard focus now, yet A
    // is still the focused window as far as the cap goes.
    let (layer_surface, layer) = map_exclusive_layer(&mut f, &mut scene, SHELL);
    assert!(
        f.state.exclusive_layer().is_some(),
        "layer is not exclusive"
    );
    assert_eq!(f.state.focused_window_surface(), None);
    let renders = scene.run(&mut f, Duration::from_millis(500));
    assert!(
        scene.free(a, renders),
        "layer focus capped A: {}/{renders}",
        scene.clients[a].dones
    );
    assert!(
        scene.capped(b, renders),
        "B: {}/{renders}",
        scene.clients[b].dones
    );

    // Focus moves to B under the layer: the cap follows at once.
    focus_on(&mut f, WINDOW_B);
    let renders = scene.run(&mut f, Duration::from_millis(500));
    assert!(
        scene.free(b, renders),
        "B: {}/{renders}",
        scene.clients[b].dones
    );
    assert!(
        scene.capped(a, renders),
        "A: {}/{renders}",
        scene.clients[a].dones
    );

    // The layer going away changes nothing for B.
    f.request(layer, 7, &[], &[]); // zwlr_layer_surface_v1.destroy
    f.request(layer_surface, 0, &[], &[]); // wl_surface.destroy
    f.dispatch();
    assert!(f.state.exclusive_layer().is_none());
    let renders = scene.run(&mut f, Duration::from_millis(400));
    assert!(
        scene.free(b, renders),
        "B: {}/{renders}",
        scene.clients[b].dones
    );
    assert!(
        scene.capped(a, renders),
        "A: {}/{renders}",
        scene.clients[a].dones
    );

    // A layer holds the keyboard again and the last-focused window closes:
    // focus falls back to A, and A's cap lifts.
    map_exclusive_layer(&mut f, &mut scene, SHELL);
    let renders = scene.run(&mut f, Duration::from_millis(300));
    assert!(
        scene.free(b, renders),
        "B: {}/{renders}",
        scene.clients[b].dones
    );
    assert!(
        scene.capped(a, renders),
        "A: {}/{renders}",
        scene.clients[a].dones
    );
    f.request(WINDOW_B + 2, 0, &[], &[]); // xdg_toplevel.destroy
    f.request(WINDOW_B + 1, 0, &[], &[]); // xdg_surface.destroy
    f.request(WINDOW_B, 0, &[], &[]); // wl_surface.destroy
    f.dispatch();
    scene.clients.remove(b);
    let renders = scene.run(&mut f, Duration::from_millis(500));
    assert!(
        scene.free(0, renders),
        "A stayed capped after the focused window closed: {}/{renders}",
        scene.clients[0].dones
    );
}

#[test]
fn max_fps_layer_focus_keeps_the_last_window_uncapped() {
    if run_isolated(
        "TIDEWM_FRAME_CAP_LAYER_CHILD",
        concat!(
            module_path!(),
            "::max_fps_layer_focus_keeps_the_last_window_uncapped"
        ),
        &format!("{CONFIG}{RULE}"),
    ) {
        return;
    }
    layer_focus_keeps_the_last_window_uncapped();
}
