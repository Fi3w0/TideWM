//! The restore-token epoch behind `screencast-forget`.
//!
//! Restore tokens are stateless and stored by `xdg-desktop-portal`, so TideWM
//! cannot delete them. Instead every token carries the epoch it was issued in
//! and a token from an older epoch is ignored. `screencast-forget` bumps the
//! epoch, which makes every app show the picker again on its next restore.
//! The epoch lives in a small state file so a forget survives a relog.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Once;

static EPOCH: AtomicU64 = AtomicU64::new(0);
static LOADED: Once = Once::new();

const FILE_NAME: &str = "screencast-restore-epoch";

/// The epoch new tokens are issued in and old tokens must match.
pub(crate) fn current() -> u64 {
    #[cfg(not(test))]
    LOADED.call_once(|| {
        if let Some(path) = state_path() {
            EPOCH.fetch_max(read_epoch(&path), Ordering::SeqCst);
        }
    });
    #[cfg(test)]
    LOADED.call_once(|| {});
    EPOCH.load(Ordering::SeqCst)
}

/// Invalidates every restore token issued so far and returns the new epoch.
/// The bump always takes effect in memory; an `Err` only means the state file
/// could not be written, so the forget would not survive a relog.
pub(crate) fn forget() -> Result<u64, String> {
    let before = current();
    let next = before.saturating_add(1);
    EPOCH.fetch_max(next, Ordering::SeqCst);
    #[cfg(not(test))]
    {
        let path = state_path().ok_or("no state directory (XDG_STATE_HOME and HOME unset)")?;
        write_epoch(&path, next).map_err(|err| format!("{}: {err}", path.display()))?;
    }
    Ok(next)
}

#[cfg(not(test))]
fn state_path() -> Option<PathBuf> {
    state_path_from(std::env::var_os("XDG_STATE_HOME"), std::env::var_os("HOME"))
}

/// `$XDG_STATE_HOME/tidewm/<file>`, else `$HOME/.local/state/tidewm/<file>`;
/// relative values are ignored.
pub(crate) fn state_path_from(
    state_home: Option<OsString>,
    home: Option<OsString>,
) -> Option<PathBuf> {
    if let Some(state_home) = state_home.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(state_home);
        if path.is_absolute() {
            return Some(path.join("tidewm").join(FILE_NAME));
        }
    }
    if let Some(home) = home.filter(|value| !value.is_empty()) {
        let path = PathBuf::from(home);
        if path.is_absolute() {
            return Some(path.join(".local/state/tidewm").join(FILE_NAME));
        }
    }
    None
}

/// Reads the epoch from `path`; a missing or garbled file is epoch 0.
pub(crate) fn read_epoch(path: &Path) -> u64 {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// Writes `epoch` to `path` through a temporary file and a rename, so a crash
/// never leaves a half-written file.
pub(crate) fn write_epoch(path: &Path, epoch: u64) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, format!("{epoch}\n"))?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
#[path = "restore_epoch_tests.rs"]
mod tests;
