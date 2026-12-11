//! Programmable timer registry and Lua bindings (`tide.after`, `tide.every`,
//! `tide.cancel`) for Wave configs. Pure scheduling state lives in
//! [`TimerRegistry`] with no calloop dependency; callbacks live in the Lua
//! named registry so dropping the Lua state frees them automatically.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    time::{Duration, Instant},
};

use mlua::{Function, Lua, Table, Value};

/// Maximum number of live timers in one Lua state.
pub(crate) const MAX_TIMERS: usize = 64;
/// Shortest repeating interval accepted by `tide.every`.
pub(crate) const MIN_EVERY: Duration = Duration::from_millis(16);
/// Longest delay or interval accepted by `tide.after` and `tide.every`.
pub(crate) const MAX_DELAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Consecutive callback errors after which a repeating timer is stopped.
pub(crate) const MAX_CONSECUTIVE_FAILURES: u32 = 3;

const MAX_DELAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
const WARN_INTERVAL: Duration = Duration::from_secs(5);
const CALLBACKS_REGISTRY_KEY: &str = "tidewm-timer-callbacks";
const METHODS_REGISTRY_KEY: &str = "tidewm-timer-methods";

#[derive(Default)]
pub(crate) struct TimerRegistry {
    next_id: u64,
    entries: BTreeMap<u64, Entry>,
    last_warn: Option<Instant>,
    suppressed: u32,
}

struct Entry {
    due: Instant,
    interval: Option<Duration>,
    failures: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Finished {
    Rescheduled,
    Removed,
    /// Hit `MAX_CONSECUTIVE_FAILURES` and was removed.
    Stopped,
    /// Cancelled before finishing.
    Gone,
}

impl TimerRegistry {
    pub(crate) fn add(
        &mut self,
        now: Instant,
        delay: Duration,
        repeat: bool,
    ) -> Result<u64, String> {
        let name = if repeat { "tide.every" } else { "tide.after" };
        let kind = if repeat { "interval" } else { "delay" };
        if repeat && delay < MIN_EVERY {
            return Err("tide.every: interval must be at least 16 ms".to_string());
        }
        if delay > MAX_DELAY {
            return Err(format!("{name}: {kind} must be at most 24 hours"));
        }
        if self.len() >= MAX_TIMERS {
            return Err(format!("{name}: timer limit ({MAX_TIMERS}) exceeded"));
        }
        self.next_id += 1;
        let id = self.next_id;
        self.entries.insert(
            id,
            Entry {
                due: now + delay,
                interval: repeat.then_some(delay),
                failures: 0,
            },
        );
        Ok(id)
    }

    pub(crate) fn cancel(&mut self, id: u64) -> bool {
        self.entries.remove(&id).is_some()
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn next_due(&self) -> Option<Instant> {
        self.entries.values().map(|entry| entry.due).min()
    }

    pub(crate) fn due(&self, now: Instant) -> Vec<u64> {
        let mut ready: Vec<(Instant, u64)> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.due <= now)
            .map(|(&id, entry)| (entry.due, id))
            .collect();
        ready.sort_unstable();
        ready.into_iter().map(|(_, id)| id).collect()
    }

    pub(crate) fn finish(&mut self, id: u64, now: Instant, ok: bool) -> Finished {
        let Some(entry) = self.entries.get_mut(&id) else {
            return Finished::Gone;
        };
        let Some(interval) = entry.interval else {
            self.entries.remove(&id);
            return Finished::Removed;
        };
        if ok {
            entry.failures = 0;
        } else {
            entry.failures += 1;
            if entry.failures >= MAX_CONSECUTIVE_FAILURES {
                self.entries.remove(&id);
                return Finished::Stopped;
            }
        }
        // Keep steady cadence when on time, but skip missed ticks so a stall
        // never triggers a burst of catch-up callbacks.
        let next = entry.due + interval;
        entry.due = if next <= now { now + interval } else { next };
        Finished::Rescheduled
    }

