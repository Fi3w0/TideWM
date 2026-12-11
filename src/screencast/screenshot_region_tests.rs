use super::*;

#[test]
fn a_picked_region_is_read_from_the_reply() {
    let line = r#"{"ok":true,"data":{"output":"DP-1","x":40,"y":30,"width":320,"height":200,"layout_x":2600,"layout_y":30}}"#;
    assert_eq!(
        parse_picked(line),
        Picked::Region {
            output: "DP-1".into(),
            region: Rectangle::new((40, 30).into(), (320, 200).into()),
        }
    );
}

#[test]
fn every_way_the_drag_can_end_without_a_region_is_a_cancel() {
    for reason in [
        "cancelled",
        "timed out waiting for a region",
        "replaced by a newer pick request",
        "client disconnected",
    ] {
        let line = format!(r#"{{"ok":false,"error":"{reason}"}}"#);
        assert_eq!(parse_picked(&line), Picked::Cancelled, "{reason}");
    }
    // A refusal is an error, not the user saying no.
    for reason in [
        "the session is locked",
        "the screencast picker is open",
        "the output changed during the pick",
    ] {
        let line = format!(r#"{{"ok":false,"error":"{reason}"}}"#);
        assert_eq!(
            parse_picked(&line),
            Picked::Failed(reason.into()),
            "{reason}"
        );
    }
}

#[test]
fn a_reply_with_no_usable_region_fails() {
    for line in [
        "not json",
        r#"{"ok":true,"data":null}"#,
        r#"{"ok":true,"data":{"output":"","x":0,"y":0,"width":5,"height":5}}"#,
        r#"{"ok":true,"data":{"output":"DP-1","x":0,"y":0,"width":0,"height":5}}"#,
        r#"{"ok":true,"data":{"output":"DP-1","x":-1,"y":0,"width":5,"height":5}}"#,
        r#"{"ok":true,"data":{"output":"DP-1","x":0,"y":0,"width":5000000,"height":5}}"#,
        r#"{"ok":true,"data":{"output":"DP-1","x":0,"y":0,"width":5.5,"height":5}}"#,
    ] {
        assert!(matches!(parse_picked(line), Picked::Failed(_)), "{line}");
    }
    let long = format!(
        r#"{{"ok":true,"data":{{"output":"{}","x":0,"y":0,"width":5,"height":5}}}}"#,
        "o".repeat(MAX_OUTPUT_NAME + 1)
    );
    assert!(matches!(parse_picked(&long), Picked::Failed(_)));
}

#[test]
fn an_app_that_cancelled_waits_before_it_may_ask_again() {
    let start = Instant::now();
    let mut cooldown = Cooldown::default();
    assert!(!cooldown.active("org.example.A", start));
    cooldown.start("org.example.A", start);
    assert!(cooldown.active("org.example.A", start));
    assert!(cooldown.active("org.example.A", start + COOLDOWN - Duration::from_millis(1)));
    // Another app, and the same app once the wait is over, are free.
    assert!(!cooldown.active("org.example.B", start));
    assert!(!cooldown.active("org.example.A", start + COOLDOWN));
    // Host applications share the empty id.
    cooldown.start("", start);
    assert!(cooldown.active("", start));
}

#[test]
fn the_cooldown_remembers_a_bounded_number_of_apps() {
    let start = Instant::now();
    let mut cooldown = Cooldown::default();
    for index in 0..MAX_COOLDOWN_APPS * 3 {
        cooldown.start(
            &format!("app.n{index}"),
            start + Duration::from_millis(index as u64),
        );
    }
    assert!(cooldown.until.len() <= MAX_COOLDOWN_APPS);
    // The newest is still waiting; the oldest were let go first.
    let last = MAX_COOLDOWN_APPS * 3 - 1;
    let now = start + Duration::from_millis(last as u64);
    assert!(cooldown.active(&format!("app.n{last}"), now));
    assert!(!cooldown.active("app.n0", now));
}

#[test]
fn the_overlay_line_names_the_app_safely() {
    assert_eq!(
        requested_by(Some("Firefox"), "org.mozilla.firefox"),
        "Screenshot requested by Firefox"
    );
    assert_eq!(
        requested_by(None, "org.mozilla.firefox"),
        "Screenshot requested by org.mozilla.firefox"
    );
    assert_eq!(requested_by(None, ""), "Screenshot requested by An app");
    assert_eq!(
        requested_by(Some("  \u{1b}[31mEvil\n  "), ""),
        "Screenshot requested by [31mEvil"
    );
    // A name of only control characters falls back to the id.
    assert_eq!(
        requested_by(Some("\u{7}\u{8}"), "org.a.B"),
        "Screenshot requested by org.a.B"
    );
    let long = requested_by(Some(&"w".repeat(10_000)), "");
    assert_eq!(
        long.chars().count(),
        "Screenshot requested by ".len() + MAX_CAPTION_NAME
    );
}

mod compositor {
    use super::*;
    use crate::handlers::pointer_fixture::{run_isolated, Fixture};
    use crate::screencast::screenshot_request::Crop;
    use smithay::backend::input::InputTime;
    use std::io::Read;
    use std::os::unix::net::UnixStream;

    const CONFIG: &str = "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 0\nanimations {\n enabled = false\n}\n";
    const BTN_LEFT: u32 = 0x110;

    fn capture(
        fixture: &mut Fixture,
        output: &str,
        region: Rectangle<i32, Logical>,
    ) -> Result<Vec<crate::screencast::screenshot_request::Shot>, &'static str> {
        let (reply, answer) = mpsc::sync_channel(1);
        fixture
            .state
            .handle_screenshot_request(ScreenshotRequest::CaptureRegion {
                output: output.to_string(),
                region,
                reply,
            });
        answer.recv().unwrap()
    }

    fn the_portal_drags_and_captures_one_output() {
        let (mut fixture, _) = Fixture::with_window();
        // The drag runs as a `pick-region` whose client is the portal.
        let (ours, theirs) = UnixStream::pair().unwrap();
        fixture
            .state
            .handle_screenshot_request(ScreenshotRequest::PickRegion {
                stream: theirs,
                caption: "Screenshot requested by Test".into(),
            });
        assert!(fixture.state.region_pick.is_some());
        fixture
            .state
            .region_pick_button(BTN_LEFT, true, (100.0, 80.0).into());
        fixture
            .state
            .region_pick_pointer_to((420.0, 230.0).into(), InputTime::from_millis(1));
        fixture
            .state
            .region_pick_button(BTN_LEFT, false, (420.0, 230.0).into());
        assert!(fixture.state.region_pick.is_none());
        let mut line = String::new();
        let mut ours = ours;
        ours.read_to_string(&mut line).unwrap();
        let Picked::Region { output, region } = parse_picked(&line) else {
            panic!("no region in {line}");
        };
        assert_eq!(region, Rectangle::new((100, 80).into(), (320, 150).into()));

        // The capture is of that output alone, with its rectangle as the crop.
        let shots = capture(&mut fixture, &output, region).unwrap();
        assert_eq!(shots.len(), 1);
        assert_eq!(
            shots[0].crop,
            Some(Crop {
                x: 100,
                y: 80,
                width: 320,
                height: 150
            })
        );
        // A region off the output, an output that is gone and a lock fail.
        let off = Rectangle::new((5000, 5000).into(), (10, 10).into());
        assert_eq!(
            capture(&mut fixture, &output, off).err(),
            Some("the region is not on the output")
        );
        assert_eq!(
            capture(&mut fixture, "nowhere", region).err(),
            Some("the output went away")
        );
        fixture.state.session_lock = crate::state::SessionLock::Locked;
        assert_eq!(
            capture(&mut fixture, &output, region).err(),
            Some("the session is locked")
        );
        // A pick under a lock answers with the refusal, which is an error.
        let (ours, theirs) = UnixStream::pair().unwrap();
        fixture
            .state
            .handle_screenshot_request(ScreenshotRequest::PickRegion {
                stream: theirs,
                caption: "Screenshot requested by Test".into(),
            });
        let mut line = String::new();
        let mut ours = ours;
        ours.read_to_string(&mut line).unwrap();
        assert_eq!(
            parse_picked(&line),
            Picked::Failed("the session is locked".into())
        );
        println!("screenshot region checked");
    }

    fn a_portal_pick_never_replaces_a_running_one() {
        let (mut fixture, _) = Fixture::with_window();
        let portal = |fixture: &mut Fixture| {
            let (ours, theirs) = UnixStream::pair().unwrap();
            fixture
                .state
                .handle_screenshot_request(ScreenshotRequest::PickRegion {
                    stream: theirs,
                    caption: "Screenshot requested by Test".into(),
                });
            ours
        };
        let read = |mut ours: UnixStream| {
            let mut line = String::new();
            ours.read_to_string(&mut line).unwrap();
            line
        };

        // The user's own drag keeps the pointer.
        let (mine, theirs) = UnixStream::pair().unwrap();
        fixture
            .state
            .begin_ipc_region_pick(theirs, crate::ipc::ConnectionLease::detached(), None);
        let refused = parse_picked(&read(portal(&mut fixture)));
        assert_eq!(refused, Picked::Failed("another pick is running".into()));
        assert!(fixture.state.region_pick.is_some());
        assert!(fixture
            .state
            .region_pick
            .as_ref()
            .unwrap()
            .caption
            .is_none());
        fixture.state.cancel_region_pick("cancelled");
        drop(mine);

        // So does a waiting pick-color.
        let (colour, theirs) = UnixStream::pair().unwrap();
        fixture.state.begin_pick(
            crate::ipc::PickKind::Color,
            theirs,
            crate::ipc::ConnectionLease::detached(),
            None,
        );
        let refused = parse_picked(&read(portal(&mut fixture)));
        assert_eq!(refused, Picked::Failed("another pick is running".into()));
        assert!(fixture.state.pick_waiting());
        drop(colour);

        // Idle, the portal gets its drag, with the app's line on the overlay.
        fixture.state.cancel_all_picks("cancelled");
        let _waiting = portal(&mut fixture);
        let pick = fixture.state.region_pick.as_ref().expect("the drag runs");
        assert_eq!(
            pick.caption.as_deref(),
            Some("Screenshot requested by Test")
        );
        // And the user can still take the pointer from it.
        let (_mine, theirs) = UnixStream::pair().unwrap();
        fixture
            .state
            .begin_ipc_region_pick(theirs, crate::ipc::ConnectionLease::detached(), None);
        assert!(fixture
            .state
            .region_pick
            .as_ref()
            .unwrap()
            .caption
            .is_none());
        println!("portal pick refusal checked");
    }

    #[test]
    fn the_portal_drags_a_region_and_captures_its_output() {
        if run_isolated(
            "TIDEWM_SCREENSHOT_REGION_CHILD",
            concat!(
                module_path!(),
                "::the_portal_drags_a_region_and_captures_its_output"
            ),
            CONFIG,
        ) {
            return;
        }
        the_portal_drags_and_captures_one_output();
    }

    #[test]
    fn a_portal_pick_is_refused_while_another_pick_runs() {
        if run_isolated(
            "TIDEWM_SCREENSHOT_REFUSAL_CHILD",
            concat!(
                module_path!(),
                "::a_portal_pick_is_refused_while_another_pick_runs"
            ),
            CONFIG,
        ) {
            return;
        }
        a_portal_pick_never_replaces_a_running_one();
    }
}
