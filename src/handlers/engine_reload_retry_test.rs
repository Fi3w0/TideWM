//! A reload whose file asks for another engine while the session refuses a
//! switch says why in a toast (not the warning panel), keeps asking until the
//! block clears, and stops asking once the user switches by hand.
use super::pointer_fixture::{run_isolated, Fixture};
use crate::{config::SpatialEngine, ipc::test_response, state::CompositorGesture};
use std::time::{Duration, Instant};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
animations {\n enabled = false\n}\n";

fn write_engine(engine: &str) {
    let path = crate::config::Config::path();
    std::fs::write(
        path,
        format!(
            "engine = {engine}\nwelcome_hint = false\nwater_effects = false\nanimations {{\n enabled = false\n}}\n"
        ),
    )
    .unwrap();
}

fn action(fixture: &mut Fixture, action: &str) -> serde_json::Value {
    test_response(
        &mut fixture.state,
        &serde_json::json!({ "request": "action", "action": action }).to_string(),
    )
}

/// Runs the event loop until `done` holds or two seconds pass.
fn pump_until(fixture: &mut Fixture, done: impl Fn(&Fixture) -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        fixture
            .event_loop
            .dispatch(Duration::from_millis(50), &mut fixture.state)
            .unwrap();
        if done(fixture) {
            return true;
        }
    }
    false
}

#[test]
fn refused_reload_switch_explains_itself_and_lands_when_unblocked() {
    if run_isolated(
        "TIDEWM_ENGINE_RELOAD_RETRY_CHILD",
        concat!(
            module_path!(),
            "::refused_reload_switch_explains_itself_and_lands_when_unblocked"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    assert_eq!(fixture.state.spatial.engine, SpatialEngine::Classic);

    // A drag or gesture is in progress when the file asks for Ocean.
    fixture.state.input.compositor_gesture = Some(CompositorGesture::Pinch { scale: 1.0 });
    let reply = action(&mut fixture, "engine:ocean");
    assert_eq!(reply["ok"], false, "{reply}");
    assert_eq!(
        reply["error"], "engine switch refused: a drag or gesture is in progress",
        "the IPC error must name the real block"
    );
    write_engine("ocean");
    fixture.state.reload_config();
    assert_eq!(fixture.state.spatial.engine, SpatialEngine::Classic);
    assert!(
        fixture.state.config_warnings.is_empty() && fixture.state.config_error_overlay.is_none(),
        "a deferred engine switch is a notice, not a config warning"
    );
    let toast = fixture
        .state
        .toast
        .as_ref()
        .expect("a toast explains the wait");
    assert_eq!(
        toast.message(),
        "Switch to the ocean engine waits: a drag or gesture is in progress"
    );

    // Still blocked: nothing moves, however long it waits.
    assert!(!pump_until(&mut fixture, |f| f.state.spatial.engine
        == SpatialEngine::Ocean));

    // The block clears and the retry lands the file's engine without a
    // second reload.
    fixture.state.input.compositor_gesture = None;
    assert!(pump_until(&mut fixture, |f| f.state.spatial.engine
        == SpatialEngine::Ocean));
    assert_eq!(
        fixture.state.toast.as_ref().map(|toast| toast.message()),
        Some("Migrated live windows to the ocean engine")
    );
    println!("deferred engine switch landed");
}

#[test]
fn manual_switch_cancels_a_waiting_reload_request() {
    if run_isolated(
        "TIDEWM_ENGINE_RELOAD_RETRY_CHILD",
        concat!(
            module_path!(),
            "::manual_switch_cancels_a_waiting_reload_request"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    fixture.state.input.compositor_gesture = Some(CompositorGesture::Pinch { scale: 1.0 });
    write_engine("ocean");
    fixture.state.reload_config();
    fixture.state.input.compositor_gesture = None;
    // The user picks Scroll by hand before the retry runs; the older file
    // request must not undo it.
    let reply = action(&mut fixture, "engine:scroll");
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(!pump_until(&mut fixture, |f| f.state.spatial.engine
        != SpatialEngine::Scroll));
    // A later reload still re-asserts the file, as documented.
    fixture.state.reload_config();
    assert_eq!(fixture.state.spatial.engine, SpatialEngine::Ocean);
    println!("manual switch cancelled the retry");
}

#[test]
fn manual_switch_to_the_running_engine_cancels_a_waiting_reload_request() {
    if run_isolated(
        "TIDEWM_ENGINE_RELOAD_RETRY_CHILD",
        concat!(
            module_path!(),
            "::manual_switch_to_the_running_engine_cancels_a_waiting_reload_request"
        ),
        CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    fixture.state.input.compositor_gesture = Some(CompositorGesture::Pinch { scale: 1.0 });
    write_engine("ocean");
    fixture.state.reload_config();
    fixture.state.input.compositor_gesture = None;
    // The user re-asserts the engine already running; the waiting file
    // request must not switch away from it afterwards.
    let reply = action(&mut fixture, "engine:classic");
    assert_eq!(reply["ok"], true, "{reply}");
    assert!(!pump_until(&mut fixture, |f| f.state.spatial.engine
        != SpatialEngine::Classic));
    println!("manual switch to the running engine cancelled the retry");
}
