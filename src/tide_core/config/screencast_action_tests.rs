use super::*;

fn parsed(text: &str) -> Option<(u64, TargetSpec)> {
    match parse(text) {
        Some(Action::ScreencastTarget(Target { id, spec })) => Some((id, spec)),
        _ => None,
    }
}

#[test]
fn screencast_target_parses_window_and_output_targets() {
    assert_eq!(
        parsed("screencast-target 3 window 12"),
        Some((3, TargetSpec::Window(Some(12))))
    );
    assert_eq!(
        parsed("screencast-target:3 window focused"),
        Some((3, TargetSpec::Window(None)))
    );
    assert_eq!(
        parsed("screencast-target  7   output   DP-4 "),
        Some((7, TargetSpec::Output(Some("DP-4".into()))))
    );
    assert_eq!(
        parsed("screencast-target 7 OUTPUT Focused"),
        Some((7, TargetSpec::Output(None)))
    );
    assert_eq!(
        parsed("screencast-target 1 output Some Panel"),
        Some((1, TargetSpec::Output(Some("Some Panel".into()))))
    );
}

#[test]
fn screencast_target_rejects_malformed_actions() {
    for bad in [
        "screencast-target",
        "screencast-target 3",
        "screencast-target 3 window",
        "screencast-target 3 window ",
        "screencast-target 0 window 1",
        "screencast-target -1 window 1",
        "screencast-target x window 1",
        "screencast-target 3 window 0",
        "screencast-target 3 window DP-4",
        "screencast-target 3 monitor DP-4",
        "screencast-targets 3 window 1",
        "screencast-targetx 3 window 1",
    ] {
        assert!(parsed(bad).is_none(), "{bad}");
    }
}

#[test]
fn screencast_forget_parses_exactly() {
    assert!(matches!(
        parse("screencast-forget"),
        Some(Action::ScreencastForget)
    ));
    for bad in [
        "screencast-forget-x",
        "screencast-forget 3",
        "screencast-forgets",
    ] {
        assert!(parse(bad).is_none(), "{bad}");
    }
}

#[test]
fn the_other_screencast_actions_still_parse() {
    assert!(matches!(
        parse("screencast-stop:4"),
        Some(Action::ScreencastStop(4))
    ));
    assert!(matches!(
        parse("screencast-answer 2 {}"),
        Some(Action::ScreencastAnswer(_))
    ));
}
