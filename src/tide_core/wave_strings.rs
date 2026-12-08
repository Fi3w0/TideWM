//! Bounds on the sandbox's string functions. Lua runs `string.find`, `match`,
//! `gmatch` and `gsub` in C, where the instruction hook cannot interrupt
//! them: `string.find(string.rep("a", 50000), string.rep("a*", 40) .. "b")`
//! ran for over 20 s. The wrappers in `wave_strings.lua` refuse a call whose
//! worst-case matching work exceeds [`MAX_WORK`] before it starts.

use mlua::Lua;

/// Longest subject a pattern function accepts. A large real config peaks near
/// 120 KiB in total, and no real config uses pattern matching at all.
const MAX_SUBJECT: u64 = 1 << 20;

/// Longest pattern accepted, far above any hand-written one.
const MAX_PATTERN: u64 = 256;

/// Ceiling on the worst-case match work: the number of ways to place the
/// start and each repeat in the subject, `C(subject + e, e)`, where `e` counts
/// the repeats (`*`, `+`, `-`, `?`, `%b`) plus one for an unanchored pattern.
/// Backtracking costs 1 to 3 ns per unit on plain repeats and up to 40 ns on
/// nested `?`, so a call at the limit takes about 5 ms (80 ms at worst). The
/// instruction hook only runs every 1,000 VM instructions, so a loop of
/// near-limit calls can overshoot the deadline by that much work. In practice
/// an anchored trim such as `^%s*(.-)%s*$` takes subjects up to about 2 KiB,
/// `^(%w+)%s*=%s*(.*)$` up to about 80 bytes, and a pattern with one repeat
/// the full subject limit.
const MAX_WORK: u64 = 1 << 21;

/// Longest `string.rep` result. It equals the subject limit so any string
/// built with `rep` can still be matched.
const MAX_REP: u64 = 1 << 20;

const BOUNDED_STRINGS: &str = include_str!("wave_strings.lua");

/// Replace the pattern functions and `string.rep` with the bounded wrappers.
pub(crate) fn install(lua: &Lua) -> mlua::Result<()> {
    lua.load(BOUNDED_STRINGS)
        .set_name("tidewm-strings")
        .call::<()>((MAX_SUBJECT, MAX_PATTERN, MAX_WORK, MAX_REP))
}
