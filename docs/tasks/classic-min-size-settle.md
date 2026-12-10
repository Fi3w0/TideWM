# Classic settles with crowded client minimums

Branch `wip/classic-settle` from the test line at dbffc87 (0.92.70). Follow-up
to [classic-switch-stall](classic-switch-stall.md).

## Goal

1. Classic never settled when tiled clients declared XDG minimum sizes that
   could not all fit: 92 to 96 of 100 fixture windows were reconfigured every
   round. Make it converge without changing layouts when minimums fit.
2. Review hardening on `layout_minimum.rs`.

## Findings

- A client whose tile is smaller than its minimum renders at its minimum.
  `note_tiled_size_refusal` then grew the nearest split by the difference
  and retiled. When minimums cannot all fit, that grow pushes a neighbour
  under its own minimum, the neighbour does the same, and the loop never
  ends. It also happened with six 300x200 windows in 1200x900 (96 rounds in
  the fixture), not only with 100 windows.
- The grow was also slow where it was needed. The layout already clamps a
  split so each side gets its minimum footprint, but before the gap inset, so
  a minimum-bound tile always comes out 2 x gap short. The grow moved the
  stored ratio, which sits inside that clamp, so it took several refusals
  before anything changed on screen.
- References: sway does not re-lay out on an oversized tiled commit; it
  clips the surface to the container (`handle_commit` in
  `desktop/xdg_shell.c`, `view_center_and_clip_surface` in `tree/view.c`).
  niri's tile reads the client minimum (`min_size_nonfullscreen` in
  `layout/tile.rs`); how its columns resolve unsatisfiable minimums was not
  confirmed (column.rs could not be fetched).

## What changed

- `layout_min_grow.rs` (new): `Layouts::grow_for_client_minimum` replaces
  `Layouts::resize_target_by`. It grows from the ratio the layout actually
  uses (the clamped one), and keeps the grow only when the workspace's total
  squared shortfall below client minimums goes down; otherwise it restores
  the ratio. The shortfall is a non-negative integer, so grows always end.
  Squaring stops a grow that helps one tile by crushing a neighbour (the
  six-window case would otherwise leave one tile 1 px wide).
  `Layouts::tile_nearer_minimum` reports when a plain retile would bring the
  tile closer to its minimum than the size it was promised (a client raised
  its minimum after layout).
- `state/spatial/min_grow.rs` (new): `Tide::make_room_for_client_minimum`
  does the lookup, the grows and the retile; `note_tiled_size_refusal` in
  `xdg_shell.rs` calls it (xdg_shell.rs shrank by 31 lines).
- `layout_minimum.rs`: `Minimums<'tree>` borrows its tree through
  `PhantomData`, so it cannot outlive the pass. A memo miss on a memoized
  pass is a `debug_assert!`; release builds still fall back to the walk.
  Skipped the optional cheaper hasher or Vec: at 0.5 ms for a 100-window
  switch in release it did not look worth a custom hasher.
- Ocean keyboard resize still uses `BspLayout::resize_target_by` unchanged.

## How verified

- Golden comparison (one-off): the 48,415 layout, resize-split and hit-test
  answers from the pre-memo code are byte-identical on this branch. The pure
  layout is untouched; only the refusal response changed.
- Settled sizes, old vs new code, with fixture clients that render at their
  minimum every frame (1200x900, gap 8):

  | Minimums | Old rounds | New rounds | Notes |
  | --- | --- | --- | --- |
  | none + 700x1 | 1 | 1 | old tile 696 (still short), new 700 |
  | 6 x 300x200 | 96 | 0 | old crushed one tile to 1 px; new keeps the layout |
  | 5 mixed | 2 | 1 | old reshaped the whole tree; new grows two tiles a little |
  | 3 none + 600x500 | 3 | 2 | both squeeze a min-less tile to about 2 px (pre-existing clamp behaviour) |
  | 100 x 40x30 after Scroll->Classic | 16 (cap) | 2 | |
  | 100 x 200x100 after Scroll->Classic | 16 (cap) | 3 | |

