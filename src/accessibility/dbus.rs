//! `org.freedesktop.a11y.KeyboardMonitor` on the session DBus, at the
//! well-known object path/name real screen readers expect
//! (`/org/freedesktop/a11y/Manager`, `org.freedesktop.a11y.Manager`) --
//! confirmed against niri's own `src/dbus/freedesktop_a11y.rs`, not
//! guessed at. Method/signal shapes match that reference exactly; see this
//! module's parent doc for what's deliberately not ported (`PointerLocator`)
//! and why signal emission is split off the compositor's own thread.
//!
//! Runs on its own OS thread via `zbus::blocking`, matching
//! `screencast/dbus.rs`'s exact precedent in this codebase: the thread's
//! job is to build the connection, register the interface, then loop
//! forever -- here, draining `KeyEventMsg`s and emitting them, rather than
//! `screencast/dbus.rs`'s idle `thread::park()`, since this thread
//! actually has ongoing work once the compositor starts sending it
//! anything. Never touches `Tide`.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use zbus::message::Header;
use zbus::names::{BusName, OwnedUniqueName, UniqueName};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::NoneValue;
use zbus::{fdo, interface};

use super::{KeyEventMsg, KeyboardGrabs};

const PATH: &str = "/org/freedesktop/a11y/Manager";
const NAME: &str = "org.freedesktop.a11y.Manager";
const MAX_CLIENTS: usize = 32;
const MAX_MODIFIERS_PER_CLIENT: usize = 64;
const MAX_KEYSTROKES_PER_CLIENT: usize = 4096;

fn ensure_client_slot(data: &KeyboardGrabs, sender: &OwnedUniqueName) -> fdo::Result<()> {
    if data.clients.contains_key(sender) || data.clients.len() < MAX_CLIENTS {
        Ok(())
    } else {
        Err(fdo::Error::LimitsExceeded(
            "too many accessibility keyboard-monitor clients".into(),
        ))
    }
}

/// Spawns the DBus service thread. Fire-and-forget: a failure here (bus
/// unreachable, name already taken) is logged and leaves accessibility
/// unavailable, not a reason to fail compositor startup over an optional,
/// default-off feature -- same policy `screencast::dbus::spawn` uses.
pub(super) fn spawn(
    grabs: Arc<Mutex<KeyboardGrabs>>,
    from_compositor: mpsc::Receiver<KeyEventMsg>,
) {
    if let Err(err) = std::thread::Builder::new()
        .name("a11y-dbus".into())
        .spawn(move || run(grabs, from_compositor))
    {
        tracing::warn!(%err, "Failed to spawn accessibility DBus service thread");
    }
}

fn run(grabs: Arc<Mutex<KeyboardGrabs>>, from_compositor: mpsc::Receiver<KeyEventMsg>) {
    let iface = KeyboardMonitor {
        grabs: grabs.clone(),
    };

    let connection = match zbus::blocking::connection::Builder::session()
        .and_then(|builder| builder.serve_at(PATH, iface))
        .and_then(|builder| builder.name(NAME))
        .and_then(|builder| builder.build())
    {
        Ok(connection) => connection,
        Err(err) => {
            tracing::warn!(%err, "Accessibility DBus service failed to start");
            return;
        }
    };
    tracing::info!(
        bus_name = NAME,
        path = PATH,
        "Accessibility DBus service registered"
    );

    // A client that closes its DBus connection without an explicit
    // Ungrab/Unwatch (crashed, killed) must not leave a phantom grab
    // suppressing keys forever -- watch the bus's own NameOwnerChanged for
    // exactly this client disappearing and clean it up. Spawned onto the
    // connection's own async executor (zbus dispatches incoming calls on
    // it regardless of what this thread does below), same as niri's own
    // `monitor_disappeared_clients`.
    let watch_grabs = grabs.clone();
    let async_conn = connection.inner().clone();
    let task = connection.inner().executor().spawn(
        async move {
            if let Err(err) = watch_disconnects(&async_conn, watch_grabs).await {
                tracing::warn!(%err, "Accessibility DBus disconnect watcher failed");
            }
        },
        "a11y disconnect watcher",
    );
    task.detach();

    let Ok(iface_ref) = connection
        .object_server()
        .interface::<_, KeyboardMonitor>(PATH)
    else {
        tracing::warn!("Accessibility DBus interface vanished immediately after registration");
        return;
    };
    let emitter = iface_ref.signal_emitter().clone();

    // This thread's only remaining job: drain outbound KeyEvents and emit
    // them. Blocks on `recv()` while idle, which is correct here -- unlike
    // the compositor's own single event-loop thread, this one has nothing
    // else to do, so blocking it on DBus I/O (via `async_io::block_on`
    // below) can't stall anything else in the process.
    while let Ok(msg) = from_compositor.recv() {
        let ctxt = emitter
            .clone()
            .set_destination(BusName::Unique(msg.destination.into()));
        async_io::block_on(async {
            if let Err(err) = KeyboardMonitor::key_event(
                &ctxt,
                msg.released,
                msg.mods,
                msg.keysym,
                msg.unichar,
                msg.keycode as u16,
            )
            .await
            {
                tracing::warn!(%err, "Failed to emit accessibility KeyEvent signal");
            }
        });
    }
}

