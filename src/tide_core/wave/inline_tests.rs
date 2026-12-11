//! One-line blocks (`border { width = 2 }`) must parse exactly like the
//! multi-line form they stand for.

use super::*;
use std::path::Path;

fn compile_str(source: &str) -> String {
    compile(source, Path::new("test.wave")).expect("compile should succeed")
}

fn compile_err(source: &str) -> String {
    compile(source, Path::new("test.wave")).expect_err("compile should fail")
}

fn entries(source: &str) -> Vec<Entry> {
    evaluate(source, Path::new("test.wave")).expect("evaluates")
}

/// The inline form compiles to the same Lua and evaluates to the same
/// entries as the multi-line form.
fn assert_same(inline: &str, multi: &str) {
    assert_eq!(compile_str(inline), compile_str(multi), "{inline}");
    assert_eq!(entries(inline), entries(multi), "{inline}");
}

#[test]
fn a_one_line_block_equals_the_multi_line_block() {
    assert_same("border { width = 2 }\n", "border {\n  width = 2\n}\n");
}

#[test]
fn entries_are_separated_by_whitespace_or_semicolons() {
    let multi = "overview {\n live = true\n clip = true\n}\n";
    assert_same("overview { live = true clip = true }\n", multi);
    assert_same("overview { live = true; clip = true }\n", multi);
    assert_same("overview { live = true; clip = true; }\n", multi);
    assert_same("overview { live=true clip=true }\n", multi);
    assert_same("overview {live = true;clip = true}\n", multi);
}

#[test]
fn values_with_several_words_stay_whole_until_the_next_key() {
    assert_same(
        "border { width = 8 * 2 gap = 3 }\n",
        "border {\n width = 8 * 2\n gap = 3\n}\n",
    );
    assert_same(
        "border { spawn = [waybar, \"swaybg -i x.png\"] gap = 3 }\n",
        "border {\n spawn = [waybar, \"swaybg -i x.png\"]\n gap = 3\n}\n",
    );
    // `==` is a comparison, not a new key.
    assert_same(
        "border { yes = 1 == 1 and 2 ~= 3 no = 1 <= 2 }\n",
        "border {\n yes = 1 == 1 and 2 ~= 3\n no = 1 <= 2\n}\n",
    );
}

#[test]
fn blocks_nest_inline() {
    assert_same(
        "input { touchpad { tap = true } }\n",
        "input {\n touchpad {\n  tap = true\n }\n}\n",
    );
    assert_same(
        "input { touchpad { tap = true natural = false } mouse { accel = 0.5 } }\n",
        "input {\n touchpad {\n  tap = true\n  natural = false\n }\n mouse {\n  accel = 0.5\n }\n}\n",
    );
}

#[test]
fn a_nested_block_after_a_leaf_needs_a_semicolon() {
    assert_same(
        "input { repeat_rate = 25; touchpad { tap = true } }\n",
        "input {\n repeat_rate = 25\n touchpad {\n  tap = true\n }\n}\n",
    );
    let err = compile_err("input { repeat_rate = 25 touchpad { tap = true } }\n");
    assert!(err.contains("line 1") && err.contains("`;`"), "{err}");
}

#[test]
fn a_nested_block_before_a_leaf_needs_no_separator() {
    assert_same(
        "input { touchpad { tap = true } repeat_rate = 25 }\n",
        "input {\n touchpad {\n  tap = true\n }\n repeat_rate = 25\n}\n",
    );
}

#[test]
fn headers_and_match_keys_work() {
    assert_same(
        "output eDP-1 { scale = 2 mode = 1920x1080 }\n",
        "output eDP-1 {\n scale = 2\n mode = 1920x1080\n}\n",
    );
    assert_same(
        "rule { app_id = kitty max_fps = 30 }\n",
        "rule {\n app_id = kitty\n max_fps = 30\n}\n",
    );
    assert_same(
        "rule { app_id = kitty; title = \"a b\"; max_fps = 30 }\n",
        "rule {\n app_id = kitty\n title = \"a b\"\n max_fps = 30\n}\n",
    );
    assert_same(
        "workspace \"two words\" { gaps = 4 }\n",
        "workspace \"two words\" {\n gaps = 4\n}\n",
    );
}

#[test]
fn strings_may_hold_braces_hashes_and_semicolons() {
    assert_same(
        "rule { title = \"a { b } # c; d\" app_id = kitty }\n",
        "rule {\n title = \"a { b } # c; d\"\n app_id = kitty\n}\n",
    );
    assert_same(
        "rule { title = \"say \\\"}\\\" now\" max_fps = 30 }\n",
        "rule {\n title = \"say \\\"}\\\" now\"\n max_fps = 30\n}\n",
    );
}

#[test]
fn colors_survive_inline() {
    assert_same(
        "theme { primary = #8EDDFF deep = #112233 }\n",
        "theme {\n primary = #8EDDFF\n deep = #112233\n}\n",
    );
    assert_same(
        "theme { primary = #8EDDFF; deep = #112233; }\n",
        "theme {\n primary = #8EDDFF\n deep = #112233\n}\n",
    );
}

