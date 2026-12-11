//! Fixture tests for IPC chooser mode: a real compositor state, a fake
//! subscribed shell on a socket pair, and the portal's response channel.

use std::{
    collections::{HashSet, VecDeque},
    io::Read,
    os::unix::net::UnixStream,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use serde_json::{json, Value};
use smithay::input::keyboard::Keysym;

use super::*;
use crate::screencast::chooser::{MONITOR, VIRTUAL, WINDOW};
use crate::{
    handlers::pointer_fixture::{run_isolated, Fixture},
    ipc::{test_response, ConnectionLease, IpcSubscriber},
    screencast::ScreencastState,
};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
animations {\n enabled = false\n}\n";
const ALL_TYPES: u32 = MONITOR | WINDOW | VIRTUAL;

struct Rig {
    fixture: Fixture,
    shell: UnixStream,
    received: Vec<u8>,
}

impl Rig {
    /// A compositor in IPC chooser mode. `filter` is what the fake shell
    /// subscribed to; `None` means no shell is connected at all.
    fn new(filter: Option<HashSet<EventKind>>) -> Self {
        let (mut fixture, _) = Fixture::with_window();
        fixture.state.screencast = Some(ScreencastState::new_for_test());
        fixture.state.config.screencast.chooser_ipc = true;
        let (subscriber_end, shell) = UnixStream::pair().unwrap();
        subscriber_end.set_nonblocking(true).unwrap();
        shell.set_nonblocking(true).unwrap();
        if let Some(filter) = filter {
            fixture.state.ipc.subscribers.insert(
                1,
                IpcSubscriber {
                    _connection_lease: ConnectionLease::detached(),
                    stream: subscriber_end,
                    filter,
                    pending: VecDeque::new(),
                    read_token: None,
                },
            );
        }
        Self {
            fixture,
            shell,
            received: Vec::new(),
        }
    }

    fn subscribed() -> Self {
        Self::new(Some(HashSet::from([EventKind::ScreencastChoose])))
    }

    fn state(&mut self) -> &mut Tide {
        &mut self.fixture.state
    }

    fn open(&mut self) -> Receiver<Option<Vec<SourceChoice>>> {
        let (tx, rx) = mpsc::sync_channel(1);
        let prompt = PickerPrompt {
            app_id: Some("org.test.Recorder".into()),
            ..Default::default()
        };
        self.state()
            .open_screencast_picker(ALL_TYPES, prompt, Vec::new(), tx);
        rx
    }

    /// Every event line the shell has been sent so far and not yet read.
    fn events(&mut self) -> Vec<Value> {
        let mut chunk = [0u8; 65536];
        loop {
            match self.shell.read(&mut chunk) {
                Ok(0) => break,
                Ok(count) => self.received.extend_from_slice(&chunk[..count]),
                Err(_) => break,
            }
        }
        let text = String::from_utf8(std::mem::take(&mut self.received)).unwrap();
        text.lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// The id and request of the one `screencast-choose` event waiting.
    fn request(&mut self) -> (u64, Value) {
        let mut events = self.events();
        assert_eq!(events.len(), 1, "{events:?}");
        let event = events.remove(0);
        assert_eq!(event["event"], "screencast-choose");
        (
            event["data"]["id"].as_u64().unwrap(),
            event["data"]["request"].clone(),
        )
    }

    fn pending(&mut self) -> bool {
        self.state()
            .screencast
            .as_ref()
            .unwrap()
            .chooser
            .is_pending()
    }

    fn picker_open(&mut self) -> bool {
        self.state().screencast_picker.is_some()
    }

    /// Runs the event loop until `done` holds or five seconds pass.
    fn dispatch_until(&mut self, done: impl Fn(&mut Tide) -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !done(&mut self.fixture.state) && Instant::now() < end {
            self.fixture
                .event_loop
                .dispatch(Duration::from_millis(10), &mut self.fixture.state)
                .unwrap();
        }
    }
}

const MONITOR_ANSWER: &str =
    r#"{"version":1,"selections":[{"kind":"monitor","output":"WINDOW_OUTPUT"}],"remember":false}"#;

fn monitor_answer(request: &Value) -> String {
    let output = request["outputs"][0]["name"].as_str().unwrap();
    MONITOR_ANSWER.replace("WINDOW_OUTPUT", output)
}

#[test]
fn the_event_carries_the_request_and_a_valid_answer_selects() {
    if run_isolated(
        "TIDEWM_CHOOSER_IPC_SELECT_CHILD",
        concat!(
            module_path!(),
            "::the_event_carries_the_request_and_a_valid_answer_selects"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut rig = Rig::subscribed();
    let rx = rig.open();
    assert!(rig.pending());
    assert!(!rig.picker_open(), "the shell owns the request");
    let (id, request) = rig.request();
    assert!(id > 0);

    // What a shell picker needs, from the same object chooser_cmd gets.
    assert_eq!(request["version"], 1);
    assert_eq!(request["type"], "pick-sources");
    assert_eq!(request["app"]["app_id"], "org.test.Recorder");
    assert_eq!(
        request["source_types"],
        json!(["monitor", "window", "virtual"])
    );
    assert_eq!(request["remember"]["supported"], true);
    assert!(request["remember"]["default"].is_boolean());
    assert!(request["virtual_display"]["width"].as_u64().unwrap() > 0);
    let output = &request["outputs"][0];
    assert!(output["width"].as_u64().unwrap() > 0);
    assert!(output["height"].as_u64().unwrap() > 0);
    assert!(output["scale"].as_f64().unwrap() > 0.0);
    assert!(output["name"].as_str().is_some());
    let window = &request["windows"][0];
    assert!(window["title"].is_string());
    assert!(window["id"].as_u64().unwrap() > 0);
    let typed: protocol::Request = serde_json::from_value(request.clone()).unwrap();
    assert_eq!(typed.version, protocol::PROTOCOL_VERSION);

    // Through the real IPC action path, as `tidectl screencast answer` does.
    let line = json!({
        "request": "action",
        "action": format!("screencast-answer {id} {}", monitor_answer(&request)),
    });
    let reply = test_response(rig.state(), &line.to_string());
    assert_eq!(reply, json!({ "ok": true }));
    let choice = rx
        .try_recv()
        .unwrap()
        .expect("the portal got a source")
        .remove(0);
    assert_eq!(choice.source_type, MONITOR);
    assert!(!choice.remember, "the shell's remember toggle wins");
    assert!(!rig.pending());
    assert!(!rig.picker_open());
    assert!(rig.state().toast.is_none());

    // An answer is accepted once.
    let again = rig
        .state()
        .answer_screencast_chooser(id, &monitor_answer(&request));
    assert!(again.unwrap_err().contains("no chooser request"));
    println!("chooser ipc select checked");
}

#[test]
fn a_cancel_is_quiet() {
    if run_isolated(
        "TIDEWM_CHOOSER_IPC_CANCEL_CHILD",
        concat!(module_path!(), "::a_cancel_is_quiet"),
        CONFIG,
    ) {
        return;
    }
    let mut rig = Rig::subscribed();
    let rx = rig.open();
    let (id, _) = rig.request();
    rig.state()
        .answer_screencast_chooser(id, r#"{"version":1,"cancelled":true}"#)
        .unwrap();
    assert!(matches!(rx.try_recv(), Ok(None)));
    assert!(!rig.picker_open(), "no fallback");
    assert!(rig.state().toast.is_none(), "no failure toast");
    assert!(rig.events().is_empty(), "nothing else is sent");
    println!("chooser ipc cancel checked");
}

#[test]
fn an_invalid_answer_is_an_error_and_opens_the_built_in_picker() {
    if run_isolated(
        "TIDEWM_CHOOSER_IPC_INVALID_CHILD",
        concat!(
            module_path!(),
            "::an_invalid_answer_is_an_error_and_opens_the_built_in_picker"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut rig = Rig::subscribed();
    let oversized = format!(
        r#"{{"version":1,"cancelled":false,"selections":[],"pad":"{}"}}"#,
        "a".repeat(MAX_RESPONSE_BYTES)
    );
    let answers = [
        ("not json", "nonsense".to_string()),
        ("wrong version", r#"{"version":2,"cancelled":true}"#.into()),
        ("nothing selected", r#"{"version":1}"#.into()),
        (
            "unknown window",
            r#"{"version":1,"selections":[{"kind":"window","id":424242}]}"#.into(),
        ),
        (
            "unknown output",
            r#"{"version":1,"selections":[{"kind":"monitor","output":"nowhere"}]}"#.into(),
        ),
        (
            "two sources",
            r#"{"version":1,"selections":[{"kind":"virtual"},{"kind":"virtual"}]}"#.into(),
        ),
        ("oversized", oversized),
    ];
    for (why, answer) in answers {
        let rx = rig.open();
        let (id, _) = rig.request();
        rig.state().toast = None;
        let result = rig.state().answer_screencast_chooser(id, &answer);
        assert!(result.is_err(), "{why}: the shell is told");
        assert!(rx.try_recv().is_err(), "{why}: the portal is still waiting");
        assert!(rig.picker_open(), "{why}: built-in picker is up");
        assert!(rig.state().toast.is_some(), "{why}: toast shown");
        assert!(!rig.pending(), "{why}: the request is over");
        let events = rig.events();
        assert_eq!(events.len(), 1, "{why}: {events:?}");
        assert_eq!(events[0]["event"], "screencast-choose-closed");
        assert_eq!(events[0]["data"]["id"], id);
        assert_eq!(events[0]["data"]["reason"], "rejected");
        // The built-in picker still answers the same portal request.
        assert!(rig.state().handle_screencast_picker_key(Keysym::Escape));
        assert!(matches!(rx.try_recv(), Ok(None)), "{why}: escape cancels");
    }
    println!("chooser ipc invalid answers checked");
}

#[test]
fn unknown_and_stale_ids_are_errors_that_change_nothing() {
    if run_isolated(
        "TIDEWM_CHOOSER_IPC_IDS_CHILD",
        concat!(
            module_path!(),
            "::unknown_and_stale_ids_are_errors_that_change_nothing"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut rig = Rig::subscribed();
    let cancel = r#"{"version":1,"cancelled":true}"#;
    // Nothing pending at all.
    assert!(rig.state().answer_screencast_chooser(1, cancel).is_err());

    let rx = rig.open();
    let (id, _) = rig.request();
    for wrong in [id + 1, id + 1000, u64::MAX, 1_000_000] {
        let result = rig.state().answer_screencast_chooser(wrong, cancel);
        assert!(
            result.unwrap_err().contains("no chooser request"),
            "{wrong}"
        );
    }
    assert!(rig.pending(), "a wrong id leaves the request waiting");
    assert!(rx.try_recv().is_err());
    // Over the IPC path an unknown id is an error reply.
    let line =
        json!({ "request": "action", "action": format!("screencast-answer {} {cancel}", id + 1) });
    let reply = test_response(rig.state(), &line.to_string());
    assert_eq!(reply["ok"], false);
    assert!(reply["error"]
        .as_str()
        .unwrap()
        .contains("no chooser request"));

    rig.state().answer_screencast_chooser(id, cancel).unwrap();
    assert!(matches!(rx.try_recv(), Ok(None)));
    println!("chooser ipc ids checked");
}

#[test]
fn a_newer_request_supersedes_the_older_one() {
    if run_isolated(
        "TIDEWM_CHOOSER_IPC_SUPERSEDE_CHILD",
        concat!(module_path!(), "::a_newer_request_supersedes_the_older_one"),
        CONFIG,
    ) {
        return;
    }
    let mut rig = Rig::subscribed();
    let first_rx = rig.open();
    let (first, _) = rig.request();
    let second_rx = rig.open();
    // The older portal request is cancelled, and the shell is told.
    assert!(matches!(first_rx.try_recv(), Ok(None)));
    let events = rig.events();
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(events[0]["event"], "screencast-choose-closed");
    assert_eq!(events[0]["data"]["id"], first);
    assert_eq!(events[0]["data"]["reason"], "superseded");
    assert_eq!(events[1]["event"], "screencast-choose");
    let second = events[1]["data"]["id"].as_u64().unwrap();
    assert!(second > first, "ids are never reused");

    let cancel = r#"{"version":1,"cancelled":true}"#;
    assert!(rig
        .state()
        .answer_screencast_chooser(first, cancel)
        .is_err());
    assert!(
        second_rx.try_recv().is_err(),
        "the old id cannot answer the new request"
    );
    rig.state()
        .answer_screencast_chooser(second, cancel)
        .unwrap();
    assert!(matches!(second_rx.try_recv(), Ok(None)));
    println!("chooser ipc supersede checked");
}

#[test]
fn without_a_subscriber_the_built_in_picker_opens() {
    if run_isolated(
        "TIDEWM_CHOOSER_IPC_NOSUB_CHILD",
        concat!(
            module_path!(),
            "::without_a_subscriber_the_built_in_picker_opens"
        ),
        CONFIG,
    ) {
        return;
    }
    // Nobody connected, a subscriber to other channels, and a catch-all
    // subscriber: none of them is a shell that can answer.
    for filter in [
        None,
        Some(HashSet::from([EventKind::Window])),
        Some(HashSet::new()),
    ] {
        let mut rig = Rig::new(filter);
        let rx = rig.open();
        assert!(rig.picker_open());
        assert!(!rig.pending());
        assert!(rig.state().toast.is_some(), "the fallback explains itself");
        assert!(rig.events().is_empty(), "no request was announced");
        assert!(rx.try_recv().is_err());
        assert!(rig.state().handle_screencast_picker_key(Keysym::Escape));
        assert!(matches!(rx.try_recv(), Ok(None)));
    }
    println!("chooser ipc no subscriber checked");
}

#[test]
fn a_shell_that_disconnects_mid_request_falls_back() {
    if run_isolated(
        "TIDEWM_CHOOSER_IPC_GONE_CHILD",
        concat!(
            module_path!(),
            "::a_shell_that_disconnects_mid_request_falls_back"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut rig = Rig::subscribed();
    // Replace the shell's end with a closed one: the write fails.
    let (subscriber_end, shell) = UnixStream::pair().unwrap();
    subscriber_end.set_nonblocking(true).unwrap();
    drop(shell);
    rig.state().ipc.subscribers.get_mut(&1).unwrap().stream = subscriber_end;
    let rx = rig.open();
    assert!(rig.picker_open(), "the built-in picker took over");
    assert!(!rig.pending());
    assert!(rig.state().toast.is_some());
    assert!(rx.try_recv().is_err());
    println!("chooser ipc disconnect checked");
}

#[test]
fn the_time_limit_falls_back_and_an_answer_cancels_the_timer() {
    if run_isolated(
        "TIDEWM_CHOOSER_IPC_TIMEOUT_CHILD",
        concat!(
            module_path!(),
            "::the_time_limit_falls_back_and_an_answer_cancels_the_timer"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut rig = Rig::subscribed();
    rig.state().config.screencast.chooser_timeout_ms = 80;

    // Silence: the built-in picker opens for the same request.
    let rx = rig.open();
    let (id, _) = rig.request();
    assert!(!rig.picker_open());
    rig.dispatch_until(|state| state.screencast_picker.is_some());
    assert!(
        rig.picker_open(),
        "the time limit opened the built-in picker"
    );
    assert!(!rig.pending());
    assert!(rig.state().toast.is_some());
    assert!(rx.try_recv().is_err(), "the portal is still waiting");
    let events = rig.events();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["event"], "screencast-choose-closed");
    assert_eq!(events[0]["data"]["id"], id);
    assert_eq!(events[0]["data"]["reason"], "timeout");
    // Too late for the shell.
    let late = rig
        .state()
        .answer_screencast_chooser(id, r#"{"version":1,"cancelled":true}"#);
    assert!(late.is_err());
    assert!(rig.state().handle_screencast_picker_key(Keysym::Escape));
    assert!(matches!(rx.try_recv(), Ok(None)));

    // An answer in time removes the timer: nothing happens later.
    rig.state().toast = None;
    let rx = rig.open();
    let (id, _) = rig.request();
    rig.state()
        .answer_screencast_chooser(id, r#"{"version":1,"cancelled":true}"#)
        .unwrap();
    assert!(matches!(rx.try_recv(), Ok(None)));
    let end = Instant::now() + Duration::from_millis(300);
    while Instant::now() < end {
        rig.fixture
            .event_loop
            .dispatch(Duration::from_millis(20), &mut rig.fixture.state)
            .unwrap();
    }
    assert!(!rig.picker_open());
    assert!(rig.state().toast.is_none());
    assert!(rig.events().is_empty());
    println!("chooser ipc timeout checked");
}

#[test]
fn chooser_cmd_mode_is_unchanged_when_ipc_mode_is_off() {
    if run_isolated(
        "TIDEWM_CHOOSER_IPC_OFF_CHILD",
        concat!(
            module_path!(),
            "::chooser_cmd_mode_is_unchanged_when_ipc_mode_is_off"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut rig = Rig::subscribed();
    rig.state().config.screencast.chooser_ipc = false;
    let rx = rig.open();
    // No chooser_cmd and no IPC mode: the built-in picker, no event.
    assert!(rig.picker_open());
    assert!(rig.events().is_empty());
    assert!(rig.state().toast.is_none());
    assert!(rig.state().handle_screencast_picker_key(Keysym::Escape));
    assert!(matches!(rx.try_recv(), Ok(None)));
    println!("chooser ipc off checked");
}
