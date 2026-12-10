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
    "cursor-position",
    "window-rules",
    "layers",
    "hidden-layers",
    "active-mode",
    "keyboard-layouts",
    "layout",
    "devices",
    "diagnostics",
    "version",
    "binds",
    "depth",
    "screencasts",
    "screencast",
    "global-shortcuts",
    "global-shortcut",
    "overview",
    "chooser-schema",
    "chooser-test",
    "eval",
    "pick-window",
    "pick-color",
    "pick-region",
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
    "set-workspace-name",
    "unset-workspace-name",
    "move-workspace-up",
    "move-workspace-down",
    "move-workspace-to-index",
    "hide-layer",
    "show-layer",
    "toggle-layer",
    "spawn",
    "mode",
    "ebb",
    "shader",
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
    "device",
    "output",
    "mode",
    "engine",
    "scroll",
    "ebb",
    "bell",
    "screencast",
    "screencast-choose",
    "overview",
    "region-pick",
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

/// Global flags that precede the command word, as listed in `tidectl --help`.
const GLOBAL_FLAGS: &[&str] = &[
    "--json",
    "-j",
    "--socket",
    "-V",
    "--version",
    "-h",
    "--help",
];

// Each script finds the command as the first word after the leading global
// flags, consuming the value of `--socket`. Subscribe channels are offered
// only after that command is `subscribe`, never because the word happens to
// appear somewhere else (`tidectl spawn subscribe`).

fn bash() -> String {
    format!(
        r#"# bash completion for tidectl
_tidectl() {{
    local cur="${{COMP_WORDS[COMP_CWORD]}}" i=1 cmd=""
    while [[ $i -lt $COMP_CWORD ]]; do
        case "${{COMP_WORDS[i]}}" in
            --socket)
                if [[ $((i + 1)) -eq $COMP_CWORD ]]; then
                    COMPREPLY=($(compgen -f -- "$cur"))
                    return
                fi
                i=$((i + 2))
                continue
                ;;
            -*) ;;
            *)
                cmd="${{COMP_WORDS[i]}}"
                break
                ;;
        esac
        i=$((i + 1))
    done
    if [[ -z $cmd ]]; then
        if [[ $cur == -* ]]; then
            COMPREPLY=($(compgen -W "{flags}" -- "$cur"))
        else
            COMPREPLY=($(compgen -W "{commands}" -- "$cur"))
        fi
    elif [[ $cmd == subscribe ]]; then
        COMPREPLY=($(compgen -W "{events}" -- "$cur"))
    fi
}}
complete -F _tidectl tidectl
"#,
        flags = GLOBAL_FLAGS.join(" "),
        commands = COMMANDS.join(" "),
        events = EVENTS.join(" "),
    )
}

fn zsh() -> String {
    format!(
        r#"#compdef tidectl

_tidectl() {{
    local i=2 cmd=""
    while (( i < CURRENT )); do
        case "$words[i]" in
            --socket)
                if (( i + 1 == CURRENT )); then
                    _files
                    return
                fi
                i=$(( i + 2 ))
                continue
                ;;
            -*) ;;
            *)
                cmd="$words[i]"
                break
                ;;
        esac
        i=$(( i + 1 ))
    done
    if [[ -z $cmd ]]; then
        if [[ $PREFIX == -* ]]; then
            compadd -- {flags}
        else
            compadd -- {commands}
        fi
    elif [[ $cmd == subscribe ]]; then
        compadd -- {events}
    fi
}}

_tidectl "$@"
"#,
        flags = GLOBAL_FLAGS.join(" "),
        commands = COMMANDS.join(" "),
        events = EVENTS.join(" "),
    )
}