struct KeyboardMonitor {
    grabs: Arc<Mutex<KeyboardGrabs>>,
}

/// Interface for monitoring keyboard input by assistive technologies (a
/// screen reader grabbing/watching keys system-wide). Method/doc shape
/// matches niri's own `src/dbus/freedesktop_a11y.rs` -- this is a
/// well-known, cross-desktop interface (KDE, GNOME/Mutter, niri all
/// implement it), not a TideWM-specific invention.
#[interface(name = "org.freedesktop.a11y.KeyboardMonitor")]
impl KeyboardMonitor {
    /// Grabs every key event: the caller receives everything via
    /// `KeyEvent`, and normal dispatch (compositor keybinds, the focused
    /// client, XKB toggle-state changes) is fully suppressed until
    /// `UngrabKeyboard` or the connection closes.
    async fn grab_keyboard(&self, #[zbus(header)] hdr: Header<'_>) -> fdo::Result<()> {
        let sender = sender_of(&hdr)?;
        tracing::debug!(%sender, "a11y: GrabKeyboard");
        let mut data = self.grabs.lock().unwrap();
        ensure_client_slot(&data, &sender)?;
        data.clients.entry(sender).or_default().grabbed = true;
        Ok(())
    }

    /// Reverses `GrabKeyboard`. Any `SetKeyGrabs` keystrokes and
    /// `WatchKeyboard` state stay in effect regardless.
    async fn ungrab_keyboard(&self, #[zbus(header)] hdr: Header<'_>) -> fdo::Result<()> {
        let sender = sender_of(&hdr)?;
        tracing::debug!(%sender, "a11y: UngrabKeyboard");
        let mut data = self.grabs.lock().unwrap();
        if let Some(client) = data.clients.get_mut(&sender) {
            client.grabbed = false;
        }
        data.prune_client_if_empty(&sender);
        Ok(())
    }

    // Starts receiving every key event via `KeyEvent`, without suppressing
    // normal dispatch -- unlike `GrabKeyboard`, the compositor and focused
    // client still see everything too.
    async fn watch_keyboard(&self, #[zbus(header)] hdr: Header<'_>) -> fdo::Result<()> {
        let sender = sender_of(&hdr)?;
        tracing::debug!(%sender, "a11y: WatchKeyboard");
        let mut data = self.grabs.lock().unwrap();
        ensure_client_slot(&data, &sender)?;
        data.clients.entry(sender).or_default().watched = true;
        Ok(())
    }

    /// Reverses `WatchKeyboard`.
    async fn unwatch_keyboard(&self, #[zbus(header)] hdr: Header<'_>) -> fdo::Result<()> {
        let sender = sender_of(&hdr)?;
        tracing::debug!(%sender, "a11y: UnwatchKeyboard");
        let mut data = self.grabs.lock().unwrap();
        if let Some(client) = data.clients.get_mut(&sender) {
            client.watched = false;
        }
        data.prune_client_if_empty(&sender);
        Ok(())
    }

    /// Replaces this client's specific grab list, overriding any previous
    /// call. `modifiers` is a list of XKB keysyms to grab as bare
    /// modifiers (see `AccessibilityState::process_key`'s double-tap
    /// passthrough); `keystrokes` is `(keysym, xkb_modifier_mask)` pairs
    /// for exact key+modifier combinations.
    async fn set_key_grabs(
        &self,
        #[zbus(header)] hdr: Header<'_>,
        modifiers: Vec<u32>,
        keystrokes: Vec<(u32, u32)>,
    ) -> fdo::Result<()> {
        let sender = sender_of(&hdr)?;
        if modifiers.len() > MAX_MODIFIERS_PER_CLIENT
            || keystrokes.len() > MAX_KEYSTROKES_PER_CLIENT
        {
            return Err(fdo::Error::LimitsExceeded(
                "accessibility key-grab list is too large".into(),
            ));
        }
        tracing::debug!(%sender, ?modifiers, ?keystrokes, "a11y: SetKeyGrabs");
        let mut data = self.grabs.lock().unwrap();
        replace_key_grabs(&mut data, sender, modifiers, keystrokes)
    }

    /// Emitted for every key press/release a client is grabbing or
    /// watching. `state` is the XKB effective-modifier mask at the time of
    /// this key; `unichar` is the Unicode codepoint, `0` if none.
    #[zbus(signal)]
    async fn key_event(
        ctxt: &SignalEmitter<'_>,
        released: bool,
        state: u32,
        keysym: u32,
        unichar: u32,
        keycode: u16,
    ) -> zbus::Result<()>;
}