- New tests: `classic_settles_when_minimums_cannot_all_fit` (at most 4
  rounds, including three extra frames), `a_grow_never_crushes_a_neighbour`,
  `a_raised_minimum_still_gets_its_room` (passes on old and new code),
  `layout_min_grow_tests.rs` (a grow that closes the gap inset is kept, one
  that only moves the shortfall is undone, a raised minimum asks for a
  retile).
- Gates: archcheck, fmt, clippy, full test suite all pass.
- Not verified: nested or native with a real client that declares a minimum
  (kitty declares none). A GTK or Qt app with a large minimum on a crowded
  Classic workspace is the native check: it should stop flickering and stay
  put.

## Review fixes

- Trimmed tiles: `promised` is the size after retile's trims (outside tab
  band for the active tab of a group, pseudo-tile scale), so shortfall and
  the catch-up check now judge the same trimmed rectangle. `MinimumRefusal`
  carries a `present` closure built by `Tide::tile_presentation`, which
  mirrors retile (fullscreen tiles are skipped). Before, an active tab whose
  minimum fit the raw slot but not slot minus band retiled on every commit.
- Cost per commit: a refusal that changed nothing is remembered per surface
  in `Layouts::minimum_refusals`, keyed by a hash of every decision input
  (output, workspace, area, gap, client minimum, actual and promised size,
  constrained axes, engine, split bias, algorithm, and the tree's shape,
  windows and ratios). An identical later commit returns before any layout
  work; the entry goes when the surface leaves the layout. Not in the key:
  a neighbour joining a group or becoming a pseudo-tile without changing
  this tile, which at worst skips one possible grow until something else
  changes.
- Hidden workspaces: a refusal from a window on a workspace that is not
  shown does nothing in Classic; the workspace is laid out when shown.
  Scroll keeps the old path (sections can show several workspaces).
- Tests: `trimmed_tiles_compare_like_retile_trims_them` (group tab and lone
  pseudo-tile), `a_hidden_workspace_waits_until_shown`,
  `an_identical_refusal_does_no_layout_work`,
  `shortfall_is_judged_on_the_trimmed_tile`. With the trim made identity
  and the hidden skip removed, the two handler tests fail.

## Open questions for Fi3w0

- Tiles without a declared minimum can still be squeezed to a few pixels by
  a neighbour's large minimum (the layout clamp counts them as 1x1). Same as
  before this change. Options: (a) leave it, (b) give min-less tiles a
  floor such as 2 x gap + 40 px in the clamp, (c) float the oversized
  window instead once its minimum cannot fit. This changes how crowded
  workspaces look, so it is your call.

## Changelog draft

CHANGELOG.md: Classic no longer keeps resizing windows forever when their
minimum sizes cannot all fit on the workspace.

DEV_CHANGELOG.md: A tiled window rendering at its XDG minimum made
`note_tiled_size_refusal` grow the nearest split from its stored ratio, which
sits inside the layout's minimum clamp and, when minimums cannot all fit,
only moved the shortfall to a neighbour that refused in turn (92 to 96 of 100
fixture windows reconfigured every round). `Layouts::grow_for_client_minimum`
(`layout_min_grow.rs`) now grows from the ratio the layout actually uses and
keeps a grow only when the workspace's total squared shortfall below client
minimums drops, so grows end and never crush a neighbour;
`tile_nearer_minimum` still retiles for a raised minimum. Both judge the
tile as retile trims it (tab band, pseudo-tile scale); a refusal that changed
nothing is cached per surface so identical commits skip layout work, and
refusals from hidden Classic workspaces wait until the workspace is shown. Crowded workspaces
settle in 2 to 3 rounds. `Minimums` now borrows its tree (`PhantomData`) and
debug-asserts on a memo miss. Pure layouts are unchanged (48k-answer golden
comparison).
