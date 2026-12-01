use super::*;

#[test]
fn parse_layout_algorithm_accepts_the_four_exact_names() {
    assert_eq!(parse_layout_algorithm("bsp"), Some(LayoutAlgorithm::Bsp));
    assert_eq!(
        parse_layout_algorithm("master"),
        Some(LayoutAlgorithm::Master)
    );
    assert_eq!(
        parse_layout_algorithm("cascade"),
        Some(LayoutAlgorithm::Cascade)
    );
    assert_eq!(
        parse_layout_algorithm("floating"),
        Some(LayoutAlgorithm::Floating)
    );
}

#[test]
fn parse_layout_algorithm_is_exact_about_case_and_whitespace() {
    assert_eq!(parse_layout_algorithm("BSP"), None);
    assert_eq!(parse_layout_algorithm(" bsp"), None);
    assert_eq!(parse_layout_algorithm("bsp "), None);
    assert_eq!(parse_layout_algorithm(""), None);
    assert_eq!(parse_layout_algorithm("dwindle"), None);
}

#[test]
fn parse_master_orientation_accepts_the_four_exact_names() {
    assert_eq!(
        parse_master_orientation("left"),
        Some(MasterOrientation::Left)
    );
    assert_eq!(
        parse_master_orientation("right"),
        Some(MasterOrientation::Right)
    );
    assert_eq!(parse_master_orientation("top"), Some(MasterOrientation::Top));
    assert_eq!(
        parse_master_orientation("bottom"),
        Some(MasterOrientation::Bottom)
    );
    assert_eq!(parse_master_orientation("Left"), None);
    assert_eq!(parse_master_orientation(" left"), None);
    assert_eq!(parse_master_orientation(""), None);
    assert_eq!(parse_master_orientation("center"), None);
}

#[test]
fn parse_split_bias_accepts_the_three_exact_names() {
    assert_eq!(parse_split_bias("auto"), Some(SplitBias::Auto));
    assert_eq!(
        parse_split_bias("horizontal"),
        Some(SplitBias::Horizontal)
    );
    assert_eq!(parse_split_bias("vertical"), Some(SplitBias::Vertical));
    assert_eq!(parse_split_bias("AUTO"), None);
    assert_eq!(parse_split_bias(" auto"), None);
    assert_eq!(parse_split_bias(""), None);
    assert_eq!(parse_split_bias("diagonal"), None);
}

#[test]
fn parse_viscosity_clamps_to_the_zero_to_four_range() {
    assert_eq!(parse_viscosity("0"), Some(0.0));
    assert_eq!(parse_viscosity("1.5"), Some(1.5));
    assert_eq!(parse_viscosity("4"), Some(4.0));
    assert_eq!(parse_viscosity("4.0001"), Some(4.0));
    assert_eq!(parse_viscosity("-1"), Some(0.0));
}

#[test]
fn parse_viscosity_rejects_non_finite_and_non_numeric_values() {
    assert_eq!(parse_viscosity("NaN"), None);
    assert_eq!(parse_viscosity("inf"), None);
    assert_eq!(parse_viscosity("1e400"), None);
    assert_eq!(parse_viscosity("text"), None);
    assert_eq!(parse_viscosity(""), None);
    assert_eq!(parse_viscosity(" 1 "), None);
}

#[test]
fn parse_workspace_gaps_reads_numbers_and_resolves_names() {
    let mut names = HashMap::new();
    names.insert("web".to_string(), 3);
    let gaps = parse_workspace_gaps(
        &[
            "1 0".to_string(),
            "web 16".to_string(),
            "9\t24".to_string(),
        ],
        &names,
    );
    assert_eq!(gaps, HashMap::from([(1, 0), (3, 16), (9, 24)]));
}

#[test]
fn parse_workspace_gaps_skips_malformed_entries() {
    let mut names = HashMap::new();
    names.insert("web".to_string(), 3);
    let gaps = parse_workspace_gaps(
        &[
            "nope 4".to_string(),
            "2".to_string(),
            "3 4 5".to_string(),
            "3 lots".to_string(),
            "".to_string(),
        ],
        &names,
    );
    assert!(gaps.is_empty(), "{gaps:?}");
}

#[test]
fn parse_workspace_gaps_accepts_negative_and_last_duplicate_wins() {
    let gaps = parse_workspace_gaps(
        &[
            "3 -4".to_string(),
            "3 9".to_string(),
            "5 12".to_string(),
        ],
        &HashMap::new(),
    );
    assert_eq!(gaps.get(&3), Some(&9));
    assert_eq!(gaps.get(&5), Some(&12));
}

#[test]
fn parse_workspace_gaps_rejects_pixels_that_overflow_i32() {
    let gaps = parse_workspace_gaps(&["3 2147483648".to_string()], &HashMap::new());
    assert!(gaps.is_empty(), "{gaps:?}");
}

#[test]
fn parse_workspace_names_reads_number_then_alias() {
    let names = parse_workspace_names(&[
        "1 web".to_string(),
        "2\tchat".to_string(),
        "3  my workspace ".to_string(),
    ]);
    assert_eq!(names.get("web"), Some(&1));
    assert_eq!(names.get("chat"), Some(&2));
    assert_eq!(names.get("my workspace"), Some(&3));
}

#[test]
fn parse_workspace_names_rejects_a_reversed_pair_and_an_empty_name() {
    let names = parse_workspace_names(&[
        "web 1".to_string(),
        "3 ".to_string(),
        "4".to_string(),
    ]);
    assert!(names.is_empty(), "{names:?}");
}

#[test]
fn parse_workspace_names_allows_duplicate_numbers_and_keeps_the_last_duplicate_name() {
    let names = parse_workspace_names(&[
        "3 first".to_string(),
        "3 second".to_string(),
        "4 web".to_string(),
        "5 web".to_string(),
    ]);
    assert_eq!(names.get("first"), Some(&3));
    assert_eq!(names.get("second"), Some(&3));
    assert_eq!(names.get("web"), Some(&5));
}

#[test]
fn parse_workspace_names_accepts_zero_the_reserved_scratchpad_number() {
    // `SCRATCHPAD_WORKSPACE` is 0; naming it is not filtered here.
    let names = parse_workspace_names(&["0 scratch".to_string()]);
    assert_eq!(names.get("scratch"), Some(&0));

    let gaps = parse_workspace_gaps(&["scratch 8".to_string()], &names);
    assert_eq!(gaps.get(&0), Some(&8));
}