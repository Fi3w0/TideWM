use super::*;
use smithay::backend::renderer::element::RenderElementStates;
use smithay::output::{PhysicalProperties, Subpixel};

#[test]
fn initial_float_centers_within_reserved_area_and_preserves_valid_position() {
    let area = Rectangle::new((-1500, 80).into(), (1400, 900).into());
    let constraints = crate::window_size::FloatingSizeConstraints::from_hints(
        (0, 0).into(),
        (0, 0).into(),
        &crate::config::WindowRule::default(),
    );
    let size = (600, 400).into();
    assert_eq!(
        initial_floating_rect(area, None, None, size, constraints),
        Rectangle::new((-1100, 330).into(), size)
    );
    let position = (-1420, 120).into();
    assert_eq!(
        initial_floating_rect(area, Some(position), None, size, constraints),
        Rectangle::new(position, size)
    );
    assert_eq!(
        initial_floating_rect(
            area,
            Some((3907, 9000).into()),
            None,
            (5000, 4000).into(),
            constraints
        ),
        area
    );
    // A dialog centers over its parent and still stays inside the area.
    let parent = Rectangle::new((-1480, 100).into(), (500, 300).into());
    assert_eq!(
        initial_floating_rect(area, None, Some(parent), size, constraints),
        Rectangle::new((-1500, 80).into(), size)
    );
    let parent = Rectangle::new((-900, 400).into(), (700, 500).into());
    assert_eq!(
        initial_floating_rect(area, None, Some(parent), size, constraints),
        Rectangle::new((-850, 450).into(), size)
    );
}

#[test]
fn initial_float_respects_client_minimum_even_when_larger_than_output() {
    let area = Rectangle::new((100, 80).into(), (700, 500).into());
    let constraints = crate::window_size::FloatingSizeConstraints::from_hints(
        (900, 600).into(),
        (0, 0).into(),
        &crate::config::WindowRule::default(),
    );
    assert_eq!(
        initial_floating_rect(area, None, None, (1200, 900).into(), constraints),
        Rectangle::new(area.loc, (900, 600).into())
    );
}

#[test]
fn untile_clamp_preserves_visible_rect_and_rescues_offscreen_without_resizing() {
    let bounds = Rectangle::new((1200, 30).into(), (1000, 700).into());
    let visible = Rectangle::new((1250, 90).into(), (600, 400).into());
    assert_eq!(fit_floating_rect_visible(visible, bounds), visible);
    let offscreen = Rectangle::new((3907, -9000).into(), visible.size);
    assert_eq!(
        fit_floating_rect_visible(offscreen, bounds),
        Rectangle::new((1600, 30).into(), visible.size)
    );
    let huge = Rectangle::new((3907, -9000).into(), (3000, 2000).into());
    assert_eq!(
        fit_floating_rect_visible(huge, bounds),
        Rectangle::new(bounds.loc, huge.size)
    );
}

