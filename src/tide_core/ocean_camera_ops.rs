//! Camera operations on [`OceanSpace`] that build on the chase camera.

use std::time::{Duration, Instant};

use smithay::utils::{Logical, Point, Rectangle, Size};

use super::{
    chase::{CameraFeel, OceanCameraMotion},
    OceanCamera, OceanPoint, OceanSpace,
};
use crate::config::OceanConfig;

impl CameraFeel {
    /// The feel an Ocean config asks for. `camera_animation_ms = 0` is the
    /// long-standing way to turn camera animation off.
    pub fn from_config(config: &OceanConfig) -> Self {
        Self {
            rate: config.nav.camera_speed,
            animate: config.camera_animation_ms != 0,
        }
    }
}

impl OceanSpace {
    /// Applies a changed config's camera feel without touching any camera.
    /// `animations_enabled` is the global animations switch: off jumps.
    pub fn set_camera_feel(&mut self, config: &OceanConfig, animations_enabled: bool) {
        let mut feel = CameraFeel::from_config(config);
        feel.animate &= animations_enabled;
        self.feel = feel;
    }

    /// Where `output`'s camera is heading: the end of the motion in flight,
    /// or the camera itself at rest. Repeated pan, zoom and key steps build
    /// on this, never on the sampled camera, so none of them is lost.
    pub fn camera_target(&self, output: &str) -> OceanCamera {
        // A glide has no destination to build on (its stored end is only the
        // far point of the curve), so new steps start from where it is.
        if self.camera_motions.get(output).is_some_and(|m| m.glide) {
            return self.camera(output);
        }
        self.cameras
            .get(output)
            .copied()
            .unwrap_or_else(|| self.camera(output))
    }

    /// Starts a glide: the camera keeps moving at `velocity` (world pixels
    /// per second) and loses half its speed every `half_life`. Returns
    /// whether a glide started; slow releases and a zero half-life stop dead.
    pub fn glide(
        &mut self,
        output: &str,
        velocity: (f64, f64),
        half_life: Duration,
        min_screen_speed: f64,
    ) -> bool {
        const STOP_SCREEN_SPEED: f64 = 15.0;
        let current = self.ensure_camera(output);
        let speed = velocity.0.hypot(velocity.1);
        if half_life.is_zero()
            || !self.feel.animate
            || !speed.is_finite()
            || speed * current.zoom < min_screen_speed.max(STOP_SCREEN_SPEED)
        {
            return false;
        }
        let rate = std::f64::consts::LN_2 / half_life.as_secs_f64();
        let target = OceanCamera {
            origin: OceanPoint {
                x: current.origin.x + velocity.0 / rate,
                y: current.origin.y + velocity.1 / rate,
            },
            zoom: current.zoom,
        };
        self.camera_revision = self.camera_revision.wrapping_add(1);
        self.cameras.insert(output.to_string(), target);
        self.camera_motions.insert(
            output.to_string(),
            OceanCameraMotion::new(
                current,
                target,
                Instant::now(),
                rate,
                STOP_SCREEN_SPEED / rate,
                true,
                None,
            ),
        );
        true
    }

    /// Chases the camera that frames `rect` (see `framing::frame_rect`).
    pub fn frame_rect(
        &mut self,
        output: &str,
        viewport: Size<i32, Logical>,
        rect: Rectangle<i32, Logical>,
        framing: super::framing::Framing,
        duration: Duration,
    ) {
        self.ensure_camera(output);
        let target = super::framing::frame_rect(viewport, rect, framing);
        self.set_camera(output, target, duration, None);
    }

    /// Jumps or chases `output`'s camera origin so `rect` is on screen with a
    /// `margin` (screen pixels) around it, moving as little as possible.
    /// A rect that is already inside the margin leaves the camera alone, and
    /// so does an unknown output. Returns whether the camera moved.
    pub fn scroll_rect_into_view(
        &mut self,
        output: &str,
        viewport: Size<i32, Logical>,
        rect: Rectangle<i32, Logical>,
        margin: f64,
        duration: Duration,
    ) -> bool {
        self.ensure_camera(output);
        let target = self.camera_target(output);
        let Some(origin) = super::framing::scroll_into_view(viewport, target, rect, margin) else {
            return false;
        };
        self.set_camera(
            output,
            OceanCamera {
                origin,
                zoom: target.zoom,
            },
            duration,
            None,
        );
        true
    }

    /// A zoom that keeps the world point under `viewport_anchor` fixed,
    /// starting from where the camera is heading so notch after notch of a
    /// wheel or pinch composes instead of restarting.
    pub fn zoom_by_at(
        &mut self,
        output: &str,
        viewport_anchor: Point<f64, Logical>,
        factor: f64,
        limits: (f64, f64),
        duration: Duration,
    ) {
        self.ensure_camera(output);
        let target_zoom = (self.camera_target(output).zoom * factor).clamp(limits.0, limits.1);
        self.zoom_at(output, viewport_anchor, target_zoom, duration);
    }
}

#[cfg(test)]
mod tests {
    use super::super::framing;
    use super::*;

    fn space() -> OceanSpace {
        OceanSpace::from_config(&OceanConfig::default())
    }

