use super::*;
use smithay::utils::{Point, Size};

fn entry(title: &str, app_id: &str, at: Option<(i32, i32)>) -> Entry {
    Entry {
        title: title.into(),
        app_id: app_id.into(),
        rect: at.map(|(x, y)| Rectangle::new(Point::from((x, y)), Size::from((100, 80)))),
    }
}

fn sample() -> Vec<Entry> {
    vec![
        entry("Inbox - Mozilla Thunderbird", "thunderbird", Some((0, 0))),
        entry("Rust Programming Language", "firefox", Some((300, 0))),
        entry("~/src: fish", "kitty", Some((0, 300))),
        entry("notes.md - Kate", "org.kde.kate", Some((300, 300))),
    ]
}

#[test]
fn an_empty_query_matches_every_window_alike() {
    let entries = sample();
    assert_eq!(ranks("", &entries), vec![Some(0); 4]);
    assert_eq!(ranks("   ", &entries), vec![Some(0); 4]);
}

#[test]
fn matching_ignores_case_in_title_and_app_id() {
    let entries = sample();
    assert_eq!(
        ranks("RUST", &entries),
        vec![None, Some(0), None, None],
        "title, any case"
    );
    let by_app = ranks("Kitty", &entries);
    assert!(by_app[2].is_some() && by_app[0].is_none(), "app id");
    // Non-ASCII text folds case too.
    let russian = [entry("Заметки", "notes", None)];
    assert!(rank("заМЕТ", &russian[0]).is_some());
}

#[test]
fn every_word_has_to_match_but_not_in_order_or_in_the_same_field() {
    let entries = sample();
    assert!(rank("kate notes", &entries[3]).is_some());
    assert!(rank("md kde", &entries[3]).is_some(), "title and app id");
    assert!(rank("kate rust", &entries[3]).is_none());
}

#[test]
fn a_start_of_name_beats_a_word_start_beats_the_middle() {
    let start = rank("fi", &entry("fish", "", None)).unwrap();
    let word = rank("fi", &entry("a fish", "", None)).unwrap();
    let middle = rank("fi", &entry("a profile", "", None)).unwrap();
    assert!(start < word && word < middle);
    // A name beats the same word only in the app id.
    let in_title = rank("kate", &entry("kate", "", None)).unwrap();
    let in_app = rank("kate", &entry("notes", "kate", None)).unwrap();
    assert!(in_title < in_app);
}

#[test]
fn the_best_match_is_selected_and_equal_ones_keep_the_current() {
    let entries = [
        entry("a terminal", "x", None),
        entry("terminal", "x", None),
        entry("a terminal too", "x", None),
    ];
    let ranks = ranks("term", &entries);
    assert_eq!(best(&ranks, None), Some(1), "the name that starts with it");
    let equal = [Some(1), Some(1), Some(1)];
    assert_eq!(best(&equal, None), Some(0), "the frontmost");
    assert_eq!(best(&equal, Some(2)), Some(2), "the current one stays");
    assert_eq!(best(&[None, None], Some(0)), None);
}

#[test]
fn cycling_walks_the_matches_best_first_and_wraps() {
    let ranks = [Some(2), None, Some(0), Some(1)];
    assert_eq!(ordered(&ranks), vec![2, 3, 0]);
    assert_eq!(cycle(&ranks, None, false), Some(2));
    assert_eq!(cycle(&ranks, Some(2), false), Some(3));
    assert_eq!(cycle(&ranks, Some(0), false), Some(2), "wraps");
    assert_eq!(cycle(&ranks, Some(2), true), Some(0), "wraps backwards");
    assert_eq!(cycle(&ranks, Some(1), false), Some(2), "not a match");
    assert_eq!(cycle(&[None, None], None, false), None);
}

#[test]
fn arrows_move_among_matches_by_where_they_sit() {
    let entries = sample();
    let all = ranks("", &entries);
    // 0 top left, 1 top right, 2 bottom left, 3 bottom right.
    assert_eq!(step(&entries, &all, 0, Direction::Right), Some(1));
    assert_eq!(step(&entries, &all, 0, Direction::Down), Some(2));
    assert_eq!(step(&entries, &all, 3, Direction::Left), Some(2));
    assert_eq!(step(&entries, &all, 3, Direction::Up), Some(1));
    assert_eq!(step(&entries, &all, 0, Direction::Left), None);
    assert_eq!(step(&entries, &all, 0, Direction::Up), None);

    // Only matches count: with "fish" and "kate" matching, Right from the
    // terminal jumps past the window that does not match.
    let some = ranks("fish kitty", &entries);
    assert_eq!(some, vec![None, None, Some(2), None]);
    let only_two: Vec<Option<u32>> = vec![None, Some(0), Some(0), Some(0)];
    assert_eq!(step(&entries, &only_two, 2, Direction::Right), Some(3));
    assert_eq!(step(&entries, &only_two, 2, Direction::Up), Some(1));
    assert_eq!(step(&entries, &only_two, 3, Direction::Up), Some(1));
}

#[test]
fn a_pinned_window_is_never_an_arrow_target_nor_a_start() {
    let entries = [
        entry("a", "", Some((0, 0))),
        entry("pinned", "", None),
        entry("b", "", Some((300, 0))),
    ];
    let all = ranks("", &entries);
    assert_eq!(step(&entries, &all, 0, Direction::Right), Some(2));
    assert_eq!(step(&entries, &all, 1, Direction::Right), None);
}

#[test]
fn the_query_is_bounded_and_ignores_control_characters() {
    let mut query = String::new();
    push_char(&mut query, 'a');
    push_char(&mut query, '\u{8}');
    push_char(&mut query, '\n');
    assert_eq!(query, "a");
    for _ in 0..200 {
        push_char(&mut query, 'é');
    }
    assert_eq!(query.chars().count(), MAX_QUERY_CHARS);
}

#[test]
fn client_names_are_cut_on_a_character_boundary() {
    let long = "é".repeat(MAX_NAME_BYTES);
    let cut = bounded(&long);
    assert!(cut.len() <= MAX_NAME_BYTES && long.starts_with(cut));
    assert_eq!(bounded("short"), "short");
    // Past the cut does not match, and it does not panic.
    let late = format!("{}needle", "x".repeat(MAX_NAME_BYTES + 10));
    assert_eq!(rank("needle", &entry(&late, "", None)), None);
}
