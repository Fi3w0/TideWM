//! Pure long-press keybind state machine.
//!
//! Tracks held keycodes across `Pending`, `Fired` and `Cancelled` phases
//! without reading a clock; timers are owned by `input/hold.rs`.

use std::{collections::HashMap, time::Duration};

use smithay::input::keyboard::Keysym;

use crate::config::Mods;

pub(crate) type HoldId = u64;

/// Inputs recorded when a hold-capable key press starts.
#[derive(Debug, Clone)]
pub(crate) struct HoldPress<A, C> {
    pub code: u32,
    pub hold: A,
    pub tap: Option<A>,
    pub mods: Mods,
    pub helpers: Vec<Keysym>,
    pub delay: Duration,
    pub ctx: C,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PressResult {
    Started { id: HoldId, delay: Duration },
    Repeat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReleaseResult<A, C> {
    Untracked,
    Swallow { id: HoldId },
    Tap { id: HoldId, action: A, ctx: C },
}

enum Phase<A, C> {
    Pending {
        hold: A,
        tap: Option<A>,
        mods: Mods,
        helpers: Vec<Keysym>,
        ctx: C,
    },
    Fired,
    Cancelled,
}

struct HoldEntry<A, C> {
    id: HoldId,
    phase: Phase<A, C>,
}

/// Deterministic tracker for in-flight long-press keybinds.
pub(crate) struct HoldTracker<A, C> {
    next_id: HoldId,
    entries: HashMap<u32, HoldEntry<A, C>>,
}

impl<A, C> Default for HoldTracker<A, C> {
    fn default() -> Self {
        Self {
            next_id: 1,
            entries: HashMap::new(),
        }
    }
}

impl<A, C> HoldTracker<A, C>
where
    C: PartialEq + Clone,
{
    /// Whether `code` is currently held in any phase (`Pending`, `Fired` or `Cancelled`).
    pub(crate) fn is_tracked(&self, code: u32) -> bool {
        self.entries.contains_key(&code)
    }

    /// Starts tracking `press.code`, or reports a repeat if already down.
    pub(crate) fn press(&mut self, press: HoldPress<A, C>) -> PressResult {
        if self.entries.contains_key(&press.code) {
            return PressResult::Repeat;
        }
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        let delay = press.delay;
        self.entries.insert(
            press.code,
            HoldEntry {
                id,
                phase: Phase::Pending {
                    hold: press.hold,
                    tap: press.tap,
                    mods: press.mods,
                    helpers: press.helpers,
                    ctx: press.ctx,
                },
            },
        );
        PressResult::Started { id, delay }
    }

    /// Transitions a pending hold to `Fired` and returns its hold action and context.
    pub(crate) fn fire(&mut self, id: HoldId) -> Option<(A, C)> {
        let entry = self.entries.values_mut().find(|entry| entry.id == id)?;
        if !matches!(entry.phase, Phase::Pending { .. }) {
            return None;
        }
        let Phase::Pending { hold, ctx, .. } = std::mem::replace(&mut entry.phase, Phase::Fired)
        else {
            unreachable!();
        };
        Some((hold, ctx))
    }

    /// Completes a tracked key on release, emitting `Tap` only if still `Pending` with a tap action.
    pub(crate) fn release(&mut self, code: u32) -> ReleaseResult<A, C> {
        let Some(entry) = self.entries.remove(&code) else {
            return ReleaseResult::Untracked;
        };
        let id = entry.id;
        match entry.phase {
            Phase::Pending {
                tap: Some(action),
                ctx,
                ..
            } => ReleaseResult::Tap { id, action, ctx },
            Phase::Pending { tap: None, .. } | Phase::Fired | Phase::Cancelled => {
                ReleaseResult::Swallow { id }
            }
        }
    }

    /// Cancels pending entries whose required modifiers are no longer held.
    /// Entries stay tracked so the trigger key's later release is still swallowed.
    pub(crate) fn modifiers_changed(&mut self, held: Mods) -> Vec<HoldId> {
        let mut cancelled = Vec::new();
        for entry in self.entries.values_mut() {
            if let Phase::Pending { mods, .. } = &entry.phase {
                if !mods.is_held_by(held) {
                    entry.phase = Phase::Cancelled;
                    cancelled.push(entry.id);
                }
            }
        }
        cancelled
    }

    /// Cancels pending entries that depend on any of the released helper keysyms.
    pub(crate) fn helper_released(&mut self, released: &[Keysym]) -> Vec<HoldId> {
        if released.is_empty() {
            return Vec::new();
        }
        let mut cancelled = Vec::new();
        for entry in self.entries.values_mut() {
            if let Phase::Pending { helpers, .. } = &entry.phase {
                if helpers.iter().any(|sym| released.contains(sym)) {
                    entry.phase = Phase::Cancelled;
                    cancelled.push(entry.id);
                }
            }
        }
        cancelled
    }

    /// Cancels all pending entries while keeping them tracked to swallow later releases.
    pub(crate) fn cancel_pending(&mut self) -> Vec<HoldId> {
        let mut cancelled = Vec::new();
        for entry in self.entries.values_mut() {
            if matches!(entry.phase, Phase::Pending { .. }) {
                entry.phase = Phase::Cancelled;
                cancelled.push(entry.id);
            }
        }
        cancelled
    }

    /// Marks one entry `Cancelled` (used by lazy validation). Returns `true` if it was `Pending`.
    pub(crate) fn cancel_entry(&mut self, id: HoldId) -> bool {
        let Some(entry) = self.entries.values_mut().find(|entry| entry.id == id) else {
            return false;
        };
        let was_pending = matches!(entry.phase, Phase::Pending { .. });
        entry.phase = Phase::Cancelled;
        was_pending
    }

    /// Drops every entry (lost releases across focus loss or VT switch), returning pending ids.
    pub(crate) fn clear(&mut self) -> Vec<HoldId> {
        self.entries
            .drain()
            .filter_map(|(_, entry)| {
                matches!(entry.phase, Phase::Pending { .. }).then_some(entry.id)
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "hold_state_tests.rs"]
mod tests;
