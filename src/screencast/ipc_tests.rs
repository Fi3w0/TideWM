use std::collections::HashSet;
use std::io::Read;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use serde_json::json;
use smithay::reexports::calloop::channel;

use super::*;
use crate::handlers::pointer_fixture::{run_isolated, Fixture};
use crate::ipc::{test_response, EventKind, IpcSubscriber};
use crate::screencast::CursorMode;
use crate::screencast::ScreencastState;

fn fake_output_info(name: &str) -> ScreencastSessionInfo {
    ScreencastSessionInfo {
        id: 0,
        source: ScreencastSource::Output(name.to_string()),
        window_app_id: None,
        client_pid: Some(4242),
        client_app: Some("obs".to_string()),
        started_at: 1_700_000_000,
        width: 1920,
        height: 1080,
        fps: Some(144),
        cursor_mode: CursorMode::Embedded,
        node_id: Some(71),
    }
}

fn fake_window_info(window_id: u64, app_id: Option<&str>) -> ScreencastSessionInfo {
    ScreencastSessionInfo {
        id: 0,
        source: ScreencastSource::Window(window_id),
        window_app_id: app_id.map(str::to_string),
        client_pid: None,
        client_app: Some("com.example.Recorder".to_string()),
        started_at: 1_700_000_010,
        width: 1280,
        height: 720,
        fps: None,
        cursor_mode: CursorMode::Metadata,
        node_id: None,
    }
}

#[test]
fn register_list_and_stop_fake_sessions() {
    let (tx, rx) = channel::channel();
    let registry = Arc::new(ScreencastRegistry::new(tx));

    let stop_count = Arc::new(AtomicUsize::new(0));
    let stop_flag = stop_count.clone();
    let reg1 = registry.register(
        fake_output_info("OUT-1"),
        Box::new(move || {
            stop_flag.fetch_add(1, Ordering::SeqCst);
        }),
    );
    let reg2 = registry.register(fake_window_info(7, Some("firefox")), Box::new(|| {}));

    assert_eq!(reg1.id(), 1);
    assert_eq!(reg2.id(), 2);
    assert_eq!(registry.list().len(), 2);
    assert_eq!(registry.list()[0].id, 1);
    assert_eq!(registry.list()[1].id, 2);

    // Unknown id is refused and leaves live sessions intact.
    assert_eq!(registry.stop(99).unwrap_err(), "unknown screencast id: 99");
    assert_eq!(registry.list().len(), 2);

    // Stopping a known id invokes its callback once and removes it.
    let stopped = registry.stop(1).unwrap();
    assert_eq!(stopped.id, 1);
    assert_eq!(stop_count.load(Ordering::SeqCst), 1);
    assert_eq!(registry.list().len(), 1);
    assert!(registry.stop(1).is_err());

    // Dropping the registration after IPC stop does not emit a duplicate stop.
    drop(reg1);
    // Dropping reg2 (client/worker stop) removes it and emits SessionStopped.
    drop(reg2);
    assert!(registry.list().is_empty());

    let mut started_ids = Vec::new();
    let mut stopped_ids = Vec::new();
    while let Ok(event) = rx.try_recv() {
        match event {
            ScreencastEvent::SessionStarted(info) => started_ids.push(info.id),
            ScreencastEvent::SessionStopped(info) => stopped_ids.push(info.id),
            _ => {}
        }
    }
    assert_eq!(started_ids, vec![1, 2]);
    assert_eq!(stopped_ids, vec![2]);
}

#[test]
fn track_live_stream_does_not_leak_when_worker_already_exited() {
    let (tx, rx) = channel::channel();
    let registry = Arc::new(ScreencastRegistry::new(tx));
    let alive = AtomicBool::new(false);
    let slot = ExitSlot::new();

    registry.track_live_stream(fake_output_info("OUT-1"), &alive, &slot, Box::new(|| {}));
    assert!(registry.list().is_empty());
    assert!(rx.try_recv().is_err());
}

#[test]
fn normalize_client_app_trims_and_bounds() {
    assert_eq!(normalize_client_app("   "), None);
    assert_eq!(
        normalize_client_app("  com.obsproject.Studio  ").as_deref(),
        Some("com.obsproject.Studio")
    );
    let long = "a".repeat(300);
    assert_eq!(normalize_client_app(&long).unwrap().len(), 256);
}

const IPC_TEST_CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
animations {\n enabled = false\n}\n";

