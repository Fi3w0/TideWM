//! Real-protocol checks of Ocean's new-window placement: `placement = beside`
//! opens a free window next to the focused one without moving anything, and
//! `placement = reef` and `rule { tile }` keep tiling into reefs.
use super::engine_transition_test::{run_isolated_in, two_output_fixture};
use super::floating_placement_test::Fixture;
use crate::config::SpatialEngine;
use smithay::{
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle, SERIAL_COUNTER},
};

const GAP: i32 = 8;

fn config(extra_ocean: &str, rules: &str) -> String {
    format!(
        "engine = ocean\nwelcome_hint = false\nwater_effects = false\ngaps = {GAP}\n\
         animations {{\n enabled = false\n}}\nocean {{\n camera_animation_ms = 0\n{extra_ocean}\n}}\n\
         rule {{\n app_id = a\n output = A\n}}\n{rules}"
    )
}

fn map(f: &mut Fixture, natural: (i32, i32)) -> (u32, WlSurface) {
    let id = f.window("a", None, natural);
    (id, f.surface(id))
}

fn rect(f: &Fixture, surface: &WlSurface) -> Rectangle<i32, Logical> {
    f.state
        .spatial
        .ocean
        .world_rect(surface, f.state.config.gaps, f.state.config.bsp_split_bias)
        .expect("window has a world rect")
}

fn assert_disjoint(rects: &[Rectangle<i32, Logical>]) {
    for (i, a) in rects.iter().enumerate() {
        for b in &rects[i + 1..] {
            assert!(!a.overlaps(*b), "windows overlap: {a:?} and {b:?}");
        }
    }
}

