use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::wave::{build_tide_table, lua_value_to_json, new_lua, resolve_with_lua, TideInfo};
use crate::wave_timers::{
    clear, finish, next_due, take_due, Finished, TimerRegistry, MAX_CONSECUTIVE_FAILURES,
    MAX_DELAY, MAX_TIMERS, MIN_EVERY,
};

fn setup_lua() -> mlua::Lua {
    let lua = new_lua().unwrap();
    let tide = build_tide_table(&lua, &TideInfo::default()).unwrap();
    lua.globals().set("tide", tide).unwrap();
    lua
}

#[test]
fn after_and_every_schedule_and_finish() {
    let mut reg = TimerRegistry::default();
    let t0 = Instant::now();

    let after_id = reg.add(t0, Duration::from_millis(100), false).unwrap();
    let every_id = reg.add(t0, Duration::from_millis(150), true).unwrap();
    assert_eq!(reg.len(), 2);
    assert_eq!(reg.next_due(), Some(t0 + Duration::from_millis(100)));

    assert!(reg.due(t0 + Duration::from_millis(99)).is_empty());
    assert_eq!(reg.due(t0 + Duration::from_millis(100)), vec![after_id]);
    // `due` does not mutate the registry.
    assert_eq!(reg.len(), 2);

    assert_eq!(
        reg.finish(after_id, t0 + Duration::from_millis(100), true),
        Finished::Removed
    );
    assert_eq!(reg.len(), 1);
    assert_eq!(reg.next_due(), Some(t0 + Duration::from_millis(150)));

    // On-time repeating timer preserves steady cadence (due + interval).
    assert_eq!(reg.due(t0 + Duration::from_millis(160)), vec![every_id]);
    assert_eq!(
        reg.finish(every_id, t0 + Duration::from_millis(160), true),
        Finished::Rescheduled
    );
    assert_eq!(reg.next_due(), Some(t0 + Duration::from_millis(300)));

    // After a long stall, missed ticks are skipped instead of bursting.
    let stalled = t0 + Duration::from_millis(1_000);
    assert_eq!(reg.due(stalled), vec![every_id]);
    assert_eq!(reg.finish(every_id, stalled, true), Finished::Rescheduled);
    assert_eq!(reg.next_due(), Some(stalled + Duration::from_millis(150)));
    assert!(reg.due(stalled).is_empty());
}

#[test]
fn due_and_next_due_order_by_deadline_then_id() {
    let mut reg = TimerRegistry::default();
    let t0 = Instant::now();

    let late = reg.add(t0, Duration::from_millis(300), false).unwrap();
    let early_a = reg.add(t0, Duration::from_millis(100), false).unwrap();
    let early_b = reg.add(t0, Duration::from_millis(100), false).unwrap();
    let mid = reg.add(t0, Duration::from_millis(200), false).unwrap();

    assert_eq!(reg.next_due(), Some(t0 + Duration::from_millis(100)));
    assert_eq!(
        reg.due(t0 + Duration::from_millis(200)),
        vec![early_a, early_b, mid]
    );
    assert_eq!(
        reg.due(t0 + Duration::from_millis(300)),
        vec![early_a, early_b, mid, late]
    );
}

#[test]
fn cancel_and_clear_do_not_reuse_ids() {
    let mut reg = TimerRegistry::default();
    let t0 = Instant::now();

    let first = reg.add(t0, Duration::from_millis(50), false).unwrap();
    let second = reg.add(t0, Duration::from_millis(50), false).unwrap();
    assert!(reg.cancel(first));
    assert!(!reg.cancel(first));
    assert!(!reg.cancel(999));
    assert_eq!(reg.len(), 1);

    reg.clear();
    assert_eq!(reg.len(), 0);
    assert_eq!(reg.next_due(), None);

    let third = reg.add(t0, Duration::from_millis(50), false).unwrap();
    assert!(third > second);
}

