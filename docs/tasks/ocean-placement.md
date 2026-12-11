# Ocean placement (0.94 rework, placement part)

Branch `wip/ocean-placement` off `511a316` (0.92.80). No version bump, no changelog edits.

## Goal

Fi3w0's decision of 2026-12-10: a new Ocean window opens beside the focused window or its cluster
at its own size, and nothing else moves. The canvas grows instead of filling with tiles. Reefs stay
available but are opt-in.

## Design

Config: `ocean { placement = beside | reef }`, default `beside`, hot-reloadable (read at map time).

`beside` (`src/tide_core/ocean/place.rs`, pure geometry, no Wayland types):

1. The anchor is the focused window's world rect. If it does not intersect the camera's visible
   rect, or nothing is focused, there is no anchor: the window is centred in the view, and if the
   centre is taken the anchor becomes the window nearest the view centre.
2. The cluster is every window reachable from the anchor through windows within `gaps` of each
   other (breadth-first, ties by y then x, so the input order never matters).
3. Rows (Fi3w0, 2026-12-11): the focused window's right side (top-aligned, then bottom-aligned) is
   taken while the row still fits the view's width (it may be off screen: the camera follows).
   Otherwise a new row starts under the whole cluster, left-aligned with it, `gaps` below its
   lowest window, so windows build a compact grid where he works.
4. Fallbacks when those are blocked: per cluster member, in BFS order, right, below, left, above,
   each top/left-aligned then bottom/right-aligned, a gap away; a fully visible free spot wins,
   else the first free one; then the cluster bounding box edges; then a march to the right past
   the blockers. A candidate is free when it clears every window on that canvas by `gaps`.

Size: what the client already drew; a client with no size gets 50 % of the output width and 60 % of
its height. Clamped by the client's min/max and the window rule, then capped to the visible canvas
(never below the output, never above 16384). Client and rule minimums are honoured only up to
16384 (`window_limits.rs`, applies to every float), so `set_min_size(i32::MAX, ..)` cannot overflow
the world.

Everything else keeps its existing path:

- Dialogs, `rule { float }`, `pin`, `maximize`, `position` and `size` still go through
  `place_initial_floating` (a dialog centres on its parent, other floats on the view). The window
  is already free, so the `toggle_floating` that used to detach it from a reef is skipped.
- `rule { tile = true }` and `pseudo_tile` tile into a reef whatever the default is.
- Camera: `reveal_ocean_window` (unchanged) centres the camera only when the new window is not
  fully visible.
- Independent monitors: only windows of the new window's output and no screen pins count as
  neighbours.
- Classic or Scroll to Ocean migration is untouched (reef islands); a window opened afterwards
  clears every migrated tile.
- Ocean to Classic or Scroll: windows `beside` placed (tracked in `OceanSpace::placed`, cleared
  when a window is tiled or closed, not set for rule/dialog floats) are tiled in reading order on
  the workspace each monitor shows; user floats stay floats. Back in Ocean they are reef tiles
  (existing migration), so nothing overlaps.
- Placement is not re-evaluated when a window grows after map, like any float (documented).

Files: `ocean/place.rs` (algorithm), `ocean/beside.rs` (`OceanSpace::insert_beside`),
`state/ocean_place.rs` (size choice, configure), `config/ocean_placement.rs` (enum),
`ocean/place/geom.rs` (i64 geometry), `window_limits.rs`, hunks in `handlers/xdg_shell.rs`,
`config/spatial.rs`, `ocean.rs`, `state/ocean.rs` (migration).

## Tests

- `ocean/place_tests.rs`: centre on empty canvas, right side top-aligned a gap away, visible spot
  beats an off-screen one, side order right/below/left/above, alignment order, order independence,
  cluster fall-through, anchor out of view, crowded grid, boxed-in march, extreme coordinates,
  negative gap, 200 random scenes with no overlap.
