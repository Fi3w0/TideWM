# Small dispatchers (TODO Next 15, 16 report, 17)

Branch `wip/dispatchers`, from `test/integration-2026-12-02` at e148f22 (0.92.65).

## Goal

- 15: exact floating move and resize, kill and signal a window's client, set, unset and toggle urgent.
- 17: `focus-monitor-next`, `focus-monitor-previous`, a follow variant of `move-to-workspace`.
- 16: selectors. Report only, nothing built (see below).

Every action is one `Action` parsed by `parse_action`, so keybinds and `tidectl` share the path.

## State found before building

- `center-window`, `focus-workspace-previous` and `focus-window-previous` existed. Nothing else on the list did.
- `urgent` existed as a flag, event and `focus-urgent`, but could only be set by clients (`mark_urgent`).
- There was no monitor history anywhere: `workspace_previous` is per output, `focus_recent` is per window.

## What changed

New actions (full syntax in DOCUMENTATION.md, Window actions list):

| Action | Notes |
| --- | --- |
| `move-window-to:<x>,<y>` / `move-window-to <x> <y>` | Focused floating window, top-left corner in logical px from the owning output's corner. |
| `resize-window-to:<w>x<h>` / `resize-window-to <w> <h>` | Focused floating window, corner kept, size hints and rules still clamp. |
| `kill-window` | SIGKILL to the focused window's client pid. |
| `signal-window[:<sig>]` | SIGTERM default; fixed list TERM KILL INT HUP QUIT USR1 USR2 STOP CONT (names or numbers). |
| `set-urgent` / `unset-urgent` / `toggle-urgent` `[:<id>]` | Window id is the `window_id` the `windows` query reports. |
| `focus-monitor-next` / `focus-monitor-previous` | Cycle physical monitors in screen order, wrapping. |
| `focus-monitor-last` | Back to the previously focused monitor (the history action). |
| `move-to-workspace-follow:<n\|name>` | `move-to-workspace`, then switch and keep the window focused. |

Code layout:

- `config/window_action.rs`: `WindowAction`, `WindowSignal`, `UrgentChange`, parsing, usage errors. One `Action::Window(..)` variant, plus `FocusMonitorStep(MonitorStep)` and `MoveToWorkspaceFollow(WorkspaceRef)`.
- `state/spatial/floating_exact.rs`: move and resize. `floating_owner_output` moved here out of `center_floating_window`, which now uses it.
- `state/window_signal.rs` and `state/peer_process.rs`: client lookup, pid checks and the raw syscalls (`unsafe` with SAFETY comments).
- `state/urgent.rs`: `change_urgency` and `clear_urgent`; the focus code now calls `clear_urgent` instead of its own copy.
- `state/monitor_history.rs`: last two monitors and the screen-order step. Sampled in `reconcile_keyboard_focus`, around `focus_monitor`, and at action time.
- `actions/window.rs`: the dispatcher. `Tide::try_window_action` returns the refusal reason; the keybind path logs it at debug level, IPC returns it as `{ok:false,error}`.
- `ipc_action_targets.rs`: `unresolved_action_target` moved out of `ipc.rs` unchanged (it was the only way to make room under the `ipc.rs` size ratchet), plus the follow variant's name lookup and Ocean refusal. `ipc.rs` got one `Action::Window` arm.

Safety rules for `kill-window` and `signal-window`:

- The target is the process recorded at accept time (`state/peer_process.rs`): a pidfd from `SO_PEERPIDFD` (Linux 6.5), else `pidfd_open` right after accept, stored in `ClientState.peer`. Signals go through `pidfd_send_signal`, so a recycled pid is never hit and a dead process answers "already exited". Plain `kill` is only the fallback for a connection with no recorded peer (in-process test clients, kernels without pidfd). No new crates: raw `libc` calls with SAFETY comments (rustix and nix are only transitive deps).
- `send_signal` itself refuses pid <= 1 and the compositor's own pid, whatever the caller did.
- Refused for X11 windows: they all share the xwayland-satellite client, so signaling it would close every X11 app. Use `close-window` there.
- The whole client process gets the signal, so every window of a multi-window process goes with it.

Refusals (IPC error, keybind logs and does nothing):

- A move or resize uses the size last asked for (the pending configure) rather than the committed one, and neither calls `retile`, which would write the stale committed size back over the new rect. A move straight after a resize in one batch keeps the new size.
- Move and resize: no focused window, tiled, fullscreen or maximized, Ocean, window entirely outside the output after the move. Partly off-screen is allowed.
- Out of range arguments: move values beyond +-100000 and sizes outside 1..=16384 fail to parse and answer with a usage line, not "unknown action".
- Set or toggle urgent on the focused window: focus clears urgency, so it could not last. Name another window with its id.
- `move-to-workspace-follow` in Ocean: "Ocean has no workspaces".

## How verified

