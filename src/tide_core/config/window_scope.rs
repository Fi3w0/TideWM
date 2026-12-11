//! Window scopes: `on <criteria>: <action>` runs a window action on the
//! windows the criteria pick instead of the focused one. One grammar for
//! keybinds, IPC and Wave, because every one of them parses action strings
//! through `parse_action`. Grammar and semantics: `docs/tasks/selectors.md`
//! and DOCUMENTATION.md, Action strings.

use std::collections::HashSet;

use super::{parse_action, parse_workspace_ref, unparsed_action_error, valid_workspace_name};
use super::{Action, WindowAction, WindowMatchFacts, WindowRule, WorkspaceRef};

/// Most criteria one scope may carry. Each one is a distinct key, so a real
/// scope has a handful; the bound only stops pathological input.
pub(crate) const MAX_SCOPE_CRITERIA: usize = 16;
/// Longest criterion value, in bytes.
pub(crate) const MAX_SCOPE_VALUE_BYTES: usize = 256;
/// Compiled-size cap for `app_regex` and `title_regex`, so an action string
/// from IPC cannot make the compositor build a huge automaton.
const REGEX_SIZE_LIMIT: usize = 1 << 20;

const CRITERIA: &str = "id, app, app_regex, title, title_regex, tag, pid, output, workspace, \
     focused, urgent, floating, tiled, xwayland, pick";

/// How a scoped action treats several matching windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
    /// Runs on every match, in ascending window id order.
    Every,
    /// Runs on one match: the most recently focused one, else the lowest id.
    /// For actions that end with one window focused.
    One,
}

/// The criteria of one scope. Every set criterion must hold.
#[derive(Debug, Clone, Default)]
pub struct WindowScope {
    /// `id=`: the `window_id` the `windows` query reports.
    pub id: Option<u64>,
    /// `app`, `app_regex`, `title`, `title_regex`, `tag`, `pid`, `urgent` and
    /// `xwayland`, matched by the window rule matcher so they mean exactly
    /// what the rule keys of the same name mean.
    pub rule: WindowRule,
    /// `workspace=`: the window's own workspace, by number or name.
    pub workspace: Option<WorkspaceRef>,
    /// `output=`: the window's monitor, by connector name or `make model
    /// serial` description, as `output { }` and `workspace_rule { output }`
    /// match monitors.
    pub output: Option<String>,
    pub focused: Option<bool>,
    /// `floating` (`Some(true)`) or `tiled` (`Some(false)`).
    pub floating: Option<bool>,
    /// `pick=recent`: act only on the most recently focused match, even for
    /// an action that otherwise runs on every match. `pick=all` is the default.
    pub pick_recent: bool,
    /// The criteria as written, for messages.
    pub text: String,
}

impl WindowScope {
    /// The identity criteria (everything `rule` holds) against one window.
    /// `id`, `workspace`, `focused` and `floating` need live compositor state
    /// and are checked by the caller.
    pub(crate) fn matches_identity(&self, facts: &WindowMatchFacts<'_>) -> bool {
        if self.rule.has_live_criteria()
            && !self.rule.matches(
                facts.app_id,
                facts.title,
                facts.pid,
                facts.is_xwayland,
                facts.urgent,
            )
        {
            return false;
        }
        !self.rule.has_tag_criteria() || self.rule.matches_tags(facts.tags)
    }
}

/// A window action with the scope that picks its windows.
#[derive(Debug, Clone)]
pub struct ScopedAction {
    pub scope: WindowScope,
    pub kind: ScopeKind,
    pub action: Action,
}

/// `None` when `action` is not scoped (does not start with `on` and
/// whitespace); otherwise the scoped action, or why it is not valid.
pub(crate) fn parse_scoped(action: &str) -> Option<Result<Action, String>> {
    let rest = action.strip_prefix("on")?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    Some(parse_scope_body(rest.trim_start()).map(|scoped| Action::Scoped(Box::new(scoped))))
}

/// How `action` takes a scope, or `None` when it does not act on a chosen
/// window (workspace, monitor, engine and global actions, and actions that
/// move relative to the focused window).
pub(crate) fn scope_kind(action: &Action) -> Option<ScopeKind> {
    match action {
        Action::FocusSubject | Action::MoveToWorkspaceFollow(_) => Some(ScopeKind::One),
        Action::CloseWindow
        | Action::ToggleFloating
        | Action::ToggleFullscreen
        | Action::ToggleWindowedFullscreen
        | Action::ToggleBorderFullscreen
        | Action::TogglePin
        | Action::ToggleOutputPin
        | Action::TogglePseudoTile
        | Action::ToggleFloatAmbient
        | Action::RaiseWindow
        | Action::LowerWindow
        | Action::TagWindow(_)
        | Action::UntagWindow(_)
        | Action::MoveToScratchpad(_)
        | Action::Ungroup
        | Action::CenterWindow
        | Action::MoveToWorkspace(_)
        | Action::Window(_) => Some(ScopeKind::Every),
        _ => None,
    }
}

