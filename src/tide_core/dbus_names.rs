//! Single-owner well-known names on the session bus.
//!
//! zbus requests names with `AllowReplacement | ReplaceExisting | DoNotQueue`
//! by default. Two TideWM instances on one bus (a nested test session, or a
//! second login) then steal each other's names, and the loser is dropped
//! instead of queued, so nothing ever gives the name back. Screen sharing
//! broke that way: a nested compositor took the portal names from the live
//! one, and after it exited the names had no owner.
//!
//! Here a name is requested without `AllowReplacement` (nobody can take it from
//! a running owner) and without `ReplaceExisting` or `DoNotQueue` (a second
//! instance joins the bus queue behind the owner instead of stealing, and the
//! bus hands the name over when the owner exits). A `NameOwnerChanged` watcher
//! then logs the hand-over and re-requests a name this connection lost or that
//! became free, with no polling.

use futures_util::StreamExt;
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};
use zbus::Connection;

/// Names one service claims together, and how to describe it in logs.
#[derive(Clone, Copy)]
pub(crate) struct NameGroup {
    pub names: &'static [&'static str],
    /// What the names provide, e.g. "screencast portal".
    pub what: &'static str,
}

/// Whether a request left this connection as the owner or in the queue.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Claim {
    Owner,
    Queued,
}

/// Requests `name` without replacing or being replaceable: owner, or queued
/// behind the current owner.
pub(crate) async fn claim(connection: &Connection, name: &str) -> zbus::Result<Claim> {
    // enumflags2 is not a direct dependency: build the empty flag set from the
    // enum's own operators.
    let flags = !RequestNameFlags::AllowReplacement
        & !RequestNameFlags::ReplaceExisting
        & !RequestNameFlags::DoNotQueue;
    match connection.request_name_with_flags(name, flags).await? {
        RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner => Ok(Claim::Owner),
        RequestNameReply::InQueue => Ok(Claim::Queued),
        // Only DoNotQueue produces Exists; treat it as queued defensively.
        RequestNameReply::Exists => Ok(Claim::Queued),
    }
}

/// Claims every name in `group`, then keeps them: logs a hand-over when a
/// queued name arrives and re-requests a name this connection lost or that
/// became free. Runs until the connection closes.
pub(crate) async fn serve(connection: Connection, group: NameGroup) {
    // Subscribe before requesting so no hand-over is missed.
    let watch = async {
        let proxy = DBusProxy::new(&connection).await?;
        proxy.receive_name_owner_changed().await
    }
    .await;
    let mut changes = match watch {
        Ok(stream) => Some(stream),
        Err(err) => {
            tracing::warn!(%err, what = group.what, "Cannot watch D-Bus name owners");
            None
        }
    };
    for name in group.names {
        claim_and_log(&connection, name, group).await;
    }
    let Some(changes) = changes.as_mut() else {
        return;
    };
    while let Some(signal) = changes.next().await {
        let Ok(args) = signal.args() else { continue };
        let Some(name) = group
            .names
            .iter()
            .find(|name| **name == args.name().as_str())
        else {
            continue;
        };
        let Some(own) = connection.unique_name().map(|own| own.as_str()) else {
            continue;
        };
        let new_owner = args.new_owner().as_ref().map(|owner| owner.as_str());
        let old_owner = args.old_owner().as_ref().map(|owner| owner.as_str());
        if new_owner == Some(own) {
            tracing::info!(
                name,
                what = group.what,
                "Acquired D-Bus name; now serving it"
            );
        } else if old_owner == Some(own) {
            tracing::warn!(
                name,
                what = group.what,
                "Lost D-Bus name; queueing to reclaim it"
            );
            reclaim(&connection, name, group).await;
        } else if new_owner.is_none() {
            tracing::info!(name, what = group.what, "D-Bus name is free; claiming it");
            reclaim(&connection, name, group).await;
        }
    }
}

/// Clears zbus's own record of the name (it may still say "owner" after a
/// loss) and requests it again.
async fn reclaim(connection: &Connection, name: &str, group: NameGroup) {
    let _ = connection.release_name(name).await;
    claim_and_log(connection, name, group).await;
}

async fn claim_and_log(connection: &Connection, name: &str, group: NameGroup) {
    match claim(connection, name).await {
        Ok(Claim::Owner) => tracing::info!(name, what = group.what, "Registered D-Bus name"),
        Ok(Claim::Queued) => tracing::warn!(
            name,
            "another TideWM already serves the {} on this bus; it stays with that instance and \
             moves here if the instance exits",
            group.what
        ),
        Err(err) => tracing::warn!(%err, name, what = group.what, "Failed to claim D-Bus name"),
    }
}

#[cfg(test)]
#[path = "dbus_names_tests.rs"]
mod tests;
