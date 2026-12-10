//! Window dispatchers that take an argument: exact floating move and resize,
//! signaling a window's client, and urgency. Keybinds and IPC parse the same
//! strings, `name:args` or `name args` (so `tidectl move-window-to 100 50`
//! works without quoting).

use super::Action;

/// Largest absolute `move-window-to` coordinate. Far beyond any real output,
/// small enough that adding an output origin never overflows `i32`.
pub(crate) const MAX_MOVE_COORD: i32 = 100_000;
/// Largest `resize-window-to` width or height, in logical pixels.
pub(crate) const MAX_RESIZE_SIDE: i32 = 16_384;

/// Signals a window's client may be sent. A fixed list: arbitrary numbers
/// would let a bind or a script reach things no window action should.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSignal {
    Term,
    Kill,
    Int,
    Hup,
    Quit,
    Usr1,
    Usr2,
    Stop,
    Cont,
}

impl WindowSignal {
    const NAMES: [(&'static str, WindowSignal); 9] = [
        ("TERM", WindowSignal::Term),
        ("KILL", WindowSignal::Kill),
        ("INT", WindowSignal::Int),
        ("HUP", WindowSignal::Hup),
        ("QUIT", WindowSignal::Quit),
        ("USR1", WindowSignal::Usr1),
        ("USR2", WindowSignal::Usr2),
        ("STOP", WindowSignal::Stop),
        ("CONT", WindowSignal::Cont),
    ];

    /// `TERM`, `SIGTERM` or `term` (any case); a number is accepted when it
    /// is one of the allowed signals' numbers on this platform.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let upper = text.to_ascii_uppercase();
        let name = upper.strip_prefix("SIG").unwrap_or(&upper);
        if let Some((_, signal)) = Self::NAMES.iter().find(|(n, _)| *n == name) {
            return Some(*signal);
        }
        let number: i32 = text.parse().ok()?;
        Self::NAMES
            .iter()
            .map(|(_, signal)| *signal)
            .find(|signal| signal.number() == number)
    }

    pub(crate) fn number(self) -> i32 {
        match self {
            Self::Term => libc::SIGTERM,
            Self::Kill => libc::SIGKILL,
            Self::Int => libc::SIGINT,
            Self::Hup => libc::SIGHUP,
            Self::Quit => libc::SIGQUIT,
            Self::Usr1 => libc::SIGUSR1,
            Self::Usr2 => libc::SIGUSR2,
            Self::Stop => libc::SIGSTOP,
            Self::Cont => libc::SIGCONT,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(_, signal)| *signal == self)
            .map_or("?", |(name, _)| name)
    }
}

/// What `set-urgent`, `unset-urgent` and `toggle-urgent` do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UrgentChange {
    Set,
    Unset,
    Toggle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowAction {
    /// `move-window-to:<x>,<y>`: the focused floating window's top-left
    /// corner, in logical pixels from its output's top-left corner.
    MoveTo { x: i32, y: i32 },
    /// `resize-window-to:<w>x<h>`: the focused floating window's size in
    /// logical pixels, top-left corner kept.
    ResizeTo { width: i32, height: i32 },
    /// `kill-window` (SIGKILL) and `signal-window[:<signal>]` (SIGTERM
    /// default): signal the focused window's own client process.
    Signal(WindowSignal),
    /// `set-urgent[:<id>]`, `unset-urgent[:<id>]`, `toggle-urgent[:<id>]`:
    /// the window with that numeric id (the one `focus-window` takes), or the
    /// focused window when omitted.
    Urgent {
        change: UrgentChange,
        window: Option<u64>,
    },
}

/// The text after `name`, when `action` is exactly `name`, `name:args` or
/// `name args`. `None` for a different action that merely starts with `name`
/// (`move-window-to-monitor-left` is not `move-window-to`).
fn args_of<'a>(action: &'a str, name: &str) -> Option<&'a str> {
    let rest = action.strip_prefix(name)?;
    match rest.chars().next() {
        None => Some(""),
        Some(':') | Some(' ') => Some(rest[1..].trim()),
        Some(_) => None,
    }
}

/// Two integers separated by commas, spaces or `separator` (`x` for sizes).
fn two_numbers(args: &str, separator: Option<char>) -> Option<(i32, i32)> {
    let mut parts = args
        .split(|c: char| c == ',' || c.is_whitespace() || Some(c.to_ascii_lowercase()) == separator)
        .filter(|part| !part.is_empty());
    let first = parts.next()?.parse().ok()?;
    let second = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((first, second))
}

pub(super) fn parse(action: &str) -> Option<Action> {
    if action.chars().any(char::is_control) {
        return None;
    }
    parse_window_action(action).map(Action::Window)
}

fn parse_window_action(action: &str) -> Option<WindowAction> {
    if let Some(args) = args_of(action, "move-window-to") {
        let (x, y) = two_numbers(args, None)?;
        let range = -MAX_MOVE_COORD..=MAX_MOVE_COORD;
        return (range.contains(&x) && range.contains(&y)).then_some(WindowAction::MoveTo { x, y });
    }
    if let Some(args) = args_of(action, "resize-window-to") {
        let (width, height) = two_numbers(args, Some('x'))?;
        let range = 1..=MAX_RESIZE_SIDE;
        return (range.contains(&width) && range.contains(&height))
            .then_some(WindowAction::ResizeTo { width, height });
    }
    if action == "kill-window" {
        return Some(WindowAction::Signal(WindowSignal::Kill));
    }
    if let Some(args) = args_of(action, "signal-window") {
        return if args.is_empty() {
            Some(WindowAction::Signal(WindowSignal::Term))
        } else {
            WindowSignal::parse(args).map(WindowAction::Signal)
        };
    }
    for (name, change) in [
        ("set-urgent", UrgentChange::Set),
        ("unset-urgent", UrgentChange::Unset),
        ("toggle-urgent", UrgentChange::Toggle),
    ] {
        let Some(args) = args_of(action, name) else {
            continue;
        };
        let window = if args.is_empty() {
            None
        } else {
            Some(args.parse::<u64>().ok().filter(|id| *id > 0)?)
        };
        return Some(WindowAction::Urgent { change, window });
    }
    None
}

/// IPC usage line for a recognized action name whose arguments did not parse,
/// so the caller learns what to fix instead of "unknown action".
pub(crate) fn usage_error(action: &str) -> Option<String> {
    let usage = |name: &str, text: &str| args_of(action, name).map(|_| text.to_string());
    usage(
        "move-window-to",
        &format!("usage: move-window-to <x>,<y> (logical pixels from the output's top-left corner, each within +-{MAX_MOVE_COORD})"),
    )
    .or_else(|| {
        usage(
            "resize-window-to",
            &format!("usage: resize-window-to <width>x<height> (logical pixels, each 1..={MAX_RESIZE_SIDE})"),
        )
    })
    .or_else(|| {
        usage(
            "signal-window",
            "usage: signal-window [TERM|KILL|INT|HUP|QUIT|USR1|USR2|STOP|CONT]",
        )
    })
    .or_else(|| {
        ["set-urgent", "unset-urgent", "toggle-urgent"]
            .iter()
            .find_map(|name| usage(name, "usage: set-urgent|unset-urgent|toggle-urgent [window-id]"))
    })
}
