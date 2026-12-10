use std::time::Instant;

use super::*;
use crate::screencast::{
    chooser::{VIRTUAL, WINDOW},
    ScreencastSource,
};

fn choice(source: ScreencastSource, source_type: u32) -> SourceChoice {
    SourceChoice {
        source,
        source_type,
        width: 1920,
        height: 1080,
        refresh_mhz: Some(59_951),
        label: String::new(),
        identity: None,
        remember: false,
    }
}

fn everything() -> Vec<SourceChoice> {
    vec![
        choice(ScreencastSource::Window(9), WINDOW),
        choice(ScreencastSource::Output("DP-1".into()), MONITOR),
        choice(ScreencastSource::Window(3), WINDOW),
        choice(ScreencastSource::Output("DP-1".into()), VIRTUAL),
    ]
}

fn texts(choices: &[SourceChoice]) -> Vec<CardText> {
    (0..choices.len())
        .map(|index| CardText {
            title: format!("source {index}"),
            detail: String::new(),
            icon: None,
            desk: (choices[index].source_type == MONITOR)
                .then(|| Rectangle::new((0, 0).into(), (1920, 1080).into())),
        })
        .collect()
}

type Answer = std::sync::mpsc::Receiver<Option<Vec<SourceChoice>>>;

fn make(choices: Vec<SourceChoice>, persist: bool, origin: (i32, i32)) -> (SourcePicker, Answer) {
    make_with(choices, persist, origin, false)
}

fn make_with(
    choices: Vec<SourceChoice>,
    persist: bool,
    origin: (i32, i32),
    region: bool,
) -> (SourcePicker, Answer) {
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let setup = PickerSetup {
        output_name: "test-output".into(),
        output_geometry: Rectangle::new(origin.into(), (1920, 1080).into()),
        scale: 1.0,
        app_name: "OBS Studio".into(),
        app_icon: None,
        persist,
        remember: true,
        region,
    };
    let texts = texts(&choices);
    (SourcePicker::new(setup, choices, texts, tx), rx)
}

fn global(picker: &SourcePicker, rect: Rect) -> (f64, f64) {
    let panel = picker.layout.panel;
    (
        (picker.output_loc.0 + panel.x + rect.x + rect.w / 2) as f64,
        (picker.output_loc.1 + panel.y + rect.y + rect.h / 2) as f64,
    )
}

#[test]
fn screens_and_windows_get_their_own_tabs() {
    let (picker, _rx) = make(everything(), false, (0, 0));
    assert_eq!(picker.tabs.len(), 2);
    let screens: Vec<(usize, ItemKind)> = picker.tabs[0]
        .entries
        .iter()
        .map(|entry| (entry.choice, entry.kind))
        .collect();
    let desk = Rect::new(0, 0, 1920, 1080);
    assert_eq!(
        screens,
        [(1, ItemKind::Monitor(desk)), (3, ItemKind::Virtual)]
    );
    // The virtual button is not a screen in the tab's count.
    assert_eq!((picker.tabs[0].count, picker.tabs[1].count), (1, 2));
    // Windows are ordered by id, not by the hash map they came from.
    let windows: Vec<usize> = picker.tabs[1].entries.iter().map(|e| e.choice).collect();
    assert_eq!(windows, [2, 0]);
    assert_eq!(picker.title, "OBS Studio wants to record your screen");
    assert_eq!(picker.toggle, None, "no switch without persistence");

    let only_windows = vec![
        choice(ScreencastSource::Window(1), WINDOW),
        choice(ScreencastSource::Window(2), WINDOW),
    ];
    let (picker, _rx) = make(only_windows, false, (0, 0));
    assert_eq!(picker.tabs.len(), 1);
    assert!(picker.layout.tabs.is_empty(), "one type, no tabs");
}

#[test]
fn the_primary_button_names_the_selection() {
    let (mut picker, _rx) = make(everything(), true, (0, 0));
    assert_eq!(picker.toggle.as_deref(), Some("Remember for OBS Studio"));
    assert_eq!(picker.share, "Share");
    picker.key(Keysym::Down);
    assert_eq!(picker.share, "Share source 1");
    picker.key(Keysym::Right);
    assert_eq!(picker.share, "Share virtual screen");
    picker.key(Keysym::Tab);
    picker.key(Keysym::Down);
    assert_eq!(picker.share, "Share source 2");
}

