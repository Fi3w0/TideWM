//! Lua errors in a Wave file must name the Wave source line, whatever the
//! compiled chunk looked like: the prelude comment, blank lines and
//! comments that emit nothing, blocks that emit several lines, inline
//! blocks, includes and `on` handlers must not shift the reported line.

use super::*;

/// Writes `files` (the first is the entry point) into a fresh directory and
/// resolves the first, returning the error or the warnings.
fn resolve_files(tag: &str, files: &[(&str, &str)]) -> Result<Vec<String>, String> {
    let dir =
        std::env::temp_dir().join(format!("tidewm-wave-errline-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let result = resolve(&dir.join(files[0].0)).map(|(_, warnings, _)| warnings);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Every `]:N:` in the message (error and traceback) must be `line`.
#[track_caller]
fn assert_only_line(tag: &str, err: &str, line: usize) {
    let mut seen = 0;
    for part in err.split("]:").skip(1) {
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() && part[digits.len()..].starts_with(':') {
            assert_eq!(digits, line.to_string(), "{tag}: {err}");
            seen += 1;
        }
    }
    assert!(seen > 0, "{tag}: no chunk line in: {err}");
}

#[track_caller]
fn assert_error_line(tag: &str, source: &str, line: usize, needle: &str) {
    let err = resolve_files(tag, &[("config.wave", source)]).expect_err("should fail");
    assert!(err.contains(needle), "{tag}: {err}");
    assert_only_line(tag, &err, line);
}

#[test]
fn syntax_error_on_line_one() {
    assert_error_line("l1", "x = = 1\n", 1, "syntax error");
}

#[test]
fn syntax_error_at_top_level_after_blank_lines_and_comments() {
    let source = "# leading comment\n\n# another\n\nx = = 1\n";
    assert_error_line("lead", source, 5, "syntax error");
}

#[test]
fn syntax_error_after_a_block_comment() {
    let source = "--[[ one\n   two\n   three ]]\nx = = 1\n";
    assert_error_line("blockc", source, 4, "syntax error");
}

#[test]
fn syntax_error_inside_a_multi_line_block() {
    let source = "general {\n    gaps = 5\n    y = = 2\n}\n";
    assert_error_line("block", source, 3, "syntax error");
}

#[test]
fn syntax_error_in_a_nested_block_after_other_blocks() {
    let source =
        "input {\n    touchpad {\n        tap = true\n    }\n}\n\nborder {\n    width = = 2\n}\n";
    assert_error_line("nested", source, 8, "syntax error");
}

#[test]
fn syntax_error_in_an_inline_block() {
    assert_error_line("inline1", "border { width = = 2 }\n", 1, "syntax error");
    let source = "gaps = 1\n\n# note\nborder { width = = 2 }\ngaps = 2\n";
    assert_error_line("inline4", source, 4, "syntax error");
}

#[test]
fn syntax_error_in_a_script_block() {
    let source = "script {\n    local x = = 1\n}\n";
    assert_error_line("script2", source, 2, "syntax error");
    let source = "# comment\n\n\nscript {\n    local x = 1\n    local y = = 2\n}\n";
    assert_error_line("script6", source, 6, "syntax error");
}

#[test]
fn syntax_error_after_blocks_and_before_a_script() {
    let source = "general {\n    gaps = 5\n}\nscript {\n    local x = 1\n    local y = = 2\n}\n";
    assert_error_line("scriptafter", source, 6, "syntax error");
}

#[test]
fn syntax_error_inside_a_fn() {
    // Lua notices the missing operand at the function's closing `}`.
    let source = "# comment\n\nfn foo(a) {\n    return a +\n}\n";
    assert_error_line("fn", source, 5, "syntax error");
}

#[test]
fn syntax_error_after_an_include() {
    let source = "include \"inc.wave\"\n\nscript {\n    local x = = 1\n}\n";
    let err = resolve_files(
        "include",
        &[
            ("config.wave", source),
            ("inc.wave", "# included\n\ngaps = 3\n"),
        ],
    )
    .expect_err("should fail");
    assert!(err.contains("syntax error"), "{err}");
    assert_only_line("include", &err, 4);
}

#[test]
fn syntax_error_inside_an_included_file_names_that_file_line() {
    // A broken include is skipped with a warning, which carries the line.
    let warnings = resolve_files(
        "incerr",
        &[
            ("config.wave", "include \"inc.wave\"\n"),
            (
                "inc.wave",
                "# included\n\ngaps = 3\nscript {\n  x = = 1\n}\n",
            ),
        ],
    )
    .expect("a broken include only warns");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("inc.wave"), "{warnings:?}");
    assert_only_line("incerr", &warnings[0], 5);
}

#[test]
fn syntax_error_in_an_event_handler() {
    let source = "gaps = 1\n\non \"workspace-changed\" {\n    local y = 1\n    local z = = 2\n}\n";
    let err = resolve_files("on", &[("config.wave", source)]).expect_err("should fail");
    // The error is on line 5; the traceback names the `on` header, line 3.
    assert!(err.contains("syntax error"), "{err}");
    assert!(err.contains("]:5: unexpected symbol"), "{err}");
    assert!(err.contains("]:3: in main chunk"), "{err}");
}

#[test]
fn runtime_error_in_a_script_block() {
    let source =
        "general {\n    gaps = 5\n}\n\nscript {\n    local x = 1\n    error(\"boom\")\n}\n";
    assert_error_line("rt", source, 7, "boom");
}

#[test]
fn runtime_error_with_leading_comments() {
    let source = "# one\n# two\nscript {\n    local y = nil + 1\n}\n";
    assert_error_line("rtlead", source, 4, "arithmetic");
}

#[test]
fn runtime_error_inside_a_called_fn_maps_every_traceback_line() {
    let source = "fn boom(a) {\n    script {\n        error(\"inner\")\n    }\n}\n\n\nboom(1)\n";
    let err = resolve_files("rtfn", &[("config.wave", source)]).expect_err("should fail");
    assert!(err.contains("inner"), "{err}");
    assert!(err.contains("]:3:"), "{err}");
    assert!(err.contains("]:8:"), "{err}");
}

#[test]
fn the_evaluate_entry_point_reports_source_lines_too() {
    let err = evaluate("# c\n\nx = = 1\n", Path::new("t.wave")).expect_err("should fail");
    assert_only_line("evaluate", &err, 3);
}

#[test]
fn entries_keep_their_source_lines_after_comments_and_blocks() {
    let dir = std::env::temp_dir().join(format!(
        "tidewm-wave-errline-entries-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config.wave");
    std::fs::write(
        &file,
        "# c\n\n--[[ a\n b ]]\ngaps = 1\nborder {\n  width = 2\n}\n",
    )
    .unwrap();
    let (entries, _, _) = resolve(&file).expect("resolves");
    let _ = std::fs::remove_dir_all(&dir);
    let lines: Vec<_> = entries.iter().map(|e| e.source().map(|s| s.line)).collect();
    assert_eq!(lines, vec![Some(5), Some(6)], "{entries:?}");
}

#[test]
fn a_handler_failing_after_load_names_its_wave_line() {
    let dir = std::env::temp_dir().join(format!(
        "tidewm-wave-errline-handler-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config.wave");
    let source =
        "# c\n\ngaps = 1\non \"workspace-changed\" {\n    local a = 1\n\n    error(\"late\")\n}\n";
    std::fs::write(&file, source).unwrap();
    let lua = new_lua().unwrap();
    resolve_with_lua(&lua, &TideInfo::default(), &file).expect("resolves");
    let _ = std::fs::remove_dir_all(&dir);

    let handlers: mlua::Table = lua.globals().get("_handlers").unwrap();
    let for_event: mlua::Table = handlers.get("workspace-changed").unwrap();
    let handler: mlua::Function = for_event.get(1).unwrap();
    let err = handler.call::<()>(()).expect_err("handler errors");
    let message = remap_handler_error(&lua, &err.to_string());
    assert!(message.contains("late"), "{message}");
    assert_only_line("handler", &message, 7);
}
