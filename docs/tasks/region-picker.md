# Region picker: `pick-region` and the picker's region button

Opened 2026-12-10 (worktree agent `region-picker`, branch `wip/region-picker`). Status: built,
gates green, checked nested, merged up to the integration line at 0.92.75. Second round (same day):
Fi3w0's four asks on the picker plus the interactive Screenshot portal, below. Native check pending.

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
  fractional scales other than 1.25), a real app through xdg-desktop-portal.

## Round 2 (Fi3w0's decisions, 2026-12-10)

1. Lone monitor: the built-in picker now always opens when the request allows monitors, so the
   region button is reachable with one monitor. Decision to know: when an external chooser
   (`chooser_cmd` or `chooser_ipc`) is configured without `chooser_regions`, a lone monitor is
   still shared at once (as before), because the chooser, not the built-in picker, would be asked.
   A request whose only source is a window or the virtual screen is still shared at once.
2. Touch and pen drag the region like the pointer: down starts, motion stretches, up accepts, a tap
   does not accept. The first contact holds the drag (`DragSource`); a second finger is ignored.
   A pen's motion and tip stay private from clients during a pick (axis, proximity, tip).
   `state/region_pick_contact.rs`, `input/modal.rs` (`modal_touch_motion`, `modal_touch_up`),
   `input/tablet.rs`.
3. The label reads `464 × 288 (580 × 360 px)`: the stream size is `output_capture_rect` of the drag,
   the same function `region_choice` uses, so label and stream agree.
4. `pick-region` action (Wave `bind`, `tidectl action pick-region`, same `Action::PickRegion`).
   Nobody waits, so it answers with events on a new `region-pick` channel: `region-picked` (the
   `pick-region` reply fields) and `region-pick-cancelled` (`{reason}`). Only drags the action
   started send them. 30 s default timeout; one pick at a time (a newer one replaces).
   `RegionPick` now owns the timer for every requester (`RegionRequester::{Ipc, Event, Picker}`).
   Files: `state/region_pick_begin.rs` (starts), `state/region_pick.rs` (runs and ends).
5. Interactive Screenshot portal (Fi3w0's decision, research in `docs/research/others-2026-12-10.md`):
   `interactive=true` runs the region drag, which is the consent; the screenshot is one capture of
   that output cropped to the rectangle, saved in the cache dir as before. Escape, another button,
   timeout, newer pick, hangup or `Request.Close` answer response 1; refusal (locked, picker open)
   or a vanished output answer 2. Non-interactive is unchanged (host or permission-checked only).
   Files: `screencast/screenshot_region.rs` (flow and reply parsing), `screenshot_pick::pick_reply`
   (the socket pair shared with `PickColor`), `screenshot_request.rs` (`PickRegion`,
   `CaptureRegion`, `Shot::crop`), `screenshot_compose::crop`.

## Round 2 verification

- Gates: see the report below; new tests: touch, pen and action-event tests
  (`handlers/pick_region_contact_test.rs`), label text, lone-monitor picker, reply parsing and a
  compositor-side `PickRegion`/`CaptureRegion` test (`screenshot_region_tests.rs`), crop tests.
- Nested over a private `dbus-run-session`, one TideWM in the live session, a kitty client, input by
  `zwlr_virtual_pointer_v1`, a Gio client calling `Screenshot` on the backend name: interactive
  host app drag answers response 0 with a PNG whose pixels are identical to the same rectangle of
  a full screenshot (no dim, no outline); an interactive sandboxed app without
  `permission_store_checked` is now accepted and a right click answers 1; `Request.Close` mid-drag
  answers 1 and frees the pointer (`tidectl pick-region` works right after); non-interactive
  sandboxed unchecked still 2, checked and host 0 with the full 1375x900 picture. No TideWM WARN.
- The size label, nested in nested: `/home/fiw/Documents/Proyects/TideWM-worktrees/region-picker/docs/tasks/region-picker-label-drag.png`
  shows `488 × 328 (610 × 410 px)` at scale 1.25. The interactive crop:
  `.../docs/tasks/screenshot-portal-interactive-crop.png`. Both untracked.
- Not verified: touch and pen on real hardware (only fixture events), Escape through the portal
  (unit-tested path, the nested driver cannot press keys), a Flatpak app, native.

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
- CHANGELOG.md (round 2): The screen share picker always opens when an app asks for a monitor, even
  with one monitor, so "Share part of a screen" is always there. A finger or a pen can drag the
  region too, and its size label shows both sizes (`464 × 288 (580 × 360 px)`). Bind `pick-region`
  to a key (`bind Super+Shift+S { pick-region }`): the result arrives as a `region-picked` or
  `region-pick-cancelled` event for shells and scripts (`tidectl subscribe region-pick`). Screenshot
  requests that ask for an interactive pick (screenshot tools in Flatpak) now show the same drag
  and return the rectangle you pick; Escape cancels.
- DEV_CHANGELOG.md (round 2): `RegionPick` carries `source: DragSource` (`Pointer`, `Touch(slot)`,
  `Pen`) and the timeout token for every requester; `RegionRequester::Event` for the new
  `Action::PickRegion` (`pick-region`), which emits `IpcEvent::RegionPicked` and
  `RegionPickCancelled` on `EventKind::RegionPick` (`region-pick`, in the default subscription).
  `state/region_pick_begin.rs` starts picks (IPC, action, picker), `state/region_pick_contact.rs`
  runs touch and pen contacts, `modal_touch_motion`/`modal_touch_up` and the tablet handlers route
  them (the pen's motion, proximity and tip stop at the pick). `RegionView::stream` and
  `label_text` give the label. `open_screencast_picker` opens the built-in picker for a lone
  monitor unless an external chooser is configured. Screenshot portal: `interactive` runs
  `ScreenshotRequest::PickRegion` (a socket pair into `begin_ipc_region_pick`, shared with `PickColor`
  through `screenshot_pick::pick_reply`), then `CaptureRegion` queues one output frame with a
  `Crop` from `output_capture_rect`, cropped in `screenshot_compose::crop` and written as before;
  the permission gate now applies only to non-interactive requests. The pick parser tests moved to
  `tidectl_parse_tests/picks_tests.rs` for the size limit.