#[test]
fn keyboard_share_answers_with_the_checkbox_value() {
    let (mut picker, rx) = make(everything(), true, (0, 0));
    assert_eq!(picker.key(Keysym::Return), PickerAction::None);
    assert_eq!(picker.key(Keysym::Down), PickerAction::Redraw);
    assert_eq!(picker.key(Keysym::space), PickerAction::Redraw);
    assert_eq!(picker.key(Keysym::Return), PickerAction::Share);
    picker.finish(true);
    let chosen = rx.try_recv().unwrap().expect("a source").remove(0);
    assert_eq!(chosen.source_type, MONITOR);
    assert!(!chosen.remember, "space turned the default off");
}

#[test]
fn without_persistence_the_choice_keeps_its_default() {
    let mut choices = everything();
    choices[1].remember = true;
    let (mut picker, rx) = make(choices, false, (0, 0));
    assert!(picker.layout.toggle.is_none());
    picker.key(Keysym::Down);
    picker.key(Keysym::space);
    picker.finish(true);
    assert!(rx.try_recv().unwrap().unwrap()[0].remember);
}

#[test]
fn pointer_input_accounts_for_the_output_origin() {
    let (mut picker, rx) = make(everything(), false, (-1920, 300));
    let windows_tab = picker.layout.tabs[1];
    assert_eq!(
        picker.press(global(&picker, windows_tab), Instant::now()),
        PickerAction::Redraw
    );
    assert_eq!(picker.model.active, 1);
    let card = picker.layout.item_rect(1, 1, 0).unwrap();
    let at = global(&picker, card);
    assert_eq!(picker.pointer_motion(at), PickerAction::Redraw);
    let now = Instant::now();
    assert_eq!(picker.press(at, now), PickerAction::Redraw);
    assert_eq!(picker.press(at, now), PickerAction::Share);
    picker.finish(true);
    let chosen = rx.try_recv().unwrap().unwrap().remove(0);
    assert_eq!(chosen.source, ScreencastSource::Window(9));
}

#[test]
fn dropping_or_cancelling_answers_none() {
    let (mut picker, rx) = make(everything(), false, (0, 0));
    assert_eq!(
        picker.press((-50.0, -50.0), Instant::now()),
        PickerAction::Cancel
    );
    picker.finish(false);
    assert!(rx.try_recv().unwrap().is_none());
    // Answering twice, or dropping afterwards, sends nothing more.
    picker.finish(true);
    drop(picker);
    assert!(rx.try_recv().is_err());

    let (mut picker, rx) = make(everything(), false, (0, 0));
    let close = global(&picker, picker.layout.close);
    assert_eq!(picker.press(close, Instant::now()), PickerAction::Redraw);
    assert_eq!(picker.release(close), PickerAction::Cancel);
    picker.finish(false);
    assert!(rx.try_recv().unwrap().is_none());

    let (picker, rx) = make(everything(), false, (0, 0));
    drop(picker);
    assert!(rx.try_recv().unwrap().is_none());
}

#[test]
fn only_the_showing_tab_asks_for_thumbnails() {
    let (mut picker, _rx) = make(everything(), false, (0, 0));
    assert_eq!(picker.visible_screens(), [(1, "DP-1".to_string())]);
    assert!(picker.visible_windows().is_empty());
    picker.key(Keysym::Tab);
    assert!(picker.visible_screens().is_empty());
    assert_eq!(picker.visible_windows(), [(2, 3), (0, 9)]);
}

#[test]
fn a_failed_screen_capture_shows_the_placeholder() {
    let (mut picker, _rx) = make(everything(), false, (0, 0));
    assert!(picker.screen_frame(1, None));
    assert_eq!(picker.previews[1], Preview::Unavailable);
    let frame = ScreencastFrame {
        pixels: vec![200; 64 * 36 * 4],
        width: 64,
        height: 36,
        stride: 64 * 4,
    };
    assert!(picker.screen_frame(1, Some(&frame)));
    assert_eq!(picker.previews[1], Preview::Live);
    assert!(picker.screens.contains_key(&1));
}

#[test]
fn downscaling_averages_and_rounds_the_corners() {
    let (w, h) = (40usize, 20usize);
    let mut pixels = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            // Left half black, right half white.
            let value = if x >= w / 2 { 255 } else { 0 };
            pixels[i..i + 3].fill(value);
        }
    }
    let frame = ScreencastFrame {
        pixels,
        width: w as u32,
        height: h as u32,
        stride: (w * 4) as u32,
    };
    let out = thumb::downscale(&frame, (4, 2), 0.0).unwrap();
    assert_eq!(out.len(), 4 * 2 * 4);
    assert_eq!(&out[0..4], &[0, 0, 0, 255]);
    assert_eq!(&out[12..16], &[255, 255, 255, 255]);
    // A rounded corner fades the corner pixel out.
    let rounded = thumb::downscale(&frame, (8, 8), 4.0).unwrap();
    assert_eq!(rounded[3], 0);
    // A frame shorter than it claims is refused.
    let short = ScreencastFrame {
        pixels: vec![0; 10],
        ..frame
    };
    assert!(thumb::downscale(&short, (4, 2), 0.0).is_none());
}