    const ANIMATE: Duration = Duration::from_millis(260);

    #[test]
    fn repeated_pan_steps_add_up_instead_of_replacing_each_other() {
        let mut ocean = space();
        for _ in 0..5 {
            ocean.animate_pan("main", 480.0, 0.0, ANIMATE, 0.0);
        }
        // The camera has barely moved, but all five steps are in the target.
        assert!(ocean.camera("main").origin.x < 480.0);
        assert!((ocean.camera_target("main").origin.x - 2400.0).abs() < 1e-9);
        let motion = ocean.camera_motions.get("main").unwrap();
        let end = motion.sample_at(motion.started + motion.settle_time());
        assert!((end.origin.x - 2400.0).abs() < 0.1);
    }

    #[test]
    fn repeated_zoom_steps_compose_from_the_target_zoom() {
        let mut ocean = space();
        let anchor = Point::from((400.0, 300.0));
        let limits = (0.1, 4.0);
        for _ in 0..3 {
            ocean.zoom_by_at("main", anchor, 1.2, limits, ANIMATE);
        }
        assert!((ocean.camera_target("main").zoom - 1.2f64.powi(3)).abs() < 1e-9);
        for _ in 0..40 {
            ocean.zoom_by_at("main", anchor, 1.2, limits, ANIMATE);
        }
        assert_eq!(
            ocean.camera_target("main").zoom,
            4.0,
            "clamped at the limit"
        );
        ocean.zoom_by_at("main", anchor, 1e-9, limits, ANIMATE);
        assert_eq!(ocean.camera_target("main").zoom, 0.1);
    }

    #[test]
    fn zoom_anchored_at_the_pointer_keeps_that_world_point_fixed() {
        let mut ocean = space();
        ocean.pan("main", 250.0, -90.0);
        let anchor = Point::from((300.0, 200.0));
        let before = ocean.camera("main");
        let world = (
            before.origin.x + anchor.x / before.zoom,
            before.origin.y + anchor.y / before.zoom,
        );
        ocean.zoom_by_at("main", anchor, 1.2, (0.1, 4.0), ANIMATE);
        ocean.zoom_by_at("main", anchor, 1.2, (0.1, 4.0), ANIMATE);
        let target = ocean.camera_target("main");
        assert!((target.origin.x + anchor.x / target.zoom - world.0).abs() < 1e-9);
        assert!((target.origin.y + anchor.y / target.zoom - world.1).abs() < 1e-9);
    }

    #[test]
    fn moves_jump_when_animation_is_off() {
        let mut ocean = space();
        ocean.set_camera_feel(&OceanConfig::default(), false);
        ocean.animate_pan("main", 100.0, 0.0, ANIMATE, 0.0);
        assert!(!ocean.has_active_camera_motion());
        assert_eq!(ocean.camera("main").origin.x, 100.0);
        ocean.set_camera_feel(
            &OceanConfig {
                camera_animation_ms: 0,
                ..Default::default()
            },
            true,
        );
        ocean.animate_pan("main", 100.0, 0.0, ANIMATE, 0.0);
        assert!(!ocean.has_active_camera_motion());
        assert_eq!(ocean.camera("main").origin.x, 200.0);
    }

    #[test]
    fn camera_speed_changes_how_fast_the_target_is_reached() {
        let settle = |speed: f64| {
            let mut config = OceanConfig::default();
            config.nav.camera_speed = speed;
            let mut ocean = OceanSpace::from_config(&config);
            ocean.animate_pan("main", 1000.0, 0.0, ANIMATE, 0.0);
            ocean.camera_motions.get("main").unwrap().settle_time()
        };
        assert!(settle(24.0) < settle(12.0) && settle(12.0) < settle(4.0));
    }

    #[test]
    fn a_glide_continues_the_release_velocity_and_decays_to_rest() {
        let mut ocean = space();
        assert!(ocean.glide("main", (2000.0, 0.0), Duration::from_millis(500), 40.0));
        let motion = *ocean.camera_motions.get("main").unwrap();
        // It starts at the release speed and covers v / rate in total.
        assert!((motion.origin_speed_at(motion.started) - 2000.0).abs() < 1e-6);
        let rate = std::f64::consts::LN_2 / 0.5;
        assert!((motion.to.origin.x - 2000.0 / rate).abs() < 1e-6);
        // After it settles the camera stays where it came to rest.
        ocean.camera_motions.get_mut("main").unwrap().started -=
            motion.settle_time() + Duration::from_secs(1);
        let rested = ocean.camera("main");
        ocean.prune_completed_camera_motions();
        assert!(ocean.camera_motions.is_empty());
        assert_eq!(ocean.camera("main"), rested);
        assert!(rested.origin.x > 0.0 && rested.origin.x < 2000.0 / rate);
    }

