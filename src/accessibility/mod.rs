//! `org.freedesktop.a11y.KeyboardMonitor` support for global screen-reader
//! key watches and grabs. The compositor thread only updates the shared grab
//! state and queues events on a bounded channel. DBus emission runs on the
//! DBus thread, outside the input path and without access to `Tide`.
//!
//! PointerLocator is outside this module's scope.

mod access;
mod dbus;
mod inhibit_gate;
mod tree;

pub(crate) use tree::{GroupSnapshot, UiSnapshot};

use std::collections::{HashMap, HashSet};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::TrySendError,
    Arc, Mutex,
};
use std::time::Duration;

use smithay::input::keyboard::Keysym;
use zbus::names::OwnedUniqueName;

const KEY_EVENT_QUEUE_CAPACITY: usize = 4096;

/// Result of `AccessibilityState::process_key`, read by
/// `Tide`'s own keyboard-input handling (`tide_core/input/`) to decide whether
/// this keystroke should reach the compositor's normal dispatch at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KbMonBlock {
    /// Not grabbed/watched by anyone in a way that blocks it -- handle normally.
    Pass,
    /// Blocked, and this is the first press of a grabbed modifier held
    /// alone -- the caller must not let this touch XKB state at all (skip
    /// calling `keyboard.input()` for it entirely), matching niri's own
    /// handling of this case exactly.
    ModifierFirstPress,
    /// Blocked; suppress normal dispatch for this key (press or release).
    Block,
}

#[derive(Debug, Default)]
struct ClientGrab {
    watched: bool,
    grabbed: bool,
    modifiers: HashSet<Keysym>,
    keystrokes: Vec<(Keysym, u32)>,
}

impl ClientGrab {
    fn is_empty(&self) -> bool {
        !self.watched && !self.grabbed && self.modifiers.is_empty() && self.keystrokes.is_empty()
    }

    fn should_grab_keypress(
        &self,
        suppressed_keys: &HashSet<Keysym>,
        mods: u32,
        keysym: Keysym,
    ) -> bool {
        if self.grabbed {
            return true;
        }
        for modifier in &self.modifiers {
            // Either this key IS a grabbed modifier, or a grabbed modifier
            // is currently held down (so e.g. Grabbed-Mod+X grabs X too).
            if *modifier == keysym || suppressed_keys.contains(modifier) {
                return true;
            }
        }
        self.keystrokes
            .iter()
            .any(|(sym, grabbed_mods)| *sym == keysym && *grabbed_mods == mods)
    }

    fn should_watch_keypress(
        &self,
        suppressed_keys: &HashSet<Keysym>,
        mods: u32,
        keysym: Keysym,
    ) -> bool {
        self.watched || self.should_grab_keypress(suppressed_keys, mods, keysym)
    }
}

#[derive(Debug, Default)]
struct KeyboardGrabs {
    /// Keyed by the client's DBus unique name (`":1.42"`-shaped), not a
    /// well-known name -- that's what `zbus`'s message header hands us,
    /// and it's stable for the life of one connection regardless of
    /// whether the client owns any well-known name at all.
    clients: HashMap<OwnedUniqueName, ClientGrab>,
    /// Union of every client's grabbed modifiers, rebuilt on every
    /// `SetKeyGrabs`/disconnect rather than recomputed per keystroke.
    grabbed_mods: HashSet<Keysym>,
    grabbed_mod_last_press: HashMap<Keysym, Duration>,
    /// Keys currently down that were grabbed on press, so the matching
    /// release is also suppressed instead of leaking through.
    suppressed_keys: HashSet<Keysym>,
    /// DBus clients that received each key's press. Modifier state may
    /// change before release, so recomputing recipients at release time can
    /// otherwise deliver an unmatched press with no corresponding release.
    pressed_recipients: HashMap<Keysym, HashSet<OwnedUniqueName>>,
}

impl KeyboardGrabs {
    fn rebuild_grabbed_mods(&mut self) {
        self.grabbed_mods.clear();
        for client in self.clients.values() {
            self.grabbed_mods.extend(&client.modifiers);
        }
        self.grabbed_mod_last_press
            .retain(|keysym, _| self.grabbed_mods.contains(keysym));
    }

    /// Removes every piece of state addressed to one DBus connection.
    /// `suppressed_keys` deliberately remains intact: if this client caused
    /// a physical press to be suppressed, its matching release must remain
    /// suppressed even after the client unsubscribes or disconnects.
    fn remove_client(&mut self, name: &OwnedUniqueName) -> bool {
        if self.clients.remove(name).is_none() {
            return false;
        }

        self.pressed_recipients.retain(|_, recipients| {
            recipients.remove(name);
            !recipients.is_empty()
        });
        self.rebuild_grabbed_mods();
        true
    }

    fn prune_client_if_empty(&mut self, name: &OwnedUniqueName) -> bool {
        if self.clients.get(name).is_some_and(ClientGrab::is_empty) {
            self.remove_client(name)
        } else {
            false
        }
    }
}

/// One outbound `KeyEvent` signal, queued by `process_key` (compositor
/// thread) and drained by the DBus thread, which does the actual send.
struct KeyEventMsg {
    destination: OwnedUniqueName,
    released: bool,
    mods: u32,
    keysym: u32,
    unichar: u32,
    keycode: u32,
}

