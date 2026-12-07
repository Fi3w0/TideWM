# Idle redraws

Branch `perf/idle-redraws` off `test/integration-2026-12-02`. Started 2026-12-07.

## Goal

An idle desktop with effects off renders 0 frames/s and wakes each output at
most once per second (TODO › 1.0 acceptance › Efficiency). With effects on, only
outputs that animate render, and one output's animation does not wake others.

Covers TODO items: "Idle empty-frame wakeup (native audit 2026-11-09)",
"Global animation timer cadence", M-51 remainder.

## Plan

1. Native baseline over 60 s with `tidectl perf --json` (read-only, live session).
2. Find which counter tracks the empty frames (`redraw_requests`,
   `animation_rearms`, `estimated_vblank_idle`), following the decision table in
   `.hermes/worklogs/oc-2026-12-01/glm3-idle-frames.md`.
3. Fix the source; add a regression test; four gates; nested smoke.
4. Fi3w0 installs and relogs; repeat the native measurement.

## Decisions (Fi3w0, 2026-12-07)

- Optimization first, then the overview and portal picker looks (Umbriel WM reference).
- Native relog after each fix, measured before moving on.

## Log

Evidence: `.hermes/worklogs/perf-2026-12-07/`.
