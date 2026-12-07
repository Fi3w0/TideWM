//! A spring that carries velocity.
//!
//! `visual::spring::SpringCurve` is an easing curve: it always starts at
//! rest and runs from zero to one. The overview needs more. A touchpad swipe
//! hands the spring the speed of the fingers, and a second open or close can
//! arrive while the first is still moving. `SpringState` keeps a position, a
//! velocity and a target, and advances all three in closed form, so a long
//! frame gap costs nothing and gives the same answer as many short ones.
//!
//! The motion is `m*x'' + c*x' + k*(x - target) = 0`, in all three damping
//! regimes. Critical damping and anything heavier never overshoot the
//! target when the spring starts at rest.

use std::time::{Duration, Instant};

/// Mass, stiffness and damping of a spring. Validated by the config layer
/// with the same limits `visual::spring::SpringCurve` enforces.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SpringParams {
    pub(crate) mass: f64,
    pub(crate) stiffness: f64,
    pub(crate) damping: f64,
}

impl SpringParams {
    /// The damping that just avoids overshoot for this mass and stiffness.
    #[cfg(test)]
    pub(crate) fn critical_damping(mass: f64, stiffness: f64) -> f64 {
        2.0 * (mass * stiffness).sqrt()
    }

    fn beta(self) -> f64 {
        self.damping / (2.0 * self.mass)
    }

    fn omega_squared(self) -> f64 {
        self.stiffness / self.mass
    }
}

/// Position and velocity are in units of the animated value per second
/// (zoom progress, so `1.0` is "fully open").
#[derive(Debug, Clone, Copy)]
pub(crate) struct SpringState {
    params: SpringParams,
    position: f64,
    velocity: f64,
    target: f64,
    /// Wall-clock time of the last `advance`, if the spring is running.
    last: Option<Instant>,
}

/// Distance from the target under which the spring counts as arrived.
const POSITION_EPSILON: f64 = 0.0005;
/// Speed under which the spring counts as stopped.
const VELOCITY_EPSILON: f64 = 0.005;

impl SpringState {
    pub(crate) fn new(params: SpringParams, position: f64) -> Self {
        Self {
            params,
            position,
            velocity: 0.0,
            target: position,
            last: None,
        }
    }

    pub(crate) fn position(&self) -> f64 {
        self.position
    }

    // Read by the swipe gestures, which arrive after the click-and-key overview.
    #[allow(dead_code)]
    pub(crate) fn velocity(&self) -> f64 {
        self.velocity
    }

    #[allow(dead_code)]
    pub(crate) fn target(&self) -> f64 {
        self.target
    }

    pub(crate) fn set_params(&mut self, params: SpringParams) {
        self.params = params;
    }

    /// Aims the spring somewhere else. Position and velocity carry over, so
    /// the motion bends toward the new target without a jump.
    pub(crate) fn retarget(&mut self, target: f64, now: Instant) {
        self.advance(now);
        self.target = target;
        self.last.get_or_insert(now);
    }

    /// Hands the spring a speed, as a swipe release does.
    // Swipe gestures arrive after the click-and-key overview.
    #[allow(dead_code)]
    pub(crate) fn kick(&mut self, velocity: f64, now: Instant) {
        self.advance(now);
        self.velocity = velocity;
        self.last.get_or_insert(now);
    }

    /// Moves straight to `target` with no motion left. This is what
    /// "animations off" does.
    pub(crate) fn snap(&mut self, target: f64) {
        self.position = target;
        self.target = target;
        self.velocity = 0.0;
        self.last = None;
    }

    // Swipe gestures arrive after the click-and-key overview.
    #[allow(dead_code)]
    /// Sets the position directly, as a finger drag does, and keeps the
    /// spring from running until it is released.
    pub(crate) fn set_position(&mut self, position: f64) {
        self.position = position;
        self.velocity = 0.0;
        self.last = None;
    }

    /// Whether the spring has arrived and stopped.
    pub(crate) fn settled(&self) -> bool {
        (self.position - self.target).abs() <= POSITION_EPSILON
            && self.velocity.abs() <= VELOCITY_EPSILON
    }

