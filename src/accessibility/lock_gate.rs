//! The keyboard monitor behind the session lock. While the session is
//! anything but unlocked, no watcher hears a key (a lock-screen password
//! must never stream to a DBus client) and no grab blocks one: the monitor
//! fails open, so the lock screen always gets its keys.

use std::time::Duration;

use smithay::input::keyboard::Keysym;

use super::{AccessibilityState, KbMonBlock};
use crate::state::SessionLock;

impl AccessibilityState {
    /// [`AccessibilityState::process_key`] while `lock` is `Unlocked`;
    /// otherwise queues nothing and passes the key. A release behind the
    /// lock also drops the monitor's record of the press, so a key grabbed
    /// before locking is not treated as still held after unlocking.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn process_key_gated(
        &self,
        lock: &SessionLock,
        repeat_delay: Duration,
        time: Duration,
        released: bool,
        mods: u32,
        keysym: Keysym,
        unichar: u32,
        keycode: u32,
    ) -> KbMonBlock {
        if matches!(lock, SessionLock::Unlocked) {
            return self.process_key(repeat_delay, time, released, mods, keysym, unichar, keycode);
        }
        if released {
            let mut data = self.grabs.lock().unwrap();
            data.suppressed_keys.remove(&keysym);
            data.pressed_recipients.remove(&keysym);
        }
        KbMonBlock::Pass
    }
}
