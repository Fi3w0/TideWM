//! The keyboard monitor behind a keyboard-shortcuts inhibitor. A client
//! holding an active `zwp_keyboard_shortcuts_inhibit` (a VM or remote
//! desktop capturing the keyboard for its guest) gets every key itself, so
//! the monitor neither grabs nor reports keys while that client has focus
//! (Mutter and KWin do the same).

use smithay::input::keyboard::Keysym;

use super::AccessibilityState;

/// Whether the monitor skips this key. A press under an inhibitor is
/// skipped. A release is skipped only when the monitor never saw its press;
/// one it did see runs through, so a grab or watch started before the
/// inhibitor still gets its matching release and nothing stays stuck.
fn skips_key(inhibited: bool, released: bool, press_tracked: bool) -> bool {
    inhibited && !(released && press_tracked)
}

impl AccessibilityState {
    /// Whether `keysym`'s event bypasses the monitor because the focused
    /// surface holds an active shortcuts inhibitor.
    pub(crate) fn skips_inhibited_key(
        &self,
        inhibited: bool,
        released: bool,
        keysym: Keysym,
    ) -> bool {
        if !inhibited {
            return false;
        }
        let data = self.grabs.lock().unwrap();
        let tracked =
            data.suppressed_keys.contains(&keysym) || data.pressed_recipients.contains_key(&keysym);
        skips_key(inhibited, released, tracked)
    }
}

#[cfg(test)]
mod tests {
    use super::skips_key;

    #[test]
    fn an_inhibitor_skips_presses_and_unseen_releases_only() {
        assert!(skips_key(true, false, false));
        assert!(skips_key(true, false, true));
        assert!(skips_key(true, true, false));
        assert!(!skips_key(true, true, true));
    }

    #[test]
    fn without_an_inhibitor_nothing_is_skipped() {
        for released in [false, true] {
            for tracked in [false, true] {
                assert!(!skips_key(false, released, tracked));
            }
        }
    }
}
