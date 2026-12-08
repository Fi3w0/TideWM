//! Bounded replacements for the sandbox's pattern-matching string functions.
//! Lua runs `string.find`, `match`, `gmatch` and `gsub` in C, where the
//! instruction hook cannot interrupt them: `string.find(string.rep("a",
//! 50000), string.rep("a*", 40) .. "b")` ran for over 20 s. The sandbox
//! installs Rust versions built on a port of lstrlib's matcher
//! ([`matcher`]) that counts its steps, so a call is refused only when it
//! really spends more than [`STEP_BUDGET`], however it is written.

mod args;
mod budget;
mod classes;
mod find;
mod gsub;
mod matcher;
mod rep;

use budget::Failure;
use mlua::{Lua, MultiValue, Value};
use std::time::Instant;

/// Longest subject a pattern function accepts. A large real config peaks near
/// 120 KiB in total, and no real config uses pattern matching at all. A
/// plain scan costs about a step per byte, so this keeps an ordinary call well
/// inside [`STEP_BUDGET`].
const MAX_SUBJECT: usize = 256 << 10;

/// Longest pattern accepted, far above any hand-written one.
const MAX_PATTERN: usize = 256;

/// Longest string `string.rep` and `string.gsub` build, which lets a
/// replacement grow a maximal subject sixteen-fold.
const MAX_RESULT: usize = 4 << 20;

/// Match steps one library call may spend. A step is one `do_match` call, one
/// character tried by a repeat, or one character scanned by `%b` or a plain
/// find. Measured in a release build a step costs 2 to 10 ns (a maximal
/// backtracking refusal took 11 ms), so a call at the limit has run for a few
/// milliseconds and the compositor thread is never held for long. In a debug
/// build it is about 100 ns, which keeps `cargo test` refusals near 100 ms.
/// Ordinary patterns such as `^(%w+)%s*=%s*(.*)$` cost a few steps per
/// subject byte, so only a pattern that backtracks can reach the limit.
const STEP_BUDGET: u64 = 1_000_000;

/// The wall-clock deadline of the execution budget a Lua call runs under,
/// stored as app data while `with_execution_budget` runs. The matcher checks
/// it every few thousand steps, so a loop of calls near [`STEP_BUDGET`] cannot
/// run past the deadline the way it could with only the instruction hook,
/// which fires once per 1,000 VM instructions.
pub(crate) struct Deadline {
    pub(crate) at: Instant,
    pub(crate) label: &'static str,
}

/// A library failure. Rust callbacks can only throw error objects that Lua
/// sees as userdata, so a user-visible failure (`Message`) is returned to
/// the shim in `wave_strings.lua` as `false, message`, which raises it as a
/// plain string error at the caller's file:line like the C library does.
pub(super) enum Fault {
    Message(String),
    Lua(mlua::Error),
}

impl From<mlua::Error> for Fault {
    fn from(error: mlua::Error) -> Self {
        Self::Lua(error)
    }
}

pub(super) type Res<T> = Result<T, Fault>;

pub(super) fn fault<T>(message: impl std::fmt::Display) -> Res<T> {
    Err(Fault::Message(message.to_string()))
}

const SHIM: &str = include_str!("wave_strings.lua");

/// The text of an error that came out of a Lua callback.
fn error_text(error: &mlua::Error) -> String {
    match error {
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::CallbackError { cause, .. } => error_text(cause),
        other => other.to_string(),
    }
}

/// Run one library function, reporting a [`Fault::Message`] as `false, text`.
fn guarded(lua: &Lua, result: Res<MultiValue>) -> mlua::Result<MultiValue> {
    match result {
        Ok(values) => Ok(values),
        Err(Fault::Message(message)) => Ok(MultiValue::from_vec(vec![
            Value::Boolean(false),
            Value::String(lua.create_string(message)?),
        ])),
        Err(Fault::Lua(error)) => Err(error),
    }
}

/// Replace the pattern functions and `string.rep` with the bounded versions.
pub(crate) fn install(lua: &Lua) -> mlua::Result<()> {
    let find = lua.create_function(|lua, args| guarded(lua, find::find(lua, args)))?;
    let match_ = lua.create_function(|lua, args| guarded(lua, find::match_(lua, args)))?;
    let gmatch = lua.create_function(|lua, args| {
        guarded(
            lua,
            find::gmatch(lua, args).map(|f| MultiValue::from_vec(vec![Value::Function(f)])),
        )
    })?;
    let gsub = lua.create_function(|lua, args| guarded(lua, gsub::gsub(lua, args)))?;
    let rep = lua.create_function(|lua, args| {
        guarded(
            lua,
            rep::rep(lua, args).map(|s| MultiValue::from_vec(vec![Value::String(s)])),
        )
    })?;
    lua.load(SHIM)
        .set_name("tidewm-strings")
        .call::<()>((find, match_, gmatch, gsub, rep))
}

/// The wall-clock deadline of the running execution budget, if any.
fn deadline(lua: &Lua) -> Option<(Instant, &'static str)> {
    lua.app_data_ref::<Deadline>().map(|d| (d.at, d.label))
}

/// Turn a matcher failure into the error the C library would raise.
fn from_matcher(name: &str, failure: Failure) -> Fault {
    match failure {
        Failure::Error(message) => Fault::Message(message),
        Failure::Budget => Fault::Message(format!(
            "string.{name}: pattern too complex (over {STEP_BUDGET} match steps); \
             anchor it with ^, use fewer repeats, or match a shorter string"
        )),
        Failure::Deadline(label) => {
            Fault::Message(format!("Wave {label} execution budget exceeded"))
        }
    }
}