#[test]
fn presentation_moves_to_the_first_new_frame_even_with_a_slower_destination() {
    use smithay::backend::renderer::element::{
        Id, PrimaryScanoutOutput, RenderElementPresentationState,
    };
    let make_output = |name: &str, refresh| {
        let output = Output::new(
            name.into(),
            PhysicalProperties {
                size: (0, 0).into(),
                subpixel: Subpixel::Unknown,
                make: "test".into(),
                model: "test".into(),
                serial_number: "test".into(),
            },
        );
        output.change_current_state(
            Some(smithay::output::Mode {
                size: (1000, 800).into(),
                refresh,
            }),
            None,
            None,
            None,
        );
        output
    };
    let left = make_output("left", 170_013);
    let right = make_output("right", 71_347);
    let id = Id::new();
    let states = RenderElementStates {
        states: HashMap::from([(
            id.clone(),
            RenderElementState {
                visible_area: 1000,
                presentation_state: RenderElementPresentationState::Rendering { reason: None },
                needs_capture: false,
            },
        )]),
    };
    let mut primary = PrimaryScanoutOutput::default();
    assert!(primary.current_output().is_none());
    primary.update_from_render_element_states(
        id.clone(),
        &left,
        None,
        &states,
        default_primary_scanout_output_compare,
    );
    // Ordinary overlap keeps Smithay's existing refresh/area preference.
    primary.update_from_render_element_states(id.clone(), &right, None, &states, |a, sa, b, sb| {
        prefer_presentation_output(a, sa, b, sb, true)
    });
    assert_eq!(primary.current_output(), Some(left));
    // The source no longer intersects the window; its older render state
    // cannot defer the first destination frame, even at a lower rate.
    primary.update_from_render_element_states(id.clone(), &right, None, &states, |a, sa, b, sb| {
        prefer_presentation_output(a, sa, b, sb, false)
    });
    assert_eq!(primary.current_output(), Some(right.clone()));
    primary.update_from_render_element_states(
        id,
        &right,
        None,
        &RenderElementStates::default(),
        default_primary_scanout_output_compare,
    );
    assert!(primary.current_output().is_none());
}

#[test]
fn monitor_resize_intersects_live_limits_and_keeps_the_world_center() {
    let constraints = crate::window_size::FloatingSizeConstraints::from_hints(
        (0, 700).into(),
        (1200, 0).into(),
        &crate::config::WindowRule {
            max_width: Some(900),
            ..Default::default()
        },
    );
    let current = Rectangle::new((-2000, 4500).into(), (300, 200).into());
    assert_eq!(
        monitor_resized_rect(current, (1600, 600).into(), 10, constraints),
        Rectangle::new((-2300, 4250).into(), (900, 700).into())
    );
}

#[test]
fn monitor_resize_uses_live_logical_dimensions_and_safe_center_arithmetic() {
    let constraints = crate::window_size::FloatingSizeConstraints::from_hints(
        (0, 0).into(),
        (0, 0).into(),
        &crate::config::WindowRule::default(),
    );
    let current = Rectangle::new((i32::MAX - 10, i32::MIN + 10).into(), (200, 100).into());
    let result = monitor_resized_rect(current, (601, 1001).into(), 8, constraints);
    assert_eq!(result.size, (585, 985).into());
    assert_eq!(result.loc.x, i32::MAX - 202);
    assert_eq!(result.loc.y, i32::MIN);
    assert_eq!(
        monitor_resized_rect(current, (1, 1).into(), i32::MAX, constraints).size,
        (1, 1).into()
    );
}

#[test]
fn keyboard_resize_obeys_rules_client_limits_and_overflow_bounds() {
    let constraints = crate::window_size::FloatingSizeConstraints::from_hints(
        (200, 100).into(),
        (900, 700).into(),
        &crate::config::WindowRule {
            max_width: Some(500),
            min_height: Some(250),
            ..Default::default()
        },
    );
    assert_eq!(
        keyboard_resized_size((490, 300).into(), Direction::Right, 24, constraints),
        (500, 300).into()
    );
    assert_eq!(
        keyboard_resized_size((300, 260).into(), Direction::Up, 24, constraints),
        (300, 250).into()
    );
    assert_eq!(
        keyboard_resized_size((220, 300).into(), Direction::Left, i32::MAX, constraints),
        (200, 300).into()
    );
    assert_eq!(
        keyboard_resized_size((i32::MAX, 300).into(), Direction::Right, 24, constraints),
        (500, 300).into()
    );
}

fn named_output(name: &str) -> Output {
    Output::new(
        name.to_string(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "test".to_string(),
            model: "test".to_string(),
            serial_number: "test".to_string(),
        },
    )
}

#[test]
fn saturating_translate_never_overflows() {
    let loc: Point<i32, Logical> = (i32::MAX - 10, i32::MIN + 10).into();
    let delta: Point<i32, Logical> = (100, -100).into();
    let out = saturating_translate(loc, delta);
    assert_eq!(out.x, i32::MAX);
    assert_eq!(out.y, i32::MIN);

    let ordinary: Point<i32, Logical> = (40, -7).into();
    let step: Point<i32, Logical> = (12, 5).into();
    assert_eq!(saturating_translate(ordinary, step), (52, -2).into());
}

#[test]
fn direction_delta_steps_one_axis() {
    let delta: Point<i32, Logical> = (-24, 0).into();
    assert_eq!(direction_delta(Direction::Left, 24), delta);
    assert_eq!(direction_delta(Direction::Right, 24), (24, 0).into());
    assert_eq!(direction_delta(Direction::Up, 24), (0, -24).into());
    assert_eq!(direction_delta(Direction::Down, 24), (0, 24).into());
}

#[test]
fn overlapping_output_priority_is_name_stable() {
    let alpha = named_output("DP-1");
    let beta = named_output("HDMI-A-1");

    assert_eq!(
        stable_output_by_name([&beta, &alpha].into_iter()).map(Output::name),
        Some("DP-1".to_string())
    );
    assert_eq!(
        stable_output_by_name([&alpha, &beta].into_iter()).map(Output::name),
        Some("DP-1".to_string())
    );
}

#[test]
fn tide_workspace_is_zero_without_classic_output_ownership() {
    use crate::config::SpatialEngine;

    assert_eq!(tide_workspace_value(SpatialEngine::Classic, Some(7)), 7);
    assert_eq!(tide_workspace_value(SpatialEngine::Classic, None), 0);
    assert_eq!(tide_workspace_value(SpatialEngine::Ocean, Some(7)), 0);
    assert_eq!(tide_workspace_value(SpatialEngine::Ocean, None), 0);
}

#[test]
fn directional_score_filters_axis_and_penalizes_off_axis_distance() {
    let from = Rectangle::new((100, 100).into(), (80, 60).into());
    let aligned = Rectangle::new((220, 110).into(), (40, 40).into());
    let diagonal = Rectangle::new((190, 260).into(), (40, 40).into());

    let aligned_score = directional_score(from, aligned, Direction::Right).unwrap();
    let diagonal_score = directional_score(from, diagonal, Direction::Right).unwrap();
    assert!(aligned_score < diagonal_score);
    assert!(directional_score(from, aligned, Direction::Left).is_none());
}

#[test]
fn directional_score_handles_world_coordinate_edges() {
    let left = Rectangle::new((i32::MIN, -17).into(), (503, 281).into());
    let right = Rectangle::new((i32::MAX - 346, 29).into(), (346, 199).into());

    let score = directional_score(left, right, Direction::Right).unwrap();
    assert!(score.is_finite());
    assert!(score > f64::from(i32::MAX));
}

#[test]
fn swapped_group_owner_follows_only_the_participating_trees() {
    // A group on output A's active workspace moves to output B's, and
    // vice versa.
    assert_eq!(
        swapped_group_owner("DP-1", 1, "DP-1", 1, "HDMI-A-1", 2),
        Some(("HDMI-A-1".to_string(), 2))
    );
    assert_eq!(
        swapped_group_owner("HDMI-A-1", 2, "DP-1", 1, "HDMI-A-1", 2),
        Some(("DP-1".to_string(), 1))
    );
    // A group parked on a hidden workspace of either output did not
    // have its tree moved and keeps its owner.
    assert_eq!(
        swapped_group_owner("DP-1", 3, "DP-1", 1, "HDMI-A-1", 2),
        None
    );
    assert_eq!(
        swapped_group_owner("HDMI-A-1", 1, "DP-1", 1, "HDMI-A-1", 2),
        None
    );
    // Both outputs on the same workspace number still swap by output.
    assert_eq!(
        swapped_group_owner("DP-1", 1, "DP-1", 1, "HDMI-A-1", 1),
        Some(("HDMI-A-1".to_string(), 1))
    );
}