    pub(crate) fn warn_gate(&mut self, now: Instant) -> Option<u32> {
        if let Some(last) = self.last_warn {
            if now.saturating_duration_since(last) < WARN_INTERVAL {
                self.suppressed = self.suppressed.saturating_add(1);
                return None;
            }
        }
        self.last_warn = Some(now);
        Some(std::mem::replace(&mut self.suppressed, 0))
    }
}

pub(crate) struct DueTimer {
    pub id: u64,
    pub function: Function,
}

fn registry(lua: &Lua) -> Rc<RefCell<TimerRegistry>> {
    let existing = lua
        .app_data_ref::<Rc<RefCell<TimerRegistry>>>()
        .map(|reg| Rc::clone(&reg));
    if let Some(reg) = existing {
        return reg;
    }
    let reg = Rc::new(RefCell::new(TimerRegistry::default()));
    lua.set_app_data(Rc::clone(&reg));
    reg
}

fn callbacks_table(lua: &Lua) -> mlua::Result<Table> {
    if let Value::Table(table) = lua.named_registry_value::<Value>(CALLBACKS_REGISTRY_KEY)? {
        return Ok(table);
    }
    let table = lua.create_table()?;
    lua.set_named_registry_value(CALLBACKS_REGISTRY_KEY, table.clone())?;
    Ok(table)
}

fn ms_arg(value: Value) -> mlua::Result<f64> {
    let ms = match value {
        Value::Integer(n) => n as f64,
        Value::Number(n) => n,
        Value::UserData(ud) => ud
            .borrow::<crate::wave::DurationValue>()
            .map(|d| d.ms)
            .map_err(|_| mlua::Error::runtime("expected a number of milliseconds or a duration"))?,
        other => {
            return Err(mlua::Error::runtime(format!(
                "expected a number of milliseconds or a duration, got {}",
                other.type_name()
            )));
        }
    };
    if !ms.is_finite() || ms < 0.0 {
        return Err(mlua::Error::runtime(
            "duration must be a finite non-negative number of milliseconds",
        ));
    }
    Ok(ms)
}

fn register_timer(lua: &Lua, value: Value, func: Function, repeat: bool) -> mlua::Result<u64> {
    let ms = ms_arg(value)?;
    let name = if repeat { "tide.every" } else { "tide.after" };
    let kind = if repeat { "interval" } else { "delay" };
    // Reject values above MAX_DELAY before constructing Duration so huge finite
    // floats can never panic Duration::from_secs_f64.
    if ms > MAX_DELAY_MS {
        return Err(mlua::Error::runtime(format!(
            "{name}: {kind} must be at most 24 hours"
        )));
    }
    let delay = if ms == 0.0 {
        Duration::ZERO
    } else {
        Duration::from_secs_f64(ms / 1000.0)
    };
    let reg = registry(lua);
    let id = reg
        .borrow_mut()
        .add(Instant::now(), delay, repeat)
        .map_err(mlua::Error::runtime)?;
    if let Err(err) = callbacks_table(lua).and_then(|table| table.set(id, func)) {
        reg.borrow_mut().cancel(id);
        return Err(err);
    }
    Ok(id)
}

fn methods_table(lua: &Lua) -> mlua::Result<Table> {
    if let Value::Table(table) = lua.named_registry_value::<Value>(METHODS_REGISTRY_KEY)? {
        return Ok(table);
    }
    let methods = lua.create_table()?;
    methods.set(
        "after",
        lua.create_function(|lua, (delay, func): (Value, Function)| {
            register_timer(lua, delay, func, false)
        })?,
    )?;
    methods.set(
        "every",
        lua.create_function(|lua, (interval, func): (Value, Function)| {
            register_timer(lua, interval, func, true)
        })?,
    )?;
    methods.set(
        "cancel",
        lua.create_function(|lua, id: u64| {
            let removed = registry(lua).borrow_mut().cancel(id);
            if removed {
                callbacks_table(lua)?.set(id, Value::Nil)?;
            }
            Ok(removed)
        })?,
    )?;
    lua.set_named_registry_value(METHODS_REGISTRY_KEY, methods.clone())?;
    Ok(methods)
}

/// Attaches `after`, `every` and `cancel` to `tide` via a metatable `__index`
/// so they stay out of `pairs(tide)` and `tidectl eval "tide"` JSON output.
pub(crate) fn attach(lua: &Lua, tide: &Table) -> mlua::Result<()> {
    let mt = lua.create_table()?;
    mt.set("__index", methods_table(lua)?)?;
    tide.set_metatable(Some(mt))?;
    Ok(())
}

pub(crate) fn clear(lua: &Lua) {
    let existing = lua
        .app_data_ref::<Rc<RefCell<TimerRegistry>>>()
        .map(|reg| Rc::clone(&reg));
    if let Some(reg) = existing {
        reg.borrow_mut().clear();
    }
    if let Ok(Value::Table(callbacks)) = lua.named_registry_value::<Value>(CALLBACKS_REGISTRY_KEY) {
        let _ = callbacks.clear();
    }
}

pub(crate) fn next_due(lua: &Lua) -> Option<Instant> {
    lua.app_data_ref::<Rc<RefCell<TimerRegistry>>>()
        .and_then(|reg| reg.borrow().next_due())
}

pub(crate) fn is_live(lua: &Lua, id: u64) -> bool {
    lua.app_data_ref::<Rc<RefCell<TimerRegistry>>>()
        .is_some_and(|reg| reg.borrow().entries.contains_key(&id))
}

/// Opaque identity for `lua`'s timer registry, used to detect a config reload
/// swapping out `config_lua` mid-dispatch.
pub(crate) fn registry_token(lua: &Lua) -> Option<usize> {
    lua.app_data_ref::<Rc<RefCell<TimerRegistry>>>()
        .map(|reg| Rc::as_ptr(&reg) as usize)
}

pub(crate) fn take_due(lua: &Lua, now: Instant) -> Vec<DueTimer> {
    let ids = {
        let Some(reg) = lua.app_data_ref::<Rc<RefCell<TimerRegistry>>>() else {
            return Vec::new();
        };
        let ids = reg.borrow().due(now);
        ids
    };
    if ids.is_empty() {
        return Vec::new();
    }
    let Ok(Value::Table(callbacks)) = lua.named_registry_value::<Value>(CALLBACKS_REGISTRY_KEY)
    else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if let Ok(Value::Function(function)) = callbacks.get::<Value>(id) {
            out.push(DueTimer { id, function });
        }
    }
    out
}

