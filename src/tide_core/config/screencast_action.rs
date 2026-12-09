//! The screencast actions that take an id: `screencast-stop` and
//! `screencast-answer`. Keybinds and IPC parse them the same way.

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

/// Parses `screencast-stop:<id>`, `screencast-stop <id>` and
/// `screencast-answer <id> <response-json>`. Ids are positive.
pub(super) fn parse(action: &str) -> Option<Action> {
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

fn positive_id(text: &str) -> Option<u64> {
    text.trim().parse::<u64>().ok().filter(|id| *id > 0)
}
