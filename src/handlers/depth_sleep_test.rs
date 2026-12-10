//! Depth sleep over the real protocol: a sleeping window is told it is
//! `suspended` and gets no frame callbacks from rendering, only the rare
//! throttled one; waking clears both. Busy clients never sleep, the waking
//! click never reaches the app, and `wake = hover` wakes on motion.

use super::pointer_fixture::{
    count, run_isolated, Fixture, TestButton, TestMotion, TestMouse, BTN_LEFT, NEXT_ID, SURFACE,
    WL_POINTER, WL_POINTER_BUTTON, WL_POINTER_MOTION,
};
use smithay::{
    backend::input::{ButtonState, InputEvent},
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::SERIAL_COUNTER,
    wayland::idle_inhibit::IdleInhibitHandler,
};
use std::time::Duration;

const TOPLEVEL: u32 = SURFACE + 2;
const SUSPENDED: u32 = 9;
const WL_POINTER_ENTER: u16 = 0;

/// Past the 100ms gate on the Depth tick.
fn tick(f: &mut Fixture) {
    std::thread::sleep(Duration::from_millis(110));
    f.state.update_window_depths();
}

fn window_surface(f: &Fixture) -> WlSurface {
    let window = f.state.space.elements().next().unwrap();
    window.toplevel().unwrap().wl_surface().clone()
}

/// Requests one `wl_surface.frame` callback and commits.
fn request_frame(f: &mut Fixture, next: &mut u32) -> u32 {
    let callback = *next;
    *next += 1;
    f.request(SURFACE, 3, &[callback], &[]);
    f.request(SURFACE, 6, &[], &[]);
    f.dispatch();
    callback
}

fn render(f: &mut Fixture) -> Vec<(u32, u16, Vec<u8>)> {
    let output = f.state.space.outputs().next().unwrap().clone();
    let scene = f.state.render_placements(&output).unwrap();
    f.state
        .send_window_frames(&output, f.state.start_time.elapsed(), &scene);
    f.dispatch()
}

/// The state array of every `xdg_toplevel.configure` in `events`.
fn configured_states(events: &[(u32, u16, Vec<u8>)]) -> Vec<Vec<u32>> {
    events
        .iter()
        .filter(|(object, opcode, _)| (*object, *opcode) == (TOPLEVEL, 0))
        .map(|(_, _, body)| {
            let len = u32::from_ne_bytes(body[8..12].try_into().unwrap()) as usize;
            body[12..12 + len]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|word| u32::from_ne_bytes(*word))
                .collect()
        })
        .collect()
}

fn unfocus(f: &mut Fixture) {
    f.state
        .focus_window_from_pointer(None, SERIAL_COUNTER.next_serial());
    f.dispatch();
}

fn click(f: &mut Fixture) -> Vec<(u32, u16, Vec<u8>)> {
    let mut events = Vec::new();
    for state in [ButtonState::Pressed, ButtonState::Released] {
        f.state
            .process_input_event(InputEvent::<TestMouse>::PointerButton {
                event: TestButton(BTN_LEFT, state),
            });
        events.extend(f.dispatch());
    }
    events
}

fn pointer_into_window(
    f: &mut Fixture,
    location: smithay::utils::Point<i32, smithay::utils::Logical>,
) -> Vec<(u32, u16, Vec<u8>)> {
    let start = f.state.seat.get_pointer().unwrap().current_location();
    let target = (location.x as f64 + 300.0, location.y as f64 + 200.0);
    f.state
        .process_input_event(InputEvent::<TestMouse>::PointerMotion {
            event: TestMotion(target.0 - start.x, target.1 - start.y),
        });
    f.dispatch()
}

