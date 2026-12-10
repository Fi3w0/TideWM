# Region picker: `pick-region` and the picker's region button

Opened 2026-12-10 (worktree agent `region-picker`, branch `wip/region-picker`). Status: built,
gates green, checked nested. Fi3w0 looks at the nested PNGs before merge; native check pending.

## Goal

Fi3w0's approved design (2026-12-10): a region button in the built-in screencast picker's Screens
tab that hands off to a compositor-drawn crosshair drag. Every output dims, the user drags a
rectangle (clamped to the output where the drag started), a logical size label shows next to it,
Escape or right click cancels. Expose the same drag as a primitive, `pick-region`, for shells and
the Screenshot portal. Choosing a region in the picker yields `ScreencastSource::Region` with
restore tokens like the chooser region path (0.92.71).

## Findings

- `pick-window` and `pick-color` answer on the press. slurp and KDE Spectacle accept a region on
  the button release, which is the natural end of a drag, so the drag accepts on release; Enter
  while dragging accepts too (the keyboard path Fi3w0 named). A click without motion is not a
  region: the overlay stays and the next press starts over (no 0x0 or 1 px regions by accident).
- `pick-window`/`pick-color` are waiting IPC requests, not keybind actions: a keybind has nobody to
  answer. `pick-region` follows them (one request path; a key binds `spawn tidectl pick-region`).
- Screencopy captures (grim) never include the picker or other modal UI, so a plain
  `grim -o winit-0` of a nested TideWM cannot show them. The screenshots below come from a
  TideWM nested inside a nested TideWM: grim captures the outer one, whose only window is the
  inner one showing the picker.
- `screencast/mod.rs`, `source_picker.rs`, `tide_core/ipc.rs`, `tidectl.rs`, `state/init.rs`
  were at their size ratchets; new code went to new files and three moves made room
  (`ipc_pick.rs`, `tidectl_picks/`, `source_picker/tabs.rs`, `IpcState::default`).

## What changed

- `tide_core/region_pick.rs` (new): the drag model. `RegionDrag` keeps both corners in global
  logical coordinates clamped to the start output (edges inclusive, non-finite input falls back),
  and `rect()` gives whole logical pixels output-local. `PickedRegion::to_json`.
- `tide_core/state/region_pick.rs` (new): starts the drag for IPC or for the picker, feeds it
  motion, buttons and keys as a modal, answers the requester. One pick at a time (it replaces and
  is replaced by `pick-window`/`pick-color`), refused while locked or while the screencast picker
  is open (IPC), cancelled by the lock (`cancel_all_picks`), by Escape or any non-left button, by
  the timeout (30 s default, 1..120 s), by an output that goes away or moves, and dropped as soon
  as its IPC client hangs up (checked on motion, buttons and keys). A press consumed by the pick
  never lets its release reach a client.
- Input: `ModalOwner::RegionPick` beats every other modal (the picker hides under it); wheel and
  touch are swallowed; keys are taken before the shortcuts inhibitor, like the pick Escape. The
  crosshair cursor shows on DRM like the other picks.
- `visual/region_overlay.rs` (new): solid-colour dim around a clear hole on every output, outline
  outside the hole, size chip (`320 × 200`) under the bottom-right corner, above it or inside when
  there is no room. Dim and outline are placed on whole physical pixels (no seams at 1.25). The
  chip uses the picker's panel fill, hairline, text colour, font and an 8 px radius.
- `region_picker { dim = 0.55, border_width = 2, border_color = #EDEDED, size_label = true }`
  (new, `config/region_picker.rs`): defaults are the picker's dim and selection ring.
- IPC `{"request":"pick-region","timeout_ms":N}` answers
  `{"output","x","y","width","height","layout_x","layout_y"}`; `tidectl pick-region [--timeout s]`
  prints `OUTPUT X Y W H` and exits 1 on cancel. `ipc_pick.rs` holds the shared reply and
  hang-up check.
- Picker: `ItemKind::Region` button ("Share part of a screen", corner-marks glyph, dashed like the
  virtual screen button; both share one row under the desk and wrap on narrow panels). Pressing it,
  or Share/Enter while it is selected with nothing picked, returns `PickerAction::PickRegion`; the
  compositor runs the drag and hands the answer to `screencast_region_picked`, which builds the
  source with the existing `region_choice` (clamp, restore identity `RestoreTarget::Region`). The
  picker comes back with the button selected, the area outlined on the monitor's live preview,
  and "Share 464 × 288 region" on the primary button. A cancelled drag restores the selection.
  The button shows whenever the request allows monitors, independent of `chooser_regions`.

