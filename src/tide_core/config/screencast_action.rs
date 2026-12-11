//! The screencast actions that take an id: `screencast-stop`,
//! `screencast-target` and `screencast-answer`. Keybinds and IPC parse them
//! the same way.

use super::Action;

/// An answer to an IPC chooser request: the id from the `screencast-choose`
/// event and the response object as JSON text. The text is parsed and
/// validated against the request when it is applied, by the same code that
/// checks a `chooser_cmd` program's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub id: u64,
    pub response: String,
}

/// What `screencast-target` points a live cast at. `None` is the focused
/// window or output, resolved when the action runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetSpec {
    Window(Option<u64>),
    Output(Option<String>),
}

/// `screencast-target <id> window <window-id>|focused` and
/// `screencast-target <id> output <name>|focused`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub id: u64,
    pub spec: TargetSpec,
}

/// Parses `screencast-forget`, `screencast-stop:<id>`, `screencast-stop <id>`,
/// `screencast-target <id> window|output <value>` (also with a colon after
/// the name) and `screencast-answer <id> <response-json>`. Ids are positive.
pub(super) fn parse(action: &str) -> Option<Action> {
    if action == "screencast-forget" {
        return Some(Action::ScreencastForget);
    }
    if let Some(rest) = action.strip_prefix("screencast-target") {
        return parse_target(rest).map(Action::ScreencastTarget);
    }
    if let Some(id) = action
        .strip_prefix("screencast-stop:")
        .or_else(|| action.strip_prefix("screencast-stop "))
    {
        return positive_id(id).map(Action::ScreencastStop);
    }
    let rest = action.strip_prefix("screencast-answer ")?;
    let (id, response) = rest.trim_start().split_once(char::is_whitespace)?;
    let response = response.trim();
    if response.is_empty() {
        return None;
    }
    Some(Action::ScreencastAnswer(Answer {
        id: positive_id(id)?,
        response: response.to_string(),
    }))
}

fn parse_target(rest: &str) -> Option<Target> {
    // `screencast-target:<id> ...` or `screencast-target <id> ...`; anything
    // else is another word that merely starts the same way.
    let rest = rest
        .strip_prefix(':')
        .or_else(|| rest.starts_with(char::is_whitespace).then_some(rest))?
        .trim_start();
    let (id, rest) = rest.split_once(char::is_whitespace)?;
    let (kind, value) = rest.trim_start().split_once(char::is_whitespace)?;
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let focused = value.eq_ignore_ascii_case("focused");
    let spec = match kind.to_ascii_lowercase().as_str() {
        "window" if focused => TargetSpec::Window(None),
        "window" => TargetSpec::Window(Some(positive_id(value)?)),
        "output" if focused => TargetSpec::Output(None),
        "output" => TargetSpec::Output(Some(value.to_string())),
        _ => return None,
    };
    Some(Target {
        id: positive_id(id)?,
        spec,
    })
}

fn positive_id(text: &str) -> Option<u64> {
    text.trim().parse::<u64>().ok().filter(|id| *id > 0)
}

#[cfg(test)]
#[path = "screencast_action_tests.rs"]
mod tests;
