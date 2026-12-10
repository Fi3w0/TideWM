//! A commit that changes nothing on screen (`wl_surface.frame` plus
//! `commit`, the way Firefox's refresh driver ticks) asks no output for a
//! frame. Its callbacks are still answered, once per retrace on the desktop
//! and once per card slot in the live overview, and a commit with new
//! content still redraws.

use super::pointer_fixture::{count, run_isolated, Fixture, NEXT_ID, SURFACE};
use crate::config::OverviewMode;
use smithay::reexports::wayland_server::Resource;
use std::time::{Duration, Instant};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\ngaps = 0\nanimations {\n enabled = false\n}\noverview {\n live = true\n live_fps = 20\n}\n";
/// The fixture's single-pixel buffer.
const BUFFER: u32 = SURFACE + 4;

/// A client that asks for the next frame as soon as one is answered,
/// committing nothing else.
struct Ticker {
    next: u32,
    outstanding: Option<u32>,
    dones: usize,
}

impl Ticker {
    fn new() -> Self {
        Ticker {
            next: NEXT_ID,
            outstanding: None,
            dones: 0,
        }
    }

    /// `wl_surface.frame` and `commit`, with `damage` re-attaching the
    /// buffer over the whole surface first.
    fn request(&mut self, f: &mut Fixture, damage: bool) {
        let callback = self.next;
        self.next += 1;
        if damage {
            f.request(SURFACE, 1, &[BUFFER, 0, 0], &[]);
            f.request(SURFACE, 2, &[0, 0, 1000, 600], &[]);
        }
        f.request(SURFACE, 3, &[callback], &[]);
        f.request(SURFACE, 6, &[], &[]);
        self.outstanding = Some(callback);
    }

    fn absorb(&mut self, f: &mut Fixture, events: &[(u32, u16, Vec<u8>)]) -> bool {
        let answered = self
            .outstanding
            .is_some_and(|callback| count(events, callback, 0) > 0);
        if answered {
            self.dones += 1;
            self.request(f, false);
        }
        answered
    }
}

/// Drives the event loop for `span` with nothing rendering. Returns the
/// callbacks answered; fails if any commit asked the output for a frame.
fn tick_for(f: &mut Fixture, ticker: &mut Ticker, span: Duration) -> usize {
    let output = f.state.space.outputs().next().unwrap().clone();
    let start = ticker.dones;
    let end = Instant::now() + span;
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(1));
        let events = f.dispatch();
        ticker.absorb(f, &events);
        assert!(
            !f.state.take_redraw_requests().includes(&output),
            "a commit that changed nothing asked for a frame"
        );
    }
    ticker.dones - start
}

/// One frame of the output, answering whatever callbacks are queued.
fn render(f: &mut Fixture) {
    let output = f.state.space.outputs().next().unwrap().clone();
    let scene = f.state.render_placements(&output).unwrap();
    f.state
        .send_window_frames(&output, f.state.start_time.elapsed(), &scene);
}

fn frame_only_commits_are_answered_without_frames() {
    let (mut f, _) = Fixture::with_window();
    let output = f.state.space.outputs().next().unwrap().clone();
    f.dispatch();
    render(&mut f);
    f.state.take_redraw_requests();

    // New content: the output draws it.
    let mut ticker = Ticker::new();
    ticker.request(&mut f, true);
    f.dispatch();
    assert!(f.state.take_redraw_requests().includes(&output));
    render(&mut f);
    let events = f.dispatch();
    assert!(
        ticker.absorb(&mut f, &events),
        "the drawn frame answered it"
    );

    // From here on the client only ticks: one callback per retrace of the
    // 60 Hz output, and no frames.
    let dones = tick_for(&mut f, &mut ticker, Duration::from_secs(1));
    assert!(
        (45..=62).contains(&dones),
        "{dones} callbacks in a second on a 60 Hz output"
    );

    // Content again: drawn, even right after the frame-only commits.
    ticker.request(&mut f, true);
    f.dispatch();
    assert!(f.state.take_redraw_requests().includes(&output));
}

#[test]
fn a_commit_that_changes_nothing_asks_for_no_frame() {
    if run_isolated(
        "TIDEWM_FRAME_ONLY_COMMIT_DESKTOP_CHILD",
        concat!(
            module_path!(),
            "::a_commit_that_changes_nothing_asks_for_no_frame"
        ),
        CONFIG,
    ) {
        return;
    }
    frame_only_commits_are_answered_without_frames();
}