    /// Whether the spring still wants frames.
    pub(crate) fn running(&self) -> bool {
        self.last.is_some() && !self.settled()
    }

    /// Advances to wall-clock `now`. Settling lands exactly on the target.
    pub(crate) fn advance(&mut self, now: Instant) {
        let Some(last) = self.last else {
            return;
        };
        self.advance_by(now.saturating_duration_since(last));
        self.last = if self.settled() { None } else { Some(now) };
    }

    /// Advances by `elapsed`, however long it is.
    pub(crate) fn advance_by(&mut self, elapsed: Duration) {
        let seconds = elapsed.as_secs_f64();
        if seconds > 0.0 {
            let (offset, velocity) = state_after(
                self.params,
                self.position - self.target,
                self.velocity,
                seconds,
            );
            self.position = self.target + offset;
            self.velocity = velocity;
        }
        if self.settled() {
            self.position = self.target;
            self.velocity = 0.0;
        }
    }
}

/// Displacement from the target and velocity after `t` seconds, starting
/// from displacement `u0` and velocity `v0`.
fn state_after(params: SpringParams, u0: f64, v0: f64, t: f64) -> (f64, f64) {
    let beta = params.beta();
    let omega_squared = params.omega_squared();
    let discriminant = beta * beta - omega_squared;
    let decay = (-beta * t).exp();
    if discriminant.abs() <= omega_squared * 1e-8 {
        let b = v0 + beta * u0;
        (decay * (u0 + b * t), decay * (v0 - beta * b * t))
    } else if discriminant < 0.0 {
        let omega = (-discriminant).sqrt();
        let a = u0;
        let b = (v0 + beta * u0) / omega;
        let (sin, cos) = (omega * t).sin_cos();
        (
            decay * (a * cos + b * sin),
            decay * ((b * omega - beta * a) * cos - (a * omega + beta * b) * sin),
        )
    } else {
        let spread = discriminant.sqrt();
        let (r1, r2) = (-beta + spread, -beta - spread);
        let c2 = (v0 - r1 * u0) / (r2 - r1);
        let c1 = u0 - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params(damping: f64) -> SpringParams {
        SpringParams {
            mass: 1.0,
            stiffness: 800.0,
            damping,
        }
    }

    fn critical() -> SpringParams {
        params(SpringParams::critical_damping(1.0, 800.0))
    }

    fn run(spring: &mut SpringState, seconds: f64, step: f64) -> Vec<f64> {
        let mut trace = Vec::new();
        let mut elapsed = 0.0;
        while elapsed < seconds {
            spring.advance_by(Duration::from_secs_f64(step));
            trace.push(spring.position());
            elapsed += step;
        }
        trace
    }

    #[test]
    fn every_damping_regime_settles_exactly_on_the_target() {
        for damping in [5.0, 20.0, 56.5, 56.6, 57.0, 120.0, 400.0] {
            let mut spring = SpringState::new(params(damping), 0.0);
            spring.target = 1.0;
            run(&mut spring, 10.0, 1.0 / 120.0);
            assert!(spring.settled(), "damping {damping} did not settle");
            assert_eq!(spring.position(), 1.0);
            assert_eq!(spring.velocity(), 0.0);
        }
    }

    #[test]
    fn critical_and_heavier_damping_never_overshoot_from_rest() {
        for damping in [
            SpringParams::critical_damping(1.0, 800.0),
            56.6,
            80.0,
            300.0,
        ] {
            let mut spring = SpringState::new(params(damping), 0.0);
            spring.target = 1.0;
            let trace = run(&mut spring, 3.0, 1.0 / 240.0);
            assert!(
                trace.iter().all(|position| *position <= 1.0 + 1e-9),
                "damping {damping} overshot"
            );
            assert!(
                trace.windows(2).all(|pair| pair[1] >= pair[0] - 1e-12),
                "damping {damping} moved backwards"
            );
        }
    }

    #[test]
    fn underdamping_overshoots() {
        let mut spring = SpringState::new(params(10.0), 0.0);
        spring.target = 1.0;
        let trace = run(&mut spring, 2.0, 1.0 / 240.0);
        assert!(trace.iter().any(|position| *position > 1.0));
    }

    #[test]
    fn one_long_step_matches_many_short_ones() {
        for damping in [10.0, 56.57, 90.0] {
            let mut long = SpringState::new(params(damping), 0.2);
            long.target = 1.0;
            long.velocity = 0.7;
            let mut short = long;
            long.advance_by(Duration::from_millis(250));
            run(&mut short, 0.25, 1.0 / 1000.0);
            assert!((long.position() - short.position()).abs() < 1e-3);
            assert!((long.velocity() - short.velocity()).abs() < 1e-2);
        }
    }

    #[test]
    fn initial_velocity_carries_the_spring_further_early_on() {
        let mut slow = SpringState::new(critical(), 0.0);
        slow.target = 1.0;
        let mut fast = slow;
        fast.velocity = 6.0;
        slow.advance_by(Duration::from_millis(40));
        fast.advance_by(Duration::from_millis(40));
        assert!(fast.position() > slow.position() + 0.05);
    }

    #[test]
    fn a_fast_release_toward_the_target_does_not_overshoot_it_when_critical() {
        // Critical damping can overshoot only if the kick is large enough to
        // outrun the pull; a normal swipe release must not.
        let mut spring = SpringState::new(critical(), 0.3);
        spring.target = 1.0;
        spring.velocity = 2.0;
        let trace = run(&mut spring, 2.0, 1.0 / 240.0);
        assert!(trace.iter().all(|position| *position <= 1.0 + 1e-9));
    }

    #[test]
    fn retargeting_keeps_position_and_velocity_continuous() {
        let start = Instant::now();
        let mut spring = SpringState::new(critical(), 0.0);
        spring.retarget(1.0, start);
        spring.advance(start + Duration::from_millis(80));
        let (position, velocity) = (spring.position(), spring.velocity());
        assert!(position > 0.0 && position < 1.0);
        spring.retarget(0.0, start + Duration::from_millis(80));
        assert_eq!(spring.position(), position);
        assert_eq!(spring.velocity(), velocity);
        assert_eq!(spring.target(), 0.0);
        // It keeps going the way it was moving before it turns around.
        spring.advance(start + Duration::from_millis(100));
        assert!(spring.position() > position - 0.01);
        spring.advance(start + Duration::from_secs(5));
        assert!(spring.settled());
        assert_eq!(spring.position(), 0.0);
    }

    #[test]
    fn snap_lands_on_the_target_with_no_motion() {
        let mut spring = SpringState::new(critical(), 0.0);
        spring.retarget(1.0, Instant::now());
        spring.snap(1.0);
        assert!(spring.settled());
        assert!(!spring.running());
        assert_eq!(spring.position(), 1.0);
        assert_eq!(spring.velocity(), 0.0);
    }

    #[test]
    fn a_resting_spring_asks_for_no_frames() {
        let now = Instant::now();
        let mut spring = SpringState::new(critical(), 0.0);
        assert!(!spring.running());
        spring.advance(now + Duration::from_secs(1));
        assert_eq!(spring.position(), 0.0);
        spring.retarget(1.0, now);
        assert!(spring.running());
        spring.advance(now + Duration::from_secs(10));
        assert!(!spring.running());
    }

    #[test]
    fn a_zero_or_backwards_step_changes_nothing() {
        let now = Instant::now();
        let mut spring = SpringState::new(critical(), 0.0);
        spring.retarget(1.0, now);
        spring.advance(now);
        assert_eq!(spring.position(), 0.0);
        spring.advance(now - Duration::from_millis(5));
        assert_eq!(spring.position(), 0.0);
    }

    #[test]
    fn dragging_sets_the_position_without_running_the_spring() {
        let mut spring = SpringState::new(critical(), 0.0);
        spring.set_position(0.4);
        assert_eq!(spring.position(), 0.4);
        assert!(!spring.running());
    }
}
