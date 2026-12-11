//! `rule { max_fps }` over the real protocol: an unfocused capped window
//! gets about N frame callbacks a second while the output renders much
//! faster, a focused one gets one per frame, focus switches the behavior
//! both ways, and a held-back request is always answered later.

use super::pointer_fixture::{count, run_isolated, Fixture, NEXT_ID, SURFACE};
use smithay::{reexports::wayland_server::protocol::wl_surface::WlSurface, utils::SERIAL_COUNTER};
use std::time::{Duration, Instant};

/// Matches every window, whatever its app ID, so the fixture client needs none.
pub(super) const RULE: &str = "rule {\n app_id_not = [no-such-app]\n max_fps = 30\n}\n";
pub(super) const CONFIG: &str =
    "engine = classic\nwelcome_hint = false\ngaps = 0\nanimations {\n enabled = false\n}\n";
/// About a 180 Hz output.
pub(super) const TICK: Duration = Duration::from_micros(5555);

fn window_surface(f: &Fixture) -> WlSurface {
    let window = f.state.space.elements().next().unwrap();
    window.toplevel().unwrap().wl_surface().clone()
}

fn focus(f: &mut Fixture) {
    let surface = window_surface(f);
    f.state
        .focus_window(Some(surface), SERIAL_COUNTER.next_serial());
    f.dispatch();
}

fn unfocus(f: &mut Fixture) {
    f.state
        .focus_window_from_pointer(None, SERIAL_COUNTER.next_serial());
    f.dispatch();
}

/// A client that paints on every frame callback: one request outstanding,
/// the next one made as soon as the previous is answered.
struct Painter {
    next: u32,
    surface: u32,
    outstanding: Option<u32>,
    dones: usize,
}

impl Painter {
    fn new(surface: u32) -> Self {
        Painter {
            next: NEXT_ID,
            surface,
            outstanding: None,
            dones: 0,
        }
    }

    /// `wl_surface.frame` plus `commit`, written but not yet dispatched.
    fn request(&mut self, f: &mut Fixture) {
        let callback = self.next;
        self.next += 1;
        f.request(self.surface, 3, &[callback], &[]);
        f.request(self.surface, 6, &[], &[]);
        self.outstanding = Some(callback);
    }

    /// Counts the answer, if `events` holds it, and asks for the next frame.
    fn absorb(&mut self, f: &mut Fixture, events: &[(u32, u16, Vec<u8>)]) {
        if self
            .outstanding
            .is_some_and(|callback| count(events, callback, 0) > 0)
        {
            self.dones += 1;
            self.request(f);
        }
    }
}

pub(super) fn render(f: &mut Fixture) -> Vec<(u32, u16, Vec<u8>)> {
    let output = f.state.space.outputs().next().unwrap().clone();
    let scene = f.state.render_placements(&output).unwrap();
    f.state
        .send_window_frames(&output, f.state.start_time.elapsed(), &scene);
    f.dispatch()
}

/// Renders at ~180 Hz for `span`, the client repainting on each callback.
/// Returns the number of renders.
fn run(f: &mut Fixture, painter: &mut Painter, span: Duration) -> usize {
    let end = Instant::now() + span;
    let mut renders = 0;
    while Instant::now() < end {
        std::thread::sleep(TICK);
        let events = f.dispatch();
        painter.absorb(f, &events);
        let events = render(f);
        painter.absorb(f, &events);
        renders += 1;
    }
    renders
}

fn capped_when_unfocused_and_free_when_focused() {
    let (mut f, _) = Fixture::with_window();
    let mut painter = Painter::new(SURFACE);
    painter.request(&mut f);
    f.dispatch();

    // Focused: every render answers the client.
    focus(&mut f);
    let renders = run(&mut f, &mut painter, Duration::from_millis(400));
    assert!(renders > 40, "{renders} renders");
    assert!(
        painter.dones >= renders - 1,
        "focused window got {} callbacks for {renders} renders",
        painter.dones
    );

    // Unfocused: about 30 a second while the output keeps rendering.
    unfocus(&mut f);
    painter.dones = 0;
    let renders = run(&mut f, &mut painter, Duration::from_millis(1000));
    assert!(renders > 100, "{renders} renders");
    assert!(
        (24..=38).contains(&painter.dones),
        "capped window got {} callbacks in a second of {renders} renders",
        painter.dones
    );

    // Gaining focus lifts the cap on the next frame.
    focus(&mut f);
    painter.dones = 0;
    let renders = run(&mut f, &mut painter, Duration::from_millis(300));
    assert!(
        painter.dones >= renders - 1,
        "refocused window got {} callbacks for {renders} renders",
        painter.dones
    );

    // Losing it caps again from then on.
    unfocus(&mut f);
    painter.dones = 0;
    let renders = run(&mut f, &mut painter, Duration::from_millis(500));
    assert!(
        painter.dones < renders / 3,
        "unfocused again, yet {} callbacks for {renders} renders",
        painter.dones
    );
}

#[test]
fn max_fps_caps_unfocused_windows_and_follows_focus() {
    if run_isolated(
        "TIDEWM_FRAME_CAP_RATE_CHILD",
        concat!(
            module_path!(),
            "::max_fps_caps_unfocused_windows_and_follows_focus"
        ),
        &format!("{CONFIG}{RULE}"),
    ) {
        return;
    }
    capped_when_unfocused_and_free_when_focused();
}