#[test]
fn ocean_islands_do_not_overlap_between_outputs() {
    let outputs = vec![
        (
            "left".to_string(),
            Rectangle::new((-300, 40).into(), (1111, 777).into()),
        ),
        (
            "right".to_string(),
            Rectangle::new((811, -90).into(), (937, 613).into()),
        ),
    ];
    let max_workspaces =
        std::collections::HashMap::from([("left".to_string(), 3), ("right".to_string(), 2)]);

    let gap = 37;
    let origins = ocean_island_origins(&outputs, &max_workspaces, gap);
    assert_eq!(origins["left"], 0);
    assert_eq!(origins["right"], 3 * (1111 + gap));
}

#[test]
fn floating_geometry_round_trips_across_offset_output_and_reef() {
    let output = Rectangle::new((-430, 275).into(), (1373, 829).into());
    let reef = Rectangle::new((8000, 0).into(), output.size);
    let classic = Rectangle::new((-310, 355).into(), (641, 479).into());

    let world = classic_rect_to_ocean(classic, output, reef);
    assert_eq!(world.loc, (8120, 80).into());
    assert_eq!(ocean_rect_to_classic(world, reef, output), classic);
}

#[test]
fn returning_float_keeps_its_monitor_even_when_only_the_other_monitor_has_tiles() {
    let world = Rectangle::new((2100, 100).into(), (600, 400).into());
    let qhd = (
        "qhd".to_string(),
        1,
        Rectangle::new((0, 0).into(), (2048, 1152).into()),
    );
    let fhd = (
        "fhd".to_string(),
        3,
        Rectangle::new((7000, 0).into(), (1920, 1080).into()),
    );
    let slots = vec![qhd.clone(), fhd];
    assert_eq!(
        ocean_classic_slot(world, &slots, Some("fhd")).unwrap().0,
        "fhd"
    );
    assert!(ocean_classic_slot(world, std::slice::from_ref(&qhd), Some("fhd")).is_none());
    assert_eq!(ocean_classic_slot(world, &[qhd], None).unwrap().0, "qhd");
}

#[test]
fn nearest_reef_uses_both_axes() {
    let window = Rectangle::new((100, 900).into(), (100, 100).into());
    let same_x_far_y = Rectangle::new((100, 0).into(), (100, 100).into());
    let near_both = Rectangle::new((300, 800).into(), (100, 100).into());

    assert!(
        squared_center_distance(window, near_both) < squared_center_distance(window, same_x_far_y)
    );
}

#[test]
fn fullscreen_restore_rect_keeps_the_original_windowed_geometry() {
    let original = Rectangle::new((10, 20).into(), (640, 480).into());
    let later_tile = Rectangle::new((100, 200).into(), (1280, 720).into());
    let mut entry = FullscreenEntry {
        output: "DP-1".to_owned(),
        restore_rect: Some(original),
        was_pinned: false,
        pin_floated_it: false,
    };

    entry.remember_restore_rect(later_tile);

    assert_eq!(entry.restore_rect, Some(original));
}

#[test]
fn explicit_glass_supports_client_alpha_without_whole_window_opacity() {
    use crate::config::GlassMode;

    assert_eq!(
        selected_glass_mode(Some(GlassMode::Frost), None, true),
        Some(GlassMode::Frost)
    );
    assert_eq!(
        selected_glass_mode(Some(GlassMode::Water), None, true),
        Some(GlassMode::Water)
    );
    assert_eq!(
        selected_glass_mode(None, Some(0.7), true),
        Some(GlassMode::Water)
    );
    assert_eq!(
        selected_glass_mode(Some(GlassMode::Plain), Some(0.7), true),
        None
    );
    assert_eq!(
        selected_glass_mode(Some(GlassMode::Frost), None, false),
        None
    );
}

