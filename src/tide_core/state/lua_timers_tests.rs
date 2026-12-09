use std::time::Duration;

use smithay::reexports::{calloop::EventLoop, wayland_server::Display};

use super::Tide;
use crate::handlers::pointer_fixture::run_isolated;

#[test]
fn lua_timers_fire_cancel_self_and_clear_on_lua_swap() {
    if run_isolated(
        "TIDEWM_LUA_TIMERS_CHILD",
        concat!(
            module_path!(),
            "::lua_timers_fire_cancel_self_and_clear_on_lua_swap"
        ),
        "welcome_hint = false\n",
    ) {
        return;
    }

    let mut event_loop = EventLoop::try_new().unwrap();
    let mut state = Tide::new(&mut event_loop, Display::new().unwrap(), "winit");

    // 1. One-shot `tide.after` fires via calloop and empties the registry.
    state
        .config_lua
        .load("fired = false; tide.after(10, function() fired = true end)")
        .exec()
        .unwrap();
    state.sync_lua_timers();
    assert!(state.lua_runtime.source.is_some());

    for _ in 0..20 {
        event_loop
            .dispatch(Some(Duration::from_millis(50)), &mut state)
            .unwrap();
        if state
            .config_lua
            .globals()
            .get::<bool>("fired")
            .unwrap_or(false)
        {
            break;
        }
    }
    assert!(state.config_lua.globals().get::<bool>("fired").unwrap());
    assert!(crate::wave_timers::next_due(&state.config_lua).is_none());
    assert!(state.lua_runtime.source.is_none());

    // 2. Repeating `tide.every` cancels itself from inside its callback and stops.
    state
        .config_lua
        .load(
            "ticks = 0
             local id
             id = tide.every(20, function()
                 ticks = ticks + 1
                 if ticks >= 2 then
                     tide.cancel(id)
                 end
             end)",
        )
        .exec()
        .unwrap();
    state.sync_lua_timers();
    assert!(state.lua_runtime.source.is_some());

    for _ in 0..30 {
        event_loop
            .dispatch(Some(Duration::from_millis(30)), &mut state)
            .unwrap();
        if crate::wave_timers::next_due(&state.config_lua).is_none() {
            break;
        }
    }
    assert_eq!(state.config_lua.globals().get::<i64>("ticks").unwrap(), 2);
    assert!(crate::wave_timers::next_due(&state.config_lua).is_none());
    assert!(state.lua_runtime.source.is_none());

    for _ in 0..3 {
        event_loop
            .dispatch(Some(Duration::from_millis(30)), &mut state)
            .unwrap();
    }
    assert_eq!(state.config_lua.globals().get::<i64>("ticks").unwrap(), 2);

    // 3. Swapping `config_lua` to a fresh state removes any armed calloop source.
    state
        .config_lua
        .load("tide.after(60000, function() end)")
        .exec()
        .unwrap();
    state.sync_lua_timers();
    assert!(state.lua_runtime.source.is_some());

    state.config_lua = crate::wave::new_lua().unwrap();
    state.sync_lua_timers();
    assert!(state.lua_runtime.source.is_none());
}