pub struct AccessibilityState {
    grabs: Arc<Mutex<KeyboardGrabs>>,
    to_dbus: std::sync::mpsc::SyncSender<KeyEventMsg>,
    dbus_backpressured: AtomicBool,
    tree: Option<tree::AccessibilityTree>,
}

impl AccessibilityState {
    pub(crate) fn update_ui(&mut self, snapshot: UiSnapshot) {
        if let Some(tree) = self.tree.as_mut() {
            tree.update(snapshot);
        }
    }

    /// Called once per real key press/release, before the compositor's own
    /// keybind/client dispatch -- see `Tide::a11y_process_key` in
    /// `tide_core/input/` for the exact call site and why it has to run before
    /// `keyboard.input()`, not inside its filter closure. Ported from
    /// niri's `KeyboardMonitor::process_key`, with signal emission moved
    /// off this call path (see this module's own doc).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn process_key(
        &self,
        repeat_delay: Duration,
        time: Duration,
        released: bool,
        mods: u32,
        keysym: Keysym,
        unichar: u32,
        keycode: u32,
    ) -> KbMonBlock {
        let mut data = self.grabs.lock().unwrap();
        let mut delivery_failed = false;

        let current_recipients: HashSet<OwnedUniqueName> = data
            .clients
            .iter()
            .filter(|(_, client)| client.should_watch_keypress(&data.suppressed_keys, mods, keysym))
            .map(|(name, _)| name.clone())
            .collect();
        let recipients = if released {
            data.pressed_recipients
                .remove(&keysym)
                .unwrap_or(current_recipients)
        } else {
            data.pressed_recipients
                .entry(keysym)
                .or_default()
                .extend(current_recipients.iter().cloned());
            current_recipients
        };

        for name in recipients {
            let message = KeyEventMsg {
                destination: name,
                released,
                mods,
                keysym: keysym.raw(),
                unichar,
                keycode,
            };
            match self.to_dbus.try_send(message) {
                Ok(()) => {
                    if self.dbus_backpressured.swap(false, Ordering::AcqRel) {
                        tracing::info!("Accessibility DBus key-event queue recovered");
                    }
                }
                Err(TrySendError::Full(_)) => {
                    delivery_failed = true;
                    if !self.dbus_backpressured.swap(true, Ordering::AcqRel) {
                        tracing::warn!(
                            capacity = KEY_EVENT_QUEUE_CAPACITY,
                            "Accessibility DBus key-event queue full; dropping events"
                        );
                    }
                }
                Err(TrySendError::Disconnected(_)) => delivery_failed = true,
            }
        }

        if delivery_failed {
            // Grabbing a key is only safe while its event can actually be
            // delivered. Fail open if the DBus consumer is gone or cannot
            // keep up, otherwise a stalled accessibility client could make
            // normal keyboard input disappear indefinitely.
            data.clients.clear();
            data.rebuild_grabbed_mods();
            data.suppressed_keys.clear();
            data.pressed_recipients.clear();
            return KbMonBlock::Pass;
        }

        // A grabbed modifier pressed twice within the repeat-delay window
        // passes through as an ordinary keypress instead of being grabbed
        // -- lets an a11y tool's own "tap the modifier alone" gesture
        // (e.g. Orca's own modifier key) still work.
        if data.grabbed_mods.contains(&keysym) {
            if released {
                if !data.suppressed_keys.contains(&keysym) {
                    return KbMonBlock::Pass;
                }
            } else {
                let last_press = data
                    .grabbed_mod_last_press
                    .get(&keysym)
                    .copied()
                    .unwrap_or(Duration::ZERO);
                data.grabbed_mod_last_press.insert(keysym, time);
                if time <= last_press.saturating_add(repeat_delay) {
                    return KbMonBlock::Pass;
                }
            }
        }

        let mut block = false;
        if released {
            if data.suppressed_keys.remove(&keysym) {
                block = true;
            }
        } else if data.suppressed_keys.contains(&keysym) {
            // Second press for an already-down key (e.g. two keyboards).
            block = true;
        } else if data
            .clients
            .values()
            .any(|c| c.should_grab_keypress(&data.suppressed_keys, mods, keysym))
        {
            data.suppressed_keys.insert(keysym);
            block = true;
        }

        if !block {
            KbMonBlock::Pass
        } else if data.grabbed_mods.contains(&keysym) {
            KbMonBlock::ModifierFirstPress
        } else {
            KbMonBlock::Block
        }
    }
}

/// Spawns the DBus service thread and returns the compositor-side handle.
/// Fire-and-forget, same as `screencast::init`: a failure to bind the bus
/// name is logged (see `dbus.rs`) and leaves accessibility unavailable,
/// not a reason to fail compositor startup over an optional feature. No
/// `LoopHandle` needed here -- unlike `screencast`, nothing flows from the
/// DBus thread back into the compositor's own event loop; every method
/// this interface exposes only ever mutates the shared grab state.
pub fn init() -> AccessibilityState {
    let grabs = Arc::new(Mutex::new(KeyboardGrabs::default()));
    let (to_dbus, from_compositor) = std::sync::mpsc::sync_channel(KEY_EVENT_QUEUE_CAPACITY);
    dbus::spawn(grabs.clone(), from_compositor);
    AccessibilityState {
        grabs,
        to_dbus,
        dbus_backpressured: AtomicBool::new(false),
        tree: Some(tree::AccessibilityTree::new(UiSnapshot::default())),
    }
}

#[cfg(test)]
mod tests;
