//! Picking the first installed program out of a candidate list.
//!
//! Shared by Wave's `wave(a, b, c)` builtin, the automatic `terminal`, and
//! spawn error reporting. A candidate is a whole command (`wofi --show
//! drun`); only its program has to be installed. When no candidate is
//! installed the last one is used anyway and remembered here, so pressing a
//! shipped bind for a tool the machine does not have logs once at debug
//! level instead of showing an error card. Same idea as sway's `config.in`
//! (`$term`, `$menu`) and niri's `default-config.kdl`, which ship working
//! binds for common tools; TideWM probes the list instead of naming one.

use std::{
    collections::HashSet,
    path::Path,
    sync::{Mutex, MutexGuard},
};

/// Terminals tried, in order, when `terminal` is not set.
pub(crate) const TERMINALS: &[&str] = &[
    "kitty",
    "alacritty",
    "foot",
    "wezterm",
    "ghostty",
    "konsole",
    "gnome-terminal",
    "xterm",
];

/// Launcher programs the shipped `$mod+D` bind tries, in order. The welcome
/// card uses this to find that bind and name its tool.
pub(crate) const LAUNCHERS: &[&str] = &[
    "fuzzel",
    "wofi",
    "rofi",
    "tofi-drun",
    "bemenu-run",
    "wmenu-run",
];

#[derive(Default)]
struct Registry {
    /// Programs a candidate list fell back to without finding them.
    unresolved: HashSet<String>,
    /// Programs already reported as missing this session.
    reported: HashSet<String>,
}

static REGISTRY: Mutex<Option<Registry>> = Mutex::new(None);

fn registry() -> MutexGuard<'static, Option<Registry>> {
    REGISTRY
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The program of a command: its first whitespace-separated word.
pub(crate) fn program(command: &str) -> Option<&str> {
    command.split_whitespace().next()
}

/// Is `path` (with a `/`) or a `$PATH` entry an executable file?
fn executable_on_path(name: &str) -> bool {
    let check = |p: &Path| {
        p.is_file() && {
            use std::os::unix::fs::PermissionsExt;
            p.metadata()
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false)
        }
    };
    if name.contains('/') {
        return check(Path::new(name));
    }
    let Some(paths) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&paths).any(|dir| check(&dir.join(name)))
}

/// Is this candidate usable? The whole string first (a path with spaces
/// keeps working as before), then the program of a command with arguments.
pub(crate) fn is_installed(candidate: &str) -> bool {
    executable_on_path(candidate)
        || program(candidate).is_some_and(|p| p != candidate && executable_on_path(p))
}

/// The first candidate `installed` accepts, or the last one with `false`
/// when none is. `None` only for an empty list.
pub(crate) fn pick<'a, S: AsRef<str>>(
    candidates: &'a [S],
    installed: impl Fn(&str) -> bool,
) -> Option<(&'a str, bool)> {
    candidates
        .iter()
        .map(AsRef::as_ref)
        .find(|candidate| installed(candidate))
        .map(|candidate| (candidate, true))
        .or_else(|| candidates.last().map(|last| (last.as_ref(), false)))
}

/// [`pick`] against the real `$PATH`, remembering an unresolved fallback.
pub(crate) fn first_installed<S: AsRef<str>>(candidates: &[S]) -> Option<String> {
    let (choice, found) = pick(candidates, is_installed)?;
    if !found {
        note_unresolved(choice);
    }
    Some(choice.to_string())
}

/// The terminal `$mod+Return` opens when `terminal` is unset.
pub(crate) fn detect_terminal() -> String {
    first_installed(TERMINALS).unwrap_or_else(|| "xterm".to_string())
}

/// Remembers that `command` was chosen only because nothing better was
/// installed.
pub(crate) fn note_unresolved(command: &str) {
    if let Some(program) = program(command) {
        registry()
            .get_or_insert_with(Registry::default)
            .unresolved
            .insert(program.to_string());
    }
}

/// For a spawn that failed because its program is missing: `true` when the
/// program came from a candidate list with nothing installed, after logging
/// that once at debug level. The caller then stays quiet.
pub(crate) fn quiet_missing(command: &str) -> bool {
    let Some(program) = program(command) else {
        return false;
    };
    let mut guard = registry();
    let registry = guard.get_or_insert_with(Registry::default);
    if !registry.unresolved.contains(program) {
        return false;
    }
    if registry.reported.insert(program.to_string()) {
        tracing::debug!(
            program,
            "No tool from this bind's list is installed; the bind does nothing"
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_takes_the_first_installed_candidate() {
        let installed = |c: &str| matches!(program(c), Some("foot" | "xterm"));
        assert_eq!(pick(TERMINALS, installed), Some(("foot", true)));

        let launchers = ["fuzzel", "wofi --show drun", "rofi -show drun"];
        let only_rofi = |c: &str| program(c) == Some("rofi");
        assert_eq!(pick(&launchers, only_rofi), Some(("rofi -show drun", true)));
    }

    #[test]
    fn pick_falls_back_to_the_last_candidate_when_nothing_is_installed() {
        assert_eq!(pick(TERMINALS, |_| false), Some(("xterm", false)));
        assert_eq!(pick::<&str>(&[], |_| true), None);
    }

    #[test]
    fn commands_are_checked_by_their_program() {
        assert!(is_installed("sh"));
        assert!(is_installed("sh -c true"));
        assert!(!is_installed("tidewm-no-such-tool --flag"));
    }

    #[test]
    fn missing_fallback_tools_are_quiet_and_others_are_not() {
        let chosen = first_installed(&["tidewm-no-such-tool-a", "tidewm-no-such-tool-b --x"]);
        assert_eq!(chosen.as_deref(), Some("tidewm-no-such-tool-b --x"));
        assert!(quiet_missing("tidewm-no-such-tool-b --x"));
        // Logged once, still quiet on the next press.
        assert!(quiet_missing("tidewm-no-such-tool-b"));
        // A program the user typed by hand still gets the normal error.
        assert!(!quiet_missing("tidewm-no-such-tool-typo"));
    }
}