#[test]
fn beside_opens_free_windows_next_to_focus_and_moves_nothing() {
    if run_isolated_in(
        module_path!(),
        "beside_opens_free_windows_next_to_focus_and_moves_nothing",
        &config("", ""),
        "beside placement checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let output = f.state.output_by_name("A").unwrap();
    let viewport = f.state.space.output_geometry(&output).unwrap().size;
    let mut placed: Vec<(WlSurface, Rectangle<i32, Logical>)> = Vec::new();
    for n in 0..10 {
        let (_, surface) = map(&mut f, (400, 300));
        assert!(
            f.state.spatial.ocean.floating_rect(&surface).is_some(),
            "window {n} is not free"
        );
        assert!(!f.state.spatial.ocean.is_tiled(&surface));
        let now = rect(&f, &surface);
        assert_eq!(now.size, (400, 300).into(), "window {n} was resized");
        if n == 0 {
            // Empty canvas: centred in the viewport.
            let camera = f.state.spatial.ocean.camera("A");
            assert_eq!(
                (
                    now.loc.x - camera.origin.x as i32,
                    now.loc.y - camera.origin.y as i32
                ),
                ((viewport.w - 400) / 2, (viewport.h - 300) / 2)
            );
        }
        if n == 1 {
            // Beside the focused window: its right side, top aligned, a gap away.
            let first = placed[0].1;
            assert_eq!(now.loc.x, first.loc.x + first.size.w + GAP);
            assert_eq!(now.loc.y, first.loc.y);
        }
        // Nothing that was already there moved or shrank.
        for (old, old_rect) in &placed {
            assert_eq!(rect(&f, old), *old_rect, "window {n} disturbed a neighbour");
        }
        placed.push((surface, now));
        let all: Vec<_> = placed.iter().map(|(_, r)| *r).collect();
        assert_disjoint(&all);
        // The camera only follows when the window would be off screen.
        assert!(
            f.state
                .spatial
                .ocean
                .rect_fully_visible_on_output("A", viewport, now),
            "window {n} is off screen"
        );
    }
    // The row wraps: the view holds two windows across, so there are rows.
    let mut ys: Vec<i32> = placed.iter().map(|(_, r)| r.loc.y).collect();
    ys.sort_unstable();
    ys.dedup();
    assert!(ys.len() >= 4, "windows did not wrap into rows: {ys:?}");
    assert_eq!(
        placed[2].1.loc.x, placed[0].1.loc.x,
        "a new row starts left"
    );
    assert_eq!(placed[2].1.loc.y, placed[0].1.loc.y + 300 + GAP);
    println!("beside placement checked");
}

#[test]
fn reef_placement_and_tile_rules_still_tile() {
    if run_isolated_in(
        module_path!(),
        "reef_placement_and_tile_rules_still_tile",
        &config(" placement = reef", ""),
        "reef placement checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let (_, first) = map(&mut f, (400, 300));
    let (_, second) = map(&mut f, (400, 300));
    assert!(f.state.spatial.ocean.is_tiled(&first));
    assert!(f.state.spatial.ocean.is_tiled(&second));
    assert!(f.state.spatial.ocean.floating_surfaces().next().is_none());
    assert!(!rect(&f, &first).overlaps(rect(&f, &second)));
    println!("reef placement checked");
}

#[test]
fn a_tile_rule_tiles_even_when_the_default_is_beside() {
    if run_isolated_in(
        module_path!(),
        "a_tile_rule_tiles_even_when_the_default_is_beside",
        &config(
            "",
            "rule {\n app_id = tiled\n output = A\n tile = true\n}\n",
        ),
        "tile rule checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let (_, free) = map(&mut f, (400, 300));
    let tiled = f.window("tiled", None, (400, 300));
    let tiled = f.surface(tiled);
    assert!(f.state.spatial.ocean.floating_rect(&free).is_some());
    assert!(f.state.spatial.ocean.is_tiled(&tiled));
    println!("tile rule checked");
}

#[test]
fn a_dialog_centres_on_its_parent_instead_of_opening_beside() {
    if run_isolated_in(
        module_path!(),
        "a_dialog_centres_on_its_parent_instead_of_opening_beside",
        &config("", ""),
        "dialog centring checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let (parent_id, parent) = map(&mut f, (600, 400));
    let dialog = f.window("a", Some(parent_id), (200, 150));
    let dialog = f.surface(dialog);
    assert_eq!(f.state.dialog_parent(&dialog), Some(parent.clone()));
    let parent_rect = rect(&f, &parent);
    let dialog_rect = rect(&f, &dialog);
    assert_eq!(
        (
            dialog_rect.loc.x + dialog_rect.size.w / 2,
            dialog_rect.loc.y + dialog_rect.size.h / 2
        ),
        (
            parent_rect.loc.x + parent_rect.size.w / 2,
            parent_rect.loc.y + parent_rect.size.h / 2
        )
    );
    println!("dialog centring checked");
}

#[test]
fn windows_open_clear_of_tiles_migrated_from_classic() {
    if run_isolated_in(
        module_path!(),
        "windows_open_clear_of_tiles_migrated_from_classic",
        &config("", "").replace("engine = ocean", "engine = classic"),
        "migration placement checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let mut all: Vec<WlSurface> = (0..4).map(|_| map(&mut f, (400, 300)).1).collect();
    f.state
        .focus_window(Some(all[3].clone()), SERIAL_COUNTER.next_serial());
    assert!(f.state.migrate_spatial_engine(SpatialEngine::Ocean));
    f.dispatch();
    assert!(all.iter().all(|s| f.state.spatial.ocean.is_tiled(s)));
    for _ in 0..4 {
        all.push(map(&mut f, (500, 350)).1);
    }
    let rects: Vec<_> = all.iter().map(|s| rect(&f, s)).collect();
    assert_disjoint(&rects);
    assert!(all[4..]
        .iter()
        .all(|s| f.state.spatial.ocean.floating_rect(s).is_some()));
    println!("migration placement checked");
}

#[test]
fn the_camera_moves_only_when_the_new_window_would_be_off_screen() {
    if run_isolated_in(
        module_path!(),
        "the_camera_moves_only_when_the_new_window_would_be_off_screen",
        &config("", ""),
        "camera follow checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let output = f.state.output_by_name("A").unwrap();
    let viewport = f.state.space.output_geometry(&output).unwrap().size;
    // Three small windows fit side by side in 1200x900: no camera travel.
    let home = f.state.spatial.ocean.camera("A");
    for _ in 0..3 {
        let (_, surface) = map(&mut f, (200, 150));
        assert_eq!(f.state.spatial.ocean.camera("A"), home);
        let now = rect(&f, &surface);
        assert!(f
            .state
            .spatial
            .ocean
            .rect_fully_visible_on_output("A", viewport, now));
    }
    // Pan far away: the focused window is out of view, so the new one opens
    // where the camera looks and the camera stays put.
    f.state.spatial.ocean.pan("A", 5000.0, 0.0);
    let away = f.state.spatial.ocean.camera("A");
    let (_, far) = map(&mut f, (200, 150));
    assert_eq!(f.state.spatial.ocean.camera("A"), away);
    assert!(f
        .state
        .spatial
        .ocean
        .rect_fully_visible_on_output("A", viewport, rect(&f, &far)));
    // Large windows cannot all fit: the camera follows the newest one.
    for _ in 0..4 {
        let (_, big) = map(&mut f, (700, 500));
        assert!(
            f.state
                .spatial
                .ocean
                .rect_fully_visible_on_output("A", viewport, rect(&f, &big)),
            "the camera left the new window off screen"
        );
    }
    println!("camera follow checked");
}

#[test]
fn a_placed_fullscreen_window_keeps_its_output_through_classic() {
    let config = config(" shared_canvas = true", "");
    let config = format!("{config}rule {{\n app_id = b\n output = B\n}}\n");
    if run_isolated_in(
        module_path!(),
        "a_placed_fullscreen_window_keeps_its_output_through_classic",
        &config,
        "free fullscreen checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let _a = map(&mut f, (400, 300));
    let b = f.window("b", None, (400, 300));
    let b = f.surface(b);
    assert!(f.state.spatial.ocean.floating_rect(&b).is_some());
    f.state
        .focus_window(Some(b.clone()), SERIAL_COUNTER.next_serial());
    f.dispatch();
    f.state.run_action(crate::config::Action::ToggleFullscreen);
    f.dispatch();
    assert_eq!(
        f.state
            .fullscreen
            .get(&b)
            .map(|entry| entry.output.as_str()),
        Some("B")
    );
    assert!(f.state.migrate_spatial_engine(SpatialEngine::Classic));
    f.dispatch();
    assert_eq!(
        f.state
            .fullscreen
            .get(&b)
            .map(|entry| entry.output.as_str()),
        Some("B")
    );
    // A placed window tiles in Classic, on the output it was fullscreen on.
    assert_eq!(f.state.spatial.workspaces.layout.output_of(&b), Some("B"));
    println!("free fullscreen checked");
}

#[test]
fn a_huge_minimum_size_cannot_overflow_the_world() {
    if run_isolated_in(
        module_path!(),
        "a_huge_minimum_size_cannot_overflow_the_world",
        &config("", ""),
        "huge minimum checked",
    ) {
        return;
    }
    let mut f = two_output_fixture();
    let output = f.state.output_by_name("A").unwrap();
    let viewport = f.state.space.output_geometry(&output).unwrap().size;
    let (_, first) = map(&mut f, (400, 300));
    // xdg_toplevel.set_min_size(i32::MAX, i32::MAX) before the first commit.
    let id = f.window_with("a", None, (400, 300), |f, id| {
        f.request(id + 2, 8, &[i32::MAX as u32, i32::MAX as u32], &[]);
    });
    let huge = f.surface(id);
    let huge_rect = rect(&f, &huge);
    assert!(
        huge_rect.size.w <= viewport.w.max(16_384) && huge_rect.size.h <= viewport.h.max(16_384)
    );
    assert!(huge_rect.size.w >= 1 && huge_rect.size.h >= 1);
    assert!(huge_rect.loc.x.checked_add(huge_rect.size.w).is_some());
    assert!(huge_rect.loc.y.checked_add(huge_rect.size.h).is_some());
    assert!(!huge_rect.overlaps(rect(&f, &first)));
    // A window much larger than the output is capped to it as well.
    let big = f.window("a", None, (30_000, 20_000));
    let big = f.surface(big);
    let big_rect = rect(&f, &big);
    assert!(
        big_rect.size.w <= viewport.w && big_rect.size.h <= viewport.h,
        "{big_rect:?}"
    );
    println!("huge minimum checked");
}

const FLOAT_RULE: &str = "rule {\n app_id = flt\n output = A\n float = true\n}\n";

/// Ocean to `target` with several placed windows and one the user floated:
/// the placed ones tile, the float stays a float, and back in Ocean nothing
/// overlaps.
fn migrate_placed_windows(target: SpatialEngine) {
    let mut f = two_output_fixture();
    let placed: Vec<WlSurface> = (0..6).map(|_| map(&mut f, (300, 200)).1).collect();
    let floated = f.window("flt", None, (300, 200));
    let floated = f.surface(floated);
    assert!(placed
        .iter()
        .all(|s| f.state.spatial.ocean.floating_rect(s).is_some()));
    assert!(f.state.migrate_spatial_engine(target));
    f.dispatch();
    let layout = &f.state.spatial.workspaces.layout;
    for surface in &placed {
        assert!(layout.contains(surface), "a placed window stayed a float");
        assert_eq!(layout.output_of(surface), Some("A"));
        assert!(!f
            .state
            .spatial
            .workspaces
            .floating_workspace
            .contains_key(surface));
    }
    assert!(
        f.state
            .spatial
            .workspaces
            .floating_workspace
            .contains_key(&floated),
        "a float the user asked for must stay a float"
    );
    if target == SpatialEngine::Classic {
        // The tree slots, not the fixture clients' fixed-size buffers.
        let rects: Vec<_> = placed
            .iter()
            .map(|s| f.state.tiled_rect_for_surface(s).expect("a tile slot"))
            .collect();
        assert_disjoint(&rects);
    }
    assert!(f.state.migrate_spatial_engine(SpatialEngine::Ocean));
    f.dispatch();
    let (_, extra) = map(&mut f, (300, 200));
    let rects: Vec<_> = placed.iter().chain([&extra]).map(|s| rect(&f, s)).collect();
    assert_disjoint(&rects);
    assert!(f.state.spatial.ocean.floating_rect(&floated).is_some());
}

#[test]
fn placed_windows_tile_when_ocean_becomes_classic() {
    if run_isolated_in(
        module_path!(),
        "placed_windows_tile_when_ocean_becomes_classic",
        &config("", FLOAT_RULE),
        "classic migration checked",
    ) {
        return;
    }
    migrate_placed_windows(SpatialEngine::Classic);
    println!("classic migration checked");
}

#[test]
fn placed_windows_tile_when_ocean_becomes_scroll() {
    if run_isolated_in(
        module_path!(),
        "placed_windows_tile_when_ocean_becomes_scroll",
        &config("", FLOAT_RULE),
        "scroll migration checked",
    ) {
        return;
    }
    migrate_placed_windows(SpatialEngine::Scroll);
    println!("scroll migration checked");
}
