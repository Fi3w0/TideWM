//! Ocean's chase camera: a target the camera eases toward, every frame.
//!
//! Input moves a target; the camera approaches it exponentially, so a new
//! target never restarts the motion from zero and the result does not depend
//! on how often input or frames arrive. The approach has a closed form,
//! `camera(t) = target + (start - target) * e^(-rate * t)`, so sampling is a
//! pure function of elapsed time: any frame rate lands on the same curve, and
//! retargeting from the sampled camera continues it without a seam.
//!
//! Pan momentum is the same curve with a different `rate` and a target set to
//! where the glide ends (`release_point + velocity / rate`): the initial
//! speed of an approach is `rate * distance`, which is the release velocity.

use std::time::{Duration, Instant};

use smithay::utils::{Logical, Point};

use super::{OceanCamera, OceanPoint};

/// Default approach rate in 1/s: about 95% of the way after a quarter second.
pub const DEFAULT_CAMERA_SPEED: f64 = 12.0;
/// Remaining distance, in screen pixels, below which a chase counts as arrived.
const ARRIVED_PX: f64 = 0.05;
/// Zoom is compared on a log scale; this many log units count as one screen
/// pixel of remaining distance per 1000 pixels of viewport.
const LOG_ZOOM_PX: f64 = 1000.0;

/// How camera moves are applied, set from the Ocean config.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraFeel {
    /// Approach rate in 1/s. Higher is snappier.
    pub rate: f64,
    /// False makes every camera move jump straight to its target.
    pub animate: bool,
}

impl Default for CameraFeel {
    fn default() -> Self {
        Self {
            rate: DEFAULT_CAMERA_SPEED,
            animate: true,
        }
    }
}

/// The anchor invariant an anchored zoom must preserve at all times:
/// `origin + viewport_anchor / zoom == world_anchor`.
#[derive(Debug, Clone, Copy)]
pub struct AnchoredZoom {
    pub world_anchor: OceanPoint,
    pub viewport_anchor: Point<f64, Logical>,
}

/// One in-flight approach from `from` toward `to`.
#[derive(Debug, Clone, Copy)]
pub struct OceanCameraMotion {
    pub from: OceanCamera,
    pub to: OceanCamera,
    pub started: Instant,
    rate: f64,
    /// Time after which the camera is held where it is (within `rest_px` of
    /// `to`); the tail of an exponential is not worth frames.
    settle: Duration,
    /// Whether the motion ends short of `to` (a glide), so the camera it
    /// leaves behind is the sampled one, not the target.
    pub glide: bool,
    /// When set, this motion is an anchored zoom: the world point under
    /// `viewport_anchor` stays fixed for every sample and the origin is
    /// derived from the sampled zoom instead of approached independently.
    anchored: Option<AnchoredZoom>,
}

impl OceanCameraMotion {
    /// A chase from `from` to `to` at `rate`, arriving within `rest_px`.
    pub fn new(
        from: OceanCamera,
        to: OceanCamera,
        started: Instant,
        rate: f64,
        rest_px: f64,
        glide: bool,
        anchored: Option<AnchoredZoom>,
    ) -> Self {
        let rate = rate.clamp(0.05, 1000.0);
        let extent = extent_px(from, to);
        let settle = if extent > rest_px {
            Duration::from_secs_f64((extent / rest_px).ln() / rate)
        } else {
            Duration::ZERO
        };
        Self {
            from,
            to,
            started,
            rate,
            settle,
            glide,
            anchored,
        }
    }

    /// A plain chase that ends on its target.
    pub fn chase(
        from: OceanCamera,
        to: OceanCamera,
        started: Instant,
        rate: f64,
        anchored: Option<AnchoredZoom>,
    ) -> Self {
        Self::new(from, to, started, rate, ARRIVED_PX, false, anchored)
    }

    pub fn sample(&self) -> OceanCamera {
        self.sample_at(Instant::now())
    }

