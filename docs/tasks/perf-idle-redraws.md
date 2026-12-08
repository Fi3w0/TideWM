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

- 2026-12-07 live baseline (normal config, 60 s): DP-4 189 fps (border animation
  re-arms every frame), HDMI 79 fps (video wallpaper), 12.8% of a core, ~0.35 ms
  CPU per frame. Empty frames 0 to 0.3/s: the 16-20/s finding does not reproduce.
- 2026-12-07 effects-off native run (session-only config copy, wallpapers paused,
  100 s, restored after): HDMI 23.5 fps, DP-4 still 186.6 fps with 340.8 redraw
  requests/s, `animation_active` false. A client on DP-4 (Spotify, Firefox,
  Vesktop or the Abyssal panel) commits at about refresh rate. Next:
  `perf/redraw-sources` to name it.
- Fi3w0 approved `border.animation_fps`, default 60, 0 = refresh:
  `feat/border-animation-fps`.
- 2026-12-08 native on 0.92.12 (normal config, 60 s, after relog): DP-4 189 fps,
  sources firefox-bin 189/s and spotify 185/s (each commits every vblank; client
  side), mpvpaper 63/s, abyssal-panel 44/s. HDMI 129 fps: border-only re-arms
  fell from ~129/s to 7/s, but the border's 60 Hz wake (`udev.rs:1300`, 58/s)
  and mpvpaper's ~63 fps do not line up, so they interleave into ~120 distinct
  frames. 13.7% of a core, 82 MiB PSS. Next: let border steps ride on frames
  that draw anyway (`perf/border-ride-along`).
- 2026-12-08 native on 0.92.16 (60 s): HDMI 129 -> 94 fps; border wakes 58/s
  -> 0.1/s (ride-along verified natively). Remaining HDMI sources: mpvpaper 63,
  abyssal-panel 36, kitty 23 (unaligned). DP-4 186 fps: spotify 183/s; Fi3w0's
  config has no `max_fps` rule yet. 15.9% of a core, 83 MiB PSS. Follow-up:
  check why the Abyssal panel commits 36/s when idle.
