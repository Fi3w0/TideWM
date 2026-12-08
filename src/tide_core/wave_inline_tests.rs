//! The one-line block expander and the formatter's use of it.

use super::super::format_source;
use super::*;

fn expand(line: &str) -> Vec<String> {
    expand_inline_block(line)
        .expect("expands")
        .expect("is an inline block")
}

#[test]
fn expands_to_the_opener_the_entries_and_the_closer() {
    assert_eq!(
        expand("border { width = 2 gap = 3 }"),
        ["border {", "width = 2", "gap = 3", "}"]
    );
    assert_eq!(
        expand("output eDP-1 { scale = 2 }"),
        ["output eDP-1 {", "scale = 2", "}"]
    );
    assert_eq!(expand("vessels { }"), ["vessels {", "}"]);
}

#[test]
fn nested_blocks_expand_recursively() {
    assert_eq!(
        expand("input { touchpad { tap = true } mouse { a = 1; b = 2 } }"),
        [
            "input {",
            "touchpad {",
            "tap = true",
            "}",
            "mouse {",
            "a = 1",
            "b = 2",
            "}",
            "}"
        ]
    );
}

#[test]
fn lines_that_are_not_inline_blocks_pass_through() {
    for line in [
        "gaps = 8",
        "border {",
        "}",
        "spawn(kitty)",
        "title = \"a { b }\"",
        "bind SUPER+Q { close-window }",
        "fn setup(a) {",
        "x = { 1, 2 }",
        "",
    ] {
        assert_eq!(expand_inline_block(line), Ok(None), "{line}");
    }
}

#[test]
fn malformed_inline_blocks_are_errors() {
    for line in [
        "{ a = 1 }",
        "border { width = 2",
        "border { width = 2 } extra",
        "border { width = 2 } }",
        "border { a = 1 b { c = 2 }",
        "border { for i = 1, 2 do }",
        "border { a = 1 b { c = 2 } }",
    ] {
        assert!(expand_inline_block(line).is_err(), "{line}");
    }
}

#[test]
fn the_formatter_expands_inline_blocks_to_the_multi_line_form() {
    assert_eq!(
        format_source("border { width = 2 }\n"),
        "border {\n  width = 2\n}\n"
    );
    assert_eq!(
        format_source("input { touchpad { tap=true } repeat_rate=25 }\n"),
        "input {\n  touchpad {\n    tap = true\n  }\n  repeat_rate = 25\n}\n"
    );
    assert_eq!(
        format_source("  rule { app_id = kitty; max_fps = 30 }\n"),
        "rule {\n  app_id = kitty\n  max_fps = 30\n}\n"
    );
}

#[test]
fn the_formatter_keeps_the_comment_on_the_opener() {
    assert_eq!(
        format_source("border { width = 2 } # thick\n"),
        "border { # thick\n  width = 2\n}\n"
    );
}

#[test]
fn the_formatter_indents_inline_blocks_inside_blocks() {
    assert_eq!(
        format_source("outer {\ninner { a = 1 b = 2 }\n}\n"),
        "outer {\n  inner {\n    a = 1\n    b = 2\n  }\n}\n"
    );
}

#[test]
fn the_formatter_is_idempotent_on_expanded_output() {
    let once = format_source("input { touchpad { tap = true } }\nborder { width = 2 } # x\n");
    assert_eq!(format_source(&once), once);
}

#[test]
fn the_formatter_leaves_empty_blocks_binds_and_script_bodies_alone() {
    let src = "vessels { }\nbind $mod+D { spawn:rofi }\nscript {\n  local t = foo { a = 1 }\n}\ngaps = 1\n";
    assert_eq!(format_source(src), src);
}

#[test]
fn the_formatter_leaves_malformed_inline_blocks_for_the_parser() {
    assert_eq!(
        format_source("border { width = 2\n"),
        "border { width = 2\n"
    );
}
