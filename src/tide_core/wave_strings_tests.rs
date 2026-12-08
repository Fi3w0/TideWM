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
        "string.gmatch(s, p)",
        "string.gsub(s, p, '')",
        "s:find(p)",
        "s:gsub(p, '')",
    ] {
        let started = Instant::now();
        let err = error_of(&format!("{setup}return {call}"));
        assert!(err.contains("pattern too complex"), "{call}: {err}");
        assert!(started.elapsed() < Duration::from_millis(100), "{call}");
    }
}

#[test]
fn optional_repeats_and_balanced_matches_count_as_backtracking() {
    let optional =
        "return string.find(string.rep('a', 30), string.rep('a?', 30) .. string.rep('a', 30))";
    assert!(error_of(optional).contains("pattern too complex"));
    let balanced = "return string.find(string.rep('(', 2000), '%b()%b()%b()%b()')";
    assert!(error_of(balanced).contains("pattern too complex"));
}

#[test]
fn gmatch_never_treats_a_caret_as_an_anchor() {
    // Anchored with two repeats, 800 bytes is fine for find but not gmatch.
    let setup = "local s = string.rep('a', 800)\n";
    assert!(run(&format!("{setup}return string.find(s, '^a*a*b')")).is_ok());
    let err = error_of(&format!("{setup}return string.gmatch(s, '^a*a*b')"));
    assert!(err.contains("pattern too complex"), "{err}");
}

#[test]
fn oversized_subjects_and_patterns_are_refused() {
    let err = error_of("return string.find(string.rep('a', 1024 * 1024) .. 'a', 'b', 1, true)");
    assert!(err.contains("string too long"), "{err}");
    let err = error_of("return string.match('abc', string.rep('a', 300))");
    assert!(err.contains("pattern too long"), "{err}");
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
    let err = error_of("return string.rep('x', 2 * 1024 * 1024)");
    assert!(err.contains("string too long"), "{err}");
    let err = error_of("return string.rep('abc', 400000, ',')");
    assert!(err.contains("string too long"), "{err}");
}

#[test]
fn ordinary_pattern_uses_keep_working() {
    assert_eq!(
        text_of("return ('  trim me  '):match('^%s*(.-)%s*$')"),
        "trim me"
    );
    assert_eq!(text_of("return (string.find('hello world', 'o w'))"), "5");
    assert_eq!(text_of("return (string.find('a.b', '.', 1, true))"), "2");
    assert_eq!(text_of("return (string.find('abcabc', 'b', 3))"), "5");
    assert_eq!(
        text_of("return (string.match('key = value', '^(%w+)%s*=%s*(.-)$'))"),
        "key"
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
    assert_eq!(text_of("return select(2, ('aaa'):gsub('a', 'b', 2))"), "2");
    assert_eq!(
        text_of("local n = 0 for _ in ('a b c'):gmatch('%a') do n = n + 1 end return n"),
        "3"
    );
    assert_eq!(text_of("return (string.find(12345, 34))"), "3");
    assert_eq!(
        text_of("return (string.match('2026-12-08', '(%d+)-(%d+)-(%d+)'))"),
        "2026"
    );
    // A 50-character line is within the bounds of a typical key=value parse.
    let line = "x".repeat(50);
    assert_eq!(
        text_of(&format!(
            "return #select(2, string.match('k = {line}', '^(%w+)%s*=%s*(.*)$'))"
        )),
        "50"
    );
}

#[test]
fn argument_errors_keep_their_messages() {
    let err = error_of("local hit = string.find(nil, 'a')\nreturn hit");
    assert!(
        err.contains("bad argument #1 to 'find' (string expected, got nil)"),
        "{err}"
    );
    // The error points at the caller, not at the bounded wrapper.
    assert!(err.contains("probe\"]:1: bad argument #1"), "{err}");
    assert!(error_of("return string.match('abc', '[a')").contains("malformed pattern"));
    assert!(error_of("return string.gsub('abc', 'b')").contains("bad argument #3"));
    assert!(error_of("return string.rep('x', 'many')").contains("bad argument #2"));
}
