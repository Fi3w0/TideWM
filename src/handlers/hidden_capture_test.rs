//! Window capture of hidden windows: resolving the owner output when a window
//! is off-screen, waking its frame callbacks per capture, leaving visible
//! windows to the normal render path, and keeping `block_capture` windows
//! silent.

use super::{action, populate};
use crate::handlers::{
    pointer_fixture::{count, run_isolated, Fixture, NEXT_ID},
    workspace_actions_test::add_window_with_app_id,
};
use smithay::{
    output::Output,
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
};
use std::time::{Duration, Instant};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
gaps = 0\nanimations {\n enabled = false\n}\n";
/// About a 180 Hz output.
const TICK: Duration = Duration::from_micros(5555);
/// About a 30 fps window cast.
const CAPTURE_INTERVAL: Duration = Duration::from_millis(33);

fn isolated(child: &str, name: &str, config: &str) -> bool {
    run_isolated(child, &format!("{}::{name}", module_path!()), config)
}

/// A client that repaints on every frame callback: one request outstanding,
/// the next one made as soon as the previous is answered.
struct Painter {
    surface: u32,
    outstanding: Option<u32>,
    dones: usize,
}

impl Painter {
    fn new(surface: &WlSurface) -> Self {
        Painter {
            surface: surface.id().protocol_id(),
            outstanding: None,
            dones: 0,
        }
    }

    fn request(&mut self, f: &mut Fixture, next: &mut u32) -> u32 {
        let callback = *next;
        *next += 1;
        f.request(self.surface, 3, &[callback], &[]);
        f.request(self.surface, 6, &[], &[]);
        self.outstanding = Some(callback);
        callback
    }

    fn absorb(&mut self, f: &mut Fixture, events: &[(u32, u16, Vec<u8>)], next: &mut u32) {
        if self
            .outstanding
            .is_some_and(|callback| count(events, callback, 0) > 0)
        {
            self.dones += 1;
            self.request(f, next);
        }
    }
}

/// One output render at the scene the backends would draw, then the frame
/// callbacks.
fn render(f: &mut Fixture) -> Vec<(u32, u16, Vec<u8>)> {
    let output = f.state.space.outputs().next().unwrap().clone();
    let scene = f.state.render_placements(&output).unwrap();
    f.state
        .send_window_frames(&output, f.state.start_time.elapsed(), &scene);
    f.dispatch()
}

/// Renders at ~180 Hz for `span`, optionally polling a hidden window capture
/// at ~30 fps. Returns the number of renders.
fn run(
    f: &mut Fixture,
    painters: &mut [&mut Painter],
    next: &mut u32,
    span: Duration,
    capture: Option<(&WlSurface, &Output)>,
) -> usize {
    let end = Instant::now() + span;
    let mut next_capture = Instant::now();
    let mut renders = 0;
    while Instant::now() < end {
        std::thread::sleep(TICK);
        let events = f.dispatch();
        for painter in painters.iter_mut() {
            painter.absorb(f, &events, next);
        }
        let events = render(f);
        for painter in painters.iter_mut() {
            painter.absorb(f, &events, next);
        }
        renders += 1;
        if let Some((surface, output)) = capture {
            if Instant::now() >= next_capture {
                next_capture += CAPTURE_INTERVAL;
                f.state.send_hidden_capture_frame(surface, output);
                let events = f.dispatch();
                for painter in painters.iter_mut() {
                    painter.absorb(f, &events, next);
                }
            }
        }
    }
    renders
}