    #[test]
    fn drift_zero_slow_releases_and_disabled_animation_stop_dead() {
        let mut ocean = space();
        assert!(
            !ocean.glide("main", (2000.0, 0.0), Duration::ZERO, 40.0),
            "drift 0"
        );
        assert!(
            !ocean.glide("main", (10.0, 0.0), Duration::from_millis(500), 40.0),
            "too slow"
        );
        assert!(!ocean.glide("main", (f64::NAN, 0.0), Duration::from_millis(500), 40.0));
        assert!(!ocean.has_active_camera_motion());
        ocean.set_camera_feel(&OceanConfig::default(), false);
        assert!(!ocean.glide("main", (2000.0, 0.0), Duration::from_millis(500), 40.0));
        assert_eq!(ocean.camera("main").origin.x, 0.0);
    }

    #[test]
    fn a_new_pan_cancels_a_glide_where_it_is() {
        let mut ocean = space();
        ocean.glide("main", (2000.0, 0.0), Duration::from_millis(500), 40.0);
        let now = ocean.camera("main");
        ocean.pan("main", -5.0, 0.0);
        assert!(!ocean.has_active_camera_motion());
        // Sampled a moment later than `now`, so within a few milliseconds of glide.
        let moved = ocean.camera("main").origin.x - (now.origin.x - 5.0);
        assert!((0.0..200.0).contains(&moved), "{moved}");
    }

    #[test]
    fn scrolling_into_view_leaves_a_visible_rect_alone() {
        let mut ocean = space();
        let viewport = (1000, 800).into();
        let inside = Rectangle::new((100, 100).into(), (300, 300).into());
        assert!(!ocean.scroll_rect_into_view("main", viewport, inside, 24.0, ANIMATE));
        assert!(!ocean.has_active_camera_motion());
        let clipped = Rectangle::new((900, 100).into(), (300, 300).into());
        assert!(ocean.scroll_rect_into_view("main", viewport, clipped, 24.0, ANIMATE));
        assert!((ocean.camera_target("main").origin.x - 224.0).abs() < 1e-9);
    }

    #[test]
    fn fit_all_frames_the_union_of_the_windows() {
        let mut ocean = space();
        let viewport = (1000, 800).into();
        let rects = [
            Rectangle::new((0, 0).into(), (800, 600).into()),
            Rectangle::new((3000, 1500).into(), (800, 600).into()),
        ];
        let all = framing::union_rects(rects).unwrap();
        let limits = framing::Framing {
            padding: 80.0,
            min_zoom: 0.1,
            max_zoom: 1.0,
        };
        ocean.frame_rect("main", viewport, all, limits, ANIMATE);
        let target = ocean.camera_target("main");
        // Both windows end up on screen inside the padding.
        for rect in rects {
            assert_eq!(
                framing::visibility(viewport, target, rect),
                framing::Visibility::Full
            );
        }
        assert!(target.zoom < 0.3 && target.zoom >= 0.1);
    }

    #[test]
    fn a_zoom_step_keeps_the_pan_that_is_still_pending() {
        let mut ocean = space();
        let anchor = Point::from((400.0, 300.0));
        ocean.animate_pan("main", 480.0, 0.0, ANIMATE, 0.0);
        ocean.zoom_by_at("main", anchor, 2.0, (0.1, 4.0), ANIMATE);
        let end = ocean.camera_target("main");
        // The point under the pointer once the pan lands (480 + 400) is the
        // one the zoom holds still.
        assert!((end.zoom - 2.0).abs() < 1e-9);
        assert!(
            (end.origin.x - (880.0 - 400.0 / 2.0)).abs() < 1e-6,
            "{end:?}"
        );
        assert!(
            (end.origin.y - (300.0 - 300.0 / 2.0)).abs() < 1e-6,
            "{end:?}"
        );
    }

    #[test]
    fn steps_during_a_glide_build_on_where_it_is_not_on_its_far_end() {
        let mut ocean = space();
        ocean.ensure_camera("main");
        assert!(ocean.glide("main", (1000.0, 0.0), Duration::from_millis(500), 40.0));
        let here = ocean.camera("main");
        let heading = ocean.camera_target("main");
        // The glide's far end is about 721 px away; the target is the camera.
        assert!(
            (heading.origin.x - here.origin.x).abs() < 5.0,
            "{here:?} {heading:?}"
        );
        ocean.animate_pan("main", 100.0, 0.0, ANIMATE, 0.0);
        assert!(ocean.camera_target("main").origin.x < 200.0);
    }

    #[test]
    fn a_reload_clamp_leaves_a_motion_in_flight_alone() {
        let mut ocean = space();
        ocean.animate_pan("main", 480.0, 0.0, ANIMATE, 0.0);
        let before = ocean.camera("main");
        ocean.clamp_zooms(0.1, 4.0);
        assert!(
            ocean.has_active_camera_motion(),
            "the reload cut the motion"
        );
        let after = ocean.camera("main");
        assert!(
            (after.origin.x - before.origin.x).abs() < 5.0,
            "jumped: {before:?} {after:?}"
        );
        assert!(after.origin.x < 400.0);

        // A zoom outside the new range is pulled in, motion included.
        ocean.zoom_by_at("main", Point::from((0.0, 0.0)), 3.0, (0.1, 8.0), ANIMATE);
        ocean.clamp_zooms(0.1, 2.0);
        assert_eq!(ocean.camera_target("main").zoom, 2.0);
    }
}
