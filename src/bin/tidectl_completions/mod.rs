//! Shell completion scripts for `tidectl`, built from static tables so no
//! new crate or generated file is needed. `COMMANDS` and `EVENTS` are the
//! single source the tests use to keep the scripts from drifting behind
//! `build_request`, `main` and the server's `EventKind` channels.

/// Every first word `main` or `build_request` treats specially, plus the
/// queries.
pub const COMMANDS: &[&str] = &[
    "outputs",
    "workspaces",
    "windows",
    "focused-window",
    "focused",
    "focused-output",
    "pointer-output",
    "layers",
    "active-mode",
    "keyboard-layouts",
    "layout",
    "diagnostics",
    "depth",
    "eval",
    "pick-window",
    "pick-color",
    "resolve-window",
    "focus-window",
    "focus-app",
    "reload",
    "load-config",
    "batch",
    "action",
    "engine",
    "workspace",
    "workspace-on",
    "move-to-workspace",
    "swap-workspaces",
    "spawn",
    "mode",
    "ebb",
    "perf",
    "subscribe",
    "doctor",
    "report",
    "completions",
    "help",
];

/// Subscribe channels, matching `EventKind::wire_name` in
/// `src/tide_core/ipc.rs`.
pub const EVENTS: &[&str] = &[
    "window",
    "workspace",
    "focus",
    "urgent",
    "depth",
    "config",
    "layout",
    "output",
    "mode",
    "engine",
    "scroll",
    "ebb",
];

/// Completion script for `shell`, or `None` when the shell is unknown.
pub fn script(shell: &str) -> Option<String> {
    match shell {
        "bash" => Some(bash()),
        "zsh" => Some(zsh()),
        "fish" => Some(fish()),
        _ => None,
    }
}

fn bash() -> String {
    format!(
        r#"# bash completion for tidectl
_tidectl() {{
    local cur
    cur="${{COMP_WORDS[COMP_CWORD]}}"
    if [[ $COMP_CWORD -eq 1 ]]; then
        COMPREPLY=($(compgen -W "{commands}" -- "$cur"))
    elif [[ ${{COMP_WORDS[1]}} == subscribe ]]; then
        COMPREPLY=($(compgen -W "{events}" -- "$cur"))
    fi
}}
complete -F _tidectl tidectl
"#,
        commands = COMMANDS.join(" "),
        events = EVENTS.join(" "),
    )
}

fn zsh() -> String {
    format!(
        r#"#compdef tidectl

_tidectl() {{
    case $words[2] in
        subscribe)
            _arguments '1: :({commands})' '*: :({events})'
            ;;
        *)
            _arguments '1: :({commands})'
            ;;
    esac
}}

_tidectl
"#,
        commands = COMMANDS.join(" "),
        events = EVENTS.join(" "),
    )
}

fn fish() -> String {
    let mut script = String::from("# fish completion for tidectl\n");
    for command in COMMANDS {
        script.push_str(&format!(
            "complete -c tidectl -n '__fish_use_subcommand' -a '{command}'\n"
        ));
    }
    for event in EVENTS {
        script.push_str(&format!(
            "complete -c tidectl -n '__fish_seen_subcommand_from subscribe' -a '{event}'\n"
        ));
    }
    script
}

#[cfg(test)]
mod tests {
    use super::{script, COMMANDS, EVENTS};
    use crate::QUERIES;

    #[test]
    fn every_query_is_a_completion_command() {
        for query in QUERIES {
            assert!(COMMANDS.contains(query), "missing query {query}");
        }
    }

    #[test]
    fn every_script_completes_subscribe_and_all_event_words() {
        for shell in ["bash", "zsh", "fish"] {
            let text = script(shell).unwrap_or_else(|| panic!("missing {shell} script"));
            assert!(text.contains("subscribe"), "{shell} lacks subscribe");
            for event in EVENTS {
                assert!(text.contains(event), "{shell} lacks event {event}");
            }
            for command in COMMANDS {
                assert!(text.contains(command), "{shell} lacks command {command}");
            }
            assert!(!text.contains('\r'), "{shell} script has CR");
            assert!(text.ends_with('\n'), "{shell} script has no final newline");
        }
    }

    #[test]
    fn unknown_shell_has_no_script() {
        assert!(script("powershell").is_none());
    }
}
