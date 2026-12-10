//! Per-bind cooldown (`:cooldown=<ms>`): a bind that fired may not fire again
//! until the cooldown has passed. Pure: the caller supplies a monotonic clock
//! reading in milliseconds.

use std::collections::HashMap;

/// A bind that has a cooldown, named by the config table, combo and trigger so
/// two binds on the same combo (press and release) keep separate timers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CooldownSlot {
    pub key: String,
    pub ms: u32,
}

/// The last firing time of every bind that has fired under a cooldown.
#[derive(Debug, Default)]
pub(crate) struct Cooldowns {
    last_fired: HashMap<String, u64>,
}

impl Cooldowns {
    /// `true` and records `now_ms` when the bind may fire. A refused attempt
    /// does not move the timer, so holding a key never postpones the next
    /// firing.
    pub(crate) fn ready(&mut self, slot: &CooldownSlot, now_ms: u64) -> bool {
        match self.last_fired.get_mut(&slot.key) {
            Some(last) if now_ms.saturating_sub(*last) < u64::from(slot.ms) => false,
            Some(last) => {
                *last = now_ms;
                true
            }
            None => {
                self.last_fired.insert(slot.key.clone(), now_ms);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(key: &str, ms: u32) -> CooldownSlot {
        CooldownSlot {
            key: key.to_string(),
            ms,
        }
    }

    #[test]
    fn first_fire_passes_then_blocks_until_the_cooldown_has_passed() {
        let mut cooldowns = Cooldowns::default();
        let bind = slot("a", 100);
        assert!(cooldowns.ready(&bind, 1_000));
        assert!(!cooldowns.ready(&bind, 1_050));
        assert!(!cooldowns.ready(&bind, 1_099));
        assert!(cooldowns.ready(&bind, 1_100));
        assert!(!cooldowns.ready(&bind, 1_150));
    }

    #[test]
    fn a_refused_attempt_does_not_postpone_the_next_fire() {
        let mut cooldowns = Cooldowns::default();
        let bind = slot("a", 100);
        assert!(cooldowns.ready(&bind, 0));
        for t in [10, 40, 70, 99] {
            assert!(!cooldowns.ready(&bind, t));
        }
        assert!(cooldowns.ready(&bind, 100));
    }

    #[test]
    fn binds_keep_separate_timers() {
        let mut cooldowns = Cooldowns::default();
        assert!(cooldowns.ready(&slot("a", 100), 0));
        assert!(cooldowns.ready(&slot("b", 100), 0));
        assert!(!cooldowns.ready(&slot("a", 100), 50));
        assert!(!cooldowns.ready(&slot("b", 100), 50));
    }

    #[test]
    fn a_clock_that_steps_back_does_not_wedge_the_bind() {
        let mut cooldowns = Cooldowns::default();
        let bind = slot("a", 100);
        assert!(cooldowns.ready(&bind, 500));
        assert!(!cooldowns.ready(&bind, 400));
        assert!(cooldowns.ready(&bind, 600));
    }
}
