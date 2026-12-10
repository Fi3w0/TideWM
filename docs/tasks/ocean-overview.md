# Ocean overview (`ocean-overview`)

## Goal

One action, `ocean-overview`, toggles a zoomed-out view of every window on the
Ocean output, live, with type-to-find. Keybinds and `tidectl action` share one
path. Decided by Fi3w0 on 2026-12-10.

## What it does

- Zooms the output's camera out to fit every window (never zooms in; floor 0.05).
- Typing filters by title and app id (case-insensitive, every word must match).
  Misses dim, matches wear the faint border, the best match is selected.
- Arrows move the selection among matches by position. Tab/Shift+Tab cycle.
  Backspace edits. Enter or a left click focuses the window, closes, and frames
  it at the zoom the camera had. Escape or an empty click closes and restores.
- A chip at the top centre shows the query, in the region-picker chip style.
- Modal (`ModalOwner::OceanOverview`): clients get no keys or pointer. Lock and
  region pick beat it. Closes on output removal, engine switch, session lock.
- Ocean only. Other engines get an error naming the engine. Refused with
  `zoom_enabled = false`, under lock, or while a region pick or screencast
  picker is open.
- Animations off means an instant zoom.

## Config

`ocean { overview { dim = 0.6  padding = 64 } }`. Documented in
DOCUMENTATION.md (`ocean { overview { } }`) and WAVE.md.

## File map

- `src/tide_core/ocean_overview/{find,fit,session}.rs`: pure matching, camera fit, session data.
- `src/tide_core/ocean/view_set.rs`: `camera_target`, `set_view`, `windows_on_output` (local camera helper).
- `src/tide_core/state/ocean_overview*.rs`: open/close/pick, key and pointer input, report, chip scene.
- `src/tide_core/state/ocean_placements.rs`: Ocean render placements (extracted from `render.rs`) plus the dim/emphasis marking.
- `src/tide_core/input/modal.rs` (+ `modal_tests.rs`), `input/key_flags.rs`: modal capture and release swallowing.
- `src/visual/ocean_chip.rs`: the query chip.
- `src/tide_core/config/ocean_overview.rs`: the config block.
- Tests: `src/handlers/ocean_overview_test.rs` (12), plus unit tests next to each module.

## IPC

Reuses the `overview` channel and `overview-changed` event with `mode: "ocean"`,
plus `query` and `matches`. `tidectl overview` prints it.

## Verified

- Gates and test counts: see the hand-back report.
- Nested-in-nested (inner TideWM `engine = ocean` inside an outer nested
  TideWM, 10 kitty clients with different titles and app ids, keys sent through
  a `zwp_virtual_keyboard_v1` client, captured with `grim -o winit-0` on the outer):
  open, typed query, arrow, Enter (focus + frame), Escape (camera restored). No WARN in either log.
  Screenshots are under `/tmp/claude-1000/s/192474752595/scratchpad/ov/img/`.
- Not verified: native, touch (no fixture test), gestures during the overview,
  a window mapping while open (does not refit).

## Try it nested

```bash
cp ~/.config/tidewm/config.wave /tmp/ov.wave   # regular-file copy
# remove the `spawn` line, set `engine = ocean`, add: bind Super+F9 { ocean-overview }
RUST_LOG=TideWM=trace target/debug/TideWM -c /tmp/ov.wave
tidectl action ocean-overview     # then type, arrows, Enter or Escape
tidectl overview                  # state: query, matches, selected
```

## Look questions for Fi3w0

- Chip text and position (top centre, "Type to find a window", "(no match)").
- Matches wear the faint Hovered border and the selection the active border.
- Defaults `dim = 0.6`, `padding = 64`.
- No titles under cards (could be added).
- Tab cycling is an addition beyond the brief.
- Zooming below `min_zoom` (floor 0.05) to fit.
- Fullscreen and maximized overrides are ignored while it is open.

## Changelog draft

Ocean gets an overview. Bind `ocean-overview` (or run `tidectl action
ocean-overview`) to zoom out to every window, live, and type to find one by
title or app id: the rest dim, arrows move among matches, Enter focuses and
frames the window, Escape goes back. `ocean { overview { dim padding } }` tunes
it. The `overview-changed` event now covers it with `mode: "ocean"`.
