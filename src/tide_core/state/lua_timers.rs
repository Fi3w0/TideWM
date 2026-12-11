//! Calloop scheduling for Wave Lua timers (`tide.after`, `tide.every`).
//!
//! One calloop `Timer` source tracks the earliest due instant in the active
//! session Lua state and re-arms whenever Lua code may have changed the
//! registry (startup, event handlers, timer callbacks, `tidectl eval`, or
//! config reload). Timers keep running while the session is locked; do not
//! special-case the lock state here.

use std::time::{Duration, Instant};

use smithay::reexports::calloop::{
    timer::{TimeoutAction, Timer},
    LoopHandle, RegistrationToken,
};

use super::Tide;

/// Maximum wall time spent running due timer callbacks in a single calloop
/// wake, so a burst of slow timers cannot stall input or rendering.
const WAKE_BUDGET: Duration = Duration::from_millis(25);

#[derive(Default)]
pub(crate) struct LuaRuntime {
    pub(super) handler_depth: u32,
    source: Option<(RegistrationToken, Instant)>,
}

impl LuaRuntime {
    /// Creates the state and arms the timer source for timers a startup config registered.
    pub(crate) fn start(lua: &mlua::Lua, handle: &LoopHandle<'static, Tide>) -> Self {
        let mut runtime = Self::default();
        runtime.sync(lua, handle);
        runtime
    }

    fn sync(&mut self, lua: &mlua::Lua, handle: &LoopHandle<'static, Tide>) {
        let next = crate::wave_timers::next_due(lua);
        if self.source.map(|(_, armed)| armed) == next {
            return;
        }
        if let Some((token, _)) = self.source.take() {
            handle.remove(token);
        }
        let Some(due) = next else {
            return;
        };
        match handle.insert_source(Timer::from_deadline(due), |_, _, state: &mut Tide| {
            state.lua_runtime.source = None;
            state.run_due_lua_timers();
            state.sync_lua_timers();
            TimeoutAction::Drop
        }) {
            Ok(token) => self.source = Some((token, due)),
            Err(err) => tracing::warn!(%err, "Failed to register Wave timer source"),
        }
    }
}

impl Tide {
    pub(crate) fn sync_lua_timers(&mut self) {
        self.lua_runtime.sync(&self.config_lua, &self.loop_handle);
    }

    fn run_due_lua_timers(&mut self) {
        let now = Instant::now();
        let due = crate::wave_timers::take_due(&self.config_lua, now);
        if due.is_empty() {
            return;
        }
        let owner = crate::wave_timers::registry_token(&self.config_lua);
        self.sync_tide();
        let started = Instant::now();
        for timer in due {
            if started.elapsed() >= WAKE_BUDGET {
                break;
            }
            if crate::wave_timers::registry_token(&self.config_lua) != owner {
                break;
            }
            if !crate::wave_timers::is_live(&self.config_lua, timer.id) {
                continue;
            }
            let result = match crate::wave::set_handler_active(&self.config_lua, true) {
                Ok(()) => {
                    let call_result = crate::wave::with_execution_budget(
                        &self.config_lua,
                        crate::wave::ExecutionBudget::Handler,
                        || timer.function.call::<()>(()),
                    );
                    if let Err(err) = crate::wave::set_handler_active(&self.config_lua, false) {
                        tracing::warn!(%err, "Failed to clear Wave handler active flag");
                    }
                    call_result
                }
                Err(err) => Err(err),
            };
            let finished_at = Instant::now();
            crate::wave_timers::finish(&self.config_lua, timer.id, finished_at, &result);
            self.drain_lua_actions();
        }
    }
}

#[cfg(test)]
#[path = "lua_timers_tests.rs"]
mod lua_timers_tests;
