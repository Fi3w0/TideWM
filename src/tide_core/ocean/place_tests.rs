use super::*;

fn r(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
    Rectangle::new((x, y).into(), (w, h).into())
}

const SIZE: (i32, i32) = (400, 300);
const GAP: i32 = 10;

fn place(
    anchor: Option<Rectangle<i32, Logical>>,
    obstacles: &[Rectangle<i32, Logical>],
    view: Rectangle<i32, Logical>,
    gap: i32,
) -> Rectangle<i32, Logical> {
    beside_rect(&BesideRequest {
        size: SIZE.into(),
        anchor,
        obstacles,
        view,
        gap,
    })
}

fn assert_clear(result: Rectangle<i32, Logical>, obstacles: &[Rectangle<i32, Logical>], gap: i32) {
    for other in obstacles {
        let inflated = r(
            other.loc.x - gap,
            other.loc.y - gap,
            other.size.w + 2 * gap,
            other.size.h + 2 * gap,
        );
        assert!(
            !result.overlaps(inflated),
            "{result:?} is closer than {gap} to {other:?}"
        );
    }
}

#[test]
fn empty_canvas_centres_in_the_view() {
    let view = r(1000, 500, 1920, 1080);
    let got = place(None, &[], view, GAP);
    assert_eq!(
        got,
        r(1000 + (1920 - 400) / 2, 500 + (1080 - 300) / 2, 400, 300)
    );
}

#[test]
fn a_window_larger_than_the_view_is_still_centred() {
    let got = place(None, &[], r(0, 0, 200, 100), GAP);
    assert_eq!(got, r(-100, -100, 400, 300));
}

#[test]
fn a_lone_anchor_gets_its_right_side_top_aligned_one_gap_away() {
    let view = r(0, 0, 3000, 2000);
    let anchor = r(500, 400, 600, 500);
    let got = place(Some(anchor), &[anchor], view, GAP);
    assert_eq!(got, r(600 + 500 + GAP, 400, 400, 300));
}

#[test]
fn a_row_wider_than_the_view_wraps_to_a_new_row_below() {
    let view = r(0, 0, 1920, 1080);
    // The right spot would make the row 2110 wide, more than the view.
    let anchor = r(100, 100, 1700, 400);
    let got = place(Some(anchor), &[anchor], view, GAP);
    assert_eq!(got, r(100, 100 + 400 + GAP, 400, 300));
}

#[test]
fn a_row_that_still_fits_the_view_width_keeps_growing_to_the_right() {
    // The right spot is off screen, but the row would be 910 wide, which
    // fits the 1920 view: the camera follows instead of starting a row.
    let view = r(0, 0, 1920, 1080);
    let anchor = r(1400, 100, 500, 400);
    let got = place(Some(anchor), &[anchor], view, GAP);
    assert_eq!(got, r(1400 + 500 + GAP, 100, 400, 300));
}

#[test]
fn the_new_row_is_taken_even_when_it_is_off_screen() {
    // The view only fits the anchor: the row would be wider than the view,
    // so the next window starts a row under it.
    let view = r(0, 0, 500, 400);
    let anchor = r(0, 0, 500, 400);
    let got = place(Some(anchor), &[anchor], view, GAP);
    assert_eq!(got, r(0, 400 + GAP, 400, 300));
}

#[test]
fn windows_build_a_grid_two_wide_in_a_view_that_holds_two() {
    // Simulate the whole flow: each new window is focused, the camera is
    // not moved (view stays), the view holds two 400 wide windows.
    let view = r(0, 0, 830, 2000);
    let mut placed: Vec<Rectangle<i32, Logical>> = Vec::new();
    let mut anchor = None;
    for _ in 0..6 {
        let got = place(anchor, &placed, view, GAP);
        placed.push(got);
        anchor = Some(got);
    }
    let first = placed[0];
    let step_x = 400 + GAP;
    let step_y = 300 + GAP;
    let expected = [
        (0, 0),
        (step_x, 0),
        (0, step_y),
        (step_x, step_y),
        (0, 2 * step_y),
        (step_x, 2 * step_y),
    ];
    for (got, (dx, dy)) in placed.iter().zip(expected) {
        assert_eq!(got.loc, (first.loc.x + dx, first.loc.y + dy).into());
    }
}