## How verified

- Gates: archcheck ok, fmt ok, clippy `-D warnings` ok, tests 2284 + 129 + 19 + 9 pass
  (`--test-threads=1`), default-feature `cargo check --all-targets` ok.
- Tests: drag geometry (both directions, clamp at edges and off-output, click is empty,
  non-finite input, reply JSON); config block (defaults, every key, clamps, bad values); picker
  (button placement and count, press asks for the drag, answer shared with the region source,
  cancel restores the selection, Enter until picked); label sizing; IPC and tidectl parsing;
  handler fixture through real input: drag answer, no button or motion reaches the client, click
  then Enter, Escape, right click, replacement, client hang-up frees the pointer, lock refusal and
  cancel, output removal.
- Nested (inner TideWM in an outer TideWM, both on private D-Bus sessions; kitty clients; input by
  a raw `zwlr_virtual_pointer_v1` client): a portal `Start` (monitor + window) showed the picker
  with the button; clicking it hid the picker and dimmed the output; a drag showed the hole,
  outline and chip; the release brought the picker back with the outline and "Share 464 × 288
  region"; Share answered a region stream (`mapping_id tidewm-winit-0-464x288+240+160`, size
  580x360 at 1.25) with a `kind=region` restore token, and that token restored without the
  picker. `tidectl pick-region` answered `winit-0 120 90 490 305`, `--json` the full object, and a
  right click `cancelled` with exit 1. No WARN in the inner log.
- Screenshots for Fi3w0 (outer `grim -o winit-0`):
  `/tmp/claude-1000/s/466256276802/scratchpad/region-picker/01-picker-region-card.png`,
  `02-region-dim.png`, `03-region-drag.png`, `04-picker-region-picked.png` in the same folder.
  The picker-driven drag shot taken before the chip fix showed a cut chip; `03` is from
  `tidectl pick-region` after the fix (same overlay code).
- Not verified: native (DRM crosshair cursor, multi-monitor drag clamping on real outputs,
  fractional scales other than 1.25), a real app through xdg-desktop-portal, touch or pen.

## Open questions for Fi3w0

1. Lone monitor. A request whose only source is one monitor is still shared at once without the
   picker (unchanged), so a one-monitor setup without windows offered never sees the region
   button. Options: (a) keep, (b) open the picker whenever the request allows monitors so the
   region button is reachable, (c) a `screencast { }` switch, default (a).
2. Touch and pen cannot drag a region (they are swallowed). Add a touch drag later?
3. The chip says `464 × 288` in logical pixels; the stream is that times the scale. Show the
   stream size too (`464 × 288 (580 × 360 px)`)?

## Changelog draft

- CHANGELOG.md: The screen share picker has a "Share part of a screen" button: drag a rectangle
  on any monitor and only that area is shared (remembered like other shares). `tidectl
  pick-region` runs the same drag for scripts and shells, and `region_picker { }` sets its dim,
  outline and size label.
- DEV_CHANGELOG.md: New `pick-region` IPC request and `tidectl pick-region`: a compositor-drawn
  drag (`tide_core/region_pick.rs` model, `state/region_pick.rs` modal, `visual/region_overlay.rs`
  drawing) answering `{output,x,y,width,height,layout_x,layout_y}` (logical, output-local plus
  layout corner); release or Enter accepts, Escape/other buttons/timeout cancel; one pick at a
  time with `pick-window`/`pick-color`; refused while locked or while the screencast picker is
  open; `ModalOwner::RegionPick` beats the other modals. Built-in screencast picker gains
  `ItemKind::Region` ("Share part of a screen") that hides the picker, runs the drag and turns
  the answer into `ScreencastSource::Region` through `region_choice` (restore token
  `kind=region`), outlining the area on the monitor preview. New `region_picker { dim,
  border_width, border_color, size_label }`. Moves for the size ratchet: pick replies to
  `tide_core/ipc_pick.rs`, tidectl pick printing to `tidectl_picks/`, picker tab sorting to
  `source_picker/tabs.rs`, `IpcState::default`.
