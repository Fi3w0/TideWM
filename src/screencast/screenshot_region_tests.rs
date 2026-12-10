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
            .handle_screenshot_request(ScreenshotRequest::PickRegion { stream: theirs });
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
            .handle_screenshot_request(ScreenshotRequest::PickRegion { stream: theirs });
        let mut line = String::new();
        let mut ours = ours;
        ours.read_to_string(&mut line).unwrap();
        assert_eq!(
            parse_picked(&line),
            Picked::Failed("the session is locked".into())
        );
        println!("screenshot region checked");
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
}
