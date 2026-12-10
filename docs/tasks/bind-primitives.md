# Bind primitives: release, wheel, locked, cooldown, repeat, focus time

Opened 2026-12-10 (TODO Next #13 and #14). Status: implemented on `wip/bind-primitives`, native test owed.

## Goal

Alt+Tab primitives for external shells and the everyday bind behaviours other compositors
ship: release-only key binds, wheel binds, binds that work on the lock screen (opt-in per
bind), a per-bind cooldown, and key repeat for compositor binds (opt-in per bind only).

## Findings (state before)

- `focus_rank` was in the `windows` query and so already in every `focus-changed` event
  (the event carries a full window snapshot). Missing: a timestamp.
- Hold binds (`:hold`) and pointer-button binds (`:click`/`:drag`/`:release`) were done.
- No key release binds, wheel binds, locked binds, cooldown or repeat existed. A bound key
  never repeated (the client does the repeat for keys it receives, and a swallowed key has none).

## What changed

- Flags after `:` on key combos stack in any order: `:release`, `:locked`, `:repeat`,
  `:cooldown=<ms>` (1..=10000), next to the existing `:hold`. Parsed in
  `config/bind_flags.rs` (`BindFlags` on `Keybind`); clashes (`hold` with the others,
  `release` with `repeat`) warn and skip the bind.
- `:release`: press arms (exact modifiers), release fires, both swallowed. A modifier key as
  trigger (`Alt_L:release`) arms with any other modifiers held (named ones are required) and is never swallowed. This
  is the Alt+Tab commit primitive. Matching in `input/keybind_match.rs`, runtime in
  `input/key_flags.rs`.
- `:locked`: while the session is locked only binds with this flag are matched (press and
  release). Default off. Wheel binds take it too.
- `:repeat`: calloop timer after `input.repeat_delay`, then `1000 / repeat_rate` ms; stops on
  key release, chord modifier release, lock (unless `:locked`), focus loss, reload.
- `:cooldown=<ms>`: pure `input/cooldown.rs`, per bind (table, combo, press or release);
  a refused attempt does not extend it. Not allowed with `:hold`. Not offered on
  pointer-button binds (the action travels through the pointer state machine without bind
  metadata; small follow-up if wanted).
- Wheel binds: `Super+WheelUp|WheelDown|WheelLeft|WheelRight` (`WheelScroll*` alias),
  flags `:locked` and `:cooldown=<ms>`. `config/wheel_bind.rs`, runtime
  `input/wheel_bind.rs` with the pure step accumulator `input/wheel_bind_state.rs`
  (v120 notches, 15 px touchpad notch, stale and direction reset, max 8 steps per event).
  Checked before the built-in Mod+wheel behaviours; top level only; a modifier is required.
- IPC `binds`: every entry has `release`, `locked`, `repeat`, `cooldown_ms`; wheel entries
  have `trigger: "wheel"` and `wheel`. `tidectl binds` spells the flags like the config.
- Windows snapshots (and so `focus-changed`) gain `focus_time_ms`: ms since compositor start
  at which the window last took focus, same ordering as `focus_rank`. Stored in the
  surface's own data map (`state/focus_stamp.rs`), so no pruning.
- Docs: WAVE.md, DOCUMENTATION.md, TECHNICAL_REPORT.md.

## How verified

- Unit: flag parsing and clashes, wheel parsing, release/locked/modifier-trigger matching,
  cooldown, wheel accumulator, `binds` JSON, `tidectl` formatting, `focus_time_ms`.
- Fixture (`handlers/bind_flags_test.rs`, real key and wheel events through
  `process_input_event` and the event loop): release, modifier-first release, modifier
  trigger, cooldown burst, locked on and off, release+locked, repeat start, rate, stop on
  key and modifier release, wheel up/down, no modifier, wheel cooldown, wheel off when locked.
- Nested (throwaway virtual keyboard and pointer client in the scratchpad driving the nested
  TideWM): `Super+F5:release` does nothing on press and switches the workspace on release,
  `Alt_L:release` commits after an Alt+Tab tap, `Super+F6:cooldown=500` triple press fires
  once, `Super+F9:repeat` held 700 ms steps repeatedly and stops on release, wheel binds
  step workspaces, cooldown limits a 3-notch burst to 2 (450 ms gaps), no modifier does
  nothing. `tidectl windows` shows `focus_time_ms`. No new WARN lines.

## Not verified

Native: lock-screen volume keys with `:locked`, repeat feel on real hardware, touchpad wheel
steps. Armed releases are dropped (not fired) when focus or the VT is lost mid-chord, so a
shell showing a switcher should also close on its own focus loss.

## Open questions for Fi3w0

- Key repeat default: today off, `:repeat` opts in. Options: keep per-bind opt-in only
  (niri's `repeat=false` is a per-bind switch that defaults to repeat on), default to repeat
  for actions that make sense held (focus moves, resizes, workspace steps) and off for the
  rest, or a global `input { bind_repeat = true }` plus per-bind off.
- Should a lost release (focus loss while Alt held) fire the armed release bind so a
  shell's switcher always closes? Currently it does not.

## Changelog draft

CHANGELOG.md: Key binds gain `:release` (fire when the key comes up, for Alt+Tab style
switchers), `:locked` (work on the lock screen), `:repeat` and `:cooldown=<ms>`; new wheel
binds (`$mod+WheelUp` and friends); windows report `focus_time_ms`.

DEV_CHANGELOG.md: `config/bind_flags.rs` splits stacked `:` flags into `BindFlags` on
`Keybind`; `input/key_flags.rs` owns armed release binds, the single calloop repeat timer and
the locked press path (`locked_key_press`, which replaces the unconditional forward under a
session lock); `matching_keybind_locked` and `matching_release_bind` extend
`keybind_match.rs` (press matching now skips release binds). `config/wheel_bind.rs` and
`input/wheel_bind*.rs` add wheel binds, hooked into `handle_pointer_axis` ahead of the built-in
Mod+wheel handling. `input/cooldown.rs` is the pure per-bind cooldown. `state/focus_stamp.rs`
stamps focus time in the surface data map. `binds` IPC entries and `tidectl binds` carry the
flags.

## Review fixes

- The key release path now runs hold, `:release`, global-shortcut and helper-key handlers every
  time and intercepts if any asked to (a hold bind beside a `:release` bind left a stale armed
  entry that fired on a later plain press).
- A tap deferred by a hold sibling keeps its `:cooldown`; `:repeat` beside a hold on the same
  chord is dropped with a config warning.
- Modifier-key release triggers ignore extra held modifiers.
