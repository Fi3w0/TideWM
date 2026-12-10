# Classic crowded tiles and tidectl region-pick

Branch `wip/classic-fixes` at 0.92.79. Two bugs from the native test of
0.92.78. Decision by Fi3w0 on 2026-12-10: "split the biggest tile".
Follows [classic-ignore-min](classic-ignore-min.md).

## 1. Tiny and overlapping Classic tiles

Since 0.92.77 Classic ignores client minimums, so nothing stopped the default
bsp layout from halving the focused tile for every new window. At 12 to 13
windows the newest tiles were 16x1 px and at 100 windows 2926 tile pairs
overlapped.

Cause of the overlap: a chain of splits (every window splits the previous
one) halves its area each level. Past about 21 levels a child's share rounds
to 0 px (`round(3 * 0.05) = 0`), and `inset` then pins a zero-area child to
a 1x1 tile at its parent's far edge, on top of the sibling. Gaps and borders
were not involved. `split_areas` now never gives a child less than one pixel
while the span holds two (`both_children_visible`).

Fix for the shape: `layout_crowded.rs`.

- `BspLayout::insert_fitted` keeps inserting at the focused tile while both
  halves stay at least `2 * gap + MIN_TILE_SPAN` (64) logical px on the split
  axis. Otherwise it splits the largest tile that still passes that floor,
  and when none does, the largest tile. Ties go to the tile nearest the
  focused one (centre distance), then tree order, so the choice only depends
  on the tree and the area.
- `Layouts::insert` uses it for Classic bsp/floating trees only (not Scroll,
  master or cascade, where tree order is window order). It reads the output's
  tiling area and gap that the last retile stored (`Layouts::note_tiling`,
  pruned for gone outputs), so the ~10 insert call sites did not change.
  Before the first retile it inserts as before.
- Safety net for trees that already are chains (Scroll strip switched to
  Classic): `Layouts::repack_crowded`, called by retile, rebuilds a tree of at
  least 12 windows in window order when some tile has no area. A tree that
  fits is untouched.
- `MIN_TILE_SPAN` is a constant, not a config key.

Normal counts are unchanged: with big tiles the target is the focused one,
checked by `a_tile_big_enough_keeps_the_focused_insertion` (1 to 6 windows,
identical rects to plain `insert`) and the existing layout tests.

## 2. `tidectl subscribe region-pick`

`tidectl_completions::EVENTS` (the list `check_subscribe_events` and the shell
completions use) lacked `region-pick`, added to `EventKind` in 0.92.78. Added
there and in the `subscribe` help text. The new test
`tidectl_event_channels_match_event_kind` (ipc tests) reads the tidectl list
from its source and compares it with `EventKind::ALL`.

## Verification

Gates in this worktree: archcheck 0, fmt 0, clippy `-D warnings` 0, test 0
(2343 + 132 + 19 + 9 passing, 1 ignored), release build 0, default-features
`cargo check --all-targets` 0.

Nested (winit, scratch config, classic, gaps 8, debug build, 1100x720 logical,
kitty clients, overlaps counted from `tidectl windows`):

| windows | overlapping pairs | smallest tile side |
| --- | --- | --- |
| 13 | 0 | 74 |
| 40 | 0 | 74 |
| 70 | 0 | 53 |
| 90 (20 opened under Scroll, then back to Classic) | 0 | 53 |

Captures: `classic-13.png`, `classic-40.png`, `classic-90-after-scroll.png`
in the agent scratchpad. No WARN beyond the D-Bus name notices. Native check
is outstanding.

## Tests

- `layout_crowded_tests.rs`: 13 windows (gaps 0, 8, 20) none below 64 px and
  no overlap; 100 windows no overlap, every tile >= 1x1; the choice is
  deterministic; 1 to 6 windows identical to plain insertion; a full
  workspace still takes a window; a 100-window chain overlaps before repack
  and not after.
- `handlers/classic_crowded_test.rs`: the same through real client maps.

## Behaviour notes for Fi3w0

- Windows beyond what fits above the floor split the largest tile anyway and
  get smaller than the floor; they never overlap. Nested (1100x720 logical,
  gaps 8) the smallest tile side was 74 px at 40 windows and 53 px at 70.
- A Scroll strip with many windows switched to Classic is rebuilt once,
  losing its split ratios.
- No config option or WAVE.md change.

## Changelog draft

CHANGELOG.md:
- Classic no longer shrinks new windows into slivers: when the focused tile
  is too small to split, a new window splits the largest tile instead, so
  a dozen windows form a grid.
- Tiles never overlap, however many windows are open.
- `tidectl subscribe region-pick` works.

DEV_CHANGELOG.md:
- `layout_crowded.rs`: `BspLayout::insert_fitted`, `TilingContext`,
  `MIN_TILE_SPAN`, `Layouts::{note_tiling, retain_tiling, fitted_insertion,
  repack_crowded}`; `Layouts::insert` picks the split target for Classic bsp
  trees from the area and gap of the last retile.
- `split_areas` keeps one pixel per child (`both_children_visible`); the
  zero-area children were the source of the 1x1 overlapping tiles.
- `tidectl_completions::EVENTS` gained `region-pick`; the ipc test
  `tidectl_event_channels_match_event_kind` ties it to `EventKind::ALL`.
