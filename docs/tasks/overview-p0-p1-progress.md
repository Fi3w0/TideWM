# Live overview P0 and P1 progress

## Done

- P0 on `refactor/overview-seams` (worktree `overview-p0`): raster helpers
  moved out of `visual/overview.rs`, workspace scene extracted, PlacedWindow
  fields, spring with velocity, `overview { }` config skeleton. Gated.
- P1 on `feat/overview-live-rows` (worktree `overview-p1`, on top of P0
  `a47ccf3`): live rows for Classic and Scroll, critically damped zoom,
  click, keyboard and wheel pick, flat dim, pin mark, selection ring and
  hover border, `clip` for Scroll, `live_fps` and `max_live_cards` on the
  `frame_cap` mechanism, `overview-open`/`overview-close` actions,
  `overview` query, `overview-changed` event, `tidectl overview`.
- Docs: DOCUMENTATION.md (`overview { }` block, action list, query, event),
  CHANGELOG.md, DEV_CHANGELOG.md, TECHNICAL_REPORT.md row.

## Gates on P1

- archcheck, fmt: passed.
- Full tests `--all-features --all-targets -- --test-threads=1`: passed
  (1518 + 73 + 9 + 9, 0 failed).
- clippy `-D warnings`: passed.
- Release build `--locked --release --all-features`: passed (2m 43s).
- Lost-comments check: 0.

## Nested evidence (not native)

Captures in `/tmp/claude-1000/s/752187152485/scratchpad/ov/img/`
(`02-open.png`, `04-hover.png`, `11-scroll-open.png`, `12-scroll-spill.png`,
`20-mpv-hidden-card.png`, `21-painters.png`, `30-noanim-immediate.png`,
`40-scale-1.75.png`). Scale 1.0, 1.25 and 1.75 checked. No WARN in the
final run log. Hidden painter client ran at 24 to 30 commits/s with the
overview open, the current-row client at the output rate. Static output with
the overview open or closed drew 0 frames in 5 s. Native, session lock and
the 1.0 capture review are not run.

## Merge with the test line

- `test/integration-2026-12-02` (5f4b3e9, 0.92.16) merged in as fc7e613.
  Conflicts were additive only (CHANGELOG.md, DEV_CHANGELOG.md, tidectl
  completions and help); both sides kept. The frame cap needed no
  reconciling: P0 already routes the placement `frame_throttle` through
  `frame_cap_allows` in `state/frame_cap.rs`, the same slots and timer as
  `rule { max_fps }`, so there is one mechanism.
- Gates after the merge: archcheck ok, fmt ok, test all-features 1562 + 107
  + 9 + 9 passed (1 ignored), clippy all-features and default clean, release
  all-features build ok.
- Lost-comments check: 0.
- Nested smoke (debug, copied config, `overview { live = true }`,
  `rule { app_id = kitty max_fps = 30 }`): two kitty windows, overview
  open and close through tidectl, reload; no WARN or ERROR in the log.

## Known limits

- A Scroll card cut by the row edge (`clip = true`) loses border, shadow and
  rounding.
- Closing-window snapshots are suppressed while the overview owns the output.
- Ocean keeps the old schematic overview.

## Next steps

1. Merge P0 then P1 into the test line when
   the coordinator says so (no push, no version bump was done).
2. Fi3w0 native check: `! sudo emerge -1 gui-wm/tidewm`, relog, try
   `overview { live = true }`.
3. Decisions before P2: whether clipped edge cards need rounding (crop with
   shader), Depth Deck parked windows in rows, and whether picking should
   also be allowed while a layer-shell surface holds the keyboard.
4. P2 scope per `docs/tasks/overview-plan.md` (drag, blur, badges, gestures).
