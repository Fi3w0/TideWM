//! The sandboxed Lua state behind Wave: only the math, string and table
//! libraries, source-text loaders, and a fixed heap cap.

use mlua::{Lua, StdLib};

/// Heap ceiling for every config Lua state, the session VM included. The
/// instruction budget does not count allocation, so a loop that keeps
/// doubling a string could otherwise take gigabytes from the compositor.
/// (`string.rep` is also bounded on its own, see `wave_strings`.)
/// A large real config peaks near 120 KiB, hundreds of times below this.
const LUA_MEMORY_LIMIT: usize = 64 * 1024 * 1024;

/// Lua 5.4 runs precompiled bytecode without verifying it, so a crafted
/// chunk can corrupt the compositor's memory. Every loader accepts source
/// text only, and `string.dump` (the usual way to obtain bytecode) is gone.
/// The wrappers keep each function's arity, because `load` treats an
/// explicit `nil` environment differently from a missing one.
const TEXT_ONLY_LOADERS: &str = r##"
local raw_load, raw_loadfile = load, loadfile
load = function(chunk, name, _, ...)
    if select("#", ...) > 0 then return raw_load(chunk, name, "t", ...) end
    return raw_load(chunk, name, "t")
end
loadfile = function(path, _, ...)
    if select("#", ...) > 0 then return raw_loadfile(path, "t", ...) end
    return raw_loadfile(path, "t")
end
dofile = function(path)
    local chunk, err = raw_loadfile(path, "t")
    if not chunk then error(err, 2) end
    return chunk()
end
string.dump = nil
"##;

pub(crate) fn new_lua() -> Result<Lua, String> {
    let lua = Lua::new_with(
        StdLib::MATH | StdLib::STRING | StdLib::TABLE,
        mlua::LuaOptions::default(),
    )
    .map_err(|e| format!("failed to create config Lua state: {e}"))?;
    lua.set_memory_limit(LUA_MEMORY_LIMIT)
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
