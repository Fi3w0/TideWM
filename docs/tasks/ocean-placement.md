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
3. Candidates, per cluster member in that order: right, below, left, above; each top-aligned (or
   left-aligned) first, then bottom-aligned (or right-aligned). Distance from the member is exactly
   `gaps`. A candidate is free when it clears every window on that canvas by `gaps`.
4. The first free candidate that is fully inside the view wins. Otherwise the first free one
   anywhere (the existing reveal then pans the camera). If the whole cluster is boxed in, the
   bounding box edges are tried, then a march to the right past the blockers.

Size: what the client already drew; a client with no size gets 50 % of the output width and 60 % of
its height. Both are clamped by the client's min/max and the window rule.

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

Files: `ocean/place.rs` (algorithm), `ocean/beside.rs` (`OceanSpace::insert_beside`),
`state/ocean_place.rs` (size choice, configure), `config/ocean_placement.rs` (enum),
hunks in `handlers/xdg_shell.rs`, `config/spatial.rs`, `ocean.rs` (two `mod` lines).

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

Automated: archcheck, fmt, clippy, all tests (2528 pass), release build and `cargo check` green.
Nested (kitty, winit-0, `gaps = 12`): 10 kitty windows each opened free at their own size
(569x401), 581 apart, none overlapping (checked from `tidectl windows --json`), the camera
following the newest; a kdialog opened centred on its parent. No `WARN` in the trace log. Native:
not run.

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

- A focused window that is out of view is ignored as an anchor (the window opens where the camera
  looks). The brief said "beside the focused window"; this is a deliberate reading, one condition
  in `beside_rect`.
- On a typical screen two windows never fit side by side or stacked in view, so every new window
  goes to the right of the last one and the camera pans after it: a single row that grows right.
  Wrapping into a second row, or preferring the side with the most free canvas, is a one-function
  change in `place.rs`; it is your call.
- New windows are now free windows, so `floating_only` borders and shadows, buoyancy and float
  physics apply to them. Check the look on a real session.
- Smart tiling still snaps a free window released over a tile back into a reef.

## Changelog draft

CHANGELOG: New Ocean windows now open beside the window you are using, at their own size, instead
of shrinking everything else into tiles. The canvas grows and the camera follows only when the new
window would be off screen. Dialogs still open centred on their parent. `ocean { placement = reef }`
brings the old tiling back, and `rule { tile = true }` or `toggle-floating` tile a single window.

DEV_CHANGELOG: `ocean { placement = beside | reef }` (default `beside`, `OceanPlacement`,
`config/ocean_placement.rs`). `map_toplevel` calls `Tide::place_ocean_beside` instead of
`OceanSpace::insert` when `placement = beside` and the rule has no `tile` or `pseudo_tile`.
`OceanSpace::insert_beside` (`ocean/beside.rs`) collects the world rects of the output's windows
(floating and tiled, no screen pins) and asks `place::beside_rect` (pure i64 geometry) for a free
rect; the window goes straight into `floating`/`floating_stack` with its entry output. The
`toggle_floating` in the rule block is skipped for a window that is already free. Four
integration-test configs now pin `placement = reef`. No change to reefs, smart tiling, migration or
the camera.
