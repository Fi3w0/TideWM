//! Camera speed for dragging a window to the edge of the screen.

use smithay::utils::{Logical, Point, Rectangle};

/// Share of the band, counted from its inner border, where nothing happens:
/// carrying a window near an edge must not start a pan by itself.
const DEAD_FRACTION: f64 = 0.2;

/// Which output edges have no neighbouring output behind them. An edge shared
/// with another monitor is a place to cross, never a place to pan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenEdges {
    pub left: bool,
    pub right: bool,
    pub top: bool,
    pub bottom: bool,
}

/// Screen pixels per second the camera should move, positive meaning right
/// and down (the pointer is pushing toward that side). `zone` is the band
/// width in pixels and `speed` the pace at the very edge; between the dead
/// zone and the edge the pace ramps up linearly.
pub fn edge_pan_velocity(
    pointer: Point<f64, Logical>,
    output: Rectangle<i32, Logical>,
    open: OpenEdges,
    zone: f64,
    speed: f64,
) -> (f64, f64) {
    let ramp = |distance: f64| -> f64 {
        if zone <= 0.0 || distance >= zone {
            return 0.0;
        }
        let depth = ((zone - distance) / zone).min(1.0);
        ((depth - DEAD_FRACTION) / (1.0 - DEAD_FRACTION)).max(0.0) * speed
    };
    let left = pointer.x - output.loc.x as f64;
    let right = (output.loc.x + output.size.w) as f64 - pointer.x;
    let top = pointer.y - output.loc.y as f64;
    let bottom = (output.loc.y + output.size.h) as f64 - pointer.y;
    let mut vx = 0.0;
    let mut vy = 0.0;
    if open.left {
        vx -= ramp(left);
    }
    if open.right {
        vx += ramp(right);
    }
    if open.top {
        vy -= ramp(top);
    }
    if open.bottom {
        vy += ramp(bottom);
    }
    (vx, vy)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: OpenEdges = OpenEdges {
        left: true,
        right: true,
        top: true,
        bottom: true,
    };

    fn output() -> Rectangle<i32, Logical> {
        Rectangle::new((100, 50).into(), (1000, 800).into())
    }

    fn at(x: f64, y: f64) -> (f64, f64) {
        edge_pan_velocity((x, y).into(), output(), OPEN, 100.0, 1000.0)
    }

    #[test]
    fn nothing_happens_away_from_the_edges() {
        assert_eq!(at(600.0, 450.0), (0.0, 0.0));
        assert_eq!(at(1000.0, 450.0), (0.0, 0.0), "right at the band border");
    }

    #[test]
    fn the_outer_fifth_of_the_band_is_a_dead_zone() {
        // 15 px into a 100 px band is still dead; 20 px is where it starts.
        assert_eq!(at(1100.0 - 85.0, 450.0), (0.0, 0.0));
        assert_eq!(at(1100.0 - 80.0, 450.0), (0.0, 0.0));
        assert!(at(1100.0 - 70.0, 450.0).0 > 0.0);
    }

    #[test]
    fn speed_ramps_up_to_the_cap_at_the_edge_and_past_it() {
        let slow = at(1100.0 - 60.0, 450.0).0;
        let fast = at(1100.0 - 20.0, 450.0).0;
        assert!(0.0 < slow && slow < fast && fast < 1000.0);
        assert_eq!(at(1100.0, 450.0).0, 1000.0);
        assert_eq!(at(1180.0, 450.0).0, 1000.0, "past the edge stays capped");
    }

    #[test]
    fn each_side_pans_toward_itself_and_corners_combine() {
        assert!(at(100.0, 450.0).0 < 0.0);
        assert!(at(600.0, 50.0).1 < 0.0);
        assert!(at(600.0, 850.0).1 > 0.0);
        let (vx, vy) = at(1100.0, 850.0);
        assert!(vx > 0.0 && vy > 0.0);
    }

    #[test]
    fn an_edge_shared_with_another_monitor_never_pans() {
        let shared = OpenEdges {
            right: false,
            ..OPEN
        };
        let v = edge_pan_velocity((1100.0, 450.0).into(), output(), shared, 100.0, 1000.0);
        assert_eq!(v, (0.0, 0.0));
    }
}
