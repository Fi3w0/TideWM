//! Pure wheel step accumulator for wheel binds.
//!
//! A mouse notch is 120 "v120" units, a high-resolution wheel sends fractions
//! of that, and a touchpad sends continuous pixels (15 px count as one notch,
//! the same scale the rest of the input code uses). The accumulator turns that
//! stream into whole steps, one bind firing each, and forgets a half step the
//! user abandoned.

use crate::config::WheelDirection;

/// Units of one wheel step.
const STEP: f64 = 120.0;
/// A touchpad's pixel delta in v120 units: 15 px per notch.
pub(super) const PIXEL_TO_V120: f64 = STEP / 15.0;
/// Most steps one event can produce, so a runaway device cannot flood actions.
const MAX_STEPS_PER_EVENT: u32 = 8;
/// A partial step older than this (milliseconds) is dropped.
const STALE_MS: u64 = 500;

#[derive(Debug, Default)]
struct Axis {
    carry: f64,
}

impl Axis {
    fn push(&mut self, amount: f64) -> (bool, u32) {
        if amount == 0.0 || !amount.is_finite() {
            return (false, 0);
        }
        // A change of direction starts over: the old half step is not a step
        // of the new direction.
        if self.carry != 0.0 && self.carry.signum() != amount.signum() {
            self.carry = 0.0;
        }
        self.carry += amount;
        let steps = ((self.carry.abs() / STEP).floor() as u32).min(MAX_STEPS_PER_EVENT);
        self.carry -= self.carry.signum() * f64::from(steps) * STEP;
        // Excess beyond the cap is dropped, not queued for the next event.
        if self.carry.abs() >= STEP {
            self.carry = 0.0;
        }
        (amount > 0.0, steps)
    }
}

/// Both axes of the wheel.
#[derive(Debug, Default)]
pub(crate) struct WheelSteps {
    vertical: Axis,
    horizontal: Axis,
    last_ms: Option<u64>,
}

impl WheelSteps {
    /// Feeds one axis event (v120 units, positive is down and right) and
    /// returns the steps it completes.
    pub(crate) fn push(
        &mut self,
        vertical: f64,
        horizontal: f64,
        now_ms: u64,
    ) -> Vec<(WheelDirection, u32)> {
        if self
            .last_ms
            .is_some_and(|last| now_ms.saturating_sub(last) > STALE_MS)
        {
            self.reset();
        }
        self.last_ms = Some(now_ms);
        let mut steps = Vec::new();
        let (positive, count) = self.vertical.push(vertical);
        if count > 0 {
            let dir = if positive {
                WheelDirection::Down
            } else {
                WheelDirection::Up
            };
            steps.push((dir, count));
        }
        let (positive, count) = self.horizontal.push(horizontal);
        if count > 0 {
            let dir = if positive {
                WheelDirection::Right
            } else {
                WheelDirection::Left
            };
            steps.push((dir, count));
        }
        steps
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
#[path = "wheel_bind_state_tests.rs"]
mod tests;
