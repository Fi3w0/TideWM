//! Guards DOCUMENTATION.md against a new IPC request or event shipping
//! without a doc entry.
//!
//! The names come from `ipc.rs` itself (`enum Request` and
//! `IpcEvent::event_name`), read as text, so adding a variant there makes
//! these tests fail until the IPC section of the documentation names it.

const DOC: &str = include_str!("../../DOCUMENTATION.md");
const IPC_SOURCE: &str = include_str!("ipc.rs");

/// The IPC section of the documentation, up to the next top-level heading.
fn ipc_section() -> &'static str {
    let start = DOC
        .find("\n## IPC and `tidectl`")
        .expect("DOCUMENTATION.md has an IPC section");
    let rest = &DOC[start + 1..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |end| end + 3);
    &rest[..end]
}

/// `FocusedWindow` becomes `focused-window`, as serde's kebab-case does.
fn kebab(variant: &str) -> String {
    let mut out = String::new();
    for (index, ch) in variant.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if index > 0 {
                out.push('-');
            }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Request names from the variants of `enum Request`.
fn request_names() -> Vec<String> {
    let body = IPC_SOURCE
        .split("\nenum Request {\n")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("ipc.rs declares enum Request");
    body.lines()
        .filter(|line| {
            line.starts_with("    ")
                && !line.starts_with("     ")
                && line
                    .trim_start()
                    .starts_with(|c: char| c.is_ascii_uppercase())
        })
        .map(|line| {
            let name: String = line
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            kebab(&name)
        })
        .collect()
}

/// Event names from the string arms of `IpcEvent::event_name`.
fn event_names() -> Vec<String> {
    let body = IPC_SOURCE
        .split("fn event_name(&self) -> &'static str {")
        .nth(1)
        .and_then(|rest| rest.split("\n    }\n").next())
        .expect("ipc.rs declares IpcEvent::event_name");
    body.lines()
        .filter_map(|line| line.split("=> \"").nth(1))
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_string)
        .collect()
}

#[test]
fn the_name_lists_are_read_from_the_source() {
    let requests = request_names();
    assert!(requests.len() >= 20, "found {requests:?}");
    assert!(requests.iter().any(|name| name == "focused-window"));
    assert!(requests.iter().any(|name| name == "ebb-stats"));
    let events = event_names();
    assert!(events.len() >= 17, "found {events:?}");
    assert!(events.iter().any(|name| name == "window-opened"));
    assert!(events.iter().any(|name| name == "ebb-pressure"));
}

#[test]
fn documentation_names_every_request() {
    let section = ipc_section();
    for name in request_names() {
        let needle = format!("`{name}`");
        assert!(
            section.contains(&needle),
            "the IPC section of DOCUMENTATION.md is missing the request {needle}"
        );
    }
}

#[test]
fn documentation_names_every_event() {
    let section = ipc_section();
    for name in event_names() {
        let needle = format!("`{name}`");
        assert!(
            section.contains(&needle),
            "the IPC section of DOCUMENTATION.md is missing the event {needle}"
        );
    }
}
