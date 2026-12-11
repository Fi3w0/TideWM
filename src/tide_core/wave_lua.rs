//! The sandboxed Lua state behind Wave: only the math, string and table
//! libraries, source-text loaders, and a fixed heap cap.

use std::sync::atomic::{AtomicBool, Ordering};

use mlua::{Lua, StdLib};

/// Default heap ceiling for every config Lua state, the session VM included.
/// The instruction budget does not count allocation, so a loop that keeps
/// doubling a string could otherwise take gigabytes from the compositor.
/// (`string.rep` is also bounded on its own, see `wave_strings`.)
/// A large real config peaks near 120 KiB, thousands of times below this.
/// The `lua_memory_limit` key replaces it once a config has loaded.
pub(crate) const DEFAULT_LUA_MEMORY_LIMIT: usize = 256 * 1024 * 1024;

/// Applies the `lua_memory_limit` key to the config state it was read in,
/// which then runs `on` handlers and `tidectl eval` under the new cap.
pub(crate) fn apply_memory_limit(lua: &Lua, bytes: usize) {
    if let Err(error) = lua.set_memory_limit(bytes) {
        tracing::warn!(%error, "Could not apply lua_memory_limit, keeping the previous cap");
    }
}

/// Logs the first time a script runs into the heap cap, so a runaway script
/// is visible in the journal without one line per attempt. The script itself
/// gets the Lua error on every attempt.
pub(crate) fn log_memory_error_once<T>(result: &mlua::Result<T>) {
    static LOGGED: AtomicBool = AtomicBool::new(false);
    if let Err(error) = result {
        if is_memory_error(error) && !LOGGED.swap(true, Ordering::Relaxed) {
            tracing::warn!(
                "A Wave Lua script hit the heap cap and was stopped; raise lua_memory_limit if it is meant to use that much"
            );
        }
    }
}

fn is_memory_error(error: &mlua::Error) -> bool {
    match error {
        mlua::Error::MemoryError(_) => true,
        mlua::Error::CallbackError { cause, .. } => is_memory_error(cause),
        mlua::Error::WithContext { cause, .. } => is_memory_error(cause),
        mlua::Error::RuntimeError(message) => message.contains("not enough memory"),
        _ => false,
    }
}

/// Lua 5.4 runs precompiled bytecode without verifying it, so a crafted
/// chunk can corrupt the compositor's memory. `load` accepts source text
/// only, and `string.dump` (the usual way to obtain bytecode) is gone.
/// The wrapper keeps `load`'s arity, because it treats an explicit `nil`
/// environment differently from a missing one. Config Lua has no file
/// access, so `loadfile` and `dofile` are removed outright.
const TEXT_ONLY_LOADERS: &str = r##"
local raw_load = load
load = function(chunk, name, _, ...)
    if select("#", ...) > 0 then return raw_load(chunk, name, "t", ...) end
    return raw_load(chunk, name, "t")
end
loadfile = nil
dofile = nil
string.dump = nil
"##;

pub(crate) fn new_lua() -> Result<Lua, String> {
    let lua = Lua::new_with(
        StdLib::MATH | StdLib::STRING | StdLib::TABLE,
        mlua::LuaOptions::default(),
    )
    .map_err(|e| format!("failed to create config Lua state: {e}"))?;
    lua.set_memory_limit(DEFAULT_LUA_MEMORY_LIMIT)
        .map_err(|e| format!("failed to cap config Lua memory: {e}"))?;
    lua.load(TEXT_ONLY_LOADERS)
        .set_name("tidewm-loaders")
        .exec()
        .map_err(|e| format!("failed to restrict config Lua loaders: {e}"))?;
    super::wave_strings::install(&lua)
        .map_err(|e| format!("failed to bound config Lua string functions: {e}"))?;
    Ok(lua)
}

#[cfg(test)]
mod tests {
    use super::new_lua;
    use crate::wave::evaluate;
    use std::path::Path;

    #[test]
    fn config_lua_loads_source_text_only() {
        let lua = new_lua().unwrap();
        assert!(lua
            .load("return string.dump == nil")
            .eval::<bool>()
            .unwrap());
        // Binary chunks are refused even when asked for explicitly.
        let refused: bool = lua
            .load(r#"return load("\27Lua", nil, "b") == nil"#)
            .eval()
            .unwrap();
        assert!(refused);
        // Source text still loads, with and without an environment.
        assert_eq!(
            lua.load(r#"return load("return 7")()"#)
                .eval::<i64>()
                .unwrap(),
            7
        );
        assert_eq!(
            lua.load(r#"return load("return x", "c", "t", { x = 9 })()"#)
                .eval::<i64>()
                .unwrap(),
            9
        );
    }

    #[test]
    fn config_lua_has_no_file_loaders() {
        let lua = new_lua().unwrap();
        assert!(lua
            .load("return loadfile == nil and dofile == nil")
            .eval::<bool>()
            .unwrap());
        for call in ["loadfile('/etc/hostname')", "dofile('/etc/hostname')"] {
            let source = format!("script {{\n    {call}\n}}\n");
            let error = evaluate(&source, Path::new("files.wave")).unwrap_err();
            assert!(error.contains("nil value"), "{call}: {error}");
        }
    }

    #[test]
    fn running_into_the_cap_is_a_memory_error_that_logs_once() {
        let lua = new_lua().unwrap();
        super::apply_memory_limit(&lua, 2 << 20);
        // Under `string.rep`'s own 4 MiB bound, over the 2 MiB cap.
        let result = lua
            .load(r#"return string.rep("x", 3000000)"#)
            .eval::<mlua::LuaString>();
        let error = result.as_ref().map(|_| ()).unwrap_err();
        assert!(super::is_memory_error(error), "{error:?}");
        assert!(!super::is_memory_error(&mlua::Error::runtime("other")));
        // Logging is a side effect only; it never changes the result.
        super::log_memory_error_once(&result);
        super::log_memory_error_once(&result);
    }

    #[test]
    fn config_lua_memory_is_capped() {
        let huge = evaluate(
            "script {\n    local s = \"x\"\n    for _ = 1, 40 do s = s .. s end\n}\n",
            Path::new("huge.wave"),
        )
        .unwrap_err();
        assert!(huge.contains("memory"), "{huge}");
        let lua = new_lua().unwrap();
        assert!(lua
            .load(r#"local s = "x" for _ = 1, 40 do s = s .. s end return s"#)
            .eval::<mlua::LuaString>()
            .is_err());
        // The state stays usable after refusing the allocation.
        assert_eq!(lua.load("return 1 + 1").eval::<i32>().unwrap(), 2);
    }
}
