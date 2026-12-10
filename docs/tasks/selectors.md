# Selectors: `on <criteria>: <action>` (TODO Next 16)

Branch `wip/selectors`, from `test/integration-2026-12-02` at 4270b61 (0.92.73).

## Goal

Fi3w0 picked option B from `docs/tasks/small-dispatchers.md`: a sway-style
scope prefix that runs a window action on windows other than the focused one,
the same string in keybinds, `tidectl` / `tidectl action`, the IPC `action`
and `batch` requests, Wave `action()` in event handlers, and every other place
that takes an action string (pointer, wheel and switch binds).

```
on app=firefox: close-window
on id=42: toggle-floating
on app=kitty title="vim": move-to-workspace:3
on workspace=2 floating: center-window
on app=mpv: focus-window
on focused app=kitty: kill-window
```

References read: sway's criteria (`[app_id="x" title="y"] command`, PCRE
values, `__focused__`, all matches) and niri's `--id` on window actions (one
window, focused by default). TideWM's grammar and code are its own.

## Grammar

```
scoped    := "on" SPACE criteria ":" SPACE* action
criteria  := criterion (SPACE+ criterion)*      all must hold (AND)
criterion := key "=" value | flag | flag "=" bool
```

- The prefix is `on` followed by whitespace. The criteria end at the first
  `:` outside quotes; the rest, trimmed, is an ordinary action string parsed by
  `parse_action`. `on app=kitty:close-window` and `on app=kitty: close-window`
  are the same.
- Values are bare (no whitespace, quote or `:`) or quoted with `"` or `'`.
  Inside quotes a backslash escapes the quote character or a backslash; any
  other backslash stays as written, so regex classes like `\d` need no
  doubling. Both quote kinds exist so the string fits inside a Wave `"..."`
  bind body, a Lua string or a shell argument without escaping:
  `bind $mod+X { "on title='Inbox: Mail': close-window" }`.
- Keys (lowercase, each at most once):

| Criterion | Matches | Same as rule key |
| --- | --- | --- |
| `id=<n>` | the window with that `window_id` (the `windows` query) | |
| `app=<id>` (`app_id=`) | app ID / X11 class, whole string, any case | `app_id` |
| `app_regex=<re>` | app ID against a regex | `app_id_regex` |
| `title=<text>` | title contains the text, any case | `title` |
| `title_regex=<re>` | title against a regex | `title_regex` |
| `tag=<name>` | the window carries the tag (`tag-window`, `add_tag`) | `tag` |
| `pid=<n>` | the client's process id | `pid` |
| `output=<name>` | the window's monitor, connector or `make model serial`, matched like `output { }` (`output_matches_selector`) | `output` |
| `workspace=<n\|name>` | the window's own workspace number, or a `workspace_name` resolved on the window's monitor; never in Ocean | `on_workspace` |
| `focused` | the focused window | |
| `urgent` | carries the urgent mark | `urgent` |
| `floating` / `tiled` | floating, or tiled (`tiled` is `floating=no`) | |
| `xwayland` | an X11 window | `xwayland` |
| `pick=recent\|all` | modifier, not a filter: `recent` acts only on the most recently focused match; `all` (default) on every match | |

- A flag takes an optional `=yes|no|true|false|on|off`: `on app=kitty focused=no: close-window`
  closes every kitty but the focused one.
- Identity criteria build a `WindowRule` and go through the rule matcher
  (`WindowRule::matches`, `matches_tags`), so `app` and `title` behave exactly
  like the rule keys of the same name.
- Bounds: at most 16 criteria, a criterion name or value at most 256 bytes, no control
  characters, regexes compiled with a size limit.

## Which actions take a scope

Each action has a scope kind (`ScopeKind`), decided at parse time:

- **Every match**, in ascending window id order: `close-window`,
  `toggle-floating`, `toggle-fullscreen`, `toggle-windowed-fullscreen`,
  `toggle-maximize` (`toggle-border-fullscreen`), `toggle-pin`,
  `toggle-output-pin`, `toggle-pseudo-tile`, `toggle-float-ambient`,
  `raise-window`, `lower-window`, `tag-window:`, `untag-window:`,
  `move-to-scratchpad[:name]`, `ungroup`, `center-window`,
  `move-to-workspace:`, `move-window-to`, `resize-window-to`, `kill-window`,
  `signal-window`, `set-urgent`, `unset-urgent`, `toggle-urgent` (without an
  id).
- **One window**, the most recently focused match (focus history; never
  focused ones by lowest id): `focus-window` (no id: only valid with a scope)
  and `move-to-workspace-follow:`. Focus and follow can land on one window
  only.
- **No scope**: everything else (workspace, monitor, engine, overview,
  directional and Scroll column actions, spawn, ...). Refused at parse time
  with "`<action>` does not act on a chosen window".

