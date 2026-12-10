//! Windows opened in a row in Classic keep usable, non-overlapping tiles: a
//! tile too small to split gives way to the largest one.

use super::super::floating_placement_test::Fixture;
use super::engine_switch_scale_test::{map_min, settle, Client};
use super::two_output_fixture;
use crate::tide_core::layout::MIN_TILE_SPAN;
use smithay::utils::{Logical, Rectangle};

const CLASSIC_CONFIG: &str =
    "engine = classic\nwelcome_hint = false\nwater_effects = false\ngaps = 8\nanimations {\n enabled = false\n}\n";

/// Opens `count` windows one after another, each focused as it maps, and
/// returns every tile as the compositor configured it.
fn open_in_a_row(count: usize) -> (Fixture, Vec<Rectangle<i32, Logical>>) {
    let mut f = two_output_fixture();
    let clients: Vec<Client> = (0..count).map(|_| map_min(&mut f, (0, 0))).collect();
    let events = f.dispatch();
    settle(&mut f, &clients, events);
    let tiles = clients
        .iter()
        .map(|client| {
            let surface = f.surface(client.id);
            let window = f.state.mapped_toplevel_window(&surface).unwrap();
            let location = f.state.space.element_location(&window).unwrap();
            Rectangle::new(location, f.state.expected_tiled_size[&surface])
        })
        .collect();
    (f, tiles)
}

fn overlapping_pairs(tiles: &[Rectangle<i32, Logical>]) -> usize {
    tiles
        .iter()
        .enumerate()
        .map(|(index, tile)| {
            tiles[index + 1..]
                .iter()
                .filter(|other| tile.overlaps(**other))
                .count()
        })
        .sum()
}

#[test]
fn thirteen_windows_in_a_row_keep_usable_tiles() {
    if super::run_isolated_in(
        module_path!(),
        "thirteen_windows_in_a_row_keep_usable_tiles",
        CLASSIC_CONFIG,
        "thirteen tiles above the floor",
    ) {
        return;
    }
    let (_f, tiles) = open_in_a_row(13);
    assert_eq!(overlapping_pairs(&tiles), 0, "{tiles:?}");
    let smallest = tiles.iter().map(|t| t.size.w.min(t.size.h)).min().unwrap();
    eprintln!("13 windows: smallest tile side {smallest}");
    assert!(smallest >= MIN_TILE_SPAN, "{tiles:?}");
    println!("thirteen tiles above the floor");
}

#[test]
fn a_hundred_windows_in_a_row_never_overlap() {
    if super::run_isolated_in(
        module_path!(),
        "a_hundred_windows_in_a_row_never_overlap",
        CLASSIC_CONFIG,
        "hundred tiles never overlap",
    ) {
        return;
    }
    let (_f, tiles) = open_in_a_row(100);
    assert_eq!(overlapping_pairs(&tiles), 0, "{tiles:?}");
    assert!(tiles.iter().all(|t| t.size.w >= 1 && t.size.h >= 1));
    println!("hundred tiles never overlap");
}
