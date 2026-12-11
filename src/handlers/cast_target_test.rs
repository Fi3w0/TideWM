//! `screencast-target` over a real compositor state: the action resolves
//! windows, outputs and `focused` into a retarget of the live stream, rejects
//! what it cannot resolve, and `rule { is_cast_target }` follows the cast as
//! it starts, moves and stops.

use super::action;
use crate::handlers::{
    pointer_fixture::{run_isolated, Fixture},
    workspace_actions_test::add_window_with_app_id,
};
use crate::screencast::{
    ipc::{handle_session_changed, handle_session_started, ScreencastSessionInfo},
    retarget::{Change, Retarget},
    CursorMode, FrameTarget, ScreencastSource, ScreencastState,
};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
gaps = 0\nanimations {\n enabled = false\n}\n\
rule {\n is_cast_target = true\n opacity = 0.5\n}\n";
const OUTPUT: &str = "pointer-output";

fn isolated(name: &str) -> bool {
    run_isolated(
        "TIDEWM_CAST_TARGET_CHILD",
        &format!("{}::{name}", module_path!()),
        CONFIG,
    )
}

fn id(f: &Fixture, surface: &WlSurface) -> u64 {
    f.state.foreign_toplevel_numeric_ids[surface]
}

fn opacity(f: &Fixture, surface: &WlSurface) -> Option<f32> {
    f.state
        .render
        .windows
        .window_opacity
        .get(surface)
        .and_then(|opacity| opacity.base)
}

/// A fixture with two windows and a fake live cast `1` of the first.
fn cast_of_first_window() -> (Fixture, WlSurface, WlSurface, FrameTarget) {
    let (mut f, _) = Fixture::with_window();
    let first = f.state.focused_window_surface().expect("fixture window");
    let second = add_window_with_app_id(&mut f, 0, Some("org.example.Second"));
    f.state.screencast = Some(ScreencastState::new_for_test());
    let control = FrameTarget::new(CursorMode::Hidden);
    let info = ScreencastSessionInfo {
        id: 0,
        source: ScreencastSource::Window(id(&f, &first)),
        window_app_id: None,
        client_pid: None,
        client_app: Some("obs".into()),
        started_at: 1,
        width: 1000,
        height: 600,
        fps: None,
        cursor_mode: CursorMode::Hidden,
        node_id: Some(9),
    };
    let registry = f.state.screencast.as_ref().unwrap().registry().clone();
    // The registration lives as long as the registry; the test never drops it.
    std::mem::forget(registry.register_controlled(info, Box::new(|| {}), Some(control.clone())));
    let started = registry.list().remove(0);
    handle_session_started(&mut f.state, started);
    (f, first, second, control)
}

#[test]
fn the_action_retargets_to_windows_outputs_and_focused() {
    if isolated("the_action_retargets_to_windows_outputs_and_focused") {
        return;
    }
    let (mut f, first, second, control) = cast_of_first_window();
    let (first_id, second_id) = (id(&f, &first), id(&f, &second));
    let current = ScreencastSource::Window(first_id);

    let reply = action(&mut f, &format!("screencast-target 1 window {second_id}"));
    assert_eq!(reply["ok"], true, "{reply}");
    let (_, size) = f.state.window_capture_target(&second).unwrap();
    assert_eq!(
        control.take_change(&current, false),
        Some(Change::Retarget(Retarget {
            source: ScreencastSource::Window(second_id),
            width: size.w as u32,
            height: size.h as u32,
        }))
    );
    let listed = crate::ipc::test_response(&mut f.state, r#"{"request":"screencasts"}"#);
    assert_eq!(listed["data"][0]["target"]["window_id"], second_id);
    assert_eq!(listed["data"][0]["size"][0], size.w as u32);
    assert_eq!(listed["data"][0]["node_id"], 9, "the stream keeps its node");

    let reply = action(&mut f, &format!("screencast-target 1 output {OUTPUT}"));
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(
        control.take_change(&current, false),
        Some(Change::Retarget(Retarget {
            source: ScreencastSource::Output(OUTPUT.into()),
            width: 1000,
            height: 600,
        }))
    );

    let focused = f.state.focused_window_surface().unwrap();
    let reply = action(&mut f, "screencast-target 1 window focused");
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(matches!(
        control.take_change(&current, false),
        Some(Change::Retarget(Retarget { source: ScreencastSource::Window(window), .. }))
            if window == id(&f, &focused)
    ));

    let reply = action(&mut f, "screencast-target 1 output focused");
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(matches!(
        control.take_change(&current, false),
        Some(Change::Retarget(Retarget { source: ScreencastSource::Output(name), .. }))
            if name == OUTPUT
    ));
}

#[test]
fn the_action_rejects_what_it_cannot_resolve() {
    if isolated("the_action_rejects_what_it_cannot_resolve") {
        return;
    }
    let (mut f, _first, _second, control) = cast_of_first_window();
    for (text, error) in [
        (
            "screencast-target 99 window focused",
            "unknown screencast id: 99",
        ),
        ("screencast-target 1 window 4242", "unknown window id: 4242"),
        (
            "screencast-target 1 output nowhere",
            "unknown output: nowhere",
        ),
    ] {
        let reply = action(&mut f, text);
        assert_eq!(reply["ok"], false, "{text}: {reply}");
        assert_eq!(reply["error"], error, "{text}");
    }
    assert!(
        control
            .take_change(&ScreencastSource::Window(1), true)
            .is_none(),
        "a refused target changes nothing"
    );
}

#[test]
fn the_cast_target_rule_follows_the_cast() {
    if isolated("the_cast_target_rule_follows_the_cast") {
        return;
    }
    let (mut f, first, second, _control) = cast_of_first_window();
    assert_eq!(opacity(&f, &first), Some(0.5), "the shared window");
    assert_eq!(opacity(&f, &second), None);
    assert!(f.state.is_cast_target(&first));
    assert!(!f.state.is_cast_target(&second));

    // The cast moves to the second window: the first is restored.
    let registry = f.state.screencast.as_ref().unwrap().registry().clone();
    let previous = registry.list()[0].source.clone();
    let second_id = id(&f, &second);
    let reply = action(&mut f, &format!("screencast-target 1 window {second_id}"));
    assert_eq!(reply["ok"], true, "{reply}");
    handle_session_changed(&mut f.state, registry.list().remove(0), previous);
    assert_eq!(opacity(&f, &first), None);
    assert_eq!(opacity(&f, &second), Some(0.5));

    // An output cast names no window.
    let previous = registry.list()[0].source.clone();
    let reply = action(&mut f, &format!("screencast-target 1 output {OUTPUT}"));
    assert_eq!(reply["ok"], true, "{reply}");
    handle_session_changed(&mut f.state, registry.list().remove(0), previous);
    assert_eq!(opacity(&f, &second), None);
    assert!(!f.state.is_cast_target(&second));

    // Back on a window, then stopped: the rule lets go.
    let previous = registry.list()[0].source.clone();
    let reply = action(&mut f, &format!("screencast-target 1 window {second_id}"));
    assert_eq!(reply["ok"], true, "{reply}");
    handle_session_changed(&mut f.state, registry.list().remove(0), previous);
    assert_eq!(opacity(&f, &second), Some(0.5));
    let reply = action(&mut f, "screencast-stop:1");
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(opacity(&f, &second), None);
    assert!(!f.state.is_cast_target(&second));
}