Other parse errors: a nested `on`, an urgency action that already names its
window with `:<id>`, an unknown key, a repeated key, an unclosed quote, a bad
number or regex, no criteria, no `:`.

## Dispatch

- `Action::Scoped(Box<ScopedAction>)` carries the criteria, the inner action
  and the criteria text for messages.
- Window actions are implemented once on a subject surface
  (`Tide::try_subject_action(&surface, &action)`); the unscoped path passes the
  focused window, the scoped path each match. The focused-only entry points
  (`toggle_fullscreen`, `try_window_action`, ...) are thin wrappers.
- Zero matches: IPC error `no window matches <criteria>`; a keybind logs it at
  debug level. When some matches refuse (say `move-window-to` on a tiled
  one), the others still run and IPC answers `<n> of <m> windows refused:
  <first reason>`.
- Engine rules stay in the engine code each action already calls (Ocean
  refusals for workspace and exact-pixel actions included).

## What changed

- `config/window_scope.rs` (new): `WindowScope`, `ScopedAction`, `ScopeKind`,
  `parse_scoped`, `scope_kind`. `parse_action` tries it first and returns
  early (warning with the reason) for an invalid scope; `unparsed_action_error`
  hands IPC the precise reason. `is_typing_key` moved from `actions.rs` to
  `chord.rs` to stay under the `actions.rs` size ratchet.
- `Action::Scoped(Box<ScopedAction>)` and `Action::FocusSubject` (bare
  `focus-window`, only produced after a scope).
- `actions/subject.rs` (new): `try_subject_action(&surface, &action)` is the
  single implementation of every scope-capable window action;
  `run_focused_subject_action` is the plain bind/IPC path (focused window, as
  before); `try_scoped_action` runs a scope (every match or the most recent
  one, one signal per client process, refusal counting).
  `actions/mod.rs` lost its per-action focused-window arms in favour of one
  delegating arm.
- `state/window_scope.rs` (new): `scope_matches` (mapped toplevels, hidden
  workspaces, parked tabs and Depth Deck entries included, id order) and
  `most_recent_of` (focus history).
- Surface threading: `toggle_fullscreen`, `toggle_windowed_fullscreen`,
  `toggle_maximize`, `center_floating_window`, `move_floating_to`,
  `resize_floating_to`, `signal_window_client` (was `signal_focused_client`),
  `change_urgency`, `move_to_workspace_action`, `move_to_workspace_follow_action`
  take the subject surface. `try_window_action` resolves the focused window
  (or an urgency id) and calls `try_window_action_on`.
  `run_move_to_workspace(_follow)` wrappers removed; Ocean's refusal for the
  two workspace moves now lives in `try_subject_action`.
- `ipc.rs`: `run_ipc_action` runs a scoped action through `try_scoped_action`
  after the inner action's `unresolved_action_target` check (unknown workspace
  names, Ocean follow).
- Docs: DOCUMENTATION.md "Window scopes" under Action strings plus two rows in
  the IPC error table; WAVE.md "Window scopes in binds"; TECHNICAL_REPORT.md
  row; `tidectl --help` ACTIONS lines.

Behavior changes for plain actions (no scope): `move-to-workspace` and
`move-to-workspace-follow` from a bind in Ocean log at debug level instead of
warn; `move-window-to`/`resize-window-to` with nothing focused in Ocean now
answer "no focused window" before the Ocean reason; exact-floating messages
say "this one is tiled" instead of "the focused one is tiled". Nothing else
moved.

## How verified

- Unit (`config/window_scope_tests.rs`, 10 tests): criteria fill, colon
  spacing, inner argument syntax, both quote kinds and escapes, regex values,
  focus/follow kinds, every scope-capable action, refusal of workspace/global/
  relative actions, 22 malformed inputs with their messages, bounds (17
  criteria, 257-byte values bare and quoted), the `on` prefix rule, and a Wave
  bind with a quoted scope through the real evaluator.