#[test]
fn registry_enforces_bounds() {
    let mut reg = TimerRegistry::default();
    let t0 = Instant::now();

    assert!(reg.add(t0, Duration::ZERO, false).is_ok());
    assert!(reg.add(t0, MIN_EVERY, true).is_ok());
    assert!(reg.add(t0, MAX_DELAY, false).is_ok());
    assert!(reg.add(t0, MAX_DELAY, true).is_ok());

    let err = reg
        .add(t0, MIN_EVERY - Duration::from_millis(1), true)
        .unwrap_err();
    assert!(err.contains("16 ms"), "{err}");

    let too_long = MAX_DELAY + Duration::from_millis(1);
    assert!(reg.add(t0, too_long, false).is_err());
    assert!(reg.add(t0, too_long, true).is_err());

    reg.clear();
    for _ in 0..MAX_TIMERS {
        reg.add(t0, Duration::from_millis(50), false).unwrap();
    }
    assert_eq!(reg.len(), MAX_TIMERS);
    assert!(reg.add(t0, Duration::from_millis(50), false).is_err());
}

#[test]
fn failure_policy_and_self_cancel() {
    let mut reg = TimerRegistry::default();
    let t0 = Instant::now();

    // Failed one-shot timer is removed immediately.
    let after_id = reg.add(t0, Duration::from_millis(50), false).unwrap();
    assert_eq!(
        reg.finish(after_id, t0 + Duration::from_millis(50), false),
        Finished::Removed
    );
    assert_eq!(reg.len(), 0);

    // Repeating timer tolerates failures below limit and resets on success.
    let every_id = reg.add(t0, Duration::from_millis(50), true).unwrap();
    let mut now = t0 + Duration::from_millis(50);
    for _ in 0..(MAX_CONSECUTIVE_FAILURES - 1) {
        assert_eq!(reg.finish(every_id, now, false), Finished::Rescheduled);
        now += Duration::from_millis(50);
    }
    assert_eq!(reg.finish(every_id, now, true), Finished::Rescheduled);
    now += Duration::from_millis(50);

    for _ in 0..(MAX_CONSECUTIVE_FAILURES - 1) {
        assert_eq!(reg.finish(every_id, now, false), Finished::Rescheduled);
        now += Duration::from_millis(50);
    }
    assert_eq!(reg.finish(every_id, now, false), Finished::Stopped);
    assert_eq!(reg.len(), 0);

    // Cancelling from inside the timer's own callback reports Gone.
    let self_id = reg.add(t0, Duration::from_millis(50), true).unwrap();
    assert!(reg.cancel(self_id));
    assert_eq!(
        reg.finish(self_id, t0 + Duration::from_millis(50), true),
        Finished::Gone
    );
}

#[test]
fn warn_gate_rate_limits_and_counts_suppressed() {
    let mut reg = TimerRegistry::default();
    let t0 = Instant::now();

    assert_eq!(reg.warn_gate(t0), Some(0));
    assert_eq!(reg.warn_gate(t0 + Duration::from_secs(1)), None);
    assert_eq!(reg.warn_gate(t0 + Duration::from_secs(4)), None);
    assert_eq!(reg.warn_gate(t0 + Duration::from_secs(5)), Some(2));
    assert_eq!(reg.warn_gate(t0 + Duration::from_secs(6)), None);
    assert_eq!(reg.warn_gate(t0 + Duration::from_secs(11)), Some(1));
}

#[test]
fn lua_api_registers_cancels_and_validates_arguments() {
    let lua = setup_lua();

    let (id1, id2): (u64, u64) = lua
        .load("return tide.after(0, function() end), tide.every(16.5, function() end)")
        .eval()
        .unwrap();
    assert!(id2 > id1);

    let first_cancel: bool = lua
        .load(format!("return tide.cancel({id1})"))
        .eval()
        .unwrap();
    let second_cancel: bool = lua
        .load(format!("return tide.cancel({id1})"))
        .eval()
        .unwrap();
    assert!(first_cancel);
    assert!(!second_cancel);
    assert!(lua
        .load(format!("return tide.cancel({id2})"))
        .eval::<bool>()
        .unwrap());
    assert!(next_due(&lua).is_none());

    // Invalid delays/intervals and non-function callbacks must return Lua errors.
    for expr in [
        "tide.after(0/0, function() end)",
        "tide.after(-1, function() end)",
        "tide.after(1/0, function() end)",
        "tide.after(-1/0, function() end)",
        "tide.after(1e300, function() end)",
        "tide.after(24 * 60 * 60 * 1000 + 1, function() end)",
        "tide.after('500', function() end)",
        "tide.after(nil, function() end)",
        "tide.after({}, function() end)",
        "tide.after(100, 'not a function')",
        "tide.every(15, function() end)",
        "tide.every(100, 42)",
    ] {
        assert!(lua.load(expr).exec().is_err(), "expected error for: {expr}");
    }
}

