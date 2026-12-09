//! Who may use `org.freedesktop.a11y.KeyboardMonitor`. A grab or watch hands
//! its owner every key on the session, passwords included, so only the
//! current owner of the screen reader's well-known bus name may call the
//! interface (as Mutter and KWin do). The check runs per call against the
//! bus, so it follows the name when it changes hands.

use std::sync::{Arc, Mutex};

use futures_util::StreamExt;
use zbus::message::Header;
use zbus::names::{BusName, OwnedUniqueName, UniqueName};
use zbus::zvariant::NoneValue;
use zbus::{fdo, Connection};

use super::KeyboardGrabs;

/// The bus name Orca owns while it is running; the same name GNOME and KDE
/// gate the interface on.
const SCREEN_READER_NAME: &str = "org.gnome.Orca.KeyboardMonitor";

/// Whether `sender` is the unique name currently owning the screen reader's
/// well-known name (`owner`, `None` while nobody owns it).
fn sender_is_screen_reader(owner: Option<&str>, sender: &str) -> bool {
    owner.is_some_and(|owner| owner == sender)
}

fn denied() -> fdo::Error {
    fdo::Error::AccessDenied("Only screen readers may use this interface".into())
}

/// The caller's unique name, if it currently owns the screen reader's bus
/// name; `AccessDenied` for anyone else, and when the bus cannot say.
pub(super) async fn screen_reader_sender(
    conn: &Connection,
    hdr: &Header<'_>,
) -> fdo::Result<OwnedUniqueName> {
    let sender = hdr
        .sender()
        .map(|name| OwnedUniqueName::from(name.to_owned()))
        .ok_or_else(|| fdo::Error::Failed("no sender on accessibility DBus call".to_owned()))?;
    let name = BusName::try_from(SCREEN_READER_NAME).map_err(|_| denied())?;
    let owner = match fdo::DBusProxy::new(conn).await?.get_name_owner(name).await {
        Ok(owner) => Some(owner),
        Err(fdo::Error::NameHasNoOwner(_)) => None,
        Err(err) => {
            tracing::warn!(%err, "Accessibility DBus caller check failed; denying");
            None
        }
    };
    if sender_is_screen_reader(owner.as_deref().map(UniqueName::as_str), sender.as_str()) {
        Ok(sender)
    } else {
        tracing::debug!(%sender, "a11y: refused a caller that does not own the screen reader name");
        Err(denied())
    }
}

/// Whether a `NameOwnerChanged` signal ends a registered client's right to
/// its grabs: its connection left the bus (`new_owner` empty), or it lost
/// the screen reader's well-known name to someone else or to nobody.
fn drops_client(name: &str, old_owner: Option<&str>, new_owner: Option<&str>) -> bool {
    old_owner.is_some() && (new_owner.is_none() || name == SCREEN_READER_NAME)
}

/// Drops the grabs and watches of a client that disconnected without an
/// explicit Ungrab/Unwatch (crashed, killed), or that no longer owns the
/// screen reader's name -- a phantom grab must not suppress keys forever.
pub(super) async fn watch_disconnects(
    conn: &Connection,
    grabs: Arc<Mutex<KeyboardGrabs>>,
) -> zbus::Result<()> {
    let proxy = fdo::DBusProxy::new(conn).await?;
    let vanished = proxy
        .receive_name_owner_changed_with_args(&[(2, UniqueName::null_value())])
        .await?;
    let reader = proxy
        .receive_name_owner_changed_with_args(&[(0, SCREEN_READER_NAME)])
        .await?;
    let mut stream = futures_util::stream::select(vanished, reader);

    while let Some(signal) = stream.next().await {
        let args = signal.args()?;
        let old_owner = args.old_owner().as_ref().map(|owner| owner.as_str());
        let new_owner = args.new_owner().as_ref().map(|owner| owner.as_str());
        if !drops_client(args.name().as_str(), old_owner, new_owner) {
            continue;
        }
        let Some(old_owner) = old_owner else { continue };
        let name = OwnedUniqueName::try_from(old_owner.to_owned())?;
        let mut data = grabs.lock().unwrap();
        if data.remove_client(&name) {
            tracing::trace!(%name, "Accessibility DBus client left, dropping its grabs");
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_current_owner_of_the_screen_reader_name_is_allowed() {
        assert!(sender_is_screen_reader(Some(":1.42"), ":1.42"));
        assert!(!sender_is_screen_reader(Some(":1.42"), ":1.43"));
        assert!(!sender_is_screen_reader(None, ":1.42"));
    }

    #[test]
    fn a_client_is_dropped_when_it_leaves_the_bus_or_loses_the_name() {
        // A unique name vanishing from the bus.
        assert!(drops_client(":1.7", Some(":1.7"), None));
        // The screen reader name released, or taken over.
        assert!(drops_client(SCREEN_READER_NAME, Some(":1.7"), None));
        assert!(drops_client(SCREEN_READER_NAME, Some(":1.7"), Some(":1.8")));
        // A fresh owner of the name has nothing to drop.
        assert!(!drops_client(SCREEN_READER_NAME, None, Some(":1.8")));
        // An unrelated well-known name changing hands is not our business.
        assert!(!drops_client(
            "org.example.Other",
            Some(":1.7"),
            Some(":1.8")
        ));
    }
}
