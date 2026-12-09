use std::time::Duration;

use smithay::input::keyboard::Keysym;

use super::{HoldPress, HoldTracker, PressResult, ReleaseResult};
use crate::config::Mods;

const DELAY: Duration = Duration::from_millis(400);

fn super_mods() -> Mods {
    Mods {
        logo: true,
        ..Mods::default()
    }
}

fn press_spec(
    code: u32,
    hold: &'static str,
    tap: Option<&'static str>,
    mods: Mods,
    helpers: Vec<Keysym>,
) -> HoldPress<&'static str, u32> {
    HoldPress {
        code,
        hold,
        tap,
        mods,
        helpers,
        delay: DELAY,
        ctx: 7,
    }
}

#[test]
fn hold_only_fires_on_timer_and_swallows_release() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id, delay } =
        tracker.press(press_spec(24, "quit", None, super_mods(), Vec::new()))
    else {
        panic!("expected Started");
    };
    assert_eq!(delay, DELAY);
    assert_eq!(tracker.fire(id), Some(("quit", 7)));
    assert_eq!(tracker.release(24), ReleaseResult::Swallow { id });
    assert_eq!(tracker.release(24), ReleaseResult::Untracked);
}

#[test]
fn short_press_on_hold_only_does_nothing_and_swallows_release() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id, .. } =
        tracker.press(press_spec(24, "quit", None, super_mods(), Vec::new()))
    else {
        panic!("expected Started");
    };
    assert_eq!(tracker.release(24), ReleaseResult::Swallow { id });
    assert_eq!(tracker.fire(id), None);
}

#[test]
fn tap_plus_hold_fires_tap_on_early_release_and_ignores_late_timer() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id, .. } = tracker.press(press_spec(
        24,
        "quit",
        Some("close"),
        super_mods(),
        Vec::new(),
    )) else {
        panic!("expected Started");
    };
    assert_eq!(
        tracker.release(24),
        ReleaseResult::Tap {
            id,
            action: "close",
            ctx: 7
        }
    );
    assert_eq!(tracker.fire(id), None);
}

#[test]
fn tap_plus_hold_fires_hold_on_timer_and_never_fires_tap_on_release() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id, .. } = tracker.press(press_spec(
        24,
        "quit",
        Some("close"),
        super_mods(),
        Vec::new(),
    )) else {
        panic!("expected Started");
    };
    assert_eq!(tracker.fire(id), Some(("quit", 7)));
    assert_eq!(tracker.release(24), ReleaseResult::Swallow { id });
}

#[test]
fn repeat_press_is_ignored_in_pending_fired_and_cancelled_phases() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id, .. } = tracker.press(press_spec(
        24,
        "quit",
        Some("close"),
        super_mods(),
        Vec::new(),
    )) else {
        panic!("expected Started");
    };
    assert_eq!(
        tracker.press(press_spec(
            24,
            "quit",
            Some("close"),
            super_mods(),
            Vec::new()
        )),
        PressResult::Repeat
    );
    assert_eq!(tracker.fire(id), Some(("quit", 7)));
    assert_eq!(
        tracker.press(press_spec(
            24,
            "quit",
            Some("close"),
            super_mods(),
            Vec::new()
        )),
        PressResult::Repeat
    );
    assert!(tracker.release(24) == ReleaseResult::Swallow { id });

    let PressResult::Started { id: id2, .. } = tracker.press(press_spec(
        24,
        "quit",
        Some("close"),
        super_mods(),
        Vec::new(),
    )) else {
        panic!("expected Started after release");
    };
    assert_eq!(tracker.cancel_pending(), vec![id2]);
    assert_eq!(
        tracker.press(press_spec(
            24,
            "quit",
            Some("close"),
            super_mods(),
            Vec::new()
        )),
        PressResult::Repeat
    );
    assert_eq!(tracker.release(24), ReleaseResult::Swallow { id: id2 });
}

