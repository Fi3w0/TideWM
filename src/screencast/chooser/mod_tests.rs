//! Fixture tests: a real compositor state, a scripted chooser process, and
//! the portal's response channel.

use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use smithay::input::keyboard::Keysym;

use super::protocol::{Request, SourceKind, SAMPLE_REQUEST};
use super::*;
use crate::handlers::pointer_fixture::{run_isolated, Fixture};
use crate::screencast::{ScreencastSource, ScreencastState};

const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\n\
animations {\n enabled = false\n}\n";
const ALL_TYPES: u32 = MONITOR | WINDOW | VIRTUAL;

/// The portal's response channel and, when a chooser took the request, the
/// channel its worker reports on.
type Started = (
    Receiver<Option<Vec<SourceChoice>>>,
    Option<Receiver<(u64, Finished)>>,
);

struct Harness {
    fixture: Fixture,
    dir: std::path::PathBuf,
    runs: u32,
    /// Whether the portal request takes several sources.
    multiple: bool,
}

impl Harness {
    fn new() -> Self {
        let (mut fixture, _) = Fixture::with_window();
        fixture.state.screencast = Some(ScreencastState::new_for_test());
        let dir =
            std::env::temp_dir().join(format!("tidewm-chooser-fixture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self {
            fixture,
            dir,
            runs: 0,
            multiple: false,
        }
    }

    fn request_path(&self) -> std::path::PathBuf {
        self.dir.join("request.json")
    }

    /// Starts a chooser running `script` for a request offering everything.
    /// Returns the portal's response channel and the channel the worker
    /// reports on; `None` for the second when no chooser took the request.
    fn start(&mut self, script: &str) -> Started {
        self.runs += 1;
        let path = self.dir.join(format!("chooser-{}.sh", self.runs));
        let script = script.replace("$REQUEST", &self.request_path().display().to_string());
        std::fs::write(&path, script).unwrap();
        self.fixture.state.config.screencast.chooser_cmd = format!("sh '{}'", path.display());

        let state = &mut self.fixture.state;
        let output = state.primary_output().expect("fixture has an output");
        let mode = output.current_mode().unwrap();
        let choices = offer::build_choices(state, ALL_TYPES, &output, (mode.size.w, mode.size.h));
        assert_eq!(choices.len(), 3, "monitor, window and virtual display");
        let (tx, rx) = mpsc::sync_channel(1);
        let (done_tx, done_rx) = mpsc::channel();
        let handoff = state.start_screencast_chooser_with(
            ALL_TYPES,
            PickerPrompt {
                app_id: Some("org.test.Recorder".into()),
                multiple: self.multiple,
                ..Default::default()
            },
            choices,
            tx,
            move |token| {
                Box::new(move |result| {
                    let _ = done_tx.send((token, result));
                })
            },
        );
        if let Some(handoff) = handoff {
            // The caller would show the built-in picker; mirror that.
            state.show_builtin_screencast_picker(handoff.choices, handoff.response, handoff.prompt);
            return (rx, None);
        }
        (rx, Some(done_rx))
    }

    /// Runs a chooser to completion and applies its result like the
    /// compositor's event loop does.
    fn run(&mut self, script: &str) -> Receiver<Option<Vec<SourceChoice>>> {
        let (rx, done) = self.start(script);
        let (token, result) = done
            .expect("a chooser was configured")
            .recv_timeout(Duration::from_secs(20))
            .expect("the chooser run finishes");
        self.fixture.state.finish_screencast_chooser(token, result);
        rx
    }

    fn press(&mut self, key: Keysym) {
        assert!(self.fixture.state.handle_screencast_picker_key(key));
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

/// Saves the request, then answers with the first window id from it.
const PICK_WINDOW: &str = r#"cat > "$REQUEST"
id=$(sed 's/.*"windows":\[{"id":\([0-9]*\).*/\1/' "$REQUEST")
printf '{"version":1,"selections":[{"kind":"window","id":%s}]}\n' "$id"
"#;
const PICK_MONITOR: &str = r#"cat > "$REQUEST"
name=$(sed 's/.*"outputs":\[{"name":"\([^"]*\)".*/\1/' "$REQUEST")
printf '{"version":1,"selections":[{"kind":"monitor","output":"%s"}],"remember":true}\n' "$name"
"#;
const PICK_VIRTUAL: &str = r#"cat >/dev/null
echo '{"version":1,"selections":[{"kind":"virtual"}]}'
"#;
const PICK_REGION: &str = r#"cat > "$REQUEST"
name=$(sed 's/.*"outputs":\[{"name":"\([^"]*\)".*/\1/' "$REQUEST")
printf '{"version":1,"selections":[{"kind":"region","output":"%s","x":900,"y":100,"width":300,"height":200}]}\n' "$name"
"#;
const PICK_MONITOR_AND_WINDOW: &str = r#"cat > "$REQUEST"
name=$(sed 's/.*"outputs":\[{"name":"\([^"]*\)".*/\1/' "$REQUEST")
id=$(sed 's/.*"windows":\[{"id":\([0-9]*\).*/\1/' "$REQUEST")
printf '{"version":1,"selections":[{"kind":"monitor","output":"%s"},{"kind":"window","id":%s}]}\n' "$name" "$id"
"#;
const PICK_SAME_REGION_TWICE: &str = r#"cat > "$REQUEST"
name=$(sed 's/.*"outputs":\[{"name":"\([^"]*\)".*/\1/' "$REQUEST")
printf '{"version":1,"selections":[{"kind":"region","output":"%s","x":-10,"y":0,"width":110,"height":50},{"kind":"region","output":"%s","x":0,"y":0,"width":100,"height":50}]}\n' "$name" "$name"
"#;
const CANCEL: &str = r#"cat >/dev/null
echo '{"version":1,"cancelled":true}'
"#;

#[test]
fn a_chooser_picks_a_window_a_monitor_or_the_virtual_display() {
    if run_isolated(
        "TIDEWM_CHOOSER_SELECT_CHILD",
        concat!(
            module_path!(),
            "::a_chooser_picks_a_window_a_monitor_or_the_virtual_display"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();

    let rx = harness.run(PICK_WINDOW);
    let chosen = rx
        .try_recv()
        .expect("the portal was answered")
        .expect("a source")
        .remove(0);
    let window_id = harness
        .fixture
        .state
        .foreign_toplevel_numeric_ids
        .values()
        .next()
        .copied();
    assert_eq!(chosen.source, ScreencastSource::Window(window_id.unwrap()));
    assert_eq!(chosen.source_type, WINDOW);
    assert!(harness.fixture.state.screencast_picker.is_none());

    // What the chooser was sent is the documented request.
    let sent: Request =
        serde_json::from_slice(&std::fs::read(harness.request_path()).unwrap()).unwrap();
    assert_eq!(sent.app.app_id.as_deref(), Some("org.test.Recorder"));
    assert_eq!(
        sent.source_types,
        [SourceKind::Monitor, SourceKind::Window, SourceKind::Virtual]
    );
    assert!(!sent.multiple && sent.remember.supported && sent.remember.default);
    assert_eq!(sent.outputs.len(), 1);
    assert!(sent.outputs[0].pointer || sent.outputs[0].focused || sent.preselect.is_some());
    assert_eq!(sent.windows.len(), 1);
    assert_eq!(Some(sent.windows[0].id), window_id);
    assert!(sent.windows[0].width > 0 && sent.windows[0].height > 0);
    assert!(sent.virtual_display.is_some());
    assert_eq!(
        sent.timeout_ms,
        harness.fixture.state.config.screencast.chooser_timeout_ms
    );

    let monitor = harness
        .run(PICK_MONITOR)
        .try_recv()
        .unwrap()
        .unwrap()
        .remove(0);
    assert_eq!(monitor.source_type, MONITOR);
    assert_eq!(
        monitor.source,
        ScreencastSource::Output(sent.outputs[0].name.clone())
    );

    let virtual_display = harness
        .run(PICK_VIRTUAL)
        .try_recv()
        .unwrap()
        .unwrap()
        .remove(0);
    assert_eq!(virtual_display.source_type, VIRTUAL);
    println!("chooser selections checked");
}

#[test]
fn a_cancel_from_the_chooser_is_a_cancel_not_a_failure() {
    if run_isolated(
        "TIDEWM_CHOOSER_CANCEL_CHILD",
        concat!(
            module_path!(),
            "::a_cancel_from_the_chooser_is_a_cancel_not_a_failure"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();
    let rx = harness.run(CANCEL);
    assert_eq!(
        rx.try_recv().unwrap().map(|choices| choices[0].source_type),
        None
    );
    assert!(
        harness.fixture.state.screencast_picker.is_none(),
        "no fallback"
    );
    assert!(harness.fixture.state.toast.is_none(), "no failure toast");
    println!("chooser cancel checked");
}

#[test]
fn failures_fall_back_to_the_built_in_picker_with_a_toast() {
    if run_isolated(
        "TIDEWM_CHOOSER_FALLBACK_CHILD",
        concat!(
            module_path!(),
            "::failures_fall_back_to_the_built_in_picker_with_a_toast"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();
    harness.fixture.state.config.screencast.chooser_timeout_ms = 1_500;
    let failures = [
        ("non-zero exit", "cat >/dev/null; echo '{\"version\":1,\"cancelled\":true}'; exit 3"),
        ("bad JSON", "cat >/dev/null; echo 'not json'"),
        ("no answer", "cat >/dev/null"),
        ("partial line", "cat >/dev/null; printf '{\"version\":1,\"selecti'"),
        ("unknown id", "cat >/dev/null; echo '{\"version\":1,\"selections\":[{\"kind\":\"window\",\"id\":424242}]}'"),
        ("unknown output", "cat >/dev/null; echo '{\"version\":1,\"selections\":[{\"kind\":\"monitor\",\"output\":\"nowhere\"}]}'"),
        ("two sources", "cat >/dev/null; echo '{\"version\":1,\"selections\":[{\"kind\":\"virtual\"},{\"kind\":\"virtual\"}]}'"),
        ("oversized answer", "cat >/dev/null; head -c 60000 /dev/zero | tr '\\0' a"),
        ("timeout", "sleep 30"),
        ("missing program", "exec /nonexistent/tidewm-chooser"),
    ];
    for (why, script) in failures {
        harness.fixture.state.toast = None;
        let rx = harness.run(script);
        assert!(rx.try_recv().is_err(), "{why}: the portal is still waiting");
        assert!(
            harness.fixture.state.screencast_picker.is_some(),
            "{why}: built-in picker is up"
        );
        assert!(harness.fixture.state.toast.is_some(), "{why}: toast shown");
        // The built-in picker still answers the same portal request.
        harness.press(Keysym::Escape);
        assert!(matches!(rx.try_recv(), Ok(None)), "{why}: escape cancels");
    }
    println!("chooser fallbacks checked");
}

#[test]
fn a_newer_request_cancels_the_running_chooser() {
    if run_isolated(
        "TIDEWM_CHOOSER_REPLACE_CHILD",
        concat!(
            module_path!(),
            "::a_newer_request_cancels_the_running_chooser"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();
    let (first_rx, first_done) = harness.start("sleep 30");
    assert!(harness
        .fixture
        .state
        .screencast
        .as_ref()
        .unwrap()
        .chooser
        .is_pending());
    let second_rx = harness.run(PICK_VIRTUAL);
    assert!(second_rx.try_recv().unwrap().is_some());
    // The replaced request was cancelled, and its worker never reports.
    assert!(matches!(
        first_rx.recv_timeout(Duration::from_secs(5)),
        Ok(None)
    ));
    let first_done = first_done.unwrap();
    assert!(first_done.recv_timeout(Duration::from_secs(3)).is_err());

    // Opening the picker again also cancels it, as the built-in one does.
    let (rx, _done) = harness.start("sleep 30");
    harness.fixture.state.cancel_screencast_chooser();
    assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(None)));
    println!("chooser replacement checked");
}

#[test]
fn a_stale_result_is_ignored() {
    if run_isolated(
        "TIDEWM_CHOOSER_STALE_CHILD",
        concat!(module_path!(), "::a_stale_result_is_ignored"),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();
    let (rx, done) = harness.start("sleep 30");
    harness
        .fixture
        .state
        .finish_screencast_chooser(999, Finished::Failed("stale".into()));
    assert!(rx.try_recv().is_err());
    assert!(harness.fixture.state.screencast_picker.is_none());
    drop(done);
    harness.fixture.state.cancel_screencast_chooser();
    println!("chooser stale result checked");
}

#[test]
fn no_chooser_command_leaves_the_request_to_the_built_in_picker() {
    if run_isolated(
        "TIDEWM_CHOOSER_NONE_CHILD",
        concat!(
            module_path!(),
            "::no_chooser_command_leaves_the_request_to_the_built_in_picker"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();
    let (tx, rx) = mpsc::sync_channel(1);
    harness
        .fixture
        .state
        .open_screencast_picker(ALL_TYPES, Default::default(), Vec::new(), tx);
    assert!(harness.fixture.state.screencast_picker.is_some());
    assert!(!harness
        .fixture
        .state
        .screencast
        .as_ref()
        .unwrap()
        .chooser
        .is_pending());
    harness.press(Keysym::Escape);
    assert!(matches!(rx.try_recv(), Ok(None)));
    println!("no chooser checked");
}

/// A valid restore token answers the portal at once, with no picker. A
/// token that resolves to nothing, or `restore = false`, shows the picker.
#[test]
fn restore_token_skips_the_picker_only_when_it_resolves() {
    if run_isolated(
        "TIDEWM_CHOOSER_RESTORE_CHILD",
        concat!(
            module_path!(),
            "::restore_token_skips_the_picker_only_when_it_resolves"
        ),
        CONFIG,
    ) {
        return;
    }
    use crate::screencast::restore::RestoreTarget;

    let mut harness = Harness::new();
    let state = &mut harness.fixture.state;
    let output = state.primary_output().expect("fixture has an output");
    let mode = output.current_mode().unwrap();
    let choices = offer::build_choices(state, ALL_TYPES, &output, (mode.size.w, mode.size.h));
    let monitor_token = choices
        .iter()
        .find(|choice| choice.source_type == MONITOR)
        .and_then(|choice| choice.identity.clone())
        .expect("monitor choices carry an identity");

    let (tx, rx) = mpsc::sync_channel(1);
    state.open_screencast_picker(
        ALL_TYPES,
        Default::default(),
        vec![monitor_token.clone()],
        tx,
    );
    let answered = rx.try_recv().expect("the token answers at once");
    assert_eq!(answered.expect("a source")[0].source_type, MONITOR);
    assert!(state.screencast_picker.is_none());

    // A window nobody has open resolves to nothing: the picker opens.
    let missing = RestoreTarget::window("org.test.not-running").unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    state.open_screencast_picker(ALL_TYPES, Default::default(), vec![missing], tx);
    assert!(rx.try_recv().is_err());
    assert!(state.screencast_picker.is_some());

    // With restore off the same valid token is ignored.
    state.screencast_picker = None;
    state.config.screencast.restore = false;
    let (tx, rx) = mpsc::sync_channel(1);
    state.open_screencast_picker(ALL_TYPES, Default::default(), vec![monitor_token], tx);
    assert!(rx.try_recv().is_err());
    assert!(state.screencast_picker.is_some());
    println!("restore token checked");
}

/// The shipped example answers the shipped sample request validly.
#[test]
fn the_example_script_speaks_the_protocol() {
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/share/tidewm/chooser/examples/dmenu-chooser.py"
    );
    if std::process::Command::new("python3")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("python3 is missing; skipping the example script test");
        return;
    }
    let request: Request = serde_json::from_str(SAMPLE_REQUEST).unwrap();
    for (menu, expect) in [
        ("sed -n 3p", Some(protocol::Selection::Window { id: 12 })),
        (
            "sed -n 1p",
            Some(protocol::Selection::Monitor {
                output: "DP-1".into(),
            }),
        ),
        ("sed -n 5p", Some(protocol::Selection::Virtual)),
        ("sed -n 99p", None),
    ] {
        let mut child = std::process::Command::new("python3")
            .arg(script)
            .env("TIDEWM_CHOOSER_MENU", menu)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), SAMPLE_REQUEST.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let line = String::from_utf8(output.stdout).unwrap();
        let verdict =
            protocol::validate(&request, protocol::parse_response(&line).unwrap()).unwrap();
        match expect {
            Some(selection) => match verdict {
                protocol::Verdict::Selected { selections, .. } => {
                    assert_eq!(selections, vec![selection])
                }
                other => panic!("expected a selection, got {other:?}"),
            },
            None => assert_eq!(verdict, protocol::Verdict::Cancelled),
        }
    }
}

#[test]
fn a_chooser_picks_a_region_or_several_sources() {
    if run_isolated(
        "TIDEWM_CHOOSER_REGION_CHILD",
        concat!(
            module_path!(),
            "::a_chooser_picks_a_region_or_several_sources"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();
    harness.fixture.state.config.screencast.chooser_regions = true;

    // The fixture output is 1000x600 at scale 1; the region hangs over its
    // right edge, so the stream gets the 100 pixels on it.
    let region = harness.run(PICK_REGION).try_recv().unwrap().unwrap();
    let sent: Request =
        serde_json::from_slice(&std::fs::read(harness.request_path()).unwrap()).unwrap();
    assert!(sent.regions && !sent.multiple);
    assert_eq!(region.len(), 1);
    let ScreencastSource::Region {
        output,
        region: rect,
    } = &region[0].source
    else {
        panic!("a region source, got {:?}", region[0].source);
    };
    assert_eq!(output, &sent.outputs[0].name);
    assert_eq!(
        (rect.x, rect.y, rect.width, rect.height),
        (900, 100, 100, 200)
    );
    assert_eq!((region[0].width, region[0].height), (100, 200));
    assert_eq!(region[0].source_type, MONITOR);
    assert!(matches!(
        region[0].identity,
        Some(crate::screencast::restore::RestoreTarget::Region { .. })
    ));

    // Two selections are a fallback to the built-in picker for a request
    // that wants one source.
    let rx = harness.run(PICK_MONITOR_AND_WINDOW);
    assert!(rx.try_recv().is_err(), "the built-in picker took over");
    assert!(harness.fixture.state.screencast_picker.is_some());
    harness.fixture.state.screencast_picker = None;

    harness.multiple = true;
    let both = harness
        .run(PICK_MONITOR_AND_WINDOW)
        .try_recv()
        .unwrap()
        .unwrap();
    let sent: Request =
        serde_json::from_slice(&std::fs::read(harness.request_path()).unwrap()).unwrap();
    assert!(sent.multiple);
    let kinds: Vec<u32> = both.iter().map(|choice| choice.source_type).collect();
    assert_eq!(kinds, vec![MONITOR, WINDOW]);

    // Two regions that clamp to the same rectangle are one stream.
    let same = harness
        .run(PICK_SAME_REGION_TWICE)
        .try_recv()
        .unwrap()
        .unwrap();
    assert_eq!(same.len(), 1, "{same:?}");

    // Without `chooser_regions` a region answer is not offered.
    harness.fixture.state.config.screencast.chooser_regions = false;
    let rx = harness.run(PICK_REGION);
    assert!(rx.try_recv().is_err(), "the built-in picker took over");
    harness.fixture.state.screencast_picker = None;
    println!("region and multiple selections checked");
}

/// Without a chooser the built-in picker opens for a lone monitor, so its
/// region button is within reach.
#[test]
fn a_lone_monitor_opens_the_built_in_picker() {
    if run_isolated(
        "TIDEWM_PICKER_LONE_MONITOR_CHILD",
        concat!(module_path!(), "::a_lone_monitor_opens_the_built_in_picker"),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();
    let (tx, rx) = mpsc::sync_channel(1);
    harness
        .fixture
        .state
        .open_screencast_picker(MONITOR, Default::default(), Vec::new(), tx);
    assert!(rx.try_recv().is_err(), "the picker waits for the user");
    assert!(harness.fixture.state.screencast_picker.is_some());
    harness.press(Keysym::Escape);
    assert!(matches!(rx.try_recv(), Ok(None)));
    println!("lone monitor picker checked");
}

/// A newer request replaces the picker, and the region drag it started
/// has nobody to answer: it ends with the picker.
#[test]
fn replacing_the_picker_ends_its_region_drag() {
    if run_isolated(
        "TIDEWM_PICKER_REPLACE_DRAG_CHILD",
        concat!(
            module_path!(),
            "::replacing_the_picker_ends_its_region_drag"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();
    let (tx, _first) = mpsc::sync_channel(1);
    let state = &mut harness.fixture.state;
    state.open_screencast_picker(MONITOR, Default::default(), Vec::new(), tx);
    assert!(state.screencast_picker.is_some());
    assert!(state.begin_picker_region_pick());
    assert!(state.region_pick.is_some());

    let (tx, _second) = mpsc::sync_channel(1);
    state.open_screencast_picker(MONITOR, Default::default(), Vec::new(), tx);
    assert!(state.screencast_picker.is_some(), "the new picker shows");
    assert!(state.region_pick.is_none(), "the old drag is gone");
    println!("replaced picker drag checked");
}

#[test]
fn a_lone_monitor_asks_the_chooser_only_when_it_picks_regions() {
    if run_isolated(
        "TIDEWM_CHOOSER_LONE_MONITOR_CHILD",
        concat!(
            module_path!(),
            "::a_lone_monitor_asks_the_chooser_only_when_it_picks_regions"
        ),
        CONFIG,
    ) {
        return;
    }
    let mut harness = Harness::new();
    harness.fixture.state.config.screencast.chooser_cmd = "sh -c 'sleep 30'".to_string();

    // A chooser that never declared regions: the only monitor is shared
    // without a prompt, as before choosers could pick regions.
    let (tx, rx) = mpsc::sync_channel(1);
    harness
        .fixture
        .state
        .open_screencast_picker(MONITOR, Default::default(), Vec::new(), tx);
    let answered = rx.try_recv().expect("answered at once").expect("a source");
    assert_eq!(answered.len(), 1);
    assert_eq!(answered[0].source_type, MONITOR);
    let screencast = harness.fixture.state.screencast.as_ref().unwrap();
    assert!(!screencast.chooser.is_pending());

    // With `chooser_regions` the chooser is asked, so it can narrow it.
    harness.fixture.state.config.screencast.chooser_regions = true;
    let (tx, rx) = mpsc::sync_channel(1);
    harness
        .fixture
        .state
        .open_screencast_picker(MONITOR, Default::default(), Vec::new(), tx);
    assert!(rx.try_recv().is_err(), "the chooser owns the request");
    let screencast = harness.fixture.state.screencast.as_ref().unwrap();
    assert!(screencast.chooser.is_pending());
    harness.fixture.state.cancel_screencast_chooser();
    assert!(matches!(rx.try_recv(), Ok(None)));
    println!("lone monitor checked");
}
