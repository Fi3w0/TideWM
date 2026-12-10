//! `tidectl --help` text, kept out of `tidectl.rs`.

/// The full `tidectl --help` text.
pub fn help_text() -> String {
    r#"tidectl - control interface for a running TideWM

USAGE:
    tidectl <query>
    tidectl <action>
    tidectl subscribe [event...]

QUERIES:
    outputs             list outputs (name, mode, scale, position, transform, active workspace)
    workspaces          list known workspaces (output, number, active, window count)
    windows             list currently mapped windows
    window-rules <ID>   indexes of the `rule {{ }}` blocks that apply to a window
    focused-window       (alias: focused) the currently focused window, if any
    focused-output      the output keybinds land on (same fields as outputs)
    pointer-output      the output under the mouse, ignoring focus (same fields)
    cursor-position     pointer position in global logical pixels and its output
    layers              layer-shell surfaces (namespace, layer, output; hidden ones are marked)
    hidden-layers       the layer namespaces `hide-layer` is holding out, and on which output
    active-mode         the currently active `mode <name> { }` block, if any
    resolve-window --pid <PID> | --app-id <ID> | --window-id <ID>
                        resolve a notification source; ambiguous matches fail
    keyboard-layouts     current XKB layout (alias: layout; `--json`: current_idx, names, codes)
    devices              list input devices (`--json` includes capabilities and touchpad settings)
    eval <expression>   evaluate a Wave expression on the running session (tidectl eval "tide.workspace")
    version             TideWM version, commit and IPC revision
    binds               every active keybind and pointer bind (mode, combo and action)
    diagnostics         build, backend, engine and config state of the running compositor
    depth                Depth settings, sleeping windows and artwork state
    screencasts         list live screencast sessions (requires the screencast feature)
    global-shortcuts    portal global shortcut sessions, each shortcut's trigger or
                        why it has none (requires the screencast feature)
    overview [open|close|toggle] [rows|spread]
                        the live overview's state; with a word, open, close or toggle it
                        (`rows` or `spread` after open or toggle picks the mode)
    chooser-schema request|response
                        print the JSON Schema of the screencast chooser protocol
    chooser-test [--request FILE] [--timeout S] PROGRAM [ARG...]
                        run a chooser against a sample request and report what TideWM
                        would do with its answer (works without a running compositor)

DEPTH (live overrides; edit depth {} in config.wave to persist):
    tidectl depth set --enabled on --after-ms 300000 --wake click|hover
    tidectl depth set --look dim|desaturate|last-frame|color|image
    tidectl depth set --color 1A2B3C|none --image "/path/to/art.png" --fit cover|contain
    tidectl depth set --image none

STREAMING:
    subscribe [event...]   long-lived: print one JSON line per event
                        ({"event": "...", "data": ...}) until TideWM exits.
                        Channel names: window, workspace, focus, urgent,
                        depth, config, layout, device, output, mode, engine,
                        scroll, ebb, bell, screencast, screencast-choose, overview,
                        region-pick. No names
                        subscribes to all except screencast-choose, which only a named
                        subscription receives. Use --socket to point at a specific compositor.

DIAGNOSTICS:
    doctor              run quick health checks (PASS/WARN/FAIL/SKIP)
    doctor --json       same checks as machine-readable JSON
    pick-window [--timeout <s>]  click a window to print it; Escape cancels
    pick-color [--timeout <s>]   click to print the on-screen pixel color;
                        Escape cancels
    pick-region [--timeout <s>]  drag a rectangle on one output and print
                        `OUTPUT X Y W H` (logical, output-local); Escape cancels
    ebb stats [--json]     show Ebb resource history and warnings
    ebb run [--deep]       queue a safe cache pass
    ebb init [--config <path>] create ebb.wave and add its include
    shader new <name> [--from <preset>] [--config <path>]
                        (experimental) write shaders/<name>.frag next to config.wave
                        and print the shader { } and rule { } blocks to paste;
                        never edits config.wave or overwrites a file
    shader list         list the shader presets `--from` accepts
    perf [--window|-w <s>] sample the compositor's RAM/CPU and render state
                        over a window (default 3s); --json for raw output.
                        No GPU-busy% (not portable); use a vendor tool.
    report [--output|-o <path>]   write a full diagnostic report file (default
                        tidewm-report.txt) for attaching to a GitHub issue;
                        embeds the doctor quick check, stays compact unless
                        problems were detected

SHELL:
    completions bash|zsh|fish  print a shell completion script

ACTIONS:
    Any action a `bind` accepts in config.wave works here too, e.g.:
        spawn:<command>, spawn-terminal,
        close-window, toggle-floating, toggle-fullscreen, toggle-windowed-fullscreen, toggle-pin,
        toggle-scratchpad, move-to-scratchpad, toggle-pseudo-tile,
        toggle-float-ambient, toggle-float-anchor,
        raise-window, lower-window, focus-urgent, focus-floating, focus-tiling, switch-focus-between-floating-and-tiling, reload-config, load-config-file:<path> (or `tidectl load-config <file>`), toggle-keyboard-shortcuts-inhibit, toggle-touchpad, toggle-dpms, power-off-monitors, power-on-monitors,
        cycle-focus, focus-window-previous, focus-left/right/up/down, swap-left/right/up/down,
        group-left/right/up/down, ungroup, cycle-tab-next/prev, quit,
        mode:<name>, exit-mode, layout:bsp, layout:master,
        master-grow, master-shrink, resize-left/right/up/down,
        move-left/right/up/down, center-window, snap:left/right/top/bottom,
        move-window-to:<x>,<y>, resize-window-to:<w>x<h>, kill-window, signal-window[:<signal>],
        set-urgent|unset-urgent|toggle-urgent[:<window-id>],
        focus-monitor-next/previous/last, move-to-workspace-follow:<n|name>,
        consume-or-expel-left/right, consume-into-column, expel-from-column,
        switch-preset-width(-back), set-column-width:<+10%|50%|800>, maximize-column, expand-column, center-column, center-visible-columns, move-column-to-workspace:<n|name>, set-window-height:<+10%|50%|400>, reset-window-height, switch-preset-height(-back),
        focus-column-first/last, focus-column-right-or-first,
        focus-column-left-or-last, focus-window-top/bottom, move-column-first/last, move-column-to-index:<n>, toggle-column-tabbed,
        workspace-down/up (focus-workspace-down/up), focus-workspace-previous,
        snap:top-left/top-right/bottom-left/bottom-right, snap:fullscreen,
        toggle-overview, toggle-overview:rows|spread, overview-open[:rows|spread], overview-close,
        pick-region (drag a rectangle; the result is a region-picked event),
        ocean-overview (Ocean: zoom out to every window and type to find one),
        set-workspace-name <name> (or --workspace <N|name> <name>), unset-workspace-name,
        move-workspace-up/down, move-workspace-to-index <n>,
        hide-layer <namespace> [output], show-layer <namespace> [output],
        toggle-layer <namespace> [output],
        toggle-output-shader[:<name>]

    A scope runs a window action on other windows than the focused one:
        tidectl on app=firefox: close-window
        tidectl 'on title="Inbox: Mail": focus-window'   (quote values with spaces)
    Criteria: id app app_regex title title_regex tag pid output workspace
    focused urgent floating tiled xwayland, and pick=recent for one window;
    see DOCUMENTATION.md.

    A few space-separated shorthands, equivalent to the colon syntax above:
        tidectl engine classic|ocean|scroll  switch the live spatial engine
        tidectl focus-window <ID>          reveal and activate an exact window
        tidectl focus-app <app_id>         reveal the most recently used matching app
        tidectl workspace <N>              same as "workspace:N"
        tidectl workspace-on <output> <N>  same as "workspace-on:<output>:N"
        tidectl move-to-workspace <N>      same as "move-to-workspace:N"
        tidectl swap-workspaces <output>   same as "swap-workspaces:<output>"
        tidectl set-workspace-name [--workspace <N|name>] <name>
                                           rename a workspace for this session (Classic, Scroll)
        tidectl unset-workspace-name [--workspace <N|name>]
                                           clear a workspace name for this session
        tidectl move-workspace-up|down     swap the active workspace with its neighbor
        tidectl move-workspace-to-index <n>  swap the active workspace with workspace n
        tidectl spawn <cmd...>             same as "spawn:<cmd...>"
        tidectl mode <name>                same as "mode:<name>"
        tidectl screencast stop <ID>       same as "screencast-stop:<ID>"
        tidectl screencast forget          same as "screencast-forget": invalidate every saved
                                           restore token so the next share shows the picker
        tidectl screencast target <ID> window <WINDOW-ID|focused>
        tidectl screencast target <ID> output <NAME|focused>
                                           same as "screencast-target <ID> ...": point a live
                                           cast at another window or output, same stream
        tidectl global-shortcut <app>:<id> fire a portal shortcut once (press and release),
                                           same as "global-shortcut:<app>:<id>"
        tidectl screencast answer <ID> <JSON>
                                           same as "screencast-answer <ID> <JSON>": answer a
                                           screencast-choose event (screencast { chooser_ipc })
        tidectl action <string>            explicit passthrough
        tidectl reload                     same as "reload-config"
        tidectl batch <action>...          validate then execute up to 128 actions

FLAGS:
    --json, -j        print the raw JSON response instead of a formatted view;
                      before any command, or after a query (tidectl outputs --json)
    --socket <path>   connect to this socket instead of auto-discovering one;
                      give it before the command: tidectl --socket <path> outputs
    -V, --version     print the tidectl version and exit
    -h, --help        global help, before the command; after a command the
                      flag belongs to that command

By default tidectl uses $TIDEWM_SOCKET if set, otherwise the newest
tidewm-*.sock under $XDG_RUNTIME_DIR.
"#
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::help_text;
    use crate::tidectl_completions;

    #[test]
    fn help_lists_exactly_the_subscribe_events() {
        let help = help_text();
        let (_, after) = help
            .split_once("Channel names:")
            .expect("help names the subscribe events");
        let (names, _) = after
            .split_once(". No names")
            .expect("the event list ends before the default");
        // Compare whole names, so a channel that only appears inside a
        // longer word cannot pass.
        let listed: Vec<&str> = names.split(',').map(str::trim).collect();
        assert_eq!(listed, tidectl_completions::EVENTS);
    }

    #[test]
    fn help_says_global_flags_go_before_the_command() {
        let help = help_text();
        assert!(help.contains("tidectl --socket <path> outputs"));
        assert!(!help.contains("(after it, it is ignored)"));
        assert!(help.contains("global help, before the command"));
        // The text is no longer a format string, so escaped braces must not leak.
        assert!(help.contains("mode <name> { }"));
        assert!(help.contains(r#"({"event": "...", "data": ...})"#));
    }

    #[test]
    fn help_lists_every_subscribe_channel() {
        let help = help_text();
        assert!(help.contains("Channel names: window, workspace, focus, urgent,"));
        assert!(help.contains(
            "screencast-choose, overview,\n                        region-pick. No names"
        ));
        assert!(!help.contains("Event names:"));
        let listed = help
            .split("Channel names:")
            .nth(1)
            .and_then(|rest| rest.split("No names").next())
            .expect("channel list");
        for name in [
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
        ] {
            assert!(listed.contains(name), "{name}");
        }
    }

    #[test]
    fn help_lists_every_query_and_shorthand() {
        let help = help_text();
        for command in [
            "set-workspace-name",
            "unset-workspace-name",
            "move-workspace-up/down",
            "move-workspace-to-index",
            "hide-layer <namespace> [output]",
            "hidden-layers",
        ] {
            assert!(help.contains(command), "{command}");
        }
        assert!(help.contains("current XKB layout (alias: layout;"));
        assert!(help.contains("eval <expression>"));
        assert!(help.contains("tidectl eval \"tide.workspace\""));
        assert!(help.contains("tidectl reload"));
        assert!(help.contains("perf [--window|-w <s>]"));
        assert!(help.contains("report [--output|-o <path>]"));
    }
}