fn parse_scope_body(body: &str) -> Result<ScopedAction, String> {
    if body.chars().any(char::is_control) {
        return Err("a scope cannot contain control characters".to_string());
    }
    let (pairs, text, inner) = split_criteria(body)?;
    if pairs.is_empty() {
        return Err("a scope needs at least one criterion: on <criteria>: <action>".to_string());
    }
    if pairs.len() > MAX_SCOPE_CRITERIA {
        return Err(format!(
            "a scope takes at most {MAX_SCOPE_CRITERIA} criteria"
        ));
    }
    let mut scope = build_scope(pairs)?;
    scope.text = text.to_string();
    let inner = inner.trim();
    if inner.is_empty() {
        return Err(format!("no action after the scope `on {text}:`"));
    }
    if parse_scoped(inner).is_some() {
        return Err("a scope cannot hold another scope".to_string());
    }
    let action = if inner == "focus-window" {
        Action::FocusSubject
    } else {
        parse_action(inner).ok_or_else(|| unparsed_action_error(inner))?
    };
    if let Action::Window(WindowAction::Urgent {
        window: Some(_), ..
    }) = action
    {
        return Err(format!(
            "{inner} already names its window; drop the id or the scope"
        ));
    }
    let kind = scope_kind(&action)
        .ok_or_else(|| format!("{inner} does not act on a chosen window, so it takes no scope"))?;
    Ok(ScopedAction {
        scope,
        kind,
        action,
    })
}

/// One `key` or `key=value` criterion as written.
type Pair = (String, Option<String>);

/// Splits `body` at the first `:` outside quotes into criteria and the
/// action text. Returns the criteria pairs, the criteria text and the rest.
fn split_criteria(body: &str) -> Result<(Vec<Pair>, &str, &str), String> {
    let mut pairs = Vec::new();
    let mut chars = body.char_indices().peekable();
    loop {
        while chars.next_if(|&(_, c)| c.is_whitespace()).is_some() {}
        let Some(&(start, c)) = chars.peek() else {
            return Err(
                "missing `:` between the scope and the action: on <criteria>: <action>".to_string(),
            );
        };
        if c == ':' {
            return Ok((pairs, body[..start].trim(), &body[start + 1..]));
        }
        let mut key = String::new();
        while let Some((_, c)) =
            chars.next_if(|&(_, c)| !c.is_whitespace() && !matches!(c, '=' | ':' | '"' | '\''))
        {
            key.push(c);
        }
        if key.is_empty() {
            return Err(format!("expected a criterion name, found `{c}`"));
        }
        if key.len() > MAX_SCOPE_VALUE_BYTES {
            return Err(format!(
                "a criterion name is longer than {MAX_SCOPE_VALUE_BYTES} bytes"
            ));
        }
        let value = if chars.next_if(|&(_, c)| c == '=').is_some() {
            Some(read_value(&mut chars, &key)?)
        } else {
            None
        };
        if let Some(&(_, c)) = chars.peek() {
            if !c.is_whitespace() && c != ':' {
                return Err(format!(
                    "unexpected `{c}` after `{key}`; quote values with spaces, quotes or `:`"
                ));
            }
        }
        pairs.push((key, value));
        if pairs.len() > MAX_SCOPE_CRITERIA {
            return Ok((pairs, "", ""));
        }
    }
}

/// A bare value (up to whitespace, `:` or a quote) or a quoted one. Inside
/// quotes, a backslash escapes the quote or a backslash; any other backslash
/// stays, so regex escapes need no doubling.
fn read_value(
    chars: &mut std::iter::Peekable<std::str::CharIndices<'_>>,
    key: &str,
) -> Result<String, String> {
    let mut value = String::new();
    if let Some((_, quote)) = chars.next_if(|&(_, c)| matches!(c, '"' | '\'')) {
        loop {
            match chars.next() {
                None => return Err(format!("unclosed quote in the value of `{key}`")),
                Some((_, c)) if c == quote => break,
                Some((_, '\\')) => match chars.next_if(|&(_, c)| c == quote || c == '\\') {
                    Some((_, escaped)) => value.push(escaped),
                    None => value.push('\\'),
                },
                Some((_, c)) => value.push(c),
            }
            if value.len() > MAX_SCOPE_VALUE_BYTES {
                return Err(too_long(key));
            }
        }
    } else {
        while let Some((_, c)) =
            chars.next_if(|&(_, c)| !c.is_whitespace() && !matches!(c, ':' | '"' | '\''))
        {
            value.push(c);
        }
    }
    if value.is_empty() {
        return Err(format!("`{key}` needs a value"));
    }
    if value.len() > MAX_SCOPE_VALUE_BYTES {
        return Err(too_long(key));
    }
    Ok(value)
}

