//! KeyboardMonitor grab and watch state machine, including the session
//! lock gate. No real DBus connection.

use super::*;

/// No real DBus connection -- `process_key`'s own logic is a pure
/// state machine over `KeyboardGrabs`, exercisable directly the same
/// way this project already tests other logic real hardware/injection
/// tools in this sandbox can't reach (see AGENT.md's own "test the
/// underlying state-mutating function directly" precedent). The
/// The receiver stays alive for the test: a disconnected DBus consumer
/// deliberately makes production fail open and discard active grabs.
fn state() -> (AccessibilityState, std::sync::mpsc::Receiver<KeyEventMsg>) {
    let (to_dbus, from_compositor) = std::sync::mpsc::sync_channel(16);
    (
        AccessibilityState {
            grabs: Arc::new(Mutex::new(KeyboardGrabs::default())),
            to_dbus,
            dbus_backpressured: AtomicBool::new(false),
            tree: None,
        },
        from_compositor,
    )
}

const DELAY: Duration = Duration::from_millis(200);

#[test]
fn ungrabbed_key_always_passes() {
    let (state, _receiver) = state();
    let sym = Keysym::a;
    assert_eq!(
        state.process_key(DELAY, Duration::ZERO, false, 0, sym, 0, 30),
        KbMonBlock::Pass
    );
    assert_eq!(
        state.process_key(DELAY, Duration::from_millis(1), true, 0, sym, 0, 30),
        KbMonBlock::Pass
    );
}

#[test]
fn full_grab_blocks_every_key_press_and_its_matching_release() {
    let (state, _receiver) = state();
    state.grabs.lock().unwrap().clients.insert(
        OwnedUniqueName::try_from(":1.1").unwrap(),
        ClientGrab {
            grabbed: true,
            ..Default::default()
        },
    );
    let sym = Keysym::a;

    assert_eq!(
        state.process_key(DELAY, Duration::ZERO, false, 0, sym, 0, 30),
        KbMonBlock::Block
    );
    // The matching release must also be blocked (suppressed_keys
    // tracking), not just the press.
    assert_eq!(
        state.process_key(DELAY, Duration::from_millis(50), true, 0, sym, 0, 30),
        KbMonBlock::Block
    );
    // Released and no longer suppressed: a *third* "release" (e.g. a
    // stray autorepeat artifact) passes through again rather than
    // blocking forever.
    assert_eq!(
        state.process_key(DELAY, Duration::from_millis(60), true, 0, sym, 0, 30),
        KbMonBlock::Pass
    );
}

#[test]
fn grabbed_key_release_keeps_press_recipients_after_modifier_release() {
    let (state, receiver) = state();
    let client = OwnedUniqueName::try_from(":1.1").unwrap();
    let control = Keysym::Control_L;
    let key = Keysym::a;
    {
        let mut grabs = state.grabs.lock().unwrap();
        grabs.clients.insert(
            client.clone(),
            ClientGrab {
                modifiers: HashSet::from([control]),
                ..Default::default()
            },
        );
        grabs.rebuild_grabbed_mods();
    }

    assert_eq!(
        state.process_key(DELAY, Duration::from_secs(1), false, 0, control, 0, 29),
        KbMonBlock::ModifierFirstPress
    );
    assert_eq!(
        state.process_key(DELAY, Duration::from_secs(1), false, 4, key, 97, 30),
        KbMonBlock::Block
    );
    assert_eq!(
        state.process_key(DELAY, Duration::from_secs(2), true, 0, control, 0, 29),
        KbMonBlock::ModifierFirstPress
    );
    assert_eq!(
        state.process_key(DELAY, Duration::from_secs(2), true, 0, key, 97, 30),
        KbMonBlock::Block
    );

    let messages: Vec<_> = receiver.try_iter().collect();
    assert_eq!(messages.len(), 4);
    assert_eq!(messages[3].destination, client);
    assert!(messages[3].released);
    assert_eq!(messages[3].keysym, key.raw());
}