fn sleeping_window_is_suspended_throttled_and_click_wakes_it() {
    let (mut f, location) = Fixture::with_window_xdg(6);
    let surface = window_surface(&f);
    let mut next = NEXT_ID;

    // Awake: every rendered frame answers the callback.
    let callback = request_frame(&mut f, &mut next);
    assert_eq!(count(&render(&mut f), callback, 0), 1);

    // Unfocused past `after`: asleep and told so.
    unfocus(&mut f);
    tick(&mut f);
    assert!(f.state.depth_asleep(&surface));
    let states = configured_states(&f.dispatch());
    assert!(
        states.last().is_some_and(|s| s.contains(&SUSPENDED)),
        "no suspended configure: {states:?}"
    );

    // Asleep: rendering sends nothing, the tick at most one per second.
    let callback = request_frame(&mut f, &mut next);
    assert_eq!(count(&render(&mut f), callback, 0), 0);
    tick(&mut f);
    assert_eq!(
        count(&f.dispatch(), callback, 0),
        0,
        "trickle not throttled"
    );
    std::thread::sleep(Duration::from_millis(1000));
    tick(&mut f);
    assert_eq!(
        count(&f.dispatch(), callback, 0),
        1,
        "a blocked client must still get its rare callback"
    );

    // Hover focus and pointer enter/motion leave the sleeping window alone
    // under `wake = click`.
    let hover_events = pointer_into_window(&mut f, location);
    assert!(f.state.depth_asleep(&surface));
    assert_eq!(f.state.focused_window_surface(), None);
    assert_eq!(count(&hover_events, WL_POINTER, WL_POINTER_ENTER), 0);
    assert_eq!(count(&hover_events, WL_POINTER, WL_POINTER_MOTION), 0);

    // The waking click is swallowed, press and release alike.
    let events = click(&mut f);
    assert_eq!(
        count(&events, WL_POINTER, WL_POINTER_BUTTON),
        0,
        "{events:?}"
    );
    assert!(!f.state.depth_asleep(&surface));
    assert_eq!(f.state.focused_window_surface(), Some(surface.clone()));
    let states = configured_states(&events);
    assert!(
        states.last().is_some_and(|s| !s.contains(&SUSPENDED)),
        "suspended not cleared: {states:?}"
    );

    // Awake again: clicks and callbacks flow normally.
    assert_eq!(count(&click(&mut f), WL_POINTER, WL_POINTER_BUTTON), 2);
    let callback = request_frame(&mut f, &mut next);
    assert_eq!(count(&render(&mut f), callback, 0), 1);

    // Sleep again, then keyboard focus wakes it even under `wake = click`.
    unfocus(&mut f);
    tick(&mut f);
    assert!(f.state.depth_asleep(&surface));
    let states = configured_states(&f.dispatch());
    assert!(states.last().is_some_and(|s| s.contains(&SUSPENDED)));
    f.state
        .focus_window(Some(surface.clone()), SERIAL_COUNTER.next_serial());
    assert!(!f.state.depth_asleep(&surface));
    let states = configured_states(&f.dispatch());
    assert!(
        states.last().is_some_and(|s| !s.contains(&SUSPENDED)),
        "keyboard wake must clear suspended: {states:?}"
    );
}

#[test]
fn depth_sleep_suspends_throttles_and_click_wakes() {
    if run_isolated(
        "TIDEWM_DEPTH_SLEEP_CLICK_CHILD",
        concat!(
            module_path!(),
            "::depth_sleep_suspends_throttles_and_click_wakes"
        ),
        &format!("{CONFIG}depth {{\n enabled = true\n after = 0\n look = color\n}}\n"),
    ) {
        return;
    }
    sleeping_window_is_suspended_throttled_and_click_wakes_it();
}

fn hover_wakes_a_sleeping_window() {
    let (mut f, location) = Fixture::with_window_xdg(6);
    let surface = window_surface(&f);
    unfocus(&mut f);
    tick(&mut f);
    assert!(f.state.depth_asleep(&surface));
    pointer_into_window(&mut f, location);
    assert!(!f.state.depth_asleep(&surface));
}

#[test]
fn depth_hover_wake_wakes_on_motion() {
    if run_isolated(
        "TIDEWM_DEPTH_SLEEP_HOVER_CHILD",
        concat!(module_path!(), "::depth_hover_wake_wakes_on_motion"),
        &format!("{CONFIG}depth {{\n enabled = true\n after = 0\n wake = hover\n}}\n"),
    ) {
        return;
    }
    hover_wakes_a_sleeping_window();
}

