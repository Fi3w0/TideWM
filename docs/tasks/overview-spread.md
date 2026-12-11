# Overview spread (plan phase 6, pulled ahead of P2)

Branch `feat/overview-spread`, based on the test line at 0.92.25. No version bump.

## Goal

A second overview mode next to the rows: a flat grid of live window cards on
the current output, like Exposé. Opened with `toggle-overview:spread`,
`overview-open:spread` (and `overview-open:rows` for symmetry). Plain
`toggle-overview` and `overview-open` keep opening the rows.

## Decisions (Fi3w0, 2026-12-09)

- No rows. Every window of the output is a card in one grid, live previews,
  same zoom spring as the rows.
- Scope `overview { spread_scope = "output" | "workspace" }`, default
  `"output"`: all workspaces of the output. Windows of non-active workspaces
  are drawn faded. Picking one switches to its workspace and focuses it.
- Out: scratchpad windows. Pinned windows show once. Depth Deck parked windows
  are dimmed cards (the rows' dim rule). Scroll: strips ignored, every
  column's windows laid out. Tab groups: only the visible tab.
- Each card has its title under it, one line, ellipsized to the card width,
  `spread_titles = true`. Raster is cached by title and width.
- Middle click on a card closes its window through the `Action::CloseWindow`
  path. No close button.
- Navigation: arrows and hjkl move in the grid, Tab and Shift+Tab walk reading
  order, Enter and Space or a click pick, Escape or a click on the background
  closes. Same modal key rules as the rows (chords go to keybinds).
- Layout is a pure function in `overview/spread.rs`: never upscales past real
  size (`spread_max_upscale`, 1.0), no overlap, aspect kept, deterministic,
  assignment of windows to slots minimises travel from their real position,
  room for the title line. Gap is `overview.gap`, plus `spread_padding`.
- Zero windows: dimmed wallpaper, any key or click closes.
- Ocean: `overview-open:spread` does what `toggle-overview` does there today
  (the schematic overview). No new Ocean behaviour.
- Every new key has a default and is documented (DOCUMENTATION.md, WAVE.md),
  with CHANGELOG.md and DEV_CHANGELOG.md entries.

## Choices I made (to confirm with Fi3w0)

- Faded cards use the rows' dim mechanism (window at lower opacity over a
  black backing). `spread_fade = 0.3` (0 turns it off).
- Cards of other workspaces grow in from half size at their own slot, behind
  the current workspace's cards; the current workspace's cards travel from
  their real position.
- Title: 13 px text in the popup text colour, centred under the card, fades in
  with the zoom.
- `spread_padding = 48`.
- Spread works with `overview { live = false }` too: the action names the mode.

## Close fade (fix/spread-close-fade, 0.92.28)

Cards of other workspaces (and parked ones) used to end the close at half
size, undimmed, then vanish. They now carry `PlacedWindow::fade = progress`, so
they are invisible at the closed end of the zoom and arrive faded on open.
Current-workspace cards are unchanged. Tests: `overview_spread_fade_test.rs`.

## File map

- `src/tide_core/overview/spread.rs`: pure layout (grid choice, assignment).
- `src/tide_core/state/overview_spread.rs`: the scene builder (scope, order,
  dedupe, fade, travel).
- `src/tide_core/state/overview_titles.rs` + `src/visual/overview_title.rs`:
  title raster, cache, render elements.
- `src/tide_core/state/overview_pointer.rs`: button routing, close a card.
- `src/tide_core/config/overview.rs`, `actions.rs`: keys and action values.
- `overview/session.rs`, `state/overview_live.rs`, `overview_input.rs`,
  `overview_report.rs`: mode in the session, open/toggle, keys, report.
- `src/bin/tidectl_overview/`: `tidectl overview open spread`.

## Tests

- Layout pure: no overlap, no upscale, deterministic and stable on re-entry,
  1/2/7/20 windows, mixed aspect ratios, title room, assignment travel.
- Scope filter: output vs workspace, scratchpad out, pinned once, parked
  dimmed, tab groups, Scroll columns.
- Wire: middle click makes the client get `xdg_toplevel.close`; grid keyboard
  navigation; picking a faded card switches workspace and focuses it; zero
  windows closes on any key or click.
- Action parsing for the new values, config keys, `animations.enabled = false`
  snaps, report carries `mode`.
