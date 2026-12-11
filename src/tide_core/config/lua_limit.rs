//! `lua_memory_limit`: the heap ceiling of the config Lua state. The state
//! starts with the default cap (`wave::DEFAULT_LUA_MEMORY_LIMIT`) so a config
//! cannot run away while it is read; the key is applied to the same state
//! once the config has loaded, which is the state `on` handlers and
//! `tidectl eval` keep using.

/// Smallest accepted cap. The sandbox itself and a large real config fit
/// well under it; anything lower would only break the config.
const MIN_BYTES: u64 = 1 << 20;

/// Largest accepted cap, so the value fits a 32-bit `usize` as well.
const MAX_BYTES: u64 = 4 << 30;

/// Parses a size such as `256MiB` or `512MB`. `None` outside the accepted
/// range, which the caller reports and ignores.
pub(super) fn parse(value: &str) -> Option<usize> {
    let bytes = crate::wave::parse_size_bytes(value)?;
    if !(MIN_BYTES..MAX_BYTES).contains(&bytes) {
        return None;
    }
    usize::try_from(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::wave;

    fn staged_lua(config: &str) -> mlua::Lua {
        // A per-call counter keeps parallel tests out of each other's
        // directory (configs of the same length used to share one).
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tidewm-lua-limit-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.wave");
        std::fs::write(&path, config).unwrap();
        let result = Config::reload_staged_from(&path, &wave::TideInfo::default());
        let _ = std::fs::remove_dir_all(&dir);
        result.expect("config loads").0
    }

    /// The cap a state is running under, read by swapping it for "none".
    fn limit_of(lua: &mlua::Lua) -> usize {
        let limit = lua.set_memory_limit(0).unwrap();
        lua.set_memory_limit(limit).unwrap();
        limit
    }

    #[test]
    fn sizes_parse_inside_the_accepted_range_only() {
        assert_eq!(parse("256MiB"), Some(256 << 20));
        assert_eq!(parse("512MB"), Some(512_000_000));
        assert_eq!(parse("1MiB"), Some(1 << 20));
        assert_eq!(parse("1KiB"), None);
        assert_eq!(parse("0"), None);
        assert_eq!(parse("8GiB"), None);
        assert_eq!(parse("lots"), None);
    }

    #[test]
    fn the_default_cap_is_256_mib() {
        let lua = staged_lua("terminal = kitty\n");
        assert_eq!(limit_of(&lua), 256 << 20);
        assert_eq!(wave::new_lua().map(|lua| limit_of(&lua)), Ok(256 << 20));
    }

    #[test]
    fn the_key_sets_the_cap_and_a_script_past_it_gets_a_lua_error() {
        let lua = staged_lua("lua_memory_limit = 2MiB\n");
        assert_eq!(limit_of(&lua), 2 << 20);
        // 3 MB is under `string.rep`'s own 4 MiB bound but over the cap.
        let error = lua
            .load(r#"return string.rep("x", 3000000)"#)
            .eval::<mlua::LuaString>()
            .unwrap_err();
        assert!(error.to_string().contains("memory"), "{error}");
        // The compositor keeps running: the same state still works.
        assert_eq!(lua.load("return 1 + 1").eval::<i32>().unwrap(), 2);
    }

    #[test]
    fn an_out_of_range_value_keeps_the_default() {
        let lua = staged_lua("lua_memory_limit = 1KiB\n");
        assert_eq!(limit_of(&lua), 256 << 20);
    }
}
