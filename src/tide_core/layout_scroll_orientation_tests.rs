use super::*;
use crate::{
    ocean::test_protocol::ProtocolFixture,
    scroll::{ScrollConfig, WorkspaceMode},
};

fn surface(window: &Window) -> WlSurface {
    window.toplevel().unwrap().wl_surface().clone()
}

fn area() -> Rectangle<i32, Logical> {
    Rectangle::new((0, 0).into(), (1200, 800).into())
}

fn layouts_with(rules: &[(u32, Orientation)]) -> Layouts {
    let mut layouts = Layouts::default();
    layouts.scroll.config = Some(ScrollConfig::default());
    layouts.scroll.orientation_overrides = rules.iter().copied().collect();
    layouts
}

/// Window origins of `workspace` on `output`, in strip order.
fn origins(layouts: &Layouts, output: &str, workspace: u32) -> Vec<(i32, i32)> {
    layouts
        .layout(output, workspace, area(), 0)
        .into_iter()
        .map(|(_, rect)| (rect.loc.x, rect.loc.y))
        .collect()
}

fn runs_along_x(origins: &[(i32, i32)]) -> bool {
    origins.len() > 1
        && origins.windows(2).all(|pair| pair[0].0 < pair[1].0)
        && origins.iter().all(|origin| origin.1 == origins[0].1)
}

fn runs_along_y(origins: &[(i32, i32)]) -> bool {
    origins.len() > 1
        && origins.windows(2).all(|pair| pair[0].1 < pair[1].1)
        && origins.iter().all(|origin| origin.0 == origins[0].0)
}

#[test]
fn a_rule_overrides_the_global_orientation_for_its_workspace_only() {
    let mut layouts = layouts_with(&[(2, Orientation::Vertical)]);
    assert_eq!(layouts.scroll_orientation(1), Orientation::Horizontal);
    assert_eq!(layouts.scroll_orientation(2), Orientation::Vertical);
    layouts.scroll.config = Some(ScrollConfig {
        orientation: Orientation::Vertical,
        ..Default::default()
    });
    layouts
        .scroll
        .orientation_overrides
        .insert(3, Orientation::Horizontal);
    assert_eq!(layouts.scroll_orientation(1), Orientation::Vertical);
    assert_eq!(layouts.scroll_orientation(2), Orientation::Vertical);
    assert_eq!(layouts.scroll_orientation(3), Orientation::Horizontal);
}

#[test]
fn sections_ignore_rules_but_scratchpads_keep_theirs() {
    let scratchpad = u32::MAX;
    let mut layouts = layouts_with(&[
        (2, Orientation::Vertical),
        (scratchpad, Orientation::Vertical),
    ]);
    layouts.scroll.config = Some(ScrollConfig {
        workspaces: WorkspaceMode::Sections,
        ..Default::default()
    });
    assert_eq!(layouts.scroll_orientation(2), Orientation::Horizontal);
    assert_eq!(
        layouts.scroll_orientation(scratchpad),
        Orientation::Vertical
    );
}

#[test]
fn mixed_workspaces_on_one_output_lay_out_along_their_own_axis() {
    let mut protocol = ProtocolFixture::new();
    let mut layouts = layouts_with(&[(2, Orientation::Vertical)]);
    for workspace in [1, 2] {
        for _ in 0..3 {
            layouts.insert("screen", workspace, protocol.window(), None);
        }
    }
    let horizontal = origins(&layouts, "screen", 1);
    let vertical = origins(&layouts, "screen", 2);
    assert!(runs_along_x(&horizontal), "{horizontal:?}");
    assert!(runs_along_y(&vertical), "{vertical:?}");
    // Both strips fill the cross axis of the output.
    for (_, rect) in layouts.layout("screen", 1, area(), 0) {
        assert_eq!(rect.size.h, 800);
    }
    for (_, rect) in layouts.layout("screen", 2, area(), 0) {
        assert_eq!(rect.size.w, 1200);
    }
}

#[test]
fn a_rule_applies_to_the_workspace_number_on_every_output() {
    let mut protocol = ProtocolFixture::new();
    let mut layouts = layouts_with(&[(2, Orientation::Vertical)]);
    for output in ["left", "right"] {
        for workspace in [1, 2] {
            for _ in 0..2 {
                layouts.insert(output, workspace, protocol.window(), None);
            }
        }
    }
    for output in ["left", "right"] {
        assert!(runs_along_x(&origins(&layouts, output, 1)), "{output} 1");
        assert!(runs_along_y(&origins(&layouts, output, 2)), "{output} 2");
    }
    // Viewports follow the axis of the workspace asked about.
    assert_eq!(layouts.scroll_viewport(1, area(), 0), 1200.0);
    assert_eq!(layouts.scroll_viewport(2, area(), 0), 800.0);
}

#[test]
fn a_window_moved_between_orientations_keeps_its_place_in_the_order() {
    let mut protocol = ProtocolFixture::new();
    let mut layouts = layouts_with(&[(2, Orientation::Vertical)]);
    let windows: Vec<_> = (0..3).map(|_| protocol.window()).collect();
    for window in &windows {
        layouts.insert("screen", 1, window.clone(), None);
    }
    let mover = surface(&windows[1]);
    layouts.remove(&mover);
    layouts.insert("screen", 2, windows[1].clone(), None);
    layouts.insert("screen", 2, protocol.window(), None);

    let source: Vec<_> = layouts
        .scroll_columns("screen", 1)
        .into_iter()
        .flat_map(|column| column.windows)
        .collect();
    assert_eq!(source, vec![surface(&windows[0]), surface(&windows[2])]);
    assert!(runs_along_x(&origins(&layouts, "screen", 1)));
    let target = origins(&layouts, "screen", 2);
    assert!(runs_along_y(&target), "{target:?}");
    assert_eq!(layouts.workspace_of(&mover), Some(2));
    // And back again: the column is a column on either axis.
    layouts.remove(&mover);
    layouts.insert("screen", 1, windows[1].clone(), None);
    assert!(runs_along_x(&origins(&layouts, "screen", 1)));
    assert_eq!(layouts.scroll_columns("screen", 1).len(), 3);
}

#[test]
fn changing_a_rule_changes_the_axis_and_keeps_the_view_inside_the_strip() {
    let mut protocol = ProtocolFixture::new();
    let mut layouts = layouts_with(&[]);
    for _ in 0..4 {
        layouts.insert("screen", 1, protocol.window(), None);
    }
    assert!(runs_along_x(&origins(&layouts, "screen", 1)));
    layouts.scroll.set_offset("screen", 1, 10_000.0);

    // A reload adds a rule: the same windows now run down the screen.
    layouts
        .scroll
        .orientation_overrides
        .insert(1, Orientation::Vertical);
    layouts.prepare_scroll("screen", 1, area(), 0, true);
    let (offset, first, last) = layouts.scroll_reach("screen", 1, area(), 0);
    assert!(
        offset >= first && offset <= last - 800.0,
        "{offset} {first} {last}"
    );
    assert_eq!(last - first, 1600.0, "four half-height tiles");
    assert!(runs_along_y(&origins(&layouts, "screen", 1)));

    // A reload drops it again.
    layouts.scroll.orientation_overrides.clear();
    layouts.prepare_scroll("screen", 1, area(), 0, true);
    assert!(runs_along_x(&origins(&layouts, "screen", 1)));
    assert_eq!(layouts.scroll_reach("screen", 1, area(), 0).2, 2400.0);
}
