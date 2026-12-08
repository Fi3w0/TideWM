//! Argument checking with lstrlib's own messages (`luaL_check*`).

use super::{fault, Res};
use mlua::{Lua, MultiValue, Value};

/// `luaL_typename`.
pub(super) fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Nil => "nil",
        Value::Boolean(_) => "boolean",
        Value::Integer(_) | Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Table(_) => "table",
        Value::Function(_) => "function",
        Value::Thread(_) => "thread",
        _ => "userdata",
    }
}

pub(super) fn arg_error<T>(name: &str, n: usize, message: &str) -> Res<T> {
    fault(format!("bad argument #{n} to '{name}' ({message})"))
}

fn type_error<T>(name: &str, n: usize, expected: &str, args: &MultiValue) -> Res<T> {
    let got = args.get(n - 1).map_or("no value", type_name);
    arg_error(name, n, &format!("{expected} expected, got {got}"))
}

/// A string argument as bytes; numbers convert as `luaL_checklstring` does.
pub(super) fn check_string(
    lua: &Lua,
    args: &MultiValue,
    n: usize,
    name: &str,
) -> Res<mlua::LuaString> {
    let value = args.get(n - 1).cloned().unwrap_or(Value::Nil);
    match lua.coerce_string(value)? {
        Some(text) => Ok(text),
        None => type_error(name, n, "string", args),
    }
}

/// An optional string argument (`luaL_optlstring`).
pub(super) fn opt_string(
    lua: &Lua,
    args: &MultiValue,
    n: usize,
    name: &str,
) -> Res<Option<mlua::LuaString>> {
    match args.get(n - 1) {
        None | Some(Value::Nil) => Ok(None),
        Some(_) => check_string(lua, args, n, name).map(Some),
    }
}

/// An integer argument (`luaL_checkinteger`).
pub(super) fn check_integer(lua: &Lua, args: &MultiValue, n: usize, name: &str) -> Res<i64> {
    let value = args.get(n - 1).cloned().unwrap_or(Value::Nil);
    if let Some(integer) = lua.coerce_integer(value.clone())? {
        return Ok(integer);
    }
    if lua.coerce_number(value)?.is_some() {
        return arg_error(name, n, "number has no integer representation");
    }
    type_error(name, n, "number", args)
}

/// An optional integer argument (`luaL_optinteger`).
pub(super) fn opt_integer(
    lua: &Lua,
    args: &MultiValue,
    n: usize,
    name: &str,
    default: i64,
) -> Res<i64> {
    match args.get(n - 1) {
        None | Some(Value::Nil) => Ok(default),
        Some(_) => check_integer(lua, args, n, name),
    }
}

/// `lua_toboolean` of an argument.
pub(super) fn truthy(args: &MultiValue, n: usize) -> bool {
    !matches!(
        args.get(n - 1),
        None | Some(Value::Nil | Value::Boolean(false))
    )
}

/// `posrelatI`: a 1-based start position, counted from the end when negative,
/// clamped to at least 1.
pub(super) fn start_position(position: i64, len: usize) -> usize {
    if position > 0 {
        position as usize
    } else if position == 0 || position < -(len as i64) {
        1
    } else {
        (len as i64 + position + 1) as usize
    }
}
