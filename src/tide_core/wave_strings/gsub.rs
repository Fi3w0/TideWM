//! `string.gsub` (`str_gsub`, `add_value` and `add_s` in lstrlib).

use super::args::{arg_error, check_string, opt_integer, type_name};
use super::budget::Budget;
use super::find::{capture_value, capture_values, check_sizes};
use super::matcher::{Captured, Matcher};
use super::{deadline, error_text, fault, from_matcher, Fault, Res, MAX_RESULT, STEP_BUDGET};
use mlua::{Lua, MultiValue, Value};

/// The replacement result under construction, bounded by [`MAX_RESULT`].
struct Output {
    bytes: Vec<u8>,
}

impl Output {
    fn push(&mut self, chunk: &[u8]) -> Res<()> {
        if self.bytes.len() + chunk.len() > MAX_RESULT {
            return fault(format!(
                "string.gsub: string too long (result over {MAX_RESULT} bytes)"
            ));
        }
        self.bytes.extend_from_slice(chunk);
        Ok(())
    }
}

pub(super) fn gsub(lua: &Lua, args: MultiValue) -> Res<MultiValue> {
    let name = "gsub";
    let subject = check_string(lua, &args, 1, name)?;
    let pattern = check_string(lua, &args, 2, name)?;
    let (src, pat) = (subject.as_bytes(), pattern.as_bytes());
    let (src, pat): (&[u8], &[u8]) = (&src, &pat);
    check_sizes(name, src.len(), pat.len())?;
    let replacement = args.get(2).cloned().unwrap_or(Value::Nil);
    let max_replacements = opt_integer(lua, &args, 4, name, src.len() as i64 + 1)?;
    if !matches!(
        replacement,
        Value::Integer(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Function(_)
            | Value::Table(_)
    ) {
        let got = args.get(2).map_or("no value", type_name);
        let message = format!("string/function/table expected, got {got}");
        return arg_error(name, 3, &message);
    }
    let anchor = pat.first() == Some(&b'^');
    let fail_with = |failure| from_matcher(name, failure);
    let mut matcher = Matcher::new(
        src,
        if anchor { &pat[1..] } else { pat },
        Budget::new(STEP_BUDGET, deadline(lua)),
    );
    let mut out = Output { bytes: Vec::new() };
    let (mut position, mut last_match) = (0, None);
    let (mut count, mut changed) = (0i64, false);
    while count < max_replacements {
        matcher.reset();
        let end = matcher.do_match(position, 0).map_err(fail_with)?;
        if let Some(end) = end.filter(|&end| Some(end) != last_match) {
            count += 1;
            changed |= add_value(lua, &matcher, &mut out, position, end, &replacement)?;
            position = end;
            last_match = Some(end);
        } else if position < src.len() {
            out.push(&src[position..=position])?;
            position += 1;
        } else {
            break;
        }
        if anchor {
            break;
        }
    }
    let result = if changed {
        out.push(&src[position..])?;
        Value::String(lua.create_string(&out.bytes)?)
    } else {
        args.front().cloned().unwrap_or(Value::Nil)
    };
    Ok(MultiValue::from_vec(vec![result, Value::Integer(count)]))
}

/// Append the replacement for the match `start..end`; returns whether it
/// changed the subject (a nil or false result keeps the original text).
fn add_value(
    lua: &Lua,
    matcher: &Matcher,
    out: &mut Output,
    start: usize,
    end: usize,
    replacement: &Value,
) -> Res<bool> {
    let name = "gsub";
    let found = match replacement {
        Value::Function(function) => {
            let captures = capture_values(lua, name, matcher, Some(start), end)?;
            function
                .call::<Value>(MultiValue::from_vec(captures))
                .map_err(|e| Fault::Message(error_text(&e)))?
        }
        Value::Table(table) => {
            let key = capture_value(lua, name, matcher, 0, start, end)?;
            table
                .get::<Value>(key)
                .map_err(|e| Fault::Message(error_text(&e)))?
        }
        _ => {
            add_string(lua, matcher, out, start, end, replacement)?;
            return Ok(true);
        }
    };
    if matches!(found, Value::Nil | Value::Boolean(false)) {
        out.push(&matcher_source(matcher)[start..end])?;
        return Ok(false);
    }
    match lua.coerce_string(found.clone())? {
        Some(text)
            if matches!(
                found,
                Value::String(_) | Value::Integer(_) | Value::Number(_)
            ) =>
        {
            out.push(&text.as_bytes())?;
            Ok(true)
        }
        _ => fault(format!(
            "invalid replacement value (a {})",
            type_name(&found)
        )),
    }
}

fn matcher_source<'a>(matcher: &Matcher<'a>) -> &'a [u8] {
    matcher.source()
}

/// Expand a replacement string: `%0` to `%9` insert captures, `%%` a percent.
fn add_string(
    lua: &Lua,
    matcher: &Matcher,
    out: &mut Output,
    start: usize,
    end: usize,
    replacement: &Value,
) -> Res<()> {
    let text = lua
        .coerce_string(replacement.clone())?
        .unwrap_or(lua.create_string("")?);
    let news = text.as_bytes();
    let mut rest: &[u8] = &news;
    while let Some(at) = rest.iter().position(|&c| c == b'%') {
        out.push(&rest[..at])?;
        let code = rest.get(at + 1).copied().unwrap_or(0);
        match code {
            b'%' => out.push(b"%")?,
            b'0' => out.push(&matcher_source(matcher)[start..end])?,
            b'1'..=b'9' => {
                let captured = matcher
                    .capture(usize::from(code - b'1'), start, end)
                    .map_err(|f| from_matcher("gsub", f))?;
                match captured {
                    Captured::Text(bytes) => out.push(bytes)?,
                    Captured::Position(position) => out.push(position.to_string().as_bytes())?,
                }
            }
            _ => return fault("invalid use of '%' in replacement string"),
        }
        rest = &rest[(at + 2).min(rest.len())..];
    }
    out.push(rest)
}