#[test]
fn sides_are_tried_right_below_left_above() {
    let view = r(-5000, -5000, 10000, 10000);
    let anchor = r(0, 0, 600, 500);
    // Satellite windows 15 away are not `near` (gap + 1) but block the
    // 10 pixel clearance, so each side can be closed off in turn.
    let east = r(615, 0, 100, 500);
    let south = r(-2000, 515, 4000, 100);
    let west = r(-115, 0, 100, 500);
    let mut taken = vec![anchor];
    assert_eq!(
        place(Some(anchor), &taken, view, GAP),
        r(600 + GAP, 0, 400, 300)
    );
    taken.push(east);
    // The row cannot continue and the new row is free.
    assert_eq!(
        place(Some(anchor), &taken, view, GAP),
        r(0, 500 + GAP, 400, 300)
    );
    taken.push(south);
    assert_eq!(
        place(Some(anchor), &taken, view, GAP),
        r(-GAP - 400, 0, 400, 300)
    );
    taken.push(west);
    assert_eq!(
        place(Some(anchor), &taken, view, GAP),
        r(0, -GAP - 300, 400, 300)
    );
}

#[test]
fn the_second_alignment_is_used_before_the_next_side() {
    let view = r(-5000, -5000, 10000, 10000);
    let anchor = r(0, 0, 600, 600);
    // Top-aligned right spot taken by a small window: bottom-aligned remains.
    let blocker = r(600 + GAP, 0, 100, 100);
    let got = place(Some(anchor), &[anchor, blocker], view, GAP);
    assert_eq!(got, r(600 + GAP, 600 - 300, 400, 300));
    assert_clear(got, &[anchor, blocker], GAP);
}

#[test]
fn the_result_does_not_depend_on_obstacle_order() {
    let view = r(0, 0, 2400, 1400);
    let anchor = r(800, 300, 500, 400);
    let scene = [
        anchor,
        r(1300 + GAP, 300, 400, 400),
        r(200, 300, 500, 400),
        r(800, 700 + GAP, 300, 300),
    ];
    let expected = place(Some(anchor), &scene, view, GAP);
    let orders: [[usize; 4]; 4] = [[3, 2, 1, 0], [1, 3, 0, 2], [2, 0, 3, 1], [0, 2, 1, 3]];
    for order in orders {
        let shuffled = order.map(|i| scene[i]);
        assert_eq!(place(Some(anchor), &shuffled, view, GAP), expected);
    }
    assert_clear(expected, &scene, GAP);
}

#[test]
fn a_blocked_right_side_falls_through_to_other_cluster_members() {
    let view = r(0, 0, 4000, 3000);
    let left = r(500, 500, 400, 300);
    let middle = r(900 + GAP, 500, 400, 300);
    let right = r(1300 + 2 * GAP, 500, 400, 300);
    let scene = [left, middle, right];
    let got = place(Some(left), &scene, view, GAP);
    // The focused window's right is the middle window; below it is free.
    assert_eq!(got, r(500, 800 + GAP, 400, 300));
    assert_clear(got, &scene, GAP);
}

#[test]
fn an_anchor_outside_the_view_is_ignored() {
    let view = r(0, 0, 1000, 800);
    let faraway = r(9000, 9000, 400, 300);
    let got = place(Some(faraway), &[faraway], view, GAP);
    assert_eq!(got, r(300, 250, 400, 300));
}