    /// The camera `now`: `to + (from - to) * e^(-rate * t)`, zoom on a log scale.
    pub fn sample_at(&self, now: Instant) -> OceanCamera {
        let elapsed = now.saturating_duration_since(self.started).min(self.settle);
        // A chase ends exactly on its target; only a glide stops short.
        let remaining = if elapsed >= self.settle && !self.glide {
            0.0
        } else {
            (-self.rate * elapsed.as_secs_f64()).exp()
        };
        let zoom = if self.from.zoom > 0.0 && self.to.zoom > 0.0 {
            self.to.zoom * (self.from.zoom / self.to.zoom).powf(remaining)
        } else {
            self.to.zoom
        };
        if let Some(anchored) = &self.anchored {
            return OceanCamera {
                origin: OceanPoint {
                    x: anchored.world_anchor.x - anchored.viewport_anchor.x / zoom,
                    y: anchored.world_anchor.y - anchored.viewport_anchor.y / zoom,
                },
                zoom,
            };
        }
        OceanCamera {
            origin: OceanPoint {
                x: self.to.origin.x + (self.from.origin.x - self.to.origin.x) * remaining,
                y: self.to.origin.y + (self.from.origin.y - self.to.origin.y) * remaining,
            },
            zoom,
        }
    }

    /// Camera speed in world pixels per second at `now`.
    #[cfg(test)]
    pub fn origin_speed_at(&self, now: Instant) -> f64 {
        let remaining_x = self.sample_at(now).origin.x - self.to.origin.x;
        let remaining_y = self.sample_at(now).origin.y - self.to.origin.y;
        self.rate * remaining_x.hypot(remaining_y)
    }

    pub fn active(&self) -> bool {
        self.active_at(Instant::now())
    }

    pub fn active_at(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) < self.settle
    }

    #[cfg(test)]
    pub fn settle_time(&self) -> Duration {
        self.settle
    }
}