#[test]
fn a_comment_may_follow_an_inline_block() {
    assert_same(
        "border { width = 2 } # a note\n",
        "border {\n  width = 2\n}\n",
    );
    assert_same(
        "border { width = 2 } -- a note\n",
        "border {\n  width = 2\n}\n",
    );
    assert_same(
        "border { width = 2 }\n# next line\ngaps = 1\n",
        "border {\n  width = 2\n}\ngaps = 1\n",
    );
}

#[test]
fn a_comment_inside_an_inline_block_swallows_its_closing_brace() {
    let err = compile_err("border { width = 2 # note }\n");
    assert!(
        err.contains("line 1") && err.contains("never closes"),
        "{err}"
    );
}

#[test]
fn empty_one_line_blocks_still_work() {
    let lua = compile_str("vessels { }\noutput eDP-1 { }\nvessels {}\n");
    assert!(lua.contains("_block(\"vessels\", \"\", function()\nend)"));
    assert!(lua.contains("_block(\"output\", \"eDP-1\", function()\nend)"));
}

#[test]
fn inline_blocks_work_inside_fn_bodies() {
    assert_same(
        "fn setup(w) {\n border { width = w }\n}\nsetup(3)\n",
        "fn setup(w) {\n border {\n width = w\n }\n}\nsetup(3)\n",
    );
}

#[test]
fn script_bodies_are_never_expanded() {
    let lua = compile_str("script {\n    local t = foo { a = 1 }\n}\n");
    assert!(lua.contains("local t = foo { a = 1 }"), "{lua}");
}

#[test]
fn an_unclosed_inline_block_is_a_clear_error() {
    let err = compile_err("gaps = 1\nborder { width = 2\n");
    assert!(
        err.contains("line 2") && err.contains("never closes"),
        "{err}"
    );
    let err = compile_err("border { touchpad { tap = true }\n");
    assert!(
        err.contains("line 1") && err.contains("never closes"),
        "{err}"
    );
}

#[test]
fn a_stray_closing_brace_is_an_error() {
    let err = compile_err("gaps = 1\n}\n");
    assert!(
        err.contains("line 2") && err.contains("unexpected `}`"),
        "{err}"
    );
    let err = compile_err("border { width = 2 } }\n");
    assert!(
        err.contains("line 1") && err.contains("after the closing"),
        "{err}"
    );
    let err = compile_err("border { width = 2 }\n}\n");
    assert!(err.contains("line 2"), "{err}");
}

#[test]
fn a_closing_brace_after_a_leaf_is_an_error() {
    let err = compile_err("gaps = 1\nborder {\n  width = 2 }\n");
    assert!(
        err.contains("line 3") && err.contains("unexpected `}`"),
        "{err}"
    );
    // a quoted brace is just text
    compile_str("title = \"a } b\"\n");
}

#[test]
fn two_blocks_on_one_line_are_an_error() {
    let err = compile_err("border { width = 2 } input { x = 1 }\n");
    assert!(
        err.contains("line 1") && err.contains("one block on each line"),
        "{err}"
    );
}

#[test]
fn statements_cannot_hide_inside_an_inline_block() {
    let err = compile_err("border { if x then }\n");
    assert!(
        err.contains("line 1") && err.contains("several lines"),
        "{err}"
    );
    let err = compile_err("border { bind SUPER+Q { close } }\n");
    assert!(
        err.contains("line 1") && err.contains("several lines"),
        "{err}"
    );
}

#[test]
fn a_bad_entry_reports_the_line_of_the_inline_block() {
    let err = compile_err("gaps = 1\n\nborder { width = $nope }\n");
    assert!(err.contains("line 3"), "{err}");
    let err = compile_err("gaps = 1\nborder { width = $nope }\n");
    assert!(err.contains("line 2"), "{err}");
}

#[test]
fn resolved_entries_point_at_the_inline_line() {
    let dir = std::env::temp_dir().join(format!("tidewm-wave-inline-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config.wave");
    std::fs::write(
        &file,
        "gaps = 1\n\ninput { touchpad { tap = true } }\nborder {\n  width = 2\n}\n",
    )
    .unwrap();
    let (resolved, _, _) = resolve(&file).expect("resolves");
    let _ = std::fs::remove_dir_all(&dir);

    let line_of = |entry: &Entry| entry.source().map(|s| s.line);
    let block = |name: &str| {
        resolved
            .iter()
            .find(|e| matches!(e.kind(), Entry::Block(k, ..) if k == name))
            .unwrap()
    };
    let input = block("input");
    assert_eq!(line_of(input), Some(3));
    let Entry::Block(_, _, body) = input.kind() else {
        unreachable!()
    };
    assert_eq!(line_of(&body[0]), Some(3));
    let Entry::Block(_, _, inner) = body[0].kind() else {
        unreachable!()
    };
    assert_eq!(line_of(&inner[0]), Some(3));
    assert_eq!(line_of(block("border")), Some(4));
}
