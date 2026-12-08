use super::wave::{with_execution_budget, ExecutionBudget};
use super::wave_lua::new_lua;
use crate::wave::evaluate;
use std::path::Path;
use std::time::{Duration, Instant};

/// The pathological pattern from the bug report, as a Wave `script` block.
const PATHOLOGICAL: &str = "script {\n    local s = string.rep(\"a\", 50000)\n    local hit = string.find(s, string.rep(\"a*\", 40) .. \"b\")\n}\n";

fn run(code: &str) -> mlua::Result<String> {
    let lua = new_lua().unwrap();
    let value: mlua::Value = lua.load(code).set_name("probe").call(())?;
    value.to_string()
}

fn error_of(code: &str) -> String {
    run(code).expect_err("expected a Lua error").to_string()
}

fn text_of(code: &str) -> String {
    run(code).unwrap()
}

#[test]
fn backtracking_pattern_fails_fast_with_a_located_error() {
    let started = Instant::now();
    let err = evaluate(PATHOLOGICAL, Path::new("bad.wave")).unwrap_err();
    assert!(
        started.elapsed() < Duration::from_millis(250),
        "refusal took {:?}",
        started.elapsed()
    );
    assert!(err.contains("pattern too complex"), "{err}");
    assert!(err.contains("string.find"), "{err}");
    // The error carries the config file and the line of the call.
    assert!(err.contains("bad.wave\"]:3:"), "{err}");
}

#[test]
fn every_pattern_function_refuses_the_backtracking_pattern() {
    let setup = "local s, p = string.rep('a', 5000), string.rep('a*', 4) .. 'b'\n";
    for call in [
        "string.find(s, p)",
        "string.match(s, p)",
        "string.gmatch(s, p)()",
        "string.gsub(s, p, '')",
        "s:find(p)",
        "s:gsub(p, '')",
    ] {
        let started = Instant::now();
        let err = error_of(&format!("{setup}local r = {call}\nreturn r"));
        assert!(err.contains("pattern too complex"), "{call}: {err}");
        assert!(err.contains("probe\"]:2:"), "{call}: {err}");
        assert!(started.elapsed() < Duration::from_millis(500), "{call}");
    }
}

#[test]
fn exponential_optional_repeats_are_refused() {
    let optional = "local r = string.find(string.rep('a', 30), string.rep('a?', 30) .. string.rep('a', 30))\nreturn r";
    assert!(error_of(optional).contains("pattern too complex"));
}

#[test]
fn a_loop_of_expensive_calls_stops_at_the_execution_deadline() {
    let lua = new_lua().unwrap();
    // Each call stays inside its own step budget (about 0.4 million steps).
    let chunk = lua
        .load("local s = string.rep('a', 600)\nfor _ = 1, 100000 do string.find(s, '^a*a*b') end");
    let started = Instant::now();
    let err = with_execution_budget(&lua, ExecutionBudget::Handler, || chunk.call::<()>(()))
        .unwrap_err()
        .to_string();
    assert!(err.contains("execution budget exceeded"), "{err}");
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "stopped after {:?}",
        started.elapsed()
    );
}

#[test]
fn oversized_subjects_and_patterns_are_refused() {
    let err = error_of(
        "local r = string.find(string.rep('a', 256 * 1024) .. 'a', 'b', 1, true)\nreturn r",
    );
    assert!(err.contains("string too long"), "{err}");
    let err = error_of("local r = string.match('abc', string.rep('a', 300))\nreturn r");
    assert!(err.contains("pattern too long"), "{err}");
}

#[test]
fn gsub_results_are_capped() {
    let err = error_of(
        "local big = string.rep('x', 200 * 1024)\nlocal r = big:gsub('x', string.rep('y', 24))\nreturn r",
    );
    assert!(err.contains("string too long"), "{err}");
}

#[test]
fn string_rep_is_bounded_without_breaking_normal_use() {
    assert_eq!(text_of("return string.rep('=', 80)"), "=".repeat(80));
    assert_eq!(text_of("return string.rep('ab', 3, ',')"), "ab,ab,ab");
    assert_eq!(text_of("return ('x'):rep(0)"), "");
    // Lua 5.4 spends seconds on an empty rep this large.
    let started = Instant::now();
    assert_eq!(text_of("return string.rep('', 2^31)"), "");
    assert!(started.elapsed() < Duration::from_millis(100));
    let err = error_of("local r = string.rep('x', 5 * 1024 * 1024)\nreturn r");
    assert!(err.contains("string too long"), "{err}");
    let err = error_of("local r = string.rep('abc', 1200000, ',')\nreturn r");
    assert!(err.contains("string too long"), "{err}");
}

#[test]
fn ordinary_pattern_uses_keep_working() {
    assert_eq!(
        text_of("return ('  trim me  '):match('^%s*(.-)%s*$')"),
        "trim me"
    );
    assert_eq!(
        text_of("return (string.gsub('one two  three', '%s+', '-'))"),
        "one-two-three"
    );
    assert_eq!(
        text_of("return (string.gsub('$name is $age', '%$(%w+)', { name = 'tide', age = '1' }))"),
        "tide is 1"
    );
    assert_eq!(
        text_of("return (('abc'):gsub('%w', function(c) return c:upper() .. '.' end))"),
        "A.B.C."
    );
    assert_eq!(
        text_of("local n = 0 for _ in ('a b c'):gmatch('%a') do n = n + 1 end return n"),
        "3"
    );
}

#[test]
fn key_value_parse_works_on_a_10_kib_subject() {
    assert_eq!(
        text_of(
            "local k, v = string.match('name = ' .. string.rep('x', 10 * 1024), '^(%w+)%s*=%s*(.*)$')\nreturn k .. ':' .. #v"
        ),
        "name:10240"
    );
    // Trimming and splitting larger strings stays linear too.
    assert_eq!(
        text_of(
            "return #(string.rep(' ', 50000) .. 'x' .. string.rep(' ', 50000)):match('^%s*(.-)%s*$')"
        ),
        "1"
    );
    assert_eq!(
        text_of(
            "local n = 0 for _ in string.rep('word ', 10000):gmatch('%a+') do n = n + 1 end return n"
        ),
        "10000"
    );
}

#[test]
fn argument_errors_point_at_the_caller() {
    let err = error_of("local hit = string.find(nil, 'a')\nreturn hit");
    assert!(
        err.contains("probe\"]:1: bad argument #1 to 'find' (string expected, got nil)"),
        "{err}"
    );
    assert!(error_of("local r = string.match('abc', '[a')\nreturn r").contains("malformed pattern"));
}