- Unit: `config/window_action_tests.rs` (8 tests: every syntax, bounds, no clash with `move-window-to-monitor*`, usage errors, valid as binds).
- State-level on the real-protocol fixture: `handlers/window_dispatch_test.rs` (6 tests: output-relative move with two outputs, refusals, resize, Ocean refusals, own-pid and X11 signal refusals, urgent set/toggle/unset/focus-clears, follow vs plain move, next/previous/last across three monitors) and `state/window_signal.rs` (SIGKILL really reaches a child).
- Nested (debug build, copied minimal config, kitty on the nested socket, `tidectl --socket` via `TIDEWM_SOCKET`): every action driven over IPC, including the refusals, `signal-window:STOP`/`CONT`/`USR1` on a live kitty (process state checked in `/proc`), `kill-window` closing the kitty and its window, `kill-window` refused on an X11 kitty through xwayland-satellite, `move-to-workspace-follow` plus `focus-workspace-previous`. The pidfd change and the review fixes came after this run and are covered by unit and fixture tests only. No unexpected WARN in the log.
- Not verified: keybind-triggered runs (same `Action`, parse covered by tests, no key injection used), a real second monitor (nested has one; covered by the fixture), native.

## Selectors (#16): current state, no code written

Today a window target is one of:

- the focused window (almost every window action: `close-window`, `toggle-floating`, `move-to-scratchpad`, `tag-window`, `move-left`, all the new ones);
- a numeric id: `focus-window:<id>`, `tidectl focus-window`, the new `*-urgent:<id>`, `screencast target <ID> window <WINDOW-ID|focused>`;
- an app id: `focus-app:<app_id>`, `close-app:<app_id>` (acts on every window of the app, or the most recent one);
- a tag: `toggle-tag:<name>` (cycles through windows carrying it);
- the IPC request `resolve-window` with `window_id`, `app_id` or `pid`, which only returns an id.

Workspace targets are `WorkspaceRef` (number or `workspace_name` alias), resolved against the focused output; `workspace-on:<output>:<N>` and `set-workspace-name --workspace <ref>` add an output or a flag in action-specific spellings. Monitors are named by connector or by direction. There is no shared grammar: each action parses its own text.

Option A, one trailing selector argument on window actions: `close-window id=42`, `toggle-floating app=firefox`, `tag-window:work app=kitty`, with keys `id`, `app`, `title`, `tag`, `pid`, `focused` (default). Reuses the existing space-separated spelling and the rule matcher's field names, easy to add to each action's parser, matches Hyprland's `window:` criteria loosely. Cost: every action's parser grows, and "many windows match" needs a rule per action (first, all, or error).

Option B, a prefix that scopes any action: `on app=firefox: close-window` (and `on id=42: toggle-floating`). One parser in `parse_action` strips the prefix and wraps the action as `Action::On(selector, Box<Action>)`; the dispatcher focuses nothing, it temporarily makes the selected window the action's subject. Sway's `[criteria] command` shape. Less code, one grammar for binds, IPC and Lua, but the "subject" has to be threaded through `focused_window_surface()` callers (many), which is the real cost. A `first`/`all` modifier handles multi-match.

Recommendation: B for the grammar, built on a `subject_window()` accessor that the new window actions already use through `focused_window_surface()`; start with id and app selectors only.

## Open questions for Fi3w0

1. `focus-monitor-previous` meaning. Done as niri does it (cycle backwards in screen order), with the history action as a separate `focus-monitor-last`. The TODO wording could also mean "previous = history" (like `focus-workspace-previous`). It is one line in `focus_monitor_step` to swap if you prefer that, with `focus-monitor-last` then redundant.
2. `move-to-workspace-follow` switches instantly (it uses `activate_toplevel`, like `focus-window`) instead of playing the workspace transition. Playing the transition needs a deferred focus after the render loop applies the switch; say if you want that.
3. Ocean refuses `move-window-to` and `resize-window-to`. They could mean "screen pixels through the current camera" (world position = camera origin + pixels / zoom). Not built because that is a new Ocean behavior.
4. `kill-window` and `signal-window` act on the whole client process. Smaller blast radius is impossible over Wayland (no per-window pid); the X11 refusal is the one safeguard beyond pid sanity.

## Changelog draft

CHANGELOG.md: New actions: `move-window-to` and `resize-window-to` place a floating window at exact pixels, `kill-window` and `signal-window` signal a window's own process, `set-urgent`, `unset-urgent` and `toggle-urgent` mark a window urgent by id, `focus-monitor-next`, `focus-monitor-previous` and `focus-monitor-last` step through monitors, and `move-to-workspace-follow` moves a window and follows it. All work from binds and `tidectl`, and over IPC they report why they refused.

DEV_CHANGELOG.md: Signals use a per-connection `PeerProcess` (pidfd from `SO_PEERPIDFD` or `pidfd_open` at accept, `pidfd_send_signal`); `move_to_workspace_follow_action` warps the pointer when the window changes monitor. Added `Action::Window(WindowAction)` (`config/window_action.rs`: move, resize, signal, urgency; `args_of` accepts `name`, `name:args` and `name args`; bounds at parse, usage lines through `unparsed_action_error`), `Action::FocusMonitorStep(MonitorStep)` with a two-name `MonitorHistory` on `Tide` sampled from `reconcile_keyboard_focus` and `focus_monitor`, and `Action::MoveToWorkspaceFollow`. `Tide::try_window_action` is the single implementation: keybinds log a refusal at debug level, `run_ipc_action` returns it as an IPC error. Exact move and resize reuse `apply_floating_placement` (resize does not `retile`, which would overwrite the new rect with the stale committed size) and refuse in Ocean. Signals go through `libc::kill` with the `SO_PEERCRED` pid, refuse pid <= 1, the compositor and the xwayland-satellite client. `clear_urgent` is shared with the focus path, `floating_owner_output` with `center-window`, and `unresolved_action_target` moved from `ipc.rs` to `ipc_action_targets.rs`.