pub(crate) fn finish(lua: &Lua, id: u64, now: Instant, result: &mlua::Result<()>) -> Finished {
    let Some(reg) = lua
        .app_data_ref::<Rc<RefCell<TimerRegistry>>>()
        .map(|reg| Rc::clone(&reg))
    else {
        return Finished::Gone;
    };
    let (outcome, suppressed) = {
        let mut reg = reg.borrow_mut();
        let outcome = reg.finish(id, now, result.is_ok());
        let suppressed = if result.is_err() && outcome != Finished::Stopped {
            reg.warn_gate(now)
        } else {
            None
        };
        (outcome, suppressed)
    };
    if matches!(outcome, Finished::Removed | Finished::Stopped) {
        if let Ok(Value::Table(callbacks)) =
            lua.named_registry_value::<Value>(CALLBACKS_REGISTRY_KEY)
        {
            let _ = callbacks.set(id, Value::Nil);
        }
    }
    if let Err(err) = result {
        let error = crate::wave::remap_handler_error(lua, &err.to_string());
        if outcome == Finished::Stopped {
            tracing::warn!(
                id,
                failures = MAX_CONSECUTIVE_FAILURES,
                %error,
                "Wave every timer stopped after consecutive failures"
            );
        } else if let Some(suppressed) = suppressed {
            if suppressed > 0 {
                tracing::warn!(
                    id,
                    %error,
                    suppressed,
                    "Wave timer callback failed (suppressed earlier warnings)"
                );
            } else {
                tracing::warn!(id, %error, "Wave timer callback failed");
            }
        }
    }
    outcome
}
