//! Windowed (fake) fullscreen: `toggle-windowed-fullscreen` makes the focused
//! client believe it is fullscreen (it hides toolbars, enters presentation
//! mode) while TideWM keeps it in its tile or floating rect and keeps every
//! other window visible. Placement is never touched, so the same test runs
//! under all three engines.

use super::pointer_fixture::{run_isolated, Fixture};
use crate::config::Action;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;

const CONFIG: &str =
    "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";
const SCROLL_CONFIG: &str =
    "engine = scroll\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";
const OCEAN_CONFIG: &str =
    "engine = ocean\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";

fn fixture_window(fixture: &Fixture) -> smithay::desktop::Window {
    fixture
        .state
        .space
        .elements()
        .next()
        .cloned()
        .expect("the fixture maps one window")
}

/// The first half of the round trip: enter windowed fullscreen and check the
/// client-facing state without any placement change.
fn enter_windowed_fullscreen(fixture: &mut Fixture) {
    let window = fixture_window(fixture);
    let surface = window.toplevel().unwrap().wl_surface().clone();
    let before = fixture.state.space.element_geometry(&window);

    fixture.state.run_action(Action::ToggleWindowedFullscreen);
    fixture.dispatch();

    let window = fixture_window(fixture);
    assert!(
        window
            .toplevel()
            .unwrap()
            .with_pending_state(|state| state.states.contains(xdg_toplevel::State::Fullscreen)),
        "the toplevel pending state must contain Fullscreen"
    );
    assert!(
        fixture.state.fullscreen.is_empty(),
        "windowed fullscreen must not enter the real fullscreen map"
    );
    assert!(
        fixture.state.windowed_fullscreen.contains(&surface),
        "the surface must be marked windowed-fullscreen"
    );
    assert_eq!(
        fixture.state.space.element_geometry(&window),
        before,
        "windowed fullscreen must not move or resize the window"
    );
    let entry = crate::ipc::window_entry(&fixture.state, &window)
        .expect("the window must serialize to an IPC entry");
    assert_eq!(
        entry["windowed_fullscreen"],
        serde_json::json!(true),
        "the windows query must report windowed_fullscreen"
    );
    assert_eq!(
        entry["fullscreen"],
        serde_json::json!(false),
        "the windows query must not report real fullscreen"
    );
}

#[test]
fn windowed_fullscreen_round_trip_in_classic() {
    if run_isolated(
        "TIDEWM_WINDOWED_FS_CLASSIC_CHILD",
        concat!(
            module_path!(),
            "::windowed_fullscreen_round_trip_in_classic"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    enter_windowed_fullscreen(&mut fixture);

    // Leaving restores the plain state without touching geometry either.
    let window = fixture_window(&fixture);
    let surface = window.toplevel().unwrap().wl_surface().clone();
    let before = fixture.state.space.element_geometry(&window);
    fixture.state.run_action(Action::ToggleWindowedFullscreen);
    fixture.dispatch();
    let window = fixture_window(&fixture);
    assert!(
        !window
            .toplevel()
            .unwrap()
            .with_pending_state(|state| state.states.contains(xdg_toplevel::State::Fullscreen)),
        "leaving windowed fullscreen must unset the Fullscreen state"
    );
    assert!(!fixture.state.windowed_fullscreen.contains(&surface));
    assert_eq!(
        fixture.state.space.element_geometry(&window),
        before,
        "leaving windowed fullscreen must not move or resize the window"
    );

    // A window that goes real fullscreen leaves windowed mode for good.
    fixture.state.run_action(Action::ToggleWindowedFullscreen);
    fixture.dispatch();
    assert!(fixture.state.windowed_fullscreen.contains(&surface));
    fixture.state.run_action(Action::ToggleFullscreen);
    fixture.dispatch();
    assert!(
        fixture.state.fullscreen.contains_key(&surface),
        "toggle-fullscreen from windowed mode must enter real fullscreen"
    );
    assert!(
        fixture.state.windowed_fullscreen.is_empty(),
        "entering real fullscreen must drop the windowed membership"
    );
}

#[test]
fn windowed_fullscreen_keeps_the_tile_in_scroll() {
    if run_isolated(
        "TIDEWM_WINDOWED_FS_SCROLL_CHILD",
        concat!(
            module_path!(),
            "::windowed_fullscreen_keeps_the_tile_in_scroll"
        ),
        SCROLL_CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    enter_windowed_fullscreen(&mut fixture);
}

#[test]
fn windowed_fullscreen_keeps_the_tile_in_ocean() {
    if run_isolated(
        "TIDEWM_WINDOWED_FS_OCEAN_CHILD",
        concat!(
            module_path!(),
            "::windowed_fullscreen_keeps_the_tile_in_ocean"
        ),
        OCEAN_CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    enter_windowed_fullscreen(&mut fixture);
}

#[test]
fn client_unset_fullscreen_leaves_windowed_mode_and_announces_it() {
    if run_isolated(
        "TIDEWM_WINDOWED_FS_UNSET_CHILD",
        concat!(
            module_path!(),
            "::client_unset_fullscreen_leaves_windowed_mode_and_announces_it"
        ),
        CONFIG,
    ) {
        return;
    }
    use smithay::wayland::shell::xdg::XdgShellHandler;
    let (mut fixture, _) = Fixture::with_window();
    enter_windowed_fullscreen(&mut fixture);
    let window = fixture_window(&fixture);
    let toplevel = window.toplevel().unwrap().clone();
    let surface = toplevel.wl_surface().clone();

    // The client-facing sizing state changes, which is what makes the
    // handler broadcast a window change to IPC subscribers.
    let before = fixture.state.sizing_state(&surface);
    fixture.state.unfullscreen_request(toplevel.clone());
    assert_ne!(
        fixture.state.sizing_state(&surface),
        before,
        "leaving windowed fullscreen must count as a sizing change"
    );
    assert!(!fixture.state.windowed_fullscreen.contains(&surface));
    assert!(!toplevel
        .with_pending_state(|state| state.states.contains(xdg_toplevel::State::Fullscreen)));
}

#[test]
fn maximized_floating_window_keeps_fullscreen_state_through_retile() {
    if run_isolated(
        "TIDEWM_WINDOWED_FS_MAXIMIZED_CHILD",
        concat!(
            module_path!(),
            "::maximized_floating_window_keeps_fullscreen_state_through_retile"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    fixture.state.run_action(Action::ToggleFloating);
    fixture.dispatch();
    fixture.state.run_action(Action::ToggleBorderFullscreen);
    fixture.dispatch();
    let window = fixture_window(&fixture);
    let toplevel = window.toplevel().unwrap().clone();
    let surface = toplevel.wl_surface().clone();
    assert!(
        fixture.state.maximized.contains_key(&surface),
        "the floating window must be maximized for this test"
    );

    fixture.state.run_action(Action::ToggleWindowedFullscreen);
    fixture.dispatch();
    fixture.state.retile();
    let (fullscreen, maximized) = toplevel.with_pending_state(|state| {
        (
            state.states.contains(xdg_toplevel::State::Fullscreen),
            state.states.contains(xdg_toplevel::State::Maximized),
        )
    });
    assert!(
        fullscreen && !maximized,
        "retile must not swap the windowed Fullscreen state for Maximized"
    );
}