/// Screen-pixel size of the whole move, at the larger of the two zooms.
fn extent_px(from: OceanCamera, to: OceanCamera) -> f64 {
    let zoom = from.zoom.max(to.zoom);
    let pan = (to.origin.x - from.origin.x).hypot(to.origin.y - from.origin.y) * zoom;
    let scale = if from.zoom > 0.0 && to.zoom > 0.0 {
        (to.zoom / from.zoom).ln().abs() * LOG_ZOOM_PX
    } else {
        0.0
    };
    pan.max(scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(x: f64, y: f64, zoom: f64) -> OceanCamera {
        OceanCamera {
            origin: OceanPoint { x, y },
            zoom,
        }
    }

    #[test]
    fn chase_converges_on_its_target() {
        let start = Instant::now();
        let motion = OceanCameraMotion::chase(
            camera(0.0, 0.0, 1.0),
            camera(800.0, -300.0, 1.0),
            start,
            DEFAULT_CAMERA_SPEED,
            None,
        );
        let end = motion.sample_at(start + motion.settle_time() + Duration::from_secs(1));
        assert!((end.origin.x - 800.0).abs() < 0.1 && (end.origin.y + 300.0).abs() < 0.1);
        assert!(!motion.active_at(start + motion.settle_time()));
        assert!(motion.active_at(start + Duration::from_millis(10)));
    }

    #[test]
    fn chase_is_independent_of_how_often_it_is_sampled() {
        let start = Instant::now();
        let motion = OceanCameraMotion::chase(
            camera(0.0, 0.0, 1.0),
            camera(1000.0, 0.0, 0.5),
            start,
            DEFAULT_CAMERA_SPEED,
            None,
        );
        // Sampling is a pure function of elapsed time, so stepping through
        // 60 Hz frames and sampling once at the end agree to the bit.
        let target = start + Duration::from_millis(300);
        let direct = motion.sample_at(target);
        let mut frame = start;
        let mut stepped = motion.sample_at(frame);
        while frame < target {
            frame = (frame + Duration::from_micros(16_667)).min(target);
            stepped = motion.sample_at(frame);
        }
        assert_eq!(stepped, direct);
        // Retargeting from the sampled camera with the same target continues
        // the same curve: exponentials are memoryless.
        let mid = motion.sample_at(start + Duration::from_millis(100));
        let restarted = OceanCameraMotion::chase(
            mid,
            motion.to,
            start + Duration::from_millis(100),
            DEFAULT_CAMERA_SPEED,
            None,
        );
        let a = direct;
        let b = restarted.sample_at(target);
        assert!((a.origin.x - b.origin.x).abs() < 1e-6);
        assert!((a.zoom - b.zoom).abs() < 1e-9);
    }

    #[test]
    fn retarget_in_flight_never_stalls_or_slows() {
        let start = Instant::now();
        let first = OceanCameraMotion::chase(
            camera(0.0, 0.0, 1.0),
            camera(480.0, 0.0, 1.0),
            start,
            DEFAULT_CAMERA_SPEED,
            None,
        );
        let at = start + Duration::from_millis(50);
        let before = first.origin_speed_at(at);
        // A second key press adds another step to the previous *target*.
        let second = OceanCameraMotion::chase(
            first.sample_at(at),
            camera(960.0, 0.0, 1.0),
            at,
            DEFAULT_CAMERA_SPEED,
            None,
        );
        let after = second.origin_speed_at(at);
        assert!(before > 0.0 && after >= before, "{before} -> {after}");
        // Position is continuous across the retarget.
        let (a, b) = (first.sample_at(at), second.sample_at(at));
        assert!((a.origin.x - b.origin.x).abs() < 1e-9 && (a.zoom - b.zoom).abs() < 1e-12);
    }

    #[test]
    fn anchored_zoom_keeps_the_anchor_fixed_at_every_instant() {
        let world_anchor = OceanPoint { x: 500.0, y: 400.0 };
        let viewport_anchor = Point::from((300.0, 200.0));
        let from = OceanCamera {
            origin: OceanPoint {
                x: world_anchor.x - viewport_anchor.x,
                y: world_anchor.y - viewport_anchor.y,
            },
            zoom: 1.0,
        };
        let to = OceanCamera {
            origin: OceanPoint {
                x: world_anchor.x - viewport_anchor.x / 3.0,
                y: world_anchor.y - viewport_anchor.y / 3.0,
            },
            zoom: 3.0,
        };
        let start = Instant::now();
        let motion = OceanCameraMotion::chase(
            from,
            to,
            start,
            DEFAULT_CAMERA_SPEED,
            Some(AnchoredZoom {
                world_anchor,
                viewport_anchor,
            }),
        );
        for ms in [0, 5, 30, 90, 200, 600] {
            let sampled = motion.sample_at(start + Duration::from_millis(ms));
            let under_x = sampled.origin.x + viewport_anchor.x / sampled.zoom;
            let under_y = sampled.origin.y + viewport_anchor.y / sampled.zoom;
            assert!((under_x - world_anchor.x).abs() < 1e-9, "x at {ms} ms");
            assert!((under_y - world_anchor.y).abs() < 1e-9, "y at {ms} ms");
        }
    }

    #[test]
    fn glide_decays_to_rest_and_never_overshoots() {
        // A flick at 2000 px/s with a 0.5 s half-life: the glide covers
        // v / rate and stops where its speed falls under 15 px/s.
        let rate = std::f64::consts::LN_2 / 0.5;
        let velocity = 2000.0;
        let from = camera(0.0, 0.0, 1.0);
        let to = camera(velocity / rate, 0.0, 1.0);
        let start = Instant::now();
        let motion = OceanCameraMotion::new(from, to, start, rate, 15.0 / rate, true, None);
        assert!((motion.origin_speed_at(start) - velocity).abs() < 1e-6);
        let mut last = 0.0;
        for ms in (0..=motion.settle_time().as_millis() as u64).step_by(20) {
            let x = motion.sample_at(start + Duration::from_millis(ms)).origin.x;
            assert!(x >= last && x <= to.origin.x);
            last = x;
        }
        assert!(!motion.active_at(start + motion.settle_time()));
        let rest = motion.sample_at(start + Duration::from_secs(60));
        assert!(motion.origin_speed_at(start + Duration::from_secs(60)) <= 15.0 + 1e-6);
        assert!(rest.origin.x < to.origin.x);
    }
}
