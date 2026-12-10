//! Compositor runtime glue for wheel binds (`bind $mod+WheelUp { ... }`).
//!
//! The step counting lives in `wheel_bind_state.rs`. This module decides
//! whether a wheel event belongs to a bind (exact held modifiers, a bind for
//! the event's direction, the lock state), runs the actions through
//! `run_action` and tells the caller to keep the event from clients.

use smithay::backend::input::{Axis, InputBackend, PointerAxisEvent};

use super::{cooldown::CooldownSlot, wheel_bind_state::PIXEL_TO_V120};
use crate::{
    config::{is_ocean_action, Mods, SpatialOwnership, WheelBind, WheelDirection},
    state::{SessionLock, Tide},
};

/// The wheel bind for a direction and held modifier set. Binds are sorted by
/// the config, so on a duplicate the first one wins.
fn bind_for(
    binds: &[WheelBind],
    direction: WheelDirection,
    held: Mods,
    locked: bool,
    ocean_selected: bool,
) -> Option<&WheelBind> {
    binds.iter().find(|bind| {
        bind.direction == direction
            && bind.mods == held
            && (!locked || bind.flags.locked)
            && (ocean_selected || !is_ocean_action(&bind.action))
    })
}

fn axis_v120<I: InputBackend>(event: &I::PointerAxisEvent, axis: Axis) -> f64 {
    event
        .amount_v120(axis)
        .or_else(|| event.amount(axis).map(|px| px * PIXEL_TO_V120))
        .unwrap_or(0.0)
}

impl Tide {
    /// A scroll event that may belong to a wheel bind. Returns `true` when the
    /// event is consumed and must not reach a client: a bind exists for the
    /// held modifiers and the direction the wheel moved.
    pub(super) fn wheel_bind_event<I: InputBackend>(
        &mut self,
        event: &I::PointerAxisEvent,
    ) -> bool {
        if self.config.wheel_binds.is_empty() || self.input.rescue_keybinds_active {
            return false;
        }
        let vertical = axis_v120::<I>(event, Axis::Vertical);
        let horizontal = axis_v120::<I>(event, Axis::Horizontal);
        let locked = !matches!(self.session_lock, SessionLock::Unlocked);
        let held = self.held_modifiers();
        let ocean = self.spatial.engine.ownership() == SpatialOwnership::Ocean;
        let bound = |dir| bind_for(&self.config.wheel_binds, dir, held, locked, ocean).is_some();
        let direction = |v: f64, neg, pos| {
            if v < 0.0 {
                Some(neg)
            } else if v > 0.0 {
                Some(pos)
            } else {
                None
            }
        };
        let owned = direction(vertical, WheelDirection::Up, WheelDirection::Down)
            .into_iter()
            .chain(direction(
                horizontal,
                WheelDirection::Left,
                WheelDirection::Right,
            ))
            .any(bound);
        if !owned {
            return false;
        }
        let now = self.start_time.elapsed().as_millis() as u64;
        let steps = self.input.key_flags.wheel.push(vertical, horizontal, now);
        let mut fire = Vec::new();
        for (dir, count) in steps {
            let Some(bind) = bind_for(&self.config.wheel_binds, dir, held, locked, ocean) else {
                continue;
            };
            let slot = bind.flags.cooldown_ms.map(|ms| CooldownSlot {
                key: format!("wheel|{}", bind.combo.to_ascii_lowercase()),
                ms,
            });
            for _ in 0..count {
                fire.push((bind.action.clone(), slot.clone()));
            }
        }
        for (action, slot) in fire {
            if self.cooldown_ready(slot.as_ref()) {
                self.run_action(action);
            }
        }
        true
    }
}