fn held_back_request_is_answered_without_a_render() {
    let (mut f, _) = Fixture::with_window();
    unfocus(&mut f);
    let mut painter = Painter::new(SURFACE);

    // The first callback goes out at once and starts the 33 ms slot.
    painter.request(&mut f);
    f.dispatch();
    let events = render(&mut f);
    painter.absorb(&mut f, &events);
    assert_eq!(painter.dones, 1);
    f.dispatch();

    // The next request is held at the next render...
    let events = render(&mut f);
    painter.absorb(&mut f, &events);
    assert_eq!(painter.dones, 1, "answered inside the slot");

    // ...and the output never renders again, yet the timer answers it.
    let started = Instant::now();
    while painter.dones < 2 && started.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(2));
        let events = f.dispatch();
        painter.absorb(&mut f, &events);
    }
    assert_eq!(painter.dones, 2, "a held frame request was never answered");
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "answered after {:?}, far past the 33 ms slot",
        started.elapsed()
    );
}

#[test]
fn max_fps_never_drops_a_held_frame_request() {
    if run_isolated(
        "TIDEWM_FRAME_CAP_TIMER_CHILD",
        concat!(module_path!(), "::max_fps_never_drops_a_held_frame_request"),
        &format!("{CONFIG}{RULE}"),
    ) {
        return;
    }
    held_back_request_is_answered_without_a_render();
}

fn subsurface_callbacks_follow_the_cap() {
    let (mut f, _) = Fixture::with_window();
    unfocus(&mut f);
    let registry = NEXT_ID;
    let sub_compositor = NEXT_ID + 1;
    let child = NEXT_ID + 2;
    let sub_surface = NEXT_ID + 3;
    let globals = f.registry_globals(registry);
    f.bind_global(registry, &globals, "wl_subcompositor", sub_compositor, 1);
    f.request(3, 0, &[child], &[]); // wl_compositor.create_surface
    f.request(sub_compositor, 1, &[sub_surface, child, SURFACE], &[]);
    f.request(sub_surface, 5, &[], &[]); // set_desync
    f.request(SURFACE, 6, &[], &[]); // the parent's commit adopts the child

    // A child with no buffer is unmapped and never gets callbacks.
    let buffer = NEXT_ID + 4;
    f.request(5, 1, &[buffer, u32::MAX, 0, 0, u32::MAX], &[]);
    f.request(child, 1, &[buffer, 0, 0], &[]);
    f.dispatch();

    // One answered round starts the slot, then a request on the child alone.
    let mut painter = Painter::new(child);
    painter.next = NEXT_ID + 5;
    painter.request(&mut f);
    f.dispatch();
    let events = render(&mut f);
    painter.absorb(&mut f, &events);
    assert_eq!(painter.dones, 1, "subsurface callback not answered");
    f.dispatch();
    let events = render(&mut f);
    painter.absorb(&mut f, &events);
    assert_eq!(painter.dones, 1, "subsurface callback escaped the cap");

    let started = Instant::now();
    while painter.dones < 2 && started.elapsed() < Duration::from_millis(500) {
        std::thread::sleep(Duration::from_millis(2));
        let events = f.dispatch();
        painter.absorb(&mut f, &events);
    }
    assert_eq!(painter.dones, 2, "held subsurface request never answered");
}

#[test]
fn max_fps_covers_subsurfaces() {
    if run_isolated(
        "TIDEWM_FRAME_CAP_SUBSURFACE_CHILD",
        concat!(module_path!(), "::max_fps_covers_subsurfaces"),
        &format!("{CONFIG}{RULE}"),
    ) {
        return;
    }
    subsurface_callbacks_follow_the_cap();
}

/// Rewrites the child's config file and reloads it, as a hot reload does.
fn rewrite_config(f: &mut Fixture, text: &str) {
    let path = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap())
        .join("tidewm/config.wave");
    std::fs::write(path, text).unwrap();
    f.state.reload_config();
    f.dispatch();
}

fn hot_reload_applies_to_existing_windows() {
    let (mut f, _) = Fixture::with_window();
    unfocus(&mut f);
    let mut painter = Painter::new(SURFACE);
    painter.request(&mut f);
    f.dispatch();

    // No rule yet: an unfocused window gets every frame.
    let renders = run(&mut f, &mut painter, Duration::from_millis(300));
    assert!(
        painter.dones >= renders - 1,
        "{} of {renders}",
        painter.dones
    );

    // The rule arrives on reload and caps the window already mapped.
    rewrite_config(&mut f, &format!("{CONFIG}{RULE}"));
    painter.dones = 0;
    let renders = run(&mut f, &mut painter, Duration::from_millis(600));
    assert!(
        painter.dones < renders / 3,
        "rule not applied: {} callbacks for {renders} renders",
        painter.dones
    );

    // And leaves again just as live.
    rewrite_config(&mut f, CONFIG);
    painter.dones = 0;
    let renders = run(&mut f, &mut painter, Duration::from_millis(300));
    assert!(
        painter.dones >= renders - 2,
        "{} of {renders}",
        painter.dones
    );
}

#[test]
fn max_fps_hot_reload_reaches_existing_windows() {
    if run_isolated(
        "TIDEWM_FRAME_CAP_RELOAD_CHILD",
        concat!(
            module_path!(),
            "::max_fps_hot_reload_reaches_existing_windows"
        ),
        CONFIG,
    ) {
        return;
    }
    hot_reload_applies_to_existing_windows();
}

#[path = "frame_cap_layer_test.rs"]
mod layer;