/// A named busy signal and how to switch it on or off.
type BusySignal = (&'static str, fn(&mut Fixture, &WlSurface, bool));

fn busy_windows_never_sleep() {
    let (mut f, _) = Fixture::with_window_xdg(6);
    let surface = window_surface(&f);

    // Each busy signal alone keeps the unfocused window awake.
    let signals: [BusySignal; 4] = [
        ("idle inhibitor", |f, surface, on| {
            if on {
                f.state.inhibit(surface.clone());
            } else {
                f.state.uninhibit(surface.clone());
            }
        }),
        ("capture target", |f, surface, on| {
            if on {
                f.state.note_depth_capture(surface);
            } else {
                f.state.render.windows.depth_captured.clear();
            }
        }),
        ("fullscreen", |f, surface, on| {
            if on {
                f.state.toggle_fullscreen(surface.clone());
                assert!(f.state.fullscreen.contains_key(surface));
            } else {
                f.state.toggle_fullscreen(surface.clone());
            }
        }),
        ("audio stream", |f, _, on| {
            let pid = std::process::id() as i32;
            let chains = if on {
                vec![vec![pid + 1_000_000, pid]]
            } else {
                Vec::new()
            };
            f.state.render.windows.depth_media.set_chains(chains);
        }),
    ];
    for (name, set) in signals {
        // Fullscreen applies to the focused window, then focus leaves.
        f.state
            .focus_window_from_pointer(Some(surface.clone()), SERIAL_COUNTER.next_serial());
        set(&mut f, &surface, true);
        f.dispatch();
        unfocus(&mut f);
        tick(&mut f);
        assert!(!f.state.depth_asleep(&surface), "{name}: busy window slept");
        f.state
            .focus_window_from_pointer(Some(surface.clone()), SERIAL_COUNTER.next_serial());
        set(&mut f, &surface, false);
        f.dispatch();
        unfocus(&mut f);
        tick(&mut f);
        assert!(
            f.state.depth_asleep(&surface),
            "{name}: idle window stayed awake"
        );
    }
}

#[test]
fn depth_never_sleeps_busy_windows() {
    if run_isolated(
        "TIDEWM_DEPTH_SLEEP_BUSY_CHILD",
        concat!(module_path!(), "::depth_never_sleeps_busy_windows"),
        &format!("{CONFIG}depth {{\n enabled = true\n after = 0\n}}\n"),
    ) {
        return;
    }
    busy_windows_never_sleep();
}

/// Maps a second toplevel at ids `id..id + 5` (surface, xdg_surface,
/// toplevel, viewport, buffer) whose `xdg_toplevel.set_parent` is the
/// fixture's window, the way a toolkit opens a modal dialog.
fn map_dialog(f: &mut Fixture, id: u32) -> WlSurface {
    f.request(3, 0, &[id], &[]);
    f.request(4, 2, &[id + 1, id], &[]);
    f.request(id + 1, 1, &[id + 2], &[]);
    f.request(id + 2, 1, &[TOPLEVEL], &[]); // set_parent
    f.request(6, 1, &[id + 3, id], &[]);
    f.request(id + 3, 2, &[300, 200], &[]);
    f.request(id, 6, &[], &[]);
    let serial = f
        .dispatch()
        .into_iter()
        .find_map(|(object, opcode, body)| {
            (object == id + 1 && opcode == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();
    f.request(id + 1, 4, &[serial], &[]);
    f.request(5, 1, &[id + 4, u32::MAX, 0, 0, u32::MAX], &[]);
    f.request(id, 1, &[id + 4, 0, 0], &[]);
    f.request(id, 6, &[], &[]);
    f.dispatch();
    f.state
        .space
        .elements()
        .filter_map(|window| window.toplevel().map(|t| t.wl_surface().clone()))
        .find(|surface| surface.id().protocol_id() == id)
        .unwrap()
}

/// A modal dialog holding focus keeps its parent awake; with focus gone
/// both sleep.
fn focused_dialog_keeps_its_parent_awake() {
    let (mut f, _) = Fixture::with_window_xdg(6);
    let parent = window_surface(&f);
    let dialog = map_dialog(&mut f, NEXT_ID);
    assert_eq!(f.state.dialog_parent(&dialog), Some(parent.clone()));

    f.state
        .focus_window(Some(dialog.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    tick(&mut f);
    assert!(!f.state.depth_asleep(&dialog), "focused dialog slept");
    assert!(
        !f.state.depth_asleep(&parent),
        "parent of the focused dialog slept"
    );

    unfocus(&mut f);
    tick(&mut f);
    assert!(
        f.state.depth_asleep(&dialog),
        "unfocused dialog stayed awake"
    );
    assert!(
        f.state.depth_asleep(&parent),
        "unfocused parent stayed awake"
    );
}

#[test]
fn depth_keeps_the_parent_of_a_focused_dialog_awake() {
    if run_isolated(
        "TIDEWM_DEPTH_SLEEP_DIALOG_CHILD",
        concat!(
            module_path!(),
            "::depth_keeps_the_parent_of_a_focused_dialog_awake"
        ),
        &format!("{CONFIG}depth {{\n enabled = true\n after = 0\n}}\n"),
    ) {
        return;
    }
    focused_dialog_keeps_its_parent_awake();
}

fn rule_depth_false_exempts_window() {
    let (mut f, _) = Fixture::with_window_xdg(6);
    let surface = window_surface(&f);
    // xdg_toplevel.set_app_id("game")
    f.request(TOPLEVEL, 3, &[5], b"game\0\0\0\0");
    f.dispatch();
    unfocus(&mut f);
    tick(&mut f);
    assert!(!f.state.depth_asleep(&surface));
}

#[test]
fn depth_rule_false_keeps_window_awake() {
    if run_isolated(
        "TIDEWM_DEPTH_SLEEP_RULE_CHILD",
        concat!(module_path!(), "::depth_rule_false_keeps_window_awake"),
        &format!(
            "{CONFIG}depth {{\n enabled = true\n after = 0\n}}\nrule {{\n app_id = \"game\"\n depth = false\n}}\n"
        ),
    ) {
        return;
    }
    rule_depth_false_exempts_window();
}

fn dim_throttles_without_suspending_and_last_frame_suspends() {
    let (mut f, _) = Fixture::with_window_xdg(6);
    let surface = window_surface(&f);
    let mut next = NEXT_ID;

    // Default look (`dim`): asleep and frame-throttled, without `suspended`.
    unfocus(&mut f);
    tick(&mut f);
    assert!(f.state.depth_asleep(&surface));
    let states = configured_states(&f.dispatch());
    assert!(
        states.iter().all(|s| !s.contains(&SUSPENDED)),
        "light look must not suspend: {states:?}"
    );
    let callback = request_frame(&mut f, &mut next);
    assert_eq!(count(&render(&mut f), callback, 0), 0);

    // Switching live to `last-frame` sends `suspended` to the sleeping window.
    let mut next_cfg = f.state.config.depth.clone();
    next_cfg.look = Some(crate::config::DepthLook::LastFrame);
    f.state.apply_depth_settings(next_cfg, false);
    let states = configured_states(&f.dispatch());
    assert!(
        states.last().is_some_and(|s| s.contains(&SUSPENDED)),
        "last-frame must suspend: {states:?}"
    );
}

#[test]
fn depth_light_vs_deep_looks_gate_suspended() {
    if run_isolated(
        "TIDEWM_DEPTH_SLEEP_LOOK_CHILD",
        concat!(module_path!(), "::depth_light_vs_deep_looks_gate_suspended"),
        &format!("{CONFIG}depth {{\n enabled = true\n after = 0\n}}\n"),
    ) {
        return;
    }
    dim_throttles_without_suspending_and_last_frame_suspends();
}

fn unmap_and_remap_clears_suspended_state() {
    let (mut f, _) = Fixture::with_window_xdg(6);
    let surface = window_surface(&f);

    unfocus(&mut f);
    tick(&mut f);
    assert!(f.state.depth_asleep(&surface));
    let states = configured_states(&f.dispatch());
    assert!(
        states.last().is_some_and(|s| s.contains(&SUSPENDED)),
        "expected suspended before unmap: {states:?}"
    );

    // Null-buffer commit unmaps the toplevel.
    f.request(SURFACE, 1, &[0, 0, 0], &[]);
    f.request(SURFACE, 6, &[], &[]);
    f.dispatch();

    // Fresh initial empty commit, ack configure, and re-attach a buffer.
    f.request(SURFACE, 6, &[], &[]);
    let init_events = f.dispatch();
    let serial = init_events
        .iter()
        .find_map(|(object, op, body)| {
            (*object == SURFACE + 1 && *op == 0)
                .then(|| u32::from_ne_bytes(body[..4].try_into().unwrap()))
        })
        .unwrap();
    f.request(SURFACE + 1, 4, &[serial], &[]);
    let buffer = NEXT_ID;
    f.request(5, 1, &[buffer, u32::MAX, 0, 0, u32::MAX], &[]);
    f.request(SURFACE, 1, &[buffer, 0, 0], &[]);
    f.request(SURFACE, 6, &[], &[]);
    let remap_events = f.dispatch();

    let mut all_states = configured_states(&init_events);
    all_states.extend(configured_states(&remap_events));
    assert!(
        all_states.last().is_some_and(|s| !s.contains(&SUSPENDED)),
        "remapped window must not remain suspended: {all_states:?}"
    );
}

#[test]
fn depth_unmap_remap_clears_suspended() {
    if run_isolated(
        "TIDEWM_DEPTH_UNMAP_REMAP_CHILD",
        concat!(module_path!(), "::depth_unmap_remap_clears_suspended"),
        &format!("{CONFIG}depth {{\n enabled = true\n after = 0\n look = last-frame\n}}\n"),
    ) {
        return;
    }
    unmap_and_remap_clears_suspended_state();
}

fn reload_after_live_depth_override_clears_suspended() {
    let (mut f, _) = Fixture::with_window_xdg(6);
    let surface = window_surface(&f);

    // Disk config has `look = dim`. Override live to `color` (deep look),
    // which does not alter `loaded_entries`.
    let mut live_cfg = f.state.config.depth.clone();
    live_cfg.look = Some(crate::config::DepthLook::Color);
    f.state.apply_depth_settings(live_cfg, false);

    unfocus(&mut f);
    tick(&mut f);
    assert!(f.state.depth_asleep(&surface));
    let states = configured_states(&f.dispatch());
    assert!(
        states.last().is_some_and(|s| s.contains(&SUSPENDED)),
        "expected suspended under live color look: {states:?}"
    );

    // Reload the unchanged disk config (`diff.is_empty()` is true, while
    // `config.depth` switches back from `color` to `dim`).
    f.state.reload_config();
    let states = configured_states(&f.dispatch());
    assert!(
        states.last().is_some_and(|s| !s.contains(&SUSPENDED)),
        "reload back to dim must clear suspended: {states:?}"
    );
}

#[test]
fn depth_reload_after_live_override_clears_suspended() {
    if run_isolated(
        "TIDEWM_DEPTH_RELOAD_OVERRIDE_CHILD",
        concat!(
            module_path!(),
            "::depth_reload_after_live_override_clears_suspended"
        ),
        &format!("{CONFIG}depth {{\n enabled = true\n after = 0\n look = dim\n}}\n"),
    ) {
        return;
    }
    reload_after_live_depth_override_clears_suspended();
}

#[test]
fn focus_follows_mouse_and_hover_wake_are_gated_by_session_lock() {
    if run_isolated(
        "TIDEWM_FFM_LOCK_GATE_CHILD",
        concat!(
            module_path!(),
            "::focus_follows_mouse_and_hover_wake_are_gated_by_session_lock"
        ),
        &format!(
            "{CONFIG}input {{\n focus_follows_mouse = true\n}}\ndepth {{\n enabled = true\n after = 0\n wake = hover\n}}\n"
        ),
    ) {
        return;
    }
    let (mut f, location) = Fixture::with_window_xdg(6);
    let surface = window_surface(&f);

    // Unfocus and put the window to sleep under `wake = hover`.
    unfocus(&mut f);
    tick(&mut f);
    assert!(f.state.depth_asleep(&surface));
    assert_eq!(f.state.focused_window_surface(), None);

    // While locked, moving the pointer over the unfocused sleeping window
    // must neither focus it nor trigger a Depth hover wake.
    f.state.session_lock = crate::state::SessionLock::Locked;
    pointer_into_window(&mut f, location);
    assert_eq!(
        f.state.focused_window_surface(),
        None,
        "focus_follows_mouse must not run while locked"
    );
    assert!(
        f.state.depth_asleep(&surface),
        "Depth hover wake must not fire while locked"
    );
}

const CONFIG: &str =
    "engine = classic\nwelcome_hint = false\ngaps = 0\nanimations {\n enabled = false\n}\n";