fn fish() -> String {
    let mut script = String::from(
        r#"# fish completion for tidectl
function __tidectl_command
    set -l words (commandline -opc)
    set -e words[1]
    set -l skip 0
    for word in $words
        if test $skip -eq 1
            set skip 0
            continue
        end
        switch $word
            case --socket
                set skip 1
            case '-*'
            case '*'
                echo $word
                return 0
        end
    end
    return 1
end
function __tidectl_needs_command
    not __tidectl_command >/dev/null
end
function __tidectl_command_is
    test (__tidectl_command) = $argv[1]
end
complete -c tidectl -f
complete -c tidectl -l json -s j -d 'print the raw JSON response'
complete -c tidectl -l socket -r -F -d 'connect to this socket'
complete -c tidectl -l version -s V -d 'print the version and exit'
complete -c tidectl -l help -s h -d 'show help'
"#,
    );
    for command in COMMANDS {
        script.push_str(&format!(
            "complete -c tidectl -f -n '__tidectl_needs_command' -a '{command}'\n"
        ));
    }
    for event in EVENTS {
        script.push_str(&format!(
            "complete -c tidectl -f -n '__tidectl_command_is subscribe' -a '{event}'\n"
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

    /// Runs `shell` with the script loaded and returns the candidates it
    /// offers for the command line `words`, the last word being the one
    /// under the cursor. `None` when the shell is not installed.
    fn candidates(shell: &str, words: &[&str]) -> Option<Vec<String>> {
        use std::process::Command;
        let text = script(shell).unwrap();
        let output = match shell {
            "bash" => {
                let cword = words.len() - 1;
                let quoted: Vec<String> = words.iter().map(|word| format!("'{word}'")).collect();
                let driver = format!(
                    "eval \"$1\"; COMP_WORDS=({}); COMP_CWORD={cword}; _tidectl; printf '%s\\n' \"${{COMPREPLY[@]}}\"",
                    quoted.join(" ")
                );
                Command::new("bash")
                    .args(["--norc", "--noprofile", "-c", &driver, "_", &text])
                    .output()
                    .ok()?
            }
            "fish" => Command::new("fish")
                .args([
                    "--no-config",
                    "-c",
                    "echo $argv[1] | source; complete -C $argv[2]",
                    &text,
                    &words.join(" "),
                ])
                .output()
                .ok()?,
            _ => return None,
        };
        assert!(
            output.status.success(),
            "{shell}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Some(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .map(|line| line.split('\t').next().unwrap_or("").to_string())
                .filter(|line| !line.is_empty())
                .collect(),
        )
    }

    #[test]
    fn shells_offer_events_only_after_the_subscribe_command() {
        for shell in ["bash", "fish"] {
            let offers = |words: &[&str]| candidates(shell, words);
            let Some(bare) = offers(&["tidectl", "subscribe", "eb"]) else {
                eprintln!("{shell} is not installed, skipping");
                continue;
            };
            assert_eq!(bare, ["ebb"], "{shell}: bare subscribe");
            let flagged = offers(&["tidectl", "-j", "subscribe", "eb"]).unwrap();
            assert_eq!(flagged, ["ebb"], "{shell}: after -j");
            let socket = offers(&["tidectl", "--socket", "s.sock", "subscribe", "eb"]).unwrap();
            assert_eq!(socket, ["ebb"], "{shell}: after --socket <path>");
            // `subscribe` as an argument of another command is not the command.
            let spawned = offers(&["tidectl", "spawn", "subscribe", "eb"]).unwrap();
            assert!(spawned.is_empty(), "{shell}: {spawned:?}");
            // Another command offers no channels at all.
            let other = offers(&["tidectl", "windows", "eb"]).unwrap();
            assert!(other.is_empty(), "{shell}: {other:?}");
        }
    }

    #[test]
    fn shells_offer_commands_in_the_command_position_only() {
        for shell in ["bash", "fish"] {
            let Some(first) = candidates(shell, &["tidectl", "subsc"]) else {
                eprintln!("{shell} is not installed, skipping");
                continue;
            };
            assert_eq!(first, ["subscribe"], "{shell}: first word");
            let after_flag = candidates(shell, &["tidectl", "-j", "subsc"]).unwrap();
            assert_eq!(after_flag, ["subscribe"], "{shell}: after -j");
            let after_socket =
                candidates(shell, &["tidectl", "--socket", "s.sock", "subsc"]).unwrap();
            assert_eq!(after_socket, ["subscribe"], "{shell}: after --socket");
            let later = candidates(shell, &["tidectl", "windows", "subsc"]).unwrap();
            assert!(later.is_empty(), "{shell}: {later:?}");
        }
    }

    #[test]
    fn unknown_shell_has_no_script() {
        assert!(script("powershell").is_none());
    }
}