fn replace_key_grabs(
    data: &mut KeyboardGrabs,
    sender: OwnedUniqueName,
    modifiers: Vec<u32>,
    keystrokes: Vec<(u32, u32)>,
) -> fdo::Result<()> {
    if modifiers.is_empty() && keystrokes.is_empty() && !data.clients.contains_key(&sender) {
        return Ok(());
    }
    ensure_client_slot(data, &sender)?;
    let client = data.clients.entry(sender.clone()).or_default();
    client.modifiers = modifiers
        .into_iter()
        .map(smithay::input::keyboard::Keysym::new)
        .filter(|keysym| !vt_switch_modifier(*keysym))
        .collect();
    client.keystrokes = keystrokes
        .into_iter()
        .map(|(key, mods)| (smithay::input::keyboard::Keysym::new(key), mods))
        .collect();
    data.rebuild_grabbed_mods();
    data.prune_client_if_empty(&sender);
    Ok(())
}

/// Control and Alt are never grabbed as bare modifiers. A grabbed
/// modifier's first press skips XKB, which would leave Ctrl+Alt+F<N>
/// without its modifiers and break VT switching.
fn vt_switch_modifier(keysym: smithay::input::keyboard::Keysym) -> bool {
    use smithay::input::keyboard::Keysym;
    matches!(
        keysym,
        Keysym::Control_L | Keysym::Control_R | Keysym::Alt_L | Keysym::Alt_R
    )
}

fn sender_of(hdr: &Header<'_>) -> fdo::Result<OwnedUniqueName> {
    hdr.sender()
        .map(|name| OwnedUniqueName::from(name.to_owned()))
        .ok_or_else(|| fdo::Error::Failed("no sender on accessibility DBus call".to_owned()))
}

async fn watch_disconnects(
    conn: &zbus::Connection,
    grabs: Arc<Mutex<KeyboardGrabs>>,
) -> zbus::Result<()> {
    let proxy = fdo::DBusProxy::new(conn).await?;
    let mut stream = proxy
        .receive_name_owner_changed_with_args(&[(2, UniqueName::null_value())])
        .await?;

    while let Some(signal) = stream.next().await {
        let args = signal.args()?;
        let Some(name) = &**args.old_owner() else {
            continue;
        };
        // `new_owner` being empty is exactly what the args filter above
        // already selects for -- a client that dropped off the bus, not
        // one that merely changed which name it owns.
        let name = OwnedUniqueName::from(name.to_owned());
        let mut data = grabs.lock().unwrap();
        if data.remove_client(&name) {
            tracing::trace!(%name, "Accessibility DBus client disconnected, dropping its grabs");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::ClientGrab;

    fn name(index: usize) -> OwnedUniqueName {
        OwnedUniqueName::try_from(format!(":1.{}", index + 1)).unwrap()
    }

    #[test]
    fn unknown_empty_key_grabs_do_not_consume_or_require_a_slot() {
        let mut data = KeyboardGrabs::default();
        for index in 0..MAX_CLIENTS {
            data.clients.insert(
                name(index),
                ClientGrab {
                    watched: true,
                    ..Default::default()
                },
            );
        }

        replace_key_grabs(&mut data, name(MAX_CLIENTS), Vec::new(), Vec::new()).unwrap();
        assert_eq!(data.clients.len(), MAX_CLIENTS);
    }

    #[test]
    fn clearing_specific_grabs_reclaims_only_fully_empty_clients() {
        let empty_after_clear = name(0);
        let still_watched = name(1);
        let mut data = KeyboardGrabs::default();
        replace_key_grabs(&mut data, empty_after_clear.clone(), vec![1], vec![]).unwrap();
        replace_key_grabs(&mut data, still_watched.clone(), vec![2], vec![]).unwrap();
        data.clients.get_mut(&still_watched).unwrap().watched = true;

        replace_key_grabs(&mut data, empty_after_clear.clone(), Vec::new(), Vec::new()).unwrap();
        replace_key_grabs(&mut data, still_watched.clone(), Vec::new(), Vec::new()).unwrap();

        assert!(!data.clients.contains_key(&empty_after_clear));
        assert!(data.clients.contains_key(&still_watched));
    }

    #[test]
    fn control_and_alt_are_never_grabbed_as_bare_modifiers() {
        use smithay::input::keyboard::Keysym;
        let mut data = KeyboardGrabs::default();
        let modifiers = [
            Keysym::Control_L,
            Keysym::Control_R,
            Keysym::Alt_L,
            Keysym::Alt_R,
            Keysym::Insert,
        ];
        replace_key_grabs(
            &mut data,
            name(0),
            modifiers.iter().map(|keysym| keysym.raw()).collect(),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(
            data.grabbed_mods,
            std::collections::HashSet::from([Keysym::Insert])
        );
    }

    #[test]
    fn keyboard_monitor_introspect_as_well_formed_xml() {
        crate::tide_core::dbus_introspection_test::assert_introspection_well_formed(
            &KeyboardMonitor {
                grabs: Arc::new(Mutex::new(KeyboardGrabs::default())),
            },
        );
    }
}