#[test]
fn lua_api_hides_methods_from_pairs_and_json_and_survives_rebuild() {
    let lua = setup_lua();

    // Timer functions live on the metatable's __index, not raw keys on `tide`.
    let listed: Vec<String> = lua
        .load(
            "local keys = {}
             for k, _ in pairs(tide) do keys[#keys + 1] = k end
             return keys",
        )
        .eval()
        .unwrap();
    for method in ["after", "every", "cancel"] {
        assert!(!listed.iter().any(|k| k == method), "{listed:?}");
    }
    let tide_val: mlua::Value = lua.globals().get("tide").unwrap();
    assert!(lua_value_to_json(tide_val).is_ok());

    let id: u64 = lua
        .load("return tide.after(500, function() end)")
        .eval()
        .unwrap();

    // Rebuilding the `tide` table (as `sync_tide` does) preserves live timers and methods.
    let rebuilt = build_tide_table(&lua, &TideInfo::default()).unwrap();
    lua.globals().set("tide", rebuilt).unwrap();
    assert!(lua
        .load(format!("return tide.cancel({id})"))
        .eval::<bool>()
        .unwrap());

    // `clear` empties both the registry and the stored Lua callbacks.
    lua.load("tide.after(0, function() end)").exec().unwrap();
    assert!(next_due(&lua).is_some());
    clear(&lua);
    assert!(next_due(&lua).is_none());
    assert!(take_due(&lua, Instant::now() + Duration::from_secs(1)).is_empty());
}

#[test]
fn lua_finish_removes_stopped_repeating_timer() {
    let lua = setup_lua();
    let id: u64 = lua
        .load("return tide.every(20, function() error('boom') end)")
        .eval()
        .unwrap();
    let mut now = Instant::now() + Duration::from_millis(30);
    for expected in [
        Finished::Rescheduled,
        Finished::Rescheduled,
        Finished::Stopped,
    ] {
        let due = take_due(&lua, now);
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].id, id);
        let result = due[0].function.call::<()>(());
        assert!(result.is_err());
        assert_eq!(finish(&lua, id, now, &result), expected);
        now += Duration::from_millis(30);
    }
    assert!(next_due(&lua).is_none());
    assert!(take_due(&lua, now).is_empty());
}

#[test]
fn wave_duration_value_works_and_round_one_timers_are_discarded() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "tidewm-wave-timers-test-{}-{nonce}.wave",
        std::process::id()
    ));
    std::fs::write(
        &path,
        "@delay = 500ms\nscript {\n    registered_id = tide.after(delay, function() end)\n}\n",
    )
    .unwrap();

    let lua = new_lua().unwrap();
    let resolved = resolve_with_lua(&lua, &TideInfo::default(), &path);
    let _ = std::fs::remove_file(&path);
    resolved.unwrap();

    // Round 1 registered timer 1 and was cleared; round 2 registered timer 2.
    let id: u64 = lua.globals().get("registered_id").unwrap();
    assert!(id >= 2, "expected round-1 timer to be cleared, got id {id}");
    assert!(next_due(&lua).is_some());
    assert!(lua
        .load(format!("return tide.cancel({id})"))
        .eval::<bool>()
        .unwrap());
    assert!(next_due(&lua).is_none());

    // Negative DurationValue is rejected.
    assert!(lua
        .load("tide.after(-delay, function() end)")
        .exec()
        .is_err());
}