#[test]
fn grabbed_modifier_double_tap_within_repeat_delay_passes_through() {
    let (state, _receiver) = state();
    let sym = Keysym::Super_L;
    {
        let mut data = state.grabs.lock().unwrap();
        data.clients.insert(
            OwnedUniqueName::try_from(":1.1").unwrap(),
            ClientGrab {
                modifiers: HashSet::from([sym]),
                ..Default::default()
            },
        );
        // The real `SetKeyGrabs` DBus handler always calls this after
        // touching `modifiers` -- `grabbed_mods` is a derived index,
        // not recomputed lazily, so skipping it here would test a
        // state `process_key` never actually sees in production.
        data.rebuild_grabbed_mods();
    }

    // Realistic-scale timestamps, not test-local small numbers: `time`
    // is a monotonic-clock reading in real use (e.g. milliseconds
    // since boot), so it's always far larger than the repeat delay --
    // a `last_press` timestamp that defaults to `Duration::ZERO` (no
    // prior press recorded yet) must never accidentally look "recent"
    // relative to it, or the very first press of a session would
    // wrongly pass through as a double-tap. And a real keyboard always
    // alternates press/release for the same key -- three presses in a
    // row with no release between them (what an earlier version of
    // this test did) isn't a sequence a real keyboard can produce, and
    // trips the *separate* already-pressed-key suppression instead of
    // the double-tap path this test means to exercise.
    let base = Duration::from_secs(1000);
    let at = |ms: u64| base + Duration::from_millis(ms);

    // First press: grabbed, and specifically the "don't touch XKB
    // state" variant since this IS a grabbed modifier.
    assert_eq!(
        state.process_key(DELAY, at(0), false, 0, sym, 0, 125),
        KbMonBlock::ModifierFirstPress
    );
    assert_eq!(
        state.process_key(DELAY, at(10), true, 0, sym, 0, 125),
        KbMonBlock::ModifierFirstPress
    );

    // Second press within the repeat-delay window of the *first*
    // press: treated as an ordinary keypress (e.g. the a11y tool's
    // own "tap modifier alone" gesture), not grabbed -- and so is its
    // release.
    assert_eq!(
        state.process_key(DELAY, at(50), false, 0, sym, 0, 125),
        KbMonBlock::Pass
    );
    assert_eq!(
        state.process_key(DELAY, at(60), true, 0, sym, 0, 125),
        KbMonBlock::Pass
    );

    // A press well after the delay window (measured from the *second*
    // press) is grabbed again.
    assert_eq!(
        state.process_key(DELAY, at(500), false, 0, sym, 0, 125),
        KbMonBlock::ModifierFirstPress
    );
}

#[test]
fn rebuilding_grabbed_modifiers_prunes_old_press_timestamps() {
    let mut grabs = KeyboardGrabs::default();
    grabs
        .grabbed_mod_last_press
        .insert(Keysym::Super_L, Duration::from_secs(1));
    grabs.rebuild_grabbed_mods();
    assert!(grabs.grabbed_mod_last_press.is_empty());
}

#[test]
fn empty_client_state_is_reclaimed_without_touching_suppression() {
    let departing = OwnedUniqueName::try_from(":1.1").unwrap();
    let remaining = OwnedUniqueName::try_from(":1.2").unwrap();
    let key = Keysym::a;
    let other_key = Keysym::b;
    let mut grabs = KeyboardGrabs::default();
    grabs
        .clients
        .insert(departing.clone(), ClientGrab::default());
    grabs.clients.insert(
        remaining.clone(),
        ClientGrab {
            watched: true,
            ..Default::default()
        },
    );
    grabs.suppressed_keys.insert(key);
    grabs
        .pressed_recipients
        .insert(key, HashSet::from([departing.clone(), remaining.clone()]));
    grabs
        .pressed_recipients
        .insert(other_key, HashSet::from([departing.clone()]));

    assert!(grabs.prune_client_if_empty(&departing));
    assert!(!grabs.clients.contains_key(&departing));
    assert_eq!(
        grabs.pressed_recipients.get(&key),
        Some(&HashSet::from([remaining]))
    );
    assert!(!grabs.pressed_recipients.contains_key(&other_key));
    assert!(grabs.suppressed_keys.contains(&key));
}

#[test]
fn active_client_state_is_not_pruned() {
    let cases = [
        ClientGrab {
            watched: true,
            ..Default::default()
        },
        ClientGrab {
            grabbed: true,
            ..Default::default()
        },
        ClientGrab {
            modifiers: HashSet::from([Keysym::Super_L]),
            ..Default::default()
        },
        ClientGrab {
            keystrokes: vec![(Keysym::a, 0)],
            ..Default::default()
        },
    ];

    for (index, client) in cases.into_iter().enumerate() {
        let name = OwnedUniqueName::try_from(format!(":1.{}", index + 1)).unwrap();
        let mut grabs = KeyboardGrabs::default();
        grabs.clients.insert(name.clone(), client);
        assert!(!grabs.prune_client_if_empty(&name));
        assert!(grabs.clients.contains_key(&name));
    }
}

