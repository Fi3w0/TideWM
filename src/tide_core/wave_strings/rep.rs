//! `string.rep` with a size limit. Lua 5.4 spends one loop iteration per
//! repeat even when the string is empty, so `string.rep("", 2^31)` takes
//! seconds without allocating anything, and a long one-byte repeat costs a
//! loop iteration per byte under the heap cap.

use super::args::{check_integer, check_string, opt_string};
use super::{fault, Res, MAX_RESULT};
use mlua::{Lua, MultiValue};

pub(super) fn rep(lua: &Lua, args: MultiValue) -> Res<mlua::LuaString> {
    let name = "rep";
    let subject = check_string(lua, &args, 1, name)?;
    let times = check_integer(lua, &args, 2, name)?;
    let separator = opt_string(lua, &args, 3, name)?;
    let (unit, gap) = (
        subject.as_bytes().len(),
        separator.as_ref().map_or(0, |s| s.as_bytes().len()),
    );
    if times <= 0 || unit + gap == 0 {
        return Ok(lua.create_string("")?);
    }
    let total = (times as u128) * (unit as u128) + (times as u128 - 1) * (gap as u128);
    if total > MAX_RESULT as u128 {
        return fault(format!(
            "string.rep: string too long (limit {MAX_RESULT} bytes)"
        ));
    }
    let mut out = Vec::with_capacity(total as usize);
    for i in 0..times {
        if i > 0 {
            if let Some(separator) = &separator {
                out.extend_from_slice(&separator.as_bytes());
            }
        }
        out.extend_from_slice(&subject.as_bytes());
    }
    Ok(lua.create_string(out)?)
}