#[test]
fn moving_fullscreen_translates_its_saved_floating_rect() {
    let original = Rectangle::new((10, 20).into(), (640, 480).into());
    let mut entry = FullscreenEntry {
        output: "DP-1".to_owned(),
        restore_rect: Some(original),
        was_pinned: false,
        pin_floated_it: false,
    };

    entry.move_to_output("HDMI-A-1".to_owned(), Some((1920, -40).into()));

    assert_eq!(entry.output, "HDMI-A-1");
    assert_eq!(entry.restore_rect.unwrap().loc, (1930, -20).into());
}

#[test]
fn output_move_keeps_a_grabbable_part_of_large_floater_visible() {
    let bounds = Rectangle::new((1920, 0).into(), (800, 600).into());
    let far_offscreen = Rectangle::new((4000, 2000).into(), (1200, 900).into());

    let clamped = clamp_rect_visible(far_offscreen, bounds);

    assert_eq!(clamped.loc, (2688, 568).into());
}

#[test]
fn visible_rect_clamp_handles_coordinate_edges() {
    let low_bounds = Rectangle::new((i32::MIN, i32::MIN).into(), (347, 199).into());
    let high_bounds = Rectangle::new((i32::MAX - 347, i32::MAX - 199).into(), (347, 199).into());
    let window = Rectangle::new((0, 0).into(), (503, 281).into());

    assert_eq!(
        clamp_rect_visible(window, low_bounds).loc,
        (i32::MIN + 315, i32::MIN + 167).into()
    );
    assert_eq!(
        clamp_rect_visible(window, high_bounds).loc,
        (i32::MAX - 818, i32::MAX - 448).into()
    );
}

#[test]
fn group_removal_promotes_next_member_wrapping() {
    // [m0, m1, m2], active m1 (index 1) closes -> m2 (now index 1)
    // becomes active.
    assert_eq!(group_removal_outcome(3, 1, 1), (1, false));
    // [m0, m1, m2], active m0 (index 0) closes -> m1 (now index 0).
    assert_eq!(group_removal_outcome(3, 0, 0), (0, false));
    // [m0, m1, m2], active m2 (last, index 2) closes -> wraps to m0.
    assert_eq!(group_removal_outcome(3, 2, 2), (0, false));
}

#[test]
fn group_removal_of_non_active_member_keeps_active_pointed_at_same_window() {
    // [m0, m1, m2, m3], active m3 (index 3); removing m0 (earlier,
    // non-active) shifts active's index down to stay pointed at m3.
    assert_eq!(group_removal_outcome(4, 3, 0), (2, false));
    // Removing a later, non-active member leaves active's index alone.
    assert_eq!(group_removal_outcome(4, 1, 3), (1, false));
}

#[test]
fn group_removal_dissolves_a_two_member_group_regardless_of_which_side_closes() {
    assert_eq!(group_removal_outcome(2, 0, 0), (0, true));
    assert_eq!(group_removal_outcome(2, 0, 1), (0, true));
}

#[test]
fn ocean_camera_scale_inverts_pointer_coordinates() {
    assert_eq!(client_scale_for_view_scale(1.0), None);
    assert_eq!(client_scale_for_view_scale(2.0), Some(0.5));
    assert_eq!(client_scale_for_view_scale(0.5), Some(2.0));
    // Keep the existing lower clamp shared with placement math.
    assert_eq!(client_scale_for_view_scale(0.0), Some(20.0));
}

#[test]
fn ocean_camera_scales_a_csd_geometry_offset_with_the_window() {
    let origin = surface_origin_for_view_parts(Point::from((100, 200)), Point::from((19, 17)), 2.0);
    assert_eq!(origin, Point::from((62.0, 166.0)));
    assert_eq!(
        surface_origin_for_view_parts(Point::from((100, 200)), Point::from((19, 17)), 1.0),
        Point::from((81.0, 183.0))
    );
}
