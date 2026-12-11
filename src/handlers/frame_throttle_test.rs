//! A placement's `frame_throttle` over the real protocol: a client that
//! paints on every frame callback gets about one callback per throttle
//! interval while the output renders much faster, a held-back request is
//! answered later without any render, and an unthrottled placement is
//! untouched.

use super::pointer_fixture::{count, run_isolated, Fixture, NEXT_ID, SURFACE};
use std::time::{Duration, Instant};

const CONFIG: &str =
    "engine = classic\nwelcome_hint = false\ngaps = 0\nanimations {\n enabled = false\n}\n";
/// About a 180 Hz output.
const TICK: Duration = Duration::from_micros(5555);
const THROTTLE: Duration = Duration::from_millis(100);

/// A client that paints on every frame callback: one request outstanding,
/// the next one made as soon as the previous is answered.
struct Painter {
    next: u32,
    outstanding: Option<u32>,
    dones: usize,
}

impl Painter {
    fn new() -> Self {
        Painter {
            next: NEXT_ID,
            outstanding: None,
            dones: 0,
        }
    }

    /// `wl_surface.frame` plus `commit`, written but not yet dispatched.
    fn request(&mut self, f: &mut Fixture) {
        let callback = self.next;
        self.next += 1;
        f.request(SURFACE, 3, &[callback], &[]);
        f.request(SURFACE, 6, &[], &[]);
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

/// One render of the output's scene with every placement throttled to
/// `throttle`, then the callbacks.
fn render(f: &mut Fixture, throttle: Option<Duration>) -> Vec<(u32, u16, Vec<u8>)> {
    let output = f.state.space.outputs().next().unwrap().clone();
    let scene: Vec<_> = f
        .state
        .render_placements(&output)
        .unwrap()
        .into_iter()
        .map(|placement| placement.with_frame_throttle(throttle))
        .collect();
    f.state
        .send_window_frames(&output, f.state.start_time.elapsed(), &scene);
    f.dispatch()
}

/// Renders at ~180 Hz for `span`. Returns the number of renders.
fn run(
    f: &mut Fixture,
    painter: &mut Painter,
    throttle: Option<Duration>,
    span: Duration,
) -> usize {
    let end = Instant::now() + span;
    let mut renders = 0;
    while Instant::now() < end {
        std::thread::sleep(TICK);
        let events = f.dispatch();
        painter.absorb(f, &events);
        let events = render(f, throttle);
        painter.absorb(f, &events);
        renders += 1;
    }
    renders
}

fn throttled_window_gets_one_callback_per_interval() {
    let (mut f, _) = Fixture::with_window();
    let mut painter = Painter::new();
    painter.request(&mut f);
    f.dispatch();

    // No throttle: every render answers the client.
    let renders = run(&mut f, &mut painter, None, Duration::from_millis(300));
    assert!(renders > 30, "{renders} renders");
    assert!(
        painter.dones >= renders - 1,
        "unthrottled window got {} callbacks for {renders} renders",
        painter.dones
    );

    // 100 ms: about ten a second while the output keeps rendering.
    painter.dones = 0;
    let renders = run(&mut f, &mut painter, Some(THROTTLE), Duration::from_secs(1));
    assert!(renders > 100, "{renders} renders");
    assert!(
        (8..=12).contains(&painter.dones),
        "throttled window got {} callbacks in a second of {renders} renders",
        painter.dones
    );
}

#[test]
fn frame_throttle_paces_a_window_to_its_interval() {
    if run_isolated(
        "TIDEWM_FRAME_THROTTLE_RATE_CHILD",
        concat!(
            module_path!(),
            "::frame_throttle_paces_a_window_to_its_interval"
        ),
        CONFIG,
    ) {
        return;
    }
    throttled_window_gets_one_callback_per_interval();
}

fn held_back_request_is_answered_without_a_render() {
    let (mut f, _) = Fixture::with_window();
    let mut painter = Painter::new();

    // The first callback goes out at once and starts the slot.
    painter.request(&mut f);
    f.dispatch();
    let events = render(&mut f, Some(THROTTLE));
    painter.absorb(&mut f, &events);
    assert_eq!(painter.dones, 1);
    f.dispatch();

    // The next request is held at the next render...
    let events = render(&mut f, Some(THROTTLE));
    painter.absorb(&mut f, &events);
    assert_eq!(painter.dones, 1, "answered inside the slot");

    // ...and the output never renders again, yet the timer answers it.
    let started = Instant::now();
    while painter.dones < 2 && started.elapsed() < Duration::from_secs(1) {
        std::thread::sleep(Duration::from_millis(2));
        let events = f.dispatch();
        painter.absorb(&mut f, &events);
    }
    assert_eq!(painter.dones, 2, "a held frame request was never answered");
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "answered after {:?}, far past the 100 ms slot",
        started.elapsed()
    );
}

#[test]
fn frame_throttle_never_drops_a_held_frame_request() {
    if run_isolated(
        "TIDEWM_FRAME_THROTTLE_TIMER_CHILD",
        concat!(
            module_path!(),
            "::frame_throttle_never_drops_a_held_frame_request"
        ),
        CONFIG,
    ) {
        return;
    }
    held_back_request_is_answered_without_a_render();
}