#[test]
fn ipc_lists_stops_and_emits_events_for_fake_screencasts() {
    if run_isolated(
        "TIDEWM_SCREENCAST_IPC_CHILD",
        concat!(
            module_path!(),
            "::ipc_lists_stops_and_emits_events_for_fake_screencasts"
        ),
        IPC_TEST_CONFIG,
    ) {
        return;
    }
    let (mut fixture, _) = Fixture::with_window();
    fixture.state.screencast = Some(ScreencastState::new_for_test());

    // Attach a subscriber filtered strictly to the `screencast` channel.
    let (sub_stream, mut peer) = UnixStream::pair().unwrap();
    sub_stream.set_nonblocking(true).unwrap();
    peer.set_nonblocking(true).unwrap();
    fixture.state.ipc.subscribers.insert(
        1,
        IpcSubscriber::for_test(sub_stream, HashSet::from([EventKind::Screencast])),
    );

    // Find the fixture's mapped window id and set a live app_id via query.
    let windows = test_response(&mut fixture.state, r#"{"request":"windows"}"#);
    let window_id = windows["data"][0]["window_id"].as_u64().unwrap();
    let output_name = fixture.state.space.outputs().next().unwrap().name();

    // Register two fake sessions: one output, one window.
    let stopped_one = Arc::new(AtomicBool::new(false));
    let stopped_one_cb = stopped_one.clone();
    let stopped_two = Arc::new(AtomicBool::new(false));
    let stopped_two_cb = stopped_two.clone();

    let registry = fixture
        .state
        .screencast
        .as_ref()
        .unwrap()
        .registry()
        .clone();
    let _reg1 = registry.register(
        fake_output_info(&output_name),
        Box::new(move || {
            stopped_one_cb.store(true, Ordering::SeqCst);
        }),
    );
    let _reg2 = registry.register(
        fake_window_info(window_id, Some("org.example.Demo")),
        Box::new(move || {
            stopped_two_cb.store(true, Ordering::SeqCst);
        }),
    );

    // Trigger compositor-side started event handling and verify delivery.
    let first_info = registry.list().into_iter().next().unwrap();
    handle_session_started(&mut fixture.state, first_info);

    // Query `screencasts`.
    let reply = test_response(&mut fixture.state, r#"{"request":"screencasts"}"#);
    assert_eq!(reply["ok"], true, "{reply}");
    let list = reply["data"].as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["id"], 1);
    assert_eq!(list[0]["kind"], "output");
    assert_eq!(list[0]["target"], json!({ "output": output_name }));
    assert_eq!(list[0]["client"], json!({ "pid": 4242, "app": "obs" }));
    assert_eq!(list[0]["started_at"], 1_700_000_000u64);
    assert_eq!(list[0]["size"], json!([1920, 1080]));
    assert_eq!(list[0]["fps"], 144);
    assert_eq!(list[0]["cursor_mode"], "embedded");
    assert_eq!(list[0]["node_id"], 71);

    assert_eq!(list[1]["id"], 2);
    assert_eq!(list[1]["kind"], "window");
    assert_eq!(list[1]["target"]["window_id"], window_id);
    assert_eq!(
        list[1]["client"],
        json!({ "pid": null, "app": "com.example.Recorder" })
    );
    assert_eq!(list[1]["size"], json!([1280, 720]));
    assert_eq!(list[1]["fps"], serde_json::Value::Null);
    assert_eq!(list[1]["cursor_mode"], "metadata");

    // Unknown id is refused with an IPC error.
    let bad = test_response(
        &mut fixture.state,
        r#"{"request":"action","action":"screencast-stop:999"}"#,
    );
    assert_eq!(bad["ok"], false, "{bad}");
    assert_eq!(bad["error"], "unknown screencast id: 999");

    // Stop session 1 via colon syntax.
    let stop1 = test_response(
        &mut fixture.state,
        r#"{"request":"action","action":"screencast-stop:1"}"#,
    );
    assert_eq!(stop1["ok"], true, "{stop1}");
    assert!(stopped_one.load(Ordering::SeqCst));

    // Stopping session 1 a second time fails.
    let again = test_response(
        &mut fixture.state,
        r#"{"request":"action","action":"screencast-stop:1"}"#,
    );
    assert_eq!(again["ok"], false, "{again}");

    // Stop session 2 via space-separated syntax.
    let stop2 = test_response(
        &mut fixture.state,
        r#"{"request":"action","action":"screencast-stop 2"}"#,
    );
    assert_eq!(stop2["ok"], true, "{stop2}");
    assert!(stopped_two.load(Ordering::SeqCst));

    // Listing is now empty.
    let empty = test_response(&mut fixture.state, r#"{"request":"screencasts"}"#);
    assert_eq!(empty, json!({ "ok": true, "data": [] }));

    // Verify subscriber received screencast-started and both screencast-stopped lines.
    let mut raw = String::new();
    let _ = peer.read_to_string(&mut raw);
    let events: Vec<serde_json::Value> = raw
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(events.len(), 3, "got events: {events:?}");
    assert_eq!(events[0]["event"], "screencast-started");
    assert_eq!(events[0]["data"]["id"], 1);
    assert_eq!(events[1]["event"], "screencast-stopped");
    assert_eq!(events[1]["data"]["id"], 1);
    assert_eq!(events[2]["event"], "screencast-stopped");
    assert_eq!(events[2]["data"]["id"], 2);
}