#[test]
fn hidden_window_resolves_an_output_for_capture() {
    if isolated(
        "TIDEWM_HIDDEN_CAPTURE_OUTPUT_CHILD",
        "hidden_window_resolves_an_output_for_capture",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    let output = f.state.space.outputs().next().unwrap().clone();

    assert!(f.state.rendered_output_for_surface(&windows[2]).is_none());
    for surface in [&windows[0], &windows[2]] {
        assert_eq!(
            f.state.capture_output_for_screencast(surface),
            Some(output.clone())
        );
        let (target_output, size) = f
            .state
            .window_capture_target(surface)
            .expect("window capture target resolves");
        assert_eq!(target_output, output);
        assert!(size.w > 0 && size.h > 0, "empty capture size: {size:?}");
    }
}

#[test]
fn hidden_window_gets_frame_callbacks_only_while_captured() {
    if isolated(
        "TIDEWM_HIDDEN_CAPTURE_PACE_CHILD",
        "hidden_window_gets_frame_callbacks_only_while_captured",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    let output = f.state.space.outputs().next().unwrap().clone();
    let mut next = NEXT_ID + 15;
    let mut shown = Painter::new(&windows[0]);
    let mut hidden = Painter::new(&windows[2]);
    shown.request(&mut f, &mut next);
    hidden.request(&mut f, &mut next);
    f.dispatch();

    // No capture: the hidden window is not drawn and gets no callbacks.
    let renders = run(
        &mut f,
        &mut [&mut shown, &mut hidden],
        &mut next,
        Duration::from_millis(300),
        None,
    );
    assert!(renders > 30, "{renders} renders");
    assert_eq!(hidden.dones, 0, "hidden window got frames without capture");

    // Capturing at ~30 fps wakes the hidden window at least at that rate, and
    // at most once per render like a visible one, while leaving the visible
    // window on its normal per-render cadence.
    shown.dones = 0;
    hidden.dones = 0;
    let renders = run(
        &mut f,
        &mut [&mut shown, &mut hidden],
        &mut next,
        Duration::from_secs(1),
        Some((&windows[2], &output)),
    );
    assert!(renders > 100, "{renders} renders");
    assert!(
        (20..=renders).contains(&hidden.dones),
        "hidden window got {} callbacks in a second of {renders} renders",
        hidden.dones
    );
    assert!(
        shown.dones <= renders,
        "visible window got {} callbacks for {renders} renders",
        shown.dones
    );

    // Stopping capture lets any in-flight callback and the short linger
    // after the last capture land, then the window falls silent again.
    run(
        &mut f,
        &mut [&mut shown, &mut hidden],
        &mut next,
        Duration::from_millis(400),
        None,
    );
    hidden.dones = 0;
    run(
        &mut f,
        &mut [&mut shown, &mut hidden],
        &mut next,
        Duration::from_millis(400),
        None,
    );
    assert_eq!(hidden.dones, 0, "frames kept arriving after capture ended");
}

#[test]
fn a_window_the_output_draws_is_left_to_the_normal_frame_path() {
    if isolated(
        "TIDEWM_HIDDEN_CAPTURE_VISIBLE_CHILD",
        "a_window_the_output_draws_is_left_to_the_normal_frame_path",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    let output = f.state.space.outputs().next().unwrap().clone();
    let mut next = NEXT_ID + 15;
    let mut shown = Painter::new(&windows[0]);
    let callback = shown.request(&mut f, &mut next);
    f.dispatch();

    for _ in 0..10 {
        f.state.send_hidden_capture_frame(&windows[0], &output);
        let events = f.dispatch();
        assert_eq!(
            count(&events, callback, 0),
            0,
            "visible window was answered by the hidden-capture path"
        );
    }

    // Confirm the request was genuinely queued and answered by normal render.
    let events = render(&mut f);
    assert_eq!(count(&events, callback, 0), 1);
}

#[test]
fn block_capture_window_is_not_woken() {
    let config = format!("{CONFIG}rule {{\n app_id = \"blocked\"\n block_capture = true\n}}\n");
    if isolated(
        "TIDEWM_HIDDEN_CAPTURE_BLOCKED_CHILD",
        "block_capture_window_is_not_woken",
        &config,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    action(&mut f, "workspace:2");
    let blocked = add_window_with_app_id(&mut f, 0, Some("blocked"));
    let allowed = add_window_with_app_id(&mut f, 1, Some("allowed"));
    action(&mut f, "workspace:1");

    assert!(f.state.resolve_window_rules_for(&blocked).block_capture);
    assert!(!f.state.resolve_window_rules_for(&allowed).block_capture);

    let output = f.state.space.outputs().next().unwrap().clone();
    let mut next = NEXT_ID + 10;
    let mut blocked_painter = Painter::new(&blocked);
    let mut allowed_painter = Painter::new(&allowed);
    let blocked_cb = blocked_painter.request(&mut f, &mut next);
    let allowed_cb = allowed_painter.request(&mut f, &mut next);
    f.dispatch();

    for _ in 0..10 {
        f.state.send_hidden_capture_frame(&blocked, &output);
        let events = f.dispatch();
        assert_eq!(
            count(&events, blocked_cb, 0),
            0,
            "block_capture window was woken by capture"
        );
    }

    f.state.send_hidden_capture_frame(&allowed, &output);
    let events = f.dispatch();
    assert_eq!(
        count(&events, allowed_cb, 0),
        1,
        "non-blocked hidden window was not woken by capture"
    );
}

#[cfg(feature = "screencast")]
#[test]
fn a_screencast_frame_request_for_a_hidden_window_wakes_it() {
    if isolated(
        "TIDEWM_HIDDEN_CAPTURE_QUEUE_CHILD",
        "a_screencast_frame_request_for_a_hidden_window_wakes_it",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    let hidden = windows[2].clone();
    let output = f
        .state
        .capture_output_for_screencast(&hidden)
        .expect("hidden window resolves an output");
    let mut next = NEXT_ID + 15;
    let mut painter = Painter::new(&hidden);
    let callback = painter.request(&mut f, &mut next);
    f.dispatch();

    let target = crate::screencast::FrameTarget::new(crate::screencast::CursorMode::Hidden);
    f.state
        .queue_window_screencast_frame(output, hidden, target);
    let events = f.dispatch();
    assert_eq!(
        count(&events, callback, 0),
        1,
        "queued screencast frame did not answer the hidden window's callback"
    );
    f.state.pending_captures.clear();
}

#[test]
fn a_captured_hidden_window_is_answered_between_captures_and_released_after() {
    if isolated(
        "TIDEWM_HIDDEN_CAPTURE_TIMER_CHILD",
        "a_captured_hidden_window_is_answered_between_captures_and_released_after",
        CONFIG,
    ) {
        return;
    }
    use smithay::reexports::calloop::timer::TimeoutAction;
    let (mut f, _) = Fixture::with_window();
    let windows = populate(&mut f);
    let output = f.state.space.outputs().next().unwrap().clone();
    let mut next = NEXT_ID + 15;
    let mut hidden = Painter::new(&windows[2]);
    hidden.request(&mut f, &mut next);
    f.dispatch();

    // One capture starts the answers; the timer then answers the window on
    // its own, without another capture.
    f.state.send_hidden_capture_frame(&windows[2], &output);
    let events = f.dispatch();
    hidden.absorb(&mut f, &events, &mut next);
    let first = hidden.dones;
    assert_eq!(first, 1);
    let mut now = Instant::now();
    for _ in 0..5 {
        now += Duration::from_millis(20);
        let action = f.state.hidden_cast_tick(now);
        assert!(matches!(action, TimeoutAction::ToDuration(_)));
        let events = f.dispatch();
        hidden.absorb(&mut f, &events, &mut next);
        // The client's next request reaches the compositor.
        f.dispatch();
    }
    assert!(
        hidden.dones >= first + 4,
        "timer answered {} frame requests",
        hidden.dones - first
    );

    // No capture for longer than the linger: the window is let go.
    now += Duration::from_secs(1);
    assert!(matches!(f.state.hidden_cast_tick(now), TimeoutAction::Drop));
    let before = hidden.dones;
    now += Duration::from_millis(20);
    f.state.hidden_cast_tick(now);
    let events = f.dispatch();
    hidden.absorb(&mut f, &events, &mut next);
    assert_eq!(hidden.dones, before, "an idle hidden window was woken");
}

#[test]
fn a_block_capture_window_never_enters_the_hidden_cast_timer() {
    let config = format!("{CONFIG}rule {{\n app_id = \"blocked\"\n block_capture = true\n}}\n");
    if isolated(
        "TIDEWM_HIDDEN_CAPTURE_TIMER_BLOCKED_CHILD",
        "a_block_capture_window_never_enters_the_hidden_cast_timer",
        &config,
    ) {
        return;
    }
    use smithay::reexports::calloop::timer::TimeoutAction;
    let (mut f, _) = Fixture::with_window();
    action(&mut f, "workspace:2");
    let blocked = add_window_with_app_id(&mut f, 0, Some("blocked"));
    let _allowed = add_window_with_app_id(&mut f, 1, Some("allowed"));
    action(&mut f, "workspace:1");
    let output = f.state.space.outputs().next().unwrap().clone();
    let mut next = NEXT_ID + 10;
    let mut painter = Painter::new(&blocked);
    painter.request(&mut f, &mut next);
    f.dispatch();

    f.state.send_hidden_capture_frame(&blocked, &output);
    assert!(matches!(
        f.state
            .hidden_cast_tick(Instant::now() + Duration::from_millis(20)),
        TimeoutAction::Drop
    ));
    let events = f.dispatch();
    painter.absorb(&mut f, &events, &mut next);
    assert_eq!(painter.dones, 0, "a block_capture window was answered");
}

/// Captures a hidden window until its client paints, within a quarter of a
/// second (the answers are throttled to the output's refresh).
fn wake(
    f: &mut Fixture,
    painter: &mut Painter,
    window: &WlSurface,
    output: &Output,
    next: &mut u32,
) {
    let before = painter.dones;
    let end = Instant::now() + Duration::from_millis(250);
    while painter.dones == before && Instant::now() < end {
        std::thread::sleep(TICK);
        f.state.send_hidden_capture_frame(window, output);
        let events = f.dispatch();
        painter.absorb(f, &events, next);
    }
}

/// Rewrites the child's config file and reloads it, as a hot reload does.
fn rewrite_config(f: &mut Fixture, text: &str) -> Vec<(u32, u16, Vec<u8>)> {
    let path = std::path::PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap())
        .join("tidewm/config.wave");
    std::fs::write(path, text).unwrap();
    f.state.reload_config();
    f.dispatch()
}

/// A `block_capture` rule added or removed by a live reload decides the very
/// next capture of a window that is already mapped and already being read:
/// the window capture render and the hidden-window wake both resolve the rule
/// per request, never from a flag kept since the window mapped.
#[test]
fn block_capture_follows_a_live_reload_for_a_mapped_window() {
    if isolated(
        "TIDEWM_HIDDEN_CAPTURE_RELOAD_CHILD",
        "block_capture_follows_a_live_reload_for_a_mapped_window",
        CONFIG,
    ) {
        return;
    }
    let (mut f, _) = Fixture::with_window();
    action(&mut f, "workspace:2");
    let window = add_window_with_app_id(&mut f, 0, Some("casttest"));
    action(&mut f, "workspace:1");
    let toplevel = window.id().protocol_id() + 2;
    f.request(
        toplevel,
        2,
        &[],
        &crate::handlers::pointer_fixture::string("casttest (Claude)"),
    ); // xdg_toplevel.set_title
    f.request(window.id().protocol_id(), 6, &[], &[]);
    f.dispatch();
    let output = f.state.space.outputs().next().unwrap().clone();
    let mut next = NEXT_ID + 5;
    let mut painter = Painter::new(&window);
    painter.request(&mut f, &mut next);
    f.dispatch();

    // Hidden on workspace 2 and read by a cast: answered, not blocked.
    assert!(!f.state.resolve_window_rules_for(&window).block_capture);
    f.state.send_hidden_capture_frame(&window, &output);
    let events = f.dispatch();
    painter.absorb(&mut f, &events, &mut next);
    assert_eq!(painter.dones, 1, "the unblocked window was not answered");
    wake(&mut f, &mut painter, &window, &output, &mut next);
    assert_eq!(
        painter.dones, 2,
        "the unblocked window stopped being answered"
    );

    let rule = "rule { title = \"casttest (Claude)\" block_capture = true }\n";
    let events = rewrite_config(&mut f, &format!("{CONFIG}{rule}"));
    painter.absorb(&mut f, &events, &mut next);
    let answered = painter.dones;
    assert!(
        f.state.resolve_window_rules_for(&window).block_capture,
        "a reload that adds the rule did not block the mapped window"
    );
    for _ in 0..5 {
        f.state.send_hidden_capture_frame(&window, &output);
        let events = f.dispatch();
        painter.absorb(&mut f, &events, &mut next);
    }
    assert_eq!(painter.dones, answered, "a blocked window was answered");

    let events = rewrite_config(&mut f, CONFIG);
    painter.absorb(&mut f, &events, &mut next);
    let answered = painter.dones;
    assert!(
        !f.state.resolve_window_rules_for(&window).block_capture,
        "a reload that removes the rule left the window blocked"
    );
    wake(&mut f, &mut painter, &window, &output, &mut next);
    assert!(
        painter.dones > answered,
        "the unblocked window was not answered"
    );
}