fn overview_card_ticks_at_its_slot() {
    let (mut f, _) = Fixture::with_window();
    let output = f.state.space.outputs().next().unwrap().clone();
    f.dispatch();
    // The window stays on workspace 1; the rows open from workspace 2, so
    // its card is paced at `live_fps`.
    f.state.switch_workspace_immediate(&output, 2);
    f.state.open_overview_as(OverviewMode::Rows).unwrap();
    f.state.refresh_space();
    let card = f
        .state
        .render_placements(&output)
        .unwrap()
        .into_iter()
        .find(|placement| {
            placement
                .surface()
                .is_some_and(|s| s.id().protocol_id() == SURFACE)
        })
        .expect("the hidden window is a card");
    assert_eq!(card.frame_throttle, Some(Duration::from_millis(50)));
    render(&mut f);
    f.dispatch();
    f.state.take_redraw_requests();

    // The window's first commit since it mapped has nothing to compare with.
    let mut ticker = Ticker::new();
    ticker.request(&mut f, false);
    f.dispatch();
    assert!(f.state.take_redraw_requests().includes(&output));
    render(&mut f);
    tick_for(&mut f, &mut ticker, Duration::from_millis(200));
    let dones = tick_for(&mut f, &mut ticker, Duration::from_secs(1));
    assert!(
        (15..=21).contains(&dones),
        "{dones} callbacks in a second for a card at live_fps = 20"
    );

    // A card whose window draws something new still redraws.
    ticker.request(&mut f, true);
    f.dispatch();
    assert!(f.state.take_redraw_requests().includes(&output));
}

#[test]
fn a_static_overview_card_asks_for_no_frames() {
    if run_isolated(
        "TIDEWM_FRAME_ONLY_COMMIT_OVERVIEW_CHILD",
        concat!(
            module_path!(),
            "::a_static_overview_card_asks_for_no_frames"
        ),
        CONFIG,
    ) {
        return;
    }
    overview_card_ticks_at_its_slot();
}

/// Starts a ticking client that the desktop answers once per retrace.
fn ticking(f: &mut Fixture) -> Ticker {
    f.dispatch();
    render(f);
    f.state.take_redraw_requests();
    let mut ticker = Ticker::new();
    ticker.request(f, true);
    f.dispatch();
    let output = f.state.space.outputs().next().unwrap().clone();
    assert!(f.state.take_redraw_requests().includes(&output));
    render(f);
    let events = f.dispatch();
    assert!(ticker.absorb(f, &events));
    assert!(tick_for(f, &mut ticker, Duration::from_millis(200)) > 5);
    ticker
}

fn dark_outputs_answer_nothing() {
    let (mut f, _) = Fixture::with_window();
    let output = f.state.space.outputs().next().unwrap().clone();
    let mut ticker = ticking(&mut f);

    // DPMS off: no render answered callbacks before, and the timer does not
    // either, so an idle Firefox does not wake TideWM all night.
    f.state
        .wlr_output_power_management_state
        .set(&output, false);
    tick_for(&mut f, &mut ticker, Duration::from_millis(100));
    assert_eq!(tick_for(&mut f, &mut ticker, Duration::from_millis(300)), 0);
    // Powering on renders a frame, which answers the waiting request.
    f.state.wlr_output_power_management_state.set(&output, true);
    render(&mut f);
    let events = f.dispatch();
    assert!(
        ticker.absorb(&mut f, &events),
        "the first frame answered it"
    );
    assert!(tick_for(&mut f, &mut ticker, Duration::from_millis(300)) > 5);

    // The same while the session is switched away.
    f.state.set_frames_paused(true);
    tick_for(&mut f, &mut ticker, Duration::from_millis(100));
    assert_eq!(tick_for(&mut f, &mut ticker, Duration::from_millis(300)), 0);
    f.state.set_frames_paused(false);
    render(&mut f);
    let events = f.dispatch();
    assert!(
        ticker.absorb(&mut f, &events),
        "the resume frame answered it"
    );
    assert!(tick_for(&mut f, &mut ticker, Duration::from_millis(300)) > 5);
}

#[test]
fn dark_outputs_and_a_paused_session_answer_no_frame_only_commits() {
    if run_isolated(
        "TIDEWM_FRAME_ONLY_COMMIT_DARK_CHILD",
        concat!(
            module_path!(),
            "::dark_outputs_and_a_paused_session_answer_no_frame_only_commits"
        ),
        CONFIG,
    ) {
        return;
    }
    dark_outputs_answer_nothing();
}

fn destroyed_window_leaves_no_entry() {
    let (mut f, _) = Fixture::with_window();
    let surface = f
        .state
        .space
        .elements()
        .next()
        .and_then(|window| window.toplevel().map(|t| t.wl_surface().clone()))
        .unwrap();
    let _ticker = ticking(&mut f);
    assert!(f.state.frame_cap_tracks(&surface));

    // xdg_toplevel, xdg_surface, then wl_surface.destroy.
    f.request(SURFACE + 2, 0, &[], &[]);
    f.request(SURFACE + 1, 0, &[], &[]);
    f.request(SURFACE, 0, &[], &[]);
    f.dispatch();
    assert!(!surface.is_alive());
    assert!(
        !f.state.frame_cap_tracks(&surface),
        "a destroyed window is still tracked by the frame cap"
    );
}

#[test]
fn a_destroyed_window_leaves_no_frame_cap_entry() {
    if run_isolated(
        "TIDEWM_FRAME_ONLY_COMMIT_DESTROY_CHILD",
        concat!(
            module_path!(),
            "::a_destroyed_window_leaves_no_frame_cap_entry"
        ),
        CONFIG,
    ) {
        return;
    }
    destroyed_window_leaves_no_entry();
}