#[test]
fn a_taken_centre_opens_beside_the_window_nearest_the_centre() {
    let view = r(0, 0, 2000, 1000);
    let centre = r(700, 350, 600, 300);
    let far = r(100, 100, 100, 100);
    let got = place(None, &[far, centre], view, GAP);
    assert_clear(got, &[far, centre], GAP);
    assert_eq!(got, r(700 + 600 + GAP, 350, 400, 300));
}

#[test]
fn a_dense_grid_starts_a_row_below_the_whole_cluster() {
    let view = r(0, 0, 6000, 4000);
    let mut grid = Vec::new();
    for row in 0..3 {
        for col in 0..3 {
            grid.push(r(
                1000 + col * (400 + GAP),
                1000 + row * (300 + GAP),
                400,
                300,
            ));
        }
    }
    let got = place(Some(grid[4]), &grid, view, GAP);
    assert_clear(got, &grid, GAP);
    // The centre is boxed in: left-aligned with the grid, a gap under it.
    assert_eq!(got, r(1000, 1000 + 3 * 300 + 2 * GAP + GAP, 400, 300));
}

#[test]
fn a_boxed_in_window_marches_past_the_blocker_on_its_right() {
    // Each side of the anchor is 15 away from a small window, which is not
    // `near` (gap + 1) yet blocks the 10 pixel clearance, so no cluster
    // side is free and the fallback marches right.
    let view = r(0, 0, 6000, 4000);
    let anchor = r(1000, 1000, 400, 300);
    let scene = [
        anchor,
        r(1415, 1000, 100, 300),
        r(885, 1000, 100, 300),
        r(1000, 1315, 400, 100),
        r(1000, 885, 400, 100),
    ];
    let got = place(Some(anchor), &scene, view, GAP);
    assert_clear(got, &scene, GAP);
    assert_eq!(got, r(1415 + 100 + GAP, 1000, 400, 300));
}

#[test]
fn extreme_coordinates_do_not_panic() {
    let big = r(i32::MAX - 500, i32::MAX - 400, 500, 400);
    let small = r(i32::MIN, i32::MIN, 500, 400);
    let view = r(i32::MAX - 1000, i32::MAX - 900, 1000, 900);
    let _ = place(Some(big), &[big, small], view, GAP);
    let view = r(i32::MIN, i32::MIN, 1000, 900);
    let _ = place(Some(small), &[big, small], view, GAP);
    let _ = place(
        None,
        &[big, small],
        r(i32::MIN, 0, i32::MAX, i32::MAX),
        i32::MAX,
    );
}

#[test]
fn a_negative_gap_behaves_like_no_gap() {
    let view = r(0, 0, 3000, 2000);
    let anchor = r(500, 400, 600, 500);
    assert_eq!(
        place(Some(anchor), &[anchor], view, -40),
        place(Some(anchor), &[anchor], view, 0)
    );
    assert_eq!(place(Some(anchor), &[anchor], view, 0).loc.x, 1100);
}

#[test]
fn random_scenes_never_overlap_and_keep_the_requested_size() {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut next = |bound: i32| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) % bound as u64) as i32
    };
    for _ in 0..200 {
        let mut scene: Vec<Rectangle<i32, Logical>> = Vec::new();
        for _ in 0..next(13) {
            let candidate = r(next(3000), next(2000), 100 + next(500), 100 + next(400));
            if scene.iter().all(|other| !other.overlaps(candidate)) {
                scene.push(candidate);
            }
        }
        let gap = next(30);
        let view = r(next(1000), next(500), 1200 + next(1000), 800 + next(600));
        let anchor =
            (!scene.is_empty() && next(4) != 0).then(|| scene[next(scene.len() as i32) as usize]);
        let got = place(anchor, &scene, view, gap);
        assert_eq!(got.size, SIZE.into());
        for other in &scene {
            assert!(
                !got.overlaps(*other),
                "{got:?} overlaps {other:?} in {scene:?}"
            );
        }
    }
}
