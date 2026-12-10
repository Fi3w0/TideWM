# Classic ignores client minimum sizes

Branch `wip/classic-ignore-min`, started at 0.92.73 and merged with the test
line at 0.92.75. Replaces the settle logic of
[classic-min-size-settle](classic-min-size-settle.md) and the Classic parts of
the 0.92.70 minimums ([classic-switch-stall](classic-switch-stall.md)).
Decision by Fi3w0 on 2026-12-10, after the survey in
`docs/research/others-2026-12-10.md`.

## Goal

Crowded Classic workspaces used to reconfigure forever when client minimum
sizes could not all fit. sway, i3 and Hyprland avoid that by ignoring client
minimums on tiled windows. Do the same: every tile gets its fair share, and a
client that draws larger than its tile is clipped to it. Floating windows keep
respecting minimums.

## What changed

- `layout_minimum.rs`: `ClientMinimums::{Honour, Ignore}`. `Ignore` makes every
  leaf's footprint 1x1, so the only floors are a pixel per tile, the gaps and
  the 5 to 95 % split band. `BspLayout::layout`, `resize_splits` and
  `hit_test_split` use `Ignore`. `layout_honouring_client_minimums` (and
  `resize_target_by`) keep `Honour` for Ocean reefs, which share `BspLayout`.
  The bounded `fits_node` search from 0.92.65 is unchanged and still bounded.
- Removed: `layout_min_grow.rs`, its tests, `state/spatial/min_grow.rs`,
  `Layouts::minimum_refusals`, `classic_min_settle_test.rs`.
  `note_tiled_size_refusal` now only logs (trace) a window held at its
  minimum, still never floats it for that, and retiles nothing.
- Clipping: `PlacedWindow::tile` carries the configured tile size
  (`state/tile_clip.rs::classic_tile_size`, Classic only, not floating or
  fullscreen). `frame_size` and `tile_crop` size the border, shadow, rounding
  and the surface crop (`window_surface.rs`) to the tile. Popups are exempt.
  The cut is per axis and holds during animations: an axis where the buffer
  is larger than the tile is never rescaled, it is cropped to the animated
  size, while the other axis scales as for any window. The close-fade
  snapshot carries the same crop (`WindowFrameSnapshot::clip`, applied to
  the damage when drawing). `placement_tile.rs` holds `TileFit`.
- Input: `Tide::tiled_element_under` (via `WindowSpace::element_under_admitted`)
  stops pointer input at the tile edge, only on an axis where the window is
  larger than its tile, so excess content never takes clicks from a
  neighbour and a fitting window keeps input over its shadow and margins.
  Popups still receive input anywhere.
- Crowded tiles: the layout floors a tile at 1x1 and `retile.rs` clamps the
  configure to at least 1x1 (0 would mean "client decides"). A tile with no
  area is never cut to.
- Window capture shows the whole window as the client drew it. A window cut
  to its tile gets no glass layer in that capture (the layer would only cover
  the tile, over a backdrop captured for the tile).
- `retile.rs`: prunes `expected_tiled_size` for windows that left the layout
  and animates from the shown (clipped) rectangle, not the full buffer.

## Verification

Tests in `src/handlers/classic_ignore_min_test.rs`: tiles ignore minimums and
never retile or float the client; oversized content is cut to the tile rect
(frame, crop, hit testing at a neighbour); keyboard resize passes a minimum;
100 windows with big minimums settle in one round, tile shares equal across
minimum sizes; floating windows still honour minimums. `layout_minimum_tests`
checks Classic layouts equal a tree with no declared minimums and that Classic
reads no client minimum.

Gates (this worktree, after merging the test line): archcheck, fmt, clippy
`-D warnings`, 2290 + 130 + 19 + 9 tests passing, release build, default
features check. Nested (winit, scratch config, debug build, trace log): 34 kitty plus one
Dolphin (a Qt client with a real minimum) in Classic took one retile pass per
map (735 `Tiling window` traces for 35 maps plus two switches), Scroll
and back to Classic each re-tiled once (35 traces on the way back, none in the
6 s after), no WARN beyond the usual D-Bus name notices and one Ebb sample
note. Dolphin sat clipped in its small tile without covering neighbours. Native
check is outstanding.

## Behaviour notes for Fi3w0

- A window with a big minimum in a crowded workspace is now cut off at its
  tile edge, as in sway. Its content past the tile is not visible and not
  clickable.
- Pointer and keyboard resizes can shrink a tile below a client's minimum.
- No config option was added or changed (WAVE.md untouched).

## Changelog draft

CHANGELOG.md:
- Classic tiles no longer grow or reshuffle for a window's minimum size: every
  tile gets its fair share, as in sway, i3 and Hyprland.
- A window that wants to be larger than its tile is clipped to the tile, so it
  never covers its neighbours or steals their clicks, also while it moves or
  fades out.
- Capturing or sharing a single window still shows the whole window.
- Crowded workspaces stay calm: no more endless resizing with many windows.
- Floating windows still respect their minimum size.

DEV_CHANGELOG.md:
- Removed the 0.92.73 min-grow settle (`layout_min_grow.rs`,
  `state/spatial/min_grow.rs`, `Layouts::minimum_refusals`,
  `MinimumRefusal`) and the Classic use of client minimums from 0.92.70.
- `layout_minimum.rs` gained `ClientMinimums::{Honour, Ignore}`; Classic
  passes `Ignore` (1x1 leaf footprints), Ocean reefs pass `Honour` through
  `BspLayout::layout_honouring_client_minimums` and `resize_target_by`.
- `PlacedWindow::tile`, `frame_size` and `tile_crop` crop a Classic window's
  surfaces to its configured tile and size its border, shadow and rounding to
  it; `WindowSpace::element_under_admitted` and `Tide::tiled_element_under`
  cut pointer input at the tile edge (popups exempt).
- Cut is per axis in `PlacedWindow::tile_fit` (animations crop the cut axis
  instead of rescaling it); the close snapshot keeps a clip applied to the
  damage in `WindowSnapshotElement::draw`; input admits a fitting axis
  whole; `classic_tile_size` ignores empty tiles and `retile` clamps
  configures to 1x1; window capture drops the tile-sized glass layer for a
  clipped window. `close_snapshot_evictions` moved to
  `window_animation_budget.rs` and `TileFit` to `placement_tile.rs` for the
  archcheck ratchet.
- `note_tiled_size_refusal` keeps never floating a window held at its client
  minimum, and no longer retiles.
- Tests: `classic_ignore_min_test.rs` replaces `classic_min_settle_test.rs`;
  the 100-window fixture with 200x100 and 900x700 minimums settles in one
  round with identical tile shares.
