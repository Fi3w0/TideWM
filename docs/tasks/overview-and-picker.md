# Live overview and screencast picker

Started 2026-12-08. Visual reference: Umbriel (MIT, reference only, no code
reuse), brief in `.hermes/worklogs/design-2026-12-07/umbriel-reference.md`.
Replaces TODO Later › Layer 5, Design-pending › Workspace overview look and
Portal picker UI, Pre-1.0 › Interactive live overview.

## Decisions (Fi3w0, 2026-12-08)

Overview
- Both modes: workspace rows (main overview: live scaled rows per workspace,
  drag windows between rows and monitors, drop in a gap to create a workspace)
  and a flat window spread (separate action). In Ocean the canvas zooms out
  instead.
- Drawn by TideWM (live zoom from the real desktop), plus IPC: overview
  open/close/state and events so shells can react.
- Motion: critically damped spring zoom, no overshoot, touchpad swipe velocity
  carries into it; respects the animations off switch.
- Card chrome: title pill, number badge (number keys pick), close button, app
  icon. Each adjustable, each with its own config switch.
- Background: blurred, tinted dim wallpaper; rows show the scaled wallpaper.
  Off falls back to dim only.
- Selection: the user's active border on the selected card, a faint version on
  hover.

Picker
- Portal runs a configurable chooser command (JSON in, JSON out) so Abyssal can
  draw it. Without one, a built-in fallback.
- Built-in fallback: centred dialog, Screens | Windows tabs, 3-column preview
  card grid (title, size), check mark on selection, a remember toggle (portal
  restore token), Cancel and Share. Abyssal style: monospace, square corners,
  hairline borders.

## Rules

Each effect has its own switch and default; core works with effects off. No
Abyssal knowledge in TideWM. Engine-specific parts stay in the engine modules.

## Plan

Phased plan: [overview-plan.md](overview-plan.md) (P0 seams, P1 live rows, P2 chrome,
P3 backdrop, P4 Ocean lens, P5 drag, P6 spread, P7 chooser command, P8 restore
tokens, P9 built-in picker, P10 app icons).

## Decisions (Fi3w0, 2026-12-08, round 2)

- Build P0 + P1 now, P7 (chooser command) in parallel. Fi3w0 tries P1
  natively before the next overview phases.
- Scroll rows: both styles, as an option: clipped to the screen (default, like
  Umbriel) or spilling sideways (like niri).
- Pinned windows show once, in the current workspace's row, with a pin mark.
  Scratchpad windows are hidden. Depth Deck windows show as normal windows.
- Chooser failure falls back to the built-in picker, with a log line and a
  toast. The remember toggle defaults to on.