#[test]
fn fit_keeps_the_aspect_and_never_enlarges() {
    let area = Rect::new(10, 20, 160, 90);
    assert_eq!(thumb::fit(area, (1920.0, 1080.0)), area);
    let tall = thumb::fit(area, (1000.0, 2000.0));
    assert_eq!((tall.w, tall.h), (45, 90));
    assert_eq!(tall.x, 10 + (160 - 45) / 2);
    let small = thumb::fit(area, (40.0, 30.0));
    assert_eq!((small.w, small.h), (40, 30));
    assert_eq!(thumb::fit(area, (0.0, 10.0)).w, 0);
}

fn region_choice() -> SourceChoice {
    let region = crate::screencast::CastRegion::new(40, 30, 320, 200).unwrap();
    let mut made = choice(
        ScreencastSource::Region {
            output: "DP-1".into(),
            region,
        },
        MONITOR,
    );
    (made.width, made.height) = (320, 200);
    made
}

#[test]
fn the_region_button_sits_between_the_monitors_and_the_virtual_screen() {
    let (picker, _rx) = make_with(everything(), false, (0, 0), true);
    let kinds: Vec<(usize, ItemKind)> = picker.tabs[0]
        .entries
        .iter()
        .map(|entry| (entry.choice, entry.kind))
        .collect();
    let desk = Rect::new(0, 0, 1920, 1080);
    assert_eq!(
        kinds,
        [
            (1, ItemKind::Monitor(desk)),
            (4, ItemKind::Region),
            (3, ItemKind::Virtual)
        ]
    );
    // Neither button counts as a screen.
    assert_eq!(picker.tabs[0].count, 1);
    // Both buttons fit on one row under the desk, region first.
    let grid = &picker.layout.grids[0];
    assert_eq!(grid.items[1].y, grid.items[2].y);
    assert!(grid.items[1].right() < grid.items[2].x);
}

#[test]
fn pressing_the_region_button_asks_for_the_drag_and_its_answer_is_shared() {
    let (mut picker, rx) = make_with(everything(), true, (0, 0), true);
    let button = picker.layout.item_rect(0, 1, 0).unwrap();
    let at = global(&picker, button);
    assert_eq!(picker.press(at, Instant::now()), PickerAction::PickRegion);
    assert_eq!(picker.share, "Select a region");

    // The drag answers with a region of DP-1.
    assert!(picker.monitor_choice("DP-1").is_some());
    assert!(picker.monitor_choice("nowhere").is_none());
    picker.region_picked(Some(region_choice()));
    assert_eq!(picker.share, "Share 320 \u{d7} 200 region");
    assert_eq!(picker.region_outline(1.0, 1.0).len(), 4);

    assert_eq!(picker.key(Keysym::Return), PickerAction::Share);
    picker.finish(true);
    let shared = rx.try_recv().unwrap().unwrap();
    assert_eq!(shared.len(), 1);
    assert!(matches!(
        shared[0].source,
        ScreencastSource::Region { ref output, .. } if output == "DP-1"
    ));
}

#[test]
fn a_cancelled_drag_gives_the_selection_back() {
    let (mut picker, _rx) = make_with(everything(), false, (0, 0), true);
    picker.key(Keysym::Down);
    assert_eq!(picker.model.selection(), Some(0));
    let button = picker.layout.item_rect(0, 1, 0).unwrap();
    assert_eq!(
        picker.press(global(&picker, button), Instant::now()),
        PickerAction::PickRegion
    );
    picker.region_picked(None);
    assert_eq!(picker.model.selection(), Some(0));
    assert_eq!(picker.share, "Share source 1");
}

#[test]
fn enter_on_the_region_button_starts_the_drag_until_a_region_is_picked() {
    let (mut picker, _rx) = make_with(everything(), false, (0, 0), true);
    picker.key(Keysym::Down);
    picker.key(Keysym::Right);
    assert_eq!(picker.share, "Select a region");
    assert_eq!(picker.key(Keysym::Return), PickerAction::PickRegion);
    picker.region_picked(None);
    // Still on the button, still nothing to share but the drag.
    assert_eq!(picker.key(Keysym::Return), PickerAction::PickRegion);
    picker.region_picked(Some(region_choice()));
    assert_eq!(picker.key(Keysym::Return), PickerAction::Share);
}
