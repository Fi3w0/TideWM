use super::values::set_f64;
use super::*;

fn items(value: &str) -> Vec<String> {
    parse_list_value(value).unwrap_or_else(|| panic!("parse_list_value({value:?})"))
}

#[test]
fn parse_list_value_reads_a_plain_bracket_list() {
    assert_eq!(items("[a, b]"), vec!["a", "b"]);
    assert_eq!(items("[a,b]"), vec!["a", "b"]);
    assert_eq!(items("[alpha]"), vec!["alpha"]);
}

#[test]
fn parse_list_value_keeps_spaces_and_commas_inside_quotes() {
    assert_eq!(items("[\"a b\", \"c\"]"), vec!["a b", "c"]);
    assert_eq!(items("[\"a, b\", \"c\"]"), vec!["a, b", "c"]);
    assert_eq!(items("[\"a,b\"]"), vec!["a,b"]);
}

#[test]
fn parse_list_value_honours_an_escaped_quote_inside_a_quoted_item() {
    assert_eq!(items(r#"["a\"b"]"#), vec!["a\"b"]);
    assert_eq!(items(r#"["a\\b"]"#), vec!["a\\b"]);
}

#[test]
fn parse_list_value_returns_none_for_empty_and_bracketless_values() {
    assert_eq!(parse_list_value("[]"), None);
    assert_eq!(parse_list_value("[ ]"), None);
    assert_eq!(parse_list_value("[,]"), None);
    assert_eq!(parse_list_value("a, b"), None);
    assert_eq!(parse_list_value("[a"), None);
    assert_eq!(parse_list_value("a]"), None);
    assert_eq!(parse_list_value(""), None);
}

#[test]
fn parse_list_value_skips_empty_items_and_trims_the_whole_value() {
    assert_eq!(items("[a,,b]"), vec!["a", "b"]);
    assert_eq!(items("[a,]"), vec!["a"]);
    assert_eq!(items("  [a, b]  "), vec!["a", "b"]);
    assert_eq!(items("[\t a \t,\n b \n]"), vec!["a", "b"]);
}

#[test]
fn parse_list_value_pins_nested_brackets_and_a_trailing_backslash() {
    // Neither case is special-cased: a nested bracket is just another
    // character, a quote consumed by a backslash never closes the quote
    // state, and a lone trailing backslash at the end of a quoted item
    // stops cleanly when `chars.next()` returns `None`.
    assert_eq!(items("[[a]]"), vec!["[a]"]);
    assert_eq!(items(r#"["a\"]"#), vec!["a\""]);
    assert_eq!(items(r#"["a\]"#), vec!["a"]);
}

#[test]
fn list_items_treats_a_bare_scalar_as_a_one_item_list() {
    assert_eq!(list_items("foo"), vec!["foo"]);
    assert_eq!(list_items("  foo "), vec!["foo"]);
    assert_eq!(list_items("[a, b]"), vec!["a", "b"]);
    // The fallback runs on whatever `parse_list_value` rejected, including
    // an empty list. Pin it: this is how a caller's empty list survives as
    // the literal string item rather than as an empty vector.
    assert_eq!(list_items("[]"), vec!["[]"]);
}

#[test]
fn parse_u32_list_accepts_bracketed_lists_and_a_scalar() {
    assert_eq!(parse_u32_list("[1, 2, 3]"), Some(vec![1, 2, 3]));
    assert_eq!(parse_u32_list("5"), Some(vec![5]));
    assert_eq!(parse_u32_list(""), None);
}

#[test]
fn parse_u32_list_rejects_negative_unknown_and_overflowing_items() {
    assert_eq!(parse_u32_list("[1, -2]"), None);
    assert_eq!(parse_u32_list("[1, x]"), None);
    assert_eq!(parse_u32_list("[]"), None);
    assert_eq!(parse_u32_list("[4294967295]"), Some(vec![u32::MAX]));
    assert_eq!(parse_u32_list("[4294967296]"), None);
}

#[test]
fn parse_duration_ms_reads_bare_and_suffixed_units() {
    assert_eq!(parse_duration_ms("600"), Some(600));
    assert_eq!(parse_duration_ms("600ms"), Some(600));
    assert_eq!(parse_duration_ms("1.5s"), Some(1_500));
    assert_eq!(parse_duration_ms("90m"), Some(5_400_000));
    assert_eq!(parse_duration_ms("  600ms  "), Some(600));
}

#[test]
fn parse_duration_ms_rejects_negative_nan_inf_unknown_and_uppercase_units() {
    assert_eq!(parse_duration_ms("-1"), None);
    assert_eq!(parse_duration_ms("-1ms"), None);
    assert_eq!(parse_duration_ms("abc"), None);
    assert_eq!(parse_duration_ms("1h"), None);
    assert_eq!(parse_duration_ms("NaN"), None);
    assert_eq!(parse_duration_ms("inf"), None);
    assert_eq!(parse_duration_ms("600MS"), None);
}

#[test]
fn parse_duration_ms_rounds_fractional_values() {
    assert_eq!(parse_duration_ms("1.5"), Some(2));
    assert_eq!(parse_duration_ms("0.4"), None);
    assert_eq!(parse_duration_ms_including_zero("0.4"), Some(0));
    assert_eq!(parse_duration_ms_including_zero("1.5"), Some(2));
}

#[test]
fn parse_duration_ms_zero_is_filtered_but_the_including_zero_parser_keeps_it() {
    assert_eq!(parse_duration_ms("0"), None);
    assert_eq!(parse_duration_ms("0ms"), None);
    assert_eq!(parse_duration_ms_including_zero("0"), Some(0));
    assert_eq!(parse_duration_ms_including_zero("0ms"), Some(0));
}

#[test]
fn parse_duration_ms_upper_bound_is_u32_max_milliseconds() {
    assert_eq!(parse_duration_ms("4294967295ms"), Some(u32::MAX));
    assert_eq!(parse_duration_ms("4294967.296s"), None);
}

#[test]
fn parse_duration_list_requires_every_item_to_be_positive() {
    assert_eq!(parse_duration_list("[600ms, 1s]"), Some(vec![600, 1_000]));
    assert_eq!(parse_duration_list("600ms"), Some(vec![600]));
    assert_eq!(parse_duration_list("[0ms, 1s]"), None);
    assert_eq!(parse_duration_list("[]"), None);
}

#[test]
fn parse_bool_accepts_only_exact_lowercase_words() {
    assert_eq!(parse_bool("true"), Some(true));
    assert_eq!(parse_bool("false"), Some(false));
    assert_eq!(parse_bool("True"), None);
    assert_eq!(parse_bool("FALSE"), None);
    assert_eq!(parse_bool("1"), None);
    assert_eq!(parse_bool("yes"), None);
    assert_eq!(parse_bool(" true"), None);
    assert_eq!(parse_bool(""), None);
}

#[test]
fn parse_f32_clamped_clamps_both_ends_and_rejects_non_finite_values() {
    assert_eq!(parse_f32_clamped("5", 0.0, 1.0, "k"), Some(1.0));
    assert_eq!(parse_f32_clamped("-5", 0.0, 1.0, "k"), Some(0.0));
    assert_eq!(parse_f32_clamped("0.5", 0.0, 1.0, "k"), Some(0.5));
    assert_eq!(parse_f32_clamped("NaN", 0.0, 1.0, "k"), None);
    assert_eq!(parse_f32_clamped("inf", 0.0, 1.0, "k"), None);
    assert_eq!(parse_f32_clamped("-inf", 0.0, 1.0, "k"), None);
    assert_eq!(parse_f32_clamped("text", 0.0, 1.0, "k"), None);
}

#[test]
fn parse_f32_clamped_keeps_negative_zero_within_range() {
    let value = parse_f32_clamped("-0.0", 0.0, 1.0, "k").expect("parse_f32_clamped(-0.0)");
    assert!(value.is_sign_negative());
    assert_eq!(value, 0.0);
}

#[test]
fn set_bool_and_set_opt_bool_only_write_on_valid_input() {
    let mut flag = true;
    set_bool(&mut flag, "flag", "false");
    assert!(!flag);
    set_bool(&mut flag, "flag", "maybe");
    assert!(!flag, "a bad value leaves the earlier one in place");
    set_bool(&mut flag, "flag", "true");
    assert!(flag);

    let mut opt = Some(true);
    set_opt_bool(&mut opt, "opt", "false");
    assert_eq!(opt, Some(false));
    set_opt_bool(&mut opt, "opt", "maybe");
    assert_eq!(
        opt,
        Some(false),
        "a bad value leaves the earlier one in place"
    );
    assert_eq!(
        {
            let mut none = None;
            set_opt_bool(&mut none, "opt", "true");
            none
        },
        Some(true)
    );
}

#[test]
fn set_i32_rejects_overflow_without_touching_the_field() {
    let mut number = 7;
    set_i32(&mut number, "n", "42");
    assert_eq!(number, 42);
    set_i32(&mut number, "n", "abc");
    assert_eq!(number, 42);
    set_i32(&mut number, "n", "2147483648");
    assert_eq!(number, 42);
    set_i32(&mut number, "n", "-2147483648");
    assert_eq!(number, i32::MIN);
}

#[test]
fn set_f64_rejects_non_finite_values_without_touching_the_field() {
    let mut number = 1.25;
    set_f64(&mut number, "n", "2.5");
    assert_eq!(number, 2.5);
    set_f64(&mut number, "n", "NaN");
    assert_eq!(number, 2.5);
    set_f64(&mut number, "n", "1e400");
    assert_eq!(number, 2.5);
    set_f64(&mut number, "n", "abc");
    assert_eq!(number, 2.5);
}