#[test]
fn modifier_release_cancels_hold_and_tap_while_swallowing_trigger_release() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id, .. } = tracker.press(press_spec(
        24,
        "quit",
        Some("close"),
        super_mods(),
        Vec::new(),
    )) else {
        panic!("expected Started");
    };
    // Extra modifier added does not cancel while Super stays held.
    let super_and_shift = Mods {
        logo: true,
        shift: true,
        ..Mods::default()
    };
    assert!(tracker.modifiers_changed(super_and_shift).is_empty());

    // Dropping Super cancels the pending hold and returns its id.
    assert_eq!(tracker.modifiers_changed(Mods::default()), vec![id]);
    assert_eq!(tracker.fire(id), None);
    assert_eq!(tracker.release(24), ReleaseResult::Swallow { id });
}

#[test]
fn helper_release_cancels_hold_and_swallows_trigger_release() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id, .. } = tracker.press(press_spec(
        35,
        "hold-h",
        Some("tap-h"),
        Mods::default(),
        vec![Keysym::p],
    )) else {
        panic!("expected Started");
    };
    assert!(tracker.helper_released(&[Keysym::r]).is_empty());
    assert_eq!(tracker.helper_released(&[Keysym::p]), vec![id]);
    assert_eq!(tracker.fire(id), None);
    assert_eq!(tracker.release(35), ReleaseResult::Swallow { id });
}

#[test]
fn cancel_pending_and_cancel_entry_swallow_later_release() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id, .. } = tracker.press(press_spec(
        24,
        "quit",
        Some("close"),
        super_mods(),
        Vec::new(),
    )) else {
        panic!("expected Started");
    };
    assert_eq!(tracker.cancel_pending(), vec![id]);
    assert!(tracker.cancel_pending().is_empty());
    assert_eq!(tracker.fire(id), None);
    assert_eq!(tracker.release(24), ReleaseResult::Swallow { id });

    let PressResult::Started { id: id2, .. } = tracker.press(press_spec(
        25,
        "quit",
        Some("close"),
        super_mods(),
        Vec::new(),
    )) else {
        panic!("expected Started");
    };
    assert!(tracker.cancel_entry(id2));
    assert!(!tracker.cancel_entry(id2));
    assert!(!tracker.cancel_entry(9999));
    assert_eq!(tracker.release(25), ReleaseResult::Swallow { id: id2 });
}

#[test]
fn clear_drops_everything_and_returns_only_pending_ids() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id: pending_id, .. } =
        tracker.press(press_spec(24, "a", None, super_mods(), Vec::new()))
    else {
        panic!("expected Started");
    };
    let PressResult::Started { id: fired_id, .. } =
        tracker.press(press_spec(25, "b", None, super_mods(), Vec::new()))
    else {
        panic!("expected Started");
    };
    assert_eq!(tracker.fire(fired_id), Some(("b", 7)));

    let pending = tracker.clear();
    assert_eq!(pending, vec![pending_id]);
    assert_eq!(tracker.release(24), ReleaseResult::Untracked);
    assert_eq!(tracker.release(25), ReleaseResult::Untracked);
    assert_eq!(tracker.fire(pending_id), None);
}

#[test]
fn two_independent_keys_can_be_tracked_at_once() {
    let mut tracker = HoldTracker::default();
    let PressResult::Started { id: id_a, .. } = tracker.press(press_spec(
        24,
        "hold-a",
        Some("tap-a"),
        super_mods(),
        Vec::new(),
    )) else {
        panic!("expected Started");
    };
    let PressResult::Started { id: id_b, .. } = tracker.press(press_spec(
        25,
        "hold-b",
        Some("tap-b"),
        super_mods(),
        Vec::new(),
    )) else {
        panic!("expected Started");
    };
    assert_ne!(id_a, id_b);
    assert_eq!(tracker.fire(id_a), Some(("hold-a", 7)));
    assert_eq!(
        tracker.release(25),
        ReleaseResult::Tap {
            id: id_b,
            action: "tap-b",
            ctx: 7
        }
    );
    assert_eq!(tracker.release(24), ReleaseResult::Swallow { id: id_a });
}

#[test]
fn unknown_id_and_double_fire_return_none() {
    let mut tracker: HoldTracker<&str, u32> = HoldTracker::default();
    assert_eq!(tracker.fire(42), None);
    let PressResult::Started { id, .. } =
        tracker.press(press_spec(24, "quit", None, super_mods(), Vec::new()))
    else {
        panic!("expected Started");
    };
    assert_eq!(tracker.fire(id), Some(("quit", 7)));
    assert_eq!(tracker.fire(id), None);
}