#[test]
fn unsubscribing_after_press_still_blocks_release_without_delivery() {
    let (state, receiver) = state();
    let client = OwnedUniqueName::try_from(":1.1").unwrap();
    let key = Keysym::a;
    state.grabs.lock().unwrap().clients.insert(
        client.clone(),
        ClientGrab {
            grabbed: true,
            ..Default::default()
        },
    );

    assert_eq!(
        state.process_key(DELAY, Duration::ZERO, false, 0, key, 0, 30),
        KbMonBlock::Block
    );
    receiver.try_recv().unwrap();
    {
        let mut grabs = state.grabs.lock().unwrap();
        grabs.clients.get_mut(&client).unwrap().grabbed = false;
        assert!(grabs.prune_client_if_empty(&client));
    }

    assert_eq!(
        state.process_key(DELAY, Duration::from_millis(1), true, 0, key, 0, 30),
        KbMonBlock::Block
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn watch_only_client_never_blocks_but_still_gets_queued_a_key_event() {
    let (to_dbus, from_compositor) = std::sync::mpsc::sync_channel(1);
    let state = AccessibilityState {
        grabs: Arc::new(Mutex::new(KeyboardGrabs::default())),
        to_dbus,
        dbus_backpressured: AtomicBool::new(false),
        tree: None,
    };
    state.grabs.lock().unwrap().clients.insert(
        OwnedUniqueName::try_from(":1.1").unwrap(),
        ClientGrab {
            watched: true,
            ..Default::default()
        },
    );
    let sym = Keysym::a;

    assert_eq!(
        state.process_key(DELAY, Duration::ZERO, false, 0, sym, 97, 30),
        KbMonBlock::Pass
    );
    let msg = from_compositor
        .try_recv()
        .expect("watched client should have been queued a KeyEvent");
    assert_eq!(msg.keysym, sym.raw());
    assert_eq!(msg.unichar, 97);
    assert!(!msg.released);
}

#[test]
fn dbus_backpressure_discards_grabs_and_fails_open() {
    let (to_dbus, _from_compositor) = std::sync::mpsc::sync_channel(1);
    let state = AccessibilityState {
        grabs: Arc::new(Mutex::new(KeyboardGrabs::default())),
        to_dbus,
        dbus_backpressured: AtomicBool::new(false),
        tree: None,
    };
    state.grabs.lock().unwrap().clients.insert(
        OwnedUniqueName::try_from(":1.1").unwrap(),
        ClientGrab {
            grabbed: true,
            ..Default::default()
        },
    );

    assert_eq!(
        state.process_key(DELAY, Duration::ZERO, false, 0, Keysym::a, 0, 30),
        KbMonBlock::Block
    );
    assert_eq!(
        state.process_key(DELAY, Duration::from_millis(1), false, 0, Keysym::b, 0, 48,),
        KbMonBlock::Pass
    );
    let grabs = state.grabs.lock().unwrap();
    assert!(grabs.clients.is_empty());
    assert!(grabs.suppressed_keys.is_empty());
}

fn watch_all(monitor: &AccessibilityState) {
    monitor.grabs.lock().unwrap().clients.insert(
        OwnedUniqueName::try_from(":1.1").unwrap(),
        ClientGrab {
            watched: true,
            grabbed: true,
            ..Default::default()
        },
    );
}

#[test]
fn a_locked_session_hides_keys_from_watchers_and_fails_open() {
    use crate::state::SessionLock;
    // `Locking` takes the same branch; its locker cannot be built here.
    let (monitor, receiver) = state();
    watch_all(&monitor);
    for released in [false, true] {
        assert_eq!(
            monitor.process_key_gated(
                &SessionLock::Locked,
                DELAY,
                Duration::ZERO,
                released,
                0,
                Keysym::a,
                97,
                30
            ),
            KbMonBlock::Pass
        );
    }
    assert_eq!(receiver.try_iter().count(), 0, "a key reached a watcher");

    // Unlocked, the same watcher hears the key and its grab holds.
    let (monitor, receiver) = state();
    watch_all(&monitor);
    assert_eq!(
        monitor.process_key_gated(
            &SessionLock::Unlocked,
            DELAY,
            Duration::ZERO,
            false,
            0,
            Keysym::a,
            97,
            30
        ),
        KbMonBlock::Block
    );
    assert_eq!(receiver.try_iter().count(), 1);
}

#[test]
fn a_key_grabbed_before_the_lock_is_not_stuck_after_it() {
    use crate::state::SessionLock;
    let (monitor, _receiver) = state();
    watch_all(&monitor);
    let key = |lock: &SessionLock, released: bool| {
        monitor.process_key_gated(lock, DELAY, Duration::ZERO, released, 0, Keysym::a, 97, 30)
    };
    assert_eq!(key(&SessionLock::Unlocked, false), KbMonBlock::Block);
    // Released behind the lock screen: the monitor forgets the press.
    assert_eq!(key(&SessionLock::Locked, true), KbMonBlock::Pass);
    monitor.grabs.lock().unwrap().clients.clear();
    assert_eq!(key(&SessionLock::Unlocked, false), KbMonBlock::Pass);
}

#[test]
fn a_shortcuts_inhibitor_skips_new_keys_but_not_the_release_of_a_seen_press() {
    let (monitor, _receiver) = state();
    watch_all(&monitor);
    let key = Keysym::a;
    // No inhibitor: nothing is skipped.
    assert!(!monitor.skips_inhibited_key(false, false, key));
    // Inhibited: a fresh press and a release of an unseen press are skipped.
    assert!(monitor.skips_inhibited_key(true, false, key));
    assert!(monitor.skips_inhibited_key(true, true, key));

    // A press the monitor grabbed before the inhibitor appeared still gets
    // its release through, so the grab is not left stuck.
    assert_eq!(
        monitor.process_key(DELAY, Duration::ZERO, false, 0, key, 97, 30),
        KbMonBlock::Block
    );
    assert!(monitor.skips_inhibited_key(true, false, key));
    assert!(!monitor.skips_inhibited_key(true, true, key));
    assert_eq!(
        monitor.process_key(DELAY, Duration::from_millis(5), true, 0, key, 97, 30),
        KbMonBlock::Block
    );
    assert!(monitor.skips_inhibited_key(true, true, key));
}