- `handlers/ocean_placement_test.rs` (real protocol, isolated config): 10 windows free, disjoint,
  neighbours untouched, camera follows only when off screen; `placement = reef` and `tile` rule
  still tile; dialog centred on parent; Classic to Ocean migration then new windows with no
  overlap; fullscreen free window through Ocean to Classic.
- Existing tests that assumed reef tiling by default now set `placement = reef`
  (`idle_redraw_test`, `dialog_float_test`, `engine_transition_test`).

## Verification

Automated on the tree merged with 0.92.82 (`f2a6148`): archcheck, fmt, clippy, release build and
`cargo check --locked --all-targets` all exit 0; 2595 tests pass (2435 + 132 + 19 + 9).
Nested (kitty 400x260, winit-0, `gaps = 12`): 12 windows in a 2 x 6 grid, rows left-aligned, none
overlapping (`tidectl windows --json`), no `WARN` in the log. Earlier run: a dialog centred on its
parent. Native: not run.

## Try it nested

```sh
cd ~/Documents/Proyects/TideWM-worktrees/ocean-placement
cargo build --locked
mkdir -p /tmp/tide-place && cat > /tmp/tide-place/config.wave <<'EOF'
engine = ocean
welcome_hint = false
gaps = 12
ocean {
  placement = beside   # change to reef to compare
}
EOF
RUST_LOG=TideWM=trace target/debug/TideWM -c /tmp/tide-place/config.wave
# in another terminal, with the nested WAYLAND_DISPLAY (see the TideWM log):
for i in $(seq 10); do WAYLAND_DISPLAY=<nested> kitty & done
tidectl windows
grim -o winit-0 /tmp/tide-place/shot.png
```

## Open for Fi3w0

- Depth travel and the compass stop at placed windows above or below (`navigate_depth`); left as
  is. Check it on a native session.
- New windows are free windows: `floating_only` borders and shadows, buoyancy and float physics
  apply to them (your decision, kept).
- Smart tiling still snaps a free window released over a tile back into a reef.
- On a view that holds only one window across (kitty at 569 px in a 1100 px view), every row has
  one window, so the grid is a column.
- Four existing test configs, plus the Ocean movement ones after the merge with 0.92.82, pin
  `placement = reef` because they assume tiled windows.

## Changelog draft

CHANGELOG: New Ocean windows now open beside the window you are using, at their own size, instead
of shrinking everything else into tiles. Rows fill to the right until they are as wide as the view,
then a new row starts below, so windows build a grid where you work. The camera follows only when
the new window would be off screen. Switching to Classic or Scroll tiles those windows. Dialogs still open centred on their parent. `ocean { placement = reef }`
brings the old tiling back, and `rule { tile = true }` or `toggle-floating` tile a single window.

DEV_CHANGELOG: `ocean { placement = beside | reef }` (default `beside`, `OceanPlacement`,
`config/ocean_placement.rs`). `map_toplevel` calls `Tide::place_ocean_beside` instead of
`OceanSpace::insert` when `placement = beside` and the rule has no `tile` or `pseudo_tile`.
`OceanSpace::insert_beside` (`ocean/beside.rs`) collects the world rects of the output's windows
(floating and tiled, no screen pins) and asks `place::beside_rect` (pure i64 geometry) for a free
rect; the window goes straight into `floating`/`floating_stack` with its entry output. The
`toggle_floating` in the rule block is skipped for a window that is already free. Four
integration-test configs now pin `placement = reef`. Rows: `place::beside_rect` tries the anchor's right
spot while the row fits `view.w`, then (cluster.left, cluster.bottom + gap). `placed_size` caps the size
to the visible world (>= output, <= 16384); `FloatingSizeConstraints::from_hints` caps minimums at
16384 for all floats. `OceanSpace::placed` marks windows `beside` opened (not rule/dialog floats);
`migrate_ocean_to_classic` tiles them in reading order (`take_placed`). No change to reefs, smart
tiling, Classic to Ocean migration or the camera.