fn too_long(key: &str) -> String {
    format!("the value of `{key}` is longer than {MAX_SCOPE_VALUE_BYTES} bytes")
}

fn build_scope(pairs: Vec<Pair>) -> Result<WindowScope, String> {
    let mut scope = WindowScope::default();
    let mut seen = HashSet::new();
    for (key, value) in pairs {
        // Aliases share one slot, so `app=a app_id=b` is a repeat too.
        let slot = match key.as_str() {
            "app_id" => "app",
            "tiled" => "floating",
            other => other,
        };
        if !seen.insert(slot.to_string()) {
            return Err(format!("`{slot}` appears twice in the scope"));
        }
        let needs = |value: Option<String>| {
            value.ok_or_else(|| format!("`{key}` needs a value: {key}=<value>"))
        };
        match key.as_str() {
            "id" => {
                let text = needs(value)?;
                scope.id = Some(
                    text.parse::<u64>()
                        .ok()
                        .filter(|id| *id > 0)
                        .ok_or_else(|| format!("`id` needs a positive window id, not `{text}`"))?,
                );
            }
            "app" | "app_id" => scope.rule.app_id = Some(needs(value)?),
            "title" => scope.rule.title = Some(needs(value)?),
            "app_regex" => scope.rule.app_id_regex = Some(regex(&key, &needs(value)?)?),
            "title_regex" => scope.rule.title_regex = Some(regex(&key, &needs(value)?)?),
            "tag" => scope.rule.tag = vec![needs(value)?],
            "pid" => {
                let text = needs(value)?;
                scope.rule.pid = Some(
                    text.parse::<i32>()
                        .ok()
                        .filter(|pid| *pid > 0)
                        .ok_or_else(|| {
                            format!("`pid` needs a positive process id, not `{text}`")
                        })?,
                );
            }
            "workspace" => {
                let text = needs(value)?;
                let workspace = parse_workspace_ref(&text);
                if let WorkspaceRef::Name(name) = &workspace {
                    if !valid_workspace_name(name) {
                        return Err(format!("`{name}` is not a valid workspace name"));
                    }
                }
                scope.workspace = Some(workspace);
            }
            "output" => scope.output = Some(needs(value)?),
            "pick" => {
                scope.pick_recent = match needs(value)?.as_str() {
                    "recent" => true,
                    "all" => false,
                    other => return Err(format!("`pick` takes recent or all, not `{other}`")),
                }
            }
            "focused" => scope.focused = Some(flag(&key, value)?),
            "urgent" => scope.rule.urgent = Some(flag(&key, value)?),
            "floating" => scope.floating = Some(flag(&key, value)?),
            "tiled" => scope.floating = Some(!flag(&key, value)?),
            "xwayland" => scope.rule.is_xwayland = Some(flag(&key, value)?),
            _ => {
                return Err(format!(
                    "unknown scope criterion `{key}` (one of {CRITERIA})"
                ))
            }
        }
    }
    Ok(scope)
}

fn flag(key: &str, value: Option<String>) -> Result<bool, String> {
    match value.as_deref() {
        None => Ok(true),
        Some(text) => match text.to_ascii_lowercase().as_str() {
            "yes" | "true" | "on" => Ok(true),
            "no" | "false" | "off" => Ok(false),
            _ => Err(format!("`{key}` takes yes or no, not `{text}`")),
        },
    }
}

fn regex(key: &str, pattern: &str) -> Result<regex::Regex, String> {
    regex::RegexBuilder::new(pattern)
        .size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|err| format!("invalid `{key}`: {err}"))
}

/// Config warning for a bind whose action did not parse: the scope's own
/// reason for an invalid scope, else the usual unknown-action line. `kind`
/// is `keybind`, `pointer bind` or `wheel bind`.
pub(super) fn unparsed_bind_warning(kind: &str, action: &str, combo: &str) -> String {
    match parse_scoped(action) {
        Some(Err(reason)) => {
            format!("Invalid window scope in {kind} \"{combo}\": {reason}, skipped")
        }
        _ => format!("Unknown action \"{action}\" for {kind} \"{combo}\", skipped"),
    }
}
