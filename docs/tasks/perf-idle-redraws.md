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
- 2026-12-10 hardware audit (Antigravity, native 0.92.63) queued three items
  here: (a) ~100 maintenance wakes/s for a 60 fps border, (b) live overview
  at ~25.8 empty frames/s from an off-workspace Firefox, (c) the Next #1
  remainder. Branch `wip/pacing` (session 2026-12-10c).

## 2026-12-10 findings

- (a) Root cause confirmed: a due border step armed the timer for one
  retrace (`maintenance_delay`, `output.period`), only to learn the next
  step's deadline and re-arm. Two wakes per step. A due paced step also made
  `output_has_active_animation` true, so the timer could not tell a
  border-only output from one with a full-rate chain. Reproduced in a fixture
  simulation of the native timer: 120 wakes for 60 border frames.
- (b) Root cause: Firefox's refresh driver commits `wl_surface.frame` +
  `commit` with no buffer and no damage on every callback (seen with
  `WAYLAND_DEBUG` in nested). Each commit requested a redraw of every output
  showing the window; the damage tracker found nothing, so the output drew an
  empty frame only to answer the callback. In the overview the card's
  `live_fps` throttle (30) paced the loop at ~26/s. The same loop drives the
  desktop empty frames (13.7% of DP-4 frames in the audit's daily session).
- (c) The maintenance timer cadence was already per output (1 s idle) since
  the 2026-12-07 work. Remaining global repaint found: an animated Depth
  `look = image` artwork frame called `request_redraw()` for every output.
  `refresh_space` still runs once per rendered frame of any output (render
  paths), which is per frame of the animating output, not a timer cadence.

## What changed (wip/pacing)

1. `perf: log each nested frame's submit result at trace level`
   (`winit.rs`, "Nested frame finished", for nested frame counts).
2. `perf: wake the maintenance timer once per paced border step`:
   `border_step_delay` returns `BorderWake { delay, next_step }`; a due step
   sleeps until the step boundary after now. The timer's sample uses
   `output_animates_besides_paced_borders`. Test:
   `border_only_output_wakes_the_timer_once_per_step` (fails on the old code
   with 120 wakes / 60 frames).
3. `perf: answer commits that change nothing without a frame`: new
   `state/frame_only_commit.rs` fingerprints the window's surface tree after
   each commit (commit counter, size, scale, transform, viewport, subsurface
   offset and order, opaque region, alpha multiplier, blur region, window
   geometry). An unchanged commit skips the redraw and holds its callbacks on
   the `frame_cap` timer (`hold_frame_request`), one retrace or one card slot
   after the last answer. Presentation feedback and FIFO barriers keep the
   old path. Tests: `frame_only_commit_test.rs` (desktop and overview card).
4. `perf: repaint only outputs that show the Depth artwork`: new
   `state/depth_artwork.rs`; artwork frames request only outputs whose scene
   holds a sleeping window.

## Verification (2026-12-10)

Gates: archcheck ok, fmt ok, clippy ok, tests 2145 + 122 + 19 + 9 passed.

Nested (debug build, winit-0 at 144 Hz, Firefox on a page with an idle
`requestAnimationFrame` loop, frames/s from the trace line, 5 s windows):

| Phase | before | after |
| --- | --- | --- |
| ws1, Firefox visible | 71 | 0 |
| ws9, empty | 0 | 0 |
| overview rows (Firefox card) | 30 | 0 |
| overview spread | 30 | 0 |
| ws1 + `border.animate`, 60 fps | 72 | 60 |
| overview rows + animated border | 60 | 60 |

Firefox still gets ~140 callbacks/s on ws1 (144 Hz) and 30/s as an overview
card, now with no frames. Live content still redraws: a Firefox CSS
animation at 71 fps (30 as a card), mpv `testsrc` at 30 fps on the desktop
and as a card (screenshots differ). The animated border still animates
(screenshots differ). Only WARNs: D-Bus names held by the live session.

Not verified natively: maintenance wakes/s (udev only; nested has no
maintenance timer), DP-4 empty frames/s, the Depth artwork scoping on two
monitors. Native check for Fi3w0 after relog: `tidectl perf -w 5 --json`
with a 60 fps animated border alone on DP-4 (expect `native_maintenance`
ticks about equal to DP-4 frames, not double), then the overview rows from
an empty workspace with Firefox on ws1 (expect empty frames ~0/s).

## Review fixes (2026-12-10)

- A frame-only hold on a dark output (DPMS off) or with the udev session
  paused is not answered: before, no render answered callbacks there, and
  the timer would have woken TideWM at refresh rate all night for an idle
  Firefox. `output_shows_frames` (power on, session active) gates both the
  hold and `frame_cap_fire`. Test:
  `dark_outputs_and_a_paused_session_answer_no_frame_only_commits`.
- `CompositorHandler::destroyed` calls `frame_cap_forget`, since frame-only
  holds record `last_sent` for windows no `max_fps` rule caps and nothing
  else swept them. Test: `a_destroyed_window_leaves_no_frame_cap_entry`.
- Firefox callback rate: nested, its refresh driver now gets ~140
  callbacks/s on the 144 Hz nested output (refresh-paced), up from ~71. The
  71 was a nested artifact (winit renders on its host tick, and each commit
  landed after the tick, so every other tick answered). Natively it already
  ran at refresh rate before this change (firefox-bin 189 to 211 commits/s
  on the 180 Hz DP-4, 2026-12-08 and the audit). One callback per refresh
  for a visible surface is standard: niri answers callbacks on every redraw
  and on its estimated-VBlank timer after an empty frame, and KWin schedules
  a repaint for a commit with a frame callback and sends callbacks per
  repaint. So Firefox's own CPU should not change natively; nested it may
  show about twice the refresh-driver ticks.

## Open

- Layer surfaces still redraw on every commit. If Abyssal's panel (36
  commits/s idle on 2026-12-08) is doing frame-only commits, the same hold
  would need a layer variant of the callback timer.
- Spotify/Chromium at ~183 commits/s on DP-4: native check whether those are
  frame-only commits (then fixed here) or real buffers (client side).

## Changelog draft

- CHANGELOG.md: Idle Firefox tabs and the live overview no longer make
  TideWM draw empty frames, and an animated border wakes TideWM once per
  border step instead of twice.
- DEV_CHANGELOG.md: The udev maintenance timer slept one retrace after a
  due `border.animation_fps` step, only to learn the next deadline: two wakes
  per step (~100/s for a 60 fps border on 180 Hz). `border_step_delay` now
  returns `BorderWake { delay, next_step }` and a due step sleeps until the
  boundary after now; the timer samples `output_animates_besides_paced_borders`
  so a due paced step no longer looks like a full-rate chain. Commits that
  change nothing the renderer reads (new `state/frame_only_commit.rs`: per
  surface commit counter, size, scale, transform, viewport, subsurface offset
  and order, opaque region, alpha multiplier, blur region, plus window
  geometry) no longer request a redraw; their frame callbacks are held on the
  `frame_cap` timer (`hold_frame_request`, not before one retrace or one
  overview card slot after the last answer) and answered without a render.
  Presentation feedback and FIFO barriers keep the render path. This removes
  the live overview's ~26 empty frames/s from an off-workspace Firefox and
  Firefox's empty frames on the desktop. `frame_cap_fire` skips windows with
  no pending callbacks. Animated Depth artwork frames now request only
  outputs with a sleeping window (`state/depth_artwork.rs`). Nested
  "Nested frame finished" trace line for frame counts.
