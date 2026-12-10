//! Parser coverage for the window dispatchers with arguments, the monitor
//! step actions and `move-to-workspace-follow`.

use super::*;

fn window(action: &str) -> Option<WindowAction> {
    match parse_action(action) {
        Some(Action::Window(parsed)) => Some(parsed),
        _ => None,
    }
}

#[test]
fn move_window_to_takes_two_signed_integers_in_any_spelling() {
    let expected = Some(WindowAction::MoveTo { x: 100, y: 50 });
    for text in [
        "move-window-to:100,50",
        "move-window-to:100 50",
        "move-window-to 100 50",
        "move-window-to 100,50",
        "move-window-to: 100 , 50",
    ] {
        assert_eq!(window(text), expected, "{text}");
    }
    assert_eq!(
        window("move-window-to:-20,0"),
        Some(WindowAction::MoveTo { x: -20, y: 0 })
    );
    for bad in [
        "move-window-to",
        "move-window-to:",
        "move-window-to:100",
        "move-window-to:1,2,3",
        "move-window-to:a,b",
        "move-window-to:1.5,2",
        "move-window-to:100001,0",
        "move-window-to:0,-100001",
        "move-window-to:99999999999,0",
        "move-window-to:1,2\n",
    ] {
        assert!(parse_action(bad).is_none(), "{bad}");
    }
}

#[test]
fn move_window_to_does_not_swallow_the_monitor_actions() {
    assert!(matches!(
        parse_action("move-window-to-monitor-left"),
        Some(Action::MoveWindowToMonitor(Direction::Left))
    ));
    assert!(matches!(
        parse_action("move-window-to-monitor:DP-1"),
        Some(Action::MoveWindowToMonitorNamed(_))
    ));
}

#[test]
fn resize_window_to_takes_width_and_height_within_bounds() {
    let expected = Some(WindowAction::ResizeTo {
        width: 800,
        height: 600,
    });
    for text in [
        "resize-window-to:800x600",
        "resize-window-to:800X600",
        "resize-window-to:800,600",
        "resize-window-to 800 600",
        "resize-window-to 800x600",
    ] {
        assert_eq!(window(text), expected, "{text}");
    }
    for bad in [
        "resize-window-to",
        "resize-window-to:800",
        "resize-window-to:0x600",
        "resize-window-to:800x0",
        "resize-window-to:-5x10",
        "resize-window-to:16385x10",
        "resize-window-to:10x600x2",
        "resize-window-to:widexhigh",
    ] {
        assert!(parse_action(bad).is_none(), "{bad}");
    }
}

#[test]
fn kill_and_signal_window_use_a_fixed_signal_list() {
    assert_eq!(
        window("kill-window"),
        Some(WindowAction::Signal(WindowSignal::Kill))
    );
    assert!(parse_action("kill-window:9").is_none());
    assert_eq!(
        window("signal-window"),
        Some(WindowAction::Signal(WindowSignal::Term)),
        "SIGTERM is the default"
    );
    for (text, signal) in [
        ("signal-window:KILL", WindowSignal::Kill),
        ("signal-window:sigkill", WindowSignal::Kill),
        ("signal-window usr1", WindowSignal::Usr1),
        ("signal-window:SIGSTOP", WindowSignal::Stop),
        ("signal-window:15", WindowSignal::Term),
        ("signal-window:9", WindowSignal::Kill),
    ] {
        assert_eq!(window(text), Some(WindowAction::Signal(signal)), "{text}");
    }
    for bad in [
        "signal-window:0",
        "signal-window:-9",
        "signal-window:SEGV",
        "signal-window:64",
        "signal-window:TERM KILL",
    ] {
        assert!(parse_action(bad).is_none(), "{bad}");
    }
}

#[test]
fn urgent_actions_take_an_optional_window_id() {
    for (name, change) in [
        ("set-urgent", UrgentChange::Set),
        ("unset-urgent", UrgentChange::Unset),
        ("toggle-urgent", UrgentChange::Toggle),
    ] {
        assert_eq!(
            window(name),
            Some(WindowAction::Urgent {
                change,
                window: None
            })
        );
        assert_eq!(
            window(&format!("{name}:42")),
            Some(WindowAction::Urgent {
                change,
                window: Some(42)
            })
        );
        assert_eq!(
            window(&format!("{name} 7")),
            Some(WindowAction::Urgent {
                change,
                window: Some(7)
            })
        );
        assert!(parse_action(&format!("{name}:0")).is_none());
        assert!(parse_action(&format!("{name}:abc")).is_none());
        assert!(parse_action(&format!("{name}:-1")).is_none());
    }
    // `focus-urgent` stays its own action.
    assert!(matches!(
        parse_action("focus-urgent"),
        Some(Action::FocusUrgent)
    ));
}

#[test]
fn monitor_step_and_follow_actions_parse() {
    for (text, step) in [
        ("focus-monitor-next", MonitorStep::Next),
        ("focus-monitor-previous", MonitorStep::Previous),
        ("focus-monitor-last", MonitorStep::Last),
    ] {
        assert!(
            matches!(parse_action(text), Some(Action::FocusMonitorStep(s)) if s == step),
            "{text}"
        );
        assert!(parse_action(&format!("{text}:1")).is_none(), "{text}:1");
    }
    assert!(matches!(
        parse_action("move-to-workspace-follow:3"),
        Some(Action::MoveToWorkspaceFollow(WorkspaceRef::Number(3)))
    ));
    assert!(matches!(
        parse_action("move-to-workspace-follow:web"),
        Some(Action::MoveToWorkspaceFollow(WorkspaceRef::Name(name))) if name == "web"
    ));
    // The plain action keeps staying put.
    assert!(matches!(
        parse_action("move-to-workspace:3"),
        Some(Action::MoveToWorkspace(WorkspaceRef::Number(3)))
    ));
}

#[test]
fn unparsed_window_actions_report_their_usage() {
    for (action, needle) in [
        ("move-window-to:foo", "usage: move-window-to"),
        ("resize-window-to:0x0", "usage: resize-window-to"),
        ("signal-window:SEGV", "usage: signal-window"),
        ("set-urgent:zero", "usage: set-urgent"),
    ] {
        let error = unparsed_action_error(action);
        assert!(error.starts_with(needle), "{action}: {error}");
    }
    assert_eq!(
        unparsed_action_error("move-window-to-nowhere"),
        "unknown action: move-window-to-nowhere"
    );
}

#[test]
fn window_actions_are_valid_binds() {
    let mut warnings = Vec::new();
    for action in [
        "move-window-to:0,0",
        "resize-window-to:640x480",
        "kill-window",
        "signal-window:TERM",
        "toggle-urgent",
        "focus-monitor-next",
        "move-to-workspace-follow:2",
    ] {
        assert!(
            parse_keybind("Super+F1", action, true, &mut warnings).is_some(),
            "{action}"
        );
    }
    assert!(warnings.is_empty(), "{warnings:?}");
}
