//! Guards DOCUMENTATION.md against a new IPC request or event shipping
//! without a doc entry.
//!
//! The lists are hand-written because `enum Request` has no runtime
//! reflection and `EventKind::ALL` is private to `ipc`, so this module cannot
//! assert its length. Adding a request or an event therefore means adding its
//! name here and to DOCUMENTATION.md. That is deliberate: the doc is part of
//! the wire surface a shell author reads.

const DOC: &str = include_str!("../../DOCUMENTATION.md");

const REQUESTS: [&str; 24] = [
    "outputs",
    "workspaces",
    "windows",
    "focused-window",
    "focus-window",
    "focus-app",
    "resolve-window",
    "active-mode",
    "focused-output",
    "pointer-output",
    "layers",
    "keyboard-layouts",
    "diagnostics",
    "depth",
    "set-depth",
    "perf",
    "ebb-stats",
    "ebb-run",
    "pick-window",
    "pick-color",
    "action",
    "batch",
    "eval",
    "subscribe",
];

const EVENTS: [&str; 17] = [
    "window-opened",
    "window-closed",
    "window-changed",
    "workspace-changed",
    "focus-changed",
    "urgent-changed",
    "depth-changed",
    "depth-settings-changed",
    "depth-background-changed",
    "ebb-warning",
    "ebb-pressure",
    "config-reloaded",
    "layout-changed",
    "output-changed",
    "mode-changed",
    "engine-changed",
    "scroll-changed",
];

#[test]
fn documentation_names_every_request() {
    for name in REQUESTS {
        let needle = format!("`{name}`");
        assert!(
            DOC.contains(&needle),
            "DOCUMENTATION.md is missing the IPC request {needle}"
        );
    }
}

#[test]
fn documentation_names_every_event() {
    for name in EVENTS {
        let needle = format!("`{name}`");
        assert!(
            DOC.contains(&needle),
            "DOCUMENTATION.md is missing the IPC event {needle}"
        );
    }
}
