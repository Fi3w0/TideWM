# Classic switch stall with many windows

Branch `wip/classic-switch` from `test/integration-2026-12-02` (0.92.65).

## Goal

Fi3w0's native session on 0.92.65 with 100 kitty windows on one workspace:
Classic->Scroll took 14 ms, Scroll->Classic took 660 ms. Make the switch into
Classic (and Ocean->Classic) cost near-linear time without changing the
resulting layout.

## Findings

- Scroll->Classic does no tree work: Classic and Scroll share the trees, so
  the switch is one Classic retile. In the test fixture the switch time
  equals one `BspLayout::layout` of the 100-window tree.
- The cost was in the split-axis choice. At every split `split_axis_for_node`
  runs four bounded fit searches (`layout_fit.rs`, budget 256 visits each).
  Every visit called `subtree_minimum`, which walks the whole subtree and
  locks each leaf's surface state through `with_states`. `split_areas` did
  the same twice per call. One layout of a deep tree therefore did hundreds
  of thousands of subtree walks.
- kitty declares no XDG minimum size (checked with `WAYLAND_DEBUG` in a
  nested session), so every leaf minimum is 1x1, every subtree fits, and each
  fit search walks as far as its budget allows. That is the worst case.
- Ocean->Classic and Classic->Ocean paid the same cost (reefs are
  `BspLayout`s too). Classic->Scroll does not run the BSP layout, which is
  why it was fast.
- Separate pre-existing issue, not fixed here: clients that DO declare a
  minimum size (tested 40x30 and 200x100) and cannot all fit in their slots
  never settle after the switch to Classic. Each refusing commit makes
  `note_tiled_size_refusal` grow its nearest split and retile, which shrinks
  another window below its minimum, which refuses in turn. The fixture saw
  92 to 96 of 100 windows reconfigured every round for 16 rounds (the test
  cap). kitty does not hit this. Possible fix for a later task: skip the grow
  when the workspace tree cannot fit every leaf minimum anyway (the layout
  already clamps ratios to minimums when it can).

## What changed

- New `src/tide_core/layout_minimum.rs`: `leaf_minimum` and `subtree_minimum`
  moved here, plus `Minimums`, a per-pass memo built bottom-up once per
  layout, hit test or resize pass (iterative post-order, keyed by node
  address; the tree is borrowed immutably for the pass). Lookups fall back to
  the old recursive walk for a node outside the memo.
- `layout.rs` and `layout_fit.rs`: `split_node`, `split_areas`,
  `split_axis_for_node` and `fits_node` take `&Minimums` instead of `gap`
  (the gap only ever fed the minimum computation). The fit search, its budget
  and its pruning are unchanged, so every answer is the same.

## Timings (fixture: two 1200x900 outputs, windows with no minimum, gaps 8)

Switch time measured around `migrate_spatial_engine`.

| Switch | Windows | Debug before | Debug after | Release before | Release after |
| --- | --- | --- | --- | --- | --- |
| Scroll->Classic | 100 | 127 ms | 5.0 ms | 28.3 ms | 0.52 ms |
| Scroll->Classic | 200 | 303 ms | 6.5 ms | 62.5 ms | 0.77 ms |
| Classic->Ocean | 100 | 138 ms | 5.6 ms | 28.1 ms | 0.49 ms |
| Ocean->Classic | 100 | 130 ms | 4.5 ms | 28.2 ms | 0.41 ms |
| Ocean->Classic | 200 | 268 ms | 6.0 ms | 62.4 ms | 0.58 ms |
| Classic->Scroll | 100 | 1.8 ms | 1.3 ms | 0.19 ms | 0.20 ms |

Release numbers come from `cargo test --release` with LTO off. "Before" ran
the same binary with the memo bypassed (every query walks the subtree, which
is the old code path).

Nested end to end (debug build, 100 real kitty windows, `tidectl engine`
round trip): Scroll->Classic 205 ms before, 7 ms after; Classic->Scroll 4 to
6 ms both.

## How verified

- Golden comparison (one-off, not committed): 48,415 answers (layouts,
  resize splits, hit tests for 1 to 12 windows across 4 minimum patterns,
  3 insertion orders, 4 areas, 2 gaps, 3 biases, plus 40 and 100 window
  chains) dumped from the old code and from the new code: byte-identical.
- `memoized_minimums_lay_out_exactly_like_the_uncached_walk`: cached vs
  uncached layout for 1 to 12 windows over the same matrix, plus 40 and 100
  window chains.
- `one_pass_reads_each_client_minimum_once`: a layout, resize-splits or
  hit-test pass over N windows reads exactly N client minimums (N up to 200).
  This is the deterministic regression guard.
- `many_window_engine_switches_stay_fast` (handlers, isolated child): 100
  and 200 real xdg windows through Classic, Scroll, Ocean and back, with the
  fake client answering configures; 2 s hang guard per switch.
- Nested session with 100 kitty windows as above. No new warnings.

Not verified: native. The native 660 ms is larger than anything the fixture
reproduces (28 ms release before the fix), so part of it may come from
outside the layout (for example the first frame drawing 100 windows).
Fi3w0's recheck: 100 kitty windows on one workspace, time
`tidectl engine classic` from Scroll, and watch for a visible stall.

## Open questions for Fi3w0

- Should the min-size refusal loop above become its own task?

## Changelog draft

CHANGELOG.md: Switching to Classic (or between Classic and Ocean) with many
windows on one workspace no longer stalls.

DEV_CHANGELOG.md: Classic's split-axis choice recomputed subtree minimums at
every fit-search visit, walking the subtree and locking each leaf's surface
state each time, so one BSP layout of a deep tree did hundreds of thousands
of walks (100 windows: 28 ms release, 127 ms debug per layout; Fi3w0 saw
660 ms natively). `layout_minimum.rs` now builds every subtree minimum once
per layout, hit-test or resize pass (`Minimums`, iterative post-order keyed by
node address), and `split_node`, `split_areas`, `split_axis_for_node` and
`fits_node` read from it. The fit search and its budget are unchanged, so
layouts are identical (golden comparison of 48k answers, plus a cached vs
uncached test); Scroll->Classic at 100 windows is now 0.5 ms release, 5 ms
debug, and a pass over N windows reads exactly N client minimums.
