//! `string.find`, `string.match` and `string.gmatch` (`str_find_aux` and
//! `gmatch` in lstrlib).

use super::args::{check_string, opt_integer, start_position, truthy};
use super::budget::Budget;
use super::classes::{no_specials, plain_find};
use super::matcher::{Captured, Matcher};
use super::{deadline, fault, from_matcher, guarded, Res, MAX_PATTERN, MAX_SUBJECT, STEP_BUDGET};
use mlua::{Function, Lua, MultiValue, Value};

/// Refuse a subject or pattern over the size limits.
pub(super) fn check_sizes(name: &str, subject_len: usize, pattern_len: usize) -> Res<()> {
    if subject_len > MAX_SUBJECT {
        return fault(format!(
            "string.{name}: string too long ({subject_len} bytes, limit {MAX_SUBJECT})"
        ));
    }
    if pattern_len > MAX_PATTERN {
        return fault(format!(
            "string.{name}: pattern too long ({pattern_len} bytes, limit {MAX_PATTERN})"
        ));
    }
    Ok(())
}

/// Capture `i` of the last match as a Lua value (`push_onecapture`).
pub(super) fn capture_value(
    lua: &Lua,
    name: &str,
    matcher: &Matcher,
    i: usize,
    start: usize,
    end: usize,
) -> Res<Value> {
    match matcher
        .capture(i, start, end)
        .map_err(|f| from_matcher(name, f))?
    {
        Captured::Text(bytes) => Ok(Value::String(lua.create_string(bytes)?)),
        Captured::Position(position) => Ok(Value::Integer(position as i64)),
    }
}

/// The values `push_captures` yields for the last match.
pub(super) fn capture_values(
    lua: &Lua,
    name: &str,
    matcher: &Matcher,
    start: Option<usize>,
    end: usize,
) -> Res<Vec<Value>> {
    (0..matcher.capture_count(start.is_some()))
        .map(|i| capture_value(lua, name, matcher, i, start.unwrap_or(0), end))
        .collect()
}

fn fail() -> MultiValue {
    MultiValue::from_vec(vec![Value::Nil])
}

fn find_aux(lua: &Lua, args: MultiValue, find: bool) -> Res<MultiValue> {
    let name = if find { "find" } else { "match" };
    let subject = check_string(lua, &args, 1, name)?;
    let pattern = check_string(lua, &args, 2, name)?;
    let (src, pat) = (subject.as_bytes(), pattern.as_bytes());
    let (src, pat): (&[u8], &[u8]) = (&src, &pat);
    check_sizes(name, src.len(), pat.len())?;
    let init = start_position(opt_integer(lua, &args, 3, name, 1)?, src.len()) - 1;
    if init > src.len() {
        return Ok(fail());
    }
    let fail_with = |failure| from_matcher(name, failure);
    let mut budget = Budget::new(STEP_BUDGET, deadline(lua));
    if find && (truthy(&args, 4) || no_specials(pat)) {
        return Ok(
            match plain_find(src, init, pat, &mut budget).map_err(fail_with)? {
                Some(start) => MultiValue::from_vec(vec![
                    Value::Integer(start as i64 + 1),
                    Value::Integer((start + pat.len()) as i64),
                ]),
                None => fail(),
            },
        );
    }
    let anchor = pat.first() == Some(&b'^');
    let mut matcher = Matcher::new(src, if anchor { &pat[1..] } else { pat }, budget);
    let mut start = init;
    loop {
        matcher.reset();
        if let Some(end) = matcher.do_match(start, 0).map_err(fail_with)? {
            let mut values = Vec::new();
            if find {
                values.push(Value::Integer(start as i64 + 1));
                values.push(Value::Integer(end as i64));
                values.extend(capture_values(lua, name, &matcher, None, 0)?);
            } else {
                values.extend(capture_values(lua, name, &matcher, Some(start), end)?);
            }
            return Ok(MultiValue::from_vec(values));
        }
        let more = start < src.len() && !anchor;
        start += 1;
        if !more {
            return Ok(fail());
        }
    }
}

pub(super) fn find(lua: &Lua, args: MultiValue) -> Res<MultiValue> {
    find_aux(lua, args, true)
}

pub(super) fn match_(lua: &Lua, args: MultiValue) -> Res<MultiValue> {
    find_aux(lua, args, false)
}

/// `string.gmatch`: the iterator keeps its position and the end of its last
/// match, and every call to it gets a fresh step budget.
pub(super) fn gmatch(lua: &Lua, args: MultiValue) -> Res<Function> {
    let name = "gmatch";
    let subject = check_string(lua, &args, 1, name)?;
    let pattern = check_string(lua, &args, 2, name)?;
    check_sizes(name, subject.as_bytes().len(), pattern.as_bytes().len())?;
    let len = subject.as_bytes().len();
    let mut position = start_position(opt_integer(lua, &args, 3, name, 1)?, len) - 1;
    if position > len {
        position = len + 1;
    }
    let mut last_match = None;
    let iterator = lua.create_function_mut(move |lua, _: MultiValue| {
        let (src, pat) = (subject.as_bytes(), pattern.as_bytes());
        let (src, pat): (&[u8], &[u8]) = (&src, &pat);
        let mut matcher = Matcher::new(src, pat, Budget::new(STEP_BUDGET, deadline(lua)));
        let mut next_match = || -> Res<Option<(usize, usize)>> {
            for start in position..=src.len() {
                matcher.reset();
                let end = matcher
                    .do_match(start, 0)
                    .map_err(|f| from_matcher(name, f))?;
                if let Some(end) = end.filter(|&end| Some(end) != last_match) {
                    return Ok(Some((start, end)));
                }
            }
            Ok(None)
        };
        let result = next_match().and_then(|found| match found {
            Some((start, end)) => {
                position = end;
                last_match = Some(end);
                capture_values(lua, name, &matcher, Some(start), end).map(MultiValue::from_vec)
            }
            None => Ok(MultiValue::new()),
        });
        guarded(lua, result)
    })?;
    Ok(iterator)
}
