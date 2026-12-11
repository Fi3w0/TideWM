//! World to view mapping for one Ocean output camera.

use smithay::utils::{Logical, Point, Rectangle, Size};

use super::ocean::OceanCamera;
#[cfg(test)]
use super::ocean::OceanPoint;

/// World-space rect -> view-space rect for one output's camera:
/// `output_loc + (rect - camera.origin) * zoom`. Shared by the placement
/// builder and ripple anchoring, so ripples land on the same rendered
/// window the camera actually shows.
pub(crate) fn world_to_view_rect(
    rect: Rectangle<i32, Logical>,
    camera: OceanCamera,
    output_loc: Point<i32, Logical>,
) -> Rectangle<i32, Logical> {
    Rectangle::new(
        Point::from((
            output_loc.x + ((rect.loc.x as f64 - camera.origin.x) * camera.zoom).round() as i32,
            output_loc.y + ((rect.loc.y as f64 - camera.origin.y) * camera.zoom).round() as i32,
        )),
        Size::from((
            (rect.size.w as f64 * camera.zoom).round().max(1.0) as i32,
            (rect.size.h as f64 * camera.zoom).round().max(1.0) as i32,
        )),
    )
}

/// What `world_to_view_rect` rounded off a rect's corner: exact view position
/// minus rounded. Carried as the placement's fractional `view_offset`, it lets
/// the renderer add an interactive follower's world-space offset to the exact
/// position and round once. Without it a zoomed drag rounds the corner here
/// and again at the final pixel, and the window jitters by up to a pixel.
pub(crate) fn world_to_view_residual(
    rect: Rectangle<i32, Logical>,
    camera: OceanCamera,
) -> Point<f64, Logical> {
    // Consumers round the residual alone (`translated_rect`) or add it to a
    // follower offset and round once. A residual of exactly +-0.5 (a view
    // coordinate on a half pixel) would round away from zero and shift a
    // resting window by a pixel, so it stays just inside that edge.
    const HALF: f64 = 0.5 - 1e-6;
    let axis = |world: i32, origin: f64| {
        let exact = (world as f64 - origin) * camera.zoom;
        (exact - exact.round()).clamp(-HALF, HALF)
    };
    Point::from((
        axis(rect.loc.x, camera.origin.x),
        axis(rect.loc.y, camera.origin.y),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(zoom: f64) -> OceanCamera {
        OceanCamera {
            origin: OceanPoint { x: 13.37, y: -5.2 },
            zoom,
        }
    }

    #[test]
    fn residual_restores_the_exact_corner_and_never_moves_a_resting_window() {
        let cam = camera(0.76);
        for x in -40..40 {
            let rect = Rectangle::new(Point::from((x * 7 + 3, x * 5 - 9)), Size::from((300, 200)));
            let rounded = world_to_view_rect(rect, cam, Point::from((0, 0)));
            let residual = world_to_view_residual(rect, cam);
            let exact_x = (rect.loc.x as f64 - cam.origin.x) * cam.zoom;
            assert!((rounded.loc.x as f64 + residual.x - exact_x).abs() < 1e-9);
            // Rounding the placement plus its residual lands where the
            // placement alone does, so a resting window does not move.
            assert_eq!(
                (rounded.loc.x as f64 + residual.x).round() as i32,
                rounded.loc.x
            );
            assert_eq!(
                (rounded.loc.y as f64 + residual.y).round() as i32,
                rounded.loc.y
            );
            assert!(residual.x.abs() <= 0.5 && residual.y.abs() <= 0.5);
        }
    }

    #[test]
    fn a_half_pixel_view_coordinate_does_not_move_a_resting_window() {
        // Origin 0.5 at zoom 1 puts every window corner on a .5 view
        // coordinate; negative and positive halves round opposite ways.
        let cam = OceanCamera {
            origin: OceanPoint { x: 0.5, y: -2.5 },
            zoom: 1.0,
        };
        for x in -4..4 {
            let rect = Rectangle::new(Point::from((x, x * 3)), Size::from((300, 200)));
            let rounded = world_to_view_rect(rect, cam, Point::from((0, 0)));
            let residual = world_to_view_residual(rect, cam);
            let resting = crate::placement::translated_rect(rounded, residual);
            assert_eq!(resting, rounded, "rect {rect:?} moved at a half pixel");
            assert_eq!(
                (rounded.loc.x as f64 + residual.x).round() as i32,
                rounded.loc.x
            );
        }
    }

    /// One interactive follower retargeted from its current position, as
    /// `ViscousMotion` does: exponential approach, half-life in seconds.
    struct Follower {
        from: f64,
        target: f64,
        start: f64,
        half_life: f64,
    }

    impl Follower {
        fn at(&self, t: f64) -> f64 {
            let remaining = 2.0_f64.powf(-(t - self.start) / self.half_life);
            self.target + (self.from - self.target) * remaining
        }
        fn retarget(&mut self, target: f64, t: f64) {
            self.from = self.at(t);
            self.target = target;
            self.start = t;
        }
    }

    /// Drags a window along x at `speed` view px/s with 1 kHz pointer events
    /// (the move grab maps the pointer to an integer world position), and
    /// draws it at 144 Hz the way the renderer does: the rounded view rect,
    /// plus the follower's world offset scaled to the view, rounded once.
    /// Returns the worst distance from the exact view position.
    fn worst_drag_error(zoom: f64, speed: f64, carry_residual: bool) -> f64 {
        let cam = camera(zoom);
        let start_world = 400;
        let mut follower = Follower {
            from: start_world as f64,
            target: start_world as f64,
            start: 0.0,
            half_life: 0.030,
        };
        let mut world_loc = start_world;
        let mut next_event = 0.0;
        let mut worst: f64 = 0.0;
        for frame in 1..=288 {
            let t = frame as f64 / 144.0;
            while next_event <= t {
                let pointer_world = start_world as f64 + next_event * speed / zoom;
                world_loc = pointer_world.round() as i32;
                follower.retarget(world_loc as f64, next_event);
                next_event += 0.001;
            }
            let rect = Rectangle::new(Point::from((world_loc, 0)), Size::from((300, 200)));
            let rounded = world_to_view_rect(rect, cam, Point::from((0, 0)));
            let residual = if carry_residual {
                world_to_view_residual(rect, cam).x
            } else {
                0.0
            };
            let correction = (follower.at(t) - world_loc as f64) * zoom;
            let drawn = (rounded.loc.x as f64 + residual + correction).round();
            let exact = (follower.at(t) - cam.origin.x) * zoom;
            worst = worst.max((drawn - exact).abs());
        }
        worst
    }

    #[test]
    fn a_zoomed_drag_rounds_once_not_twice() {
        for zoom in [0.76, 0.5, 1.37] {
            let before = worst_drag_error(zoom, 1500.0, false);
            let after = worst_drag_error(zoom, 1500.0, true);
            eprintln!("zoom {zoom}: worst error {before:.2} px before, {after:.2} px after");
            assert!(after <= 0.5 + 1e-9, "zoom {zoom}: {after}");
            assert!(before > after, "zoom {zoom}: no worse before");
        }
        // At zoom 1 the corner never rounds, so nothing changes.
        assert!(worst_drag_error(1.0, 1500.0, true) <= 0.5 + 1e-9);
    }
}