- Protocol fixture (`handlers/window_scope_test.rs`, 3 tests, two `alpha` and
  one `beta` window plus the fixture's): every-match tagging without moving
  focus, combined criteria, `focused=no`/`focused`, most-recent pick for
  `focus-window` (twice, different histories), `floating`/`tiled`/`urgent`,
  no match over IPC and from the bind path, `1 of 2 windows refused`, single
  refusal keeps the plain reason, `move-to-workspace` by scope without
  following, `workspace=` matching, follow picks one window, Ocean refusals,
  `close-window` sends `xdg_toplevel.close` to exactly the matches.
- tidectl parse test: `tidectl on app=firefox: close-window`, a quoted
  argument and `tidectl action` all reach the compositor as one string.
- Existing groups re-run green: window_dispatch, actions_small, depth_sleep,
  workspace_actions, window_action, action_parse, keybind.
- Nested (winit, scratch config, three `kitty --config NONE --class
  alpha|alpha|beta`, `tidectl` over the nested socket):
  `on app=alpha: toggle-floating` floated both alphas only;
  `on title="beta window": set-urgent` refused while beta was focused and
  worked after focus moved; `action 'on app=alpha focused=no: tag-window:work'`
  ok; `on app=gamma: close-window` -> `no window matches app=gamma`;
  `on app=alpha: workspace:2` -> `workspace:2 does not act on a chosen window,
  so it takes no scope`; `on app=alpha: move-window-to 50 60` ok;
  `on app=alpha: focus-window` focused id 2 (the more recent alpha);
  `on app=alpha tiled: ...` -> no match; `batch` with two scoped actions ok;
  unclosed quote reported; `on app=alpha: kill-window` killed both alpha
  kitty processes and left beta. No WARN in the log beyond the expected
  D-Bus name notices and the parse warnings of the two invalid strings.
- Not verified: keyboard-triggered scoped binds in a live session (the bind
  path is the same `run_action` the fixture test drives), native session.

## Review fixes and Fi3w0's answers (round 2)

Opus review found no regression for plain actions and one real issue; Fi3w0
answered the four open questions.

- Focus: `move_to_workspace` (tiled and floating branches) and
  `move_window_to_output_workspace` (both branches) called
  `refocus_after_hide` assuming the moved window had focus, so a scoped move
  of a window on monitor A took focus from monitor B, or cleared it. They now
  call `refocus_after_moving_away(surface, output)`, which refocuses only when
  `surface` holds keyboard focus. `move-to-scratchpad` goes through the same
  code. Fixture test with focus on the second monitor; it fails without the
  fix.
- A criterion name is capped at 256 bytes, so a 64 KiB unknown key is not
  echoed back.
- `toggle-fullscreen`, `toggle-windowed-fullscreen` and `toggle-maximize` on a
  window that is not shown (hidden workspace, also Scroll's still-mapped
  hidden workspaces, parked tab, deck) or under an exclusive layer are refused
  with a reason instead of answering ok and doing nothing.
- (a) `output=<selector>` added: connector or description via
  `output_matches_selector`; the window's monitor comes from
  `workspace_owner`, else (Ocean) `output_for_window`.
- (b) `pick=recent` added (`pick=all` is the default): an every-match action
  acts only on the most recently focused match.
- (c) No further scope-capable actions.
- (d) Key, pointer and wheel binds with an invalid scope now warn
  `Invalid window scope in keybind "Super+X": <reason>, skipped` on the config
  panel (`window_scope::unparsed_bind_warning`).

## Open questions for Fi3w0

None left from this task.

## Changelog draft

CHANGELOG.md: Window scopes: `on <criteria>: <action>` runs a window action on other windows than the focused one, from binds, `tidectl` and Wave alike, e.g. `on app=firefox: close-window` or `on app=mpv: focus-window`. Criteria: `id`, `app`, `app_regex`, `title`, `title_regex`, `tag`, `pid`, `output`, `workspace`, `focused`, `urgent`, `floating`, `tiled`, `xwayland`; `pick=recent` acts on the most recently used match only.

DEV_CHANGELOG.md: Added `Action::Scoped(Box<ScopedAction>)` and `Action::FocusSubject`, parsed by `config/window_scope.rs` (`parse_scoped`, `scope_kind`, `WindowScope` reusing `WindowRule::matches`/`matches_tags` for identity criteria; values bare or `"`/`'` quoted with `\` escaping only the quote or a backslash; at most 16 criteria, 256-byte values, regexes with a 1 MiB size limit; `unparsed_action_error` returns the scope's reason). Window actions now run once on a subject surface in `actions/subject.rs` (`try_subject_action`, `run_focused_subject_action`, `try_scoped_action`), replacing the per-action `focused_window_surface()` arms in `run_action`; `ScopeKind::Every` runs in window id order, `ScopeKind::One` takes the first match in `focus_history`, signals are sent once per client, and refusals are counted as `<n> of <m> windows refused`. `state/window_scope.rs` matches mapped toplevels (`foreign_toplevel_numeric_ids`, `mapped_toplevel_window`) by id, focus, floating, output (`output_matches_selector`), workspace (`workspace_owner`, names resolved on the window's monitor) and rule facts (`with_rule_facts`); `pick=recent` narrows every-match actions to the first match in `focus_history`. Moving a window away refocuses only when it held focus (`refocus_after_moving_away`), so a scoped move never steals focus from another monitor; fullscreen and maximize toggles refuse windows that are not shown. Bind warnings for an invalid scope carry its reason (`unparsed_bind_warning`). Fullscreen/maximize toggles, `center_floating_window`, `move_floating_to`, `resize_floating_to`, `signal_window_client`, `change_urgency` and the move-to-workspace actions take the surface; `run_ipc_action` runs scoped actions after the inner action's target checks.
