# ocean-movement

Movement half of the Ocean rework (branch `wip/ocean-movement`, base dd60c95 / 0.92.79).
Placement of new windows, the overview and the minimap belong to other tasks and are untouched.

## Goal

Make moving around the Ocean canvas feel like a continuous surface: a camera that
chases a target, momentum after a pan, pointer-anchored zoom, navigation that works
without binds, and fixes for the camera jumping when it should not.

## Decisions (Fi3w0, 2026-12-10)

1. Camera chase target: input moves a target, the camera eases toward it, exponential and frame-time independent. Retargeting never restarts from zero. One knob `ocean { camera_speed }`. Animations off means jump.
2. Momentum: pan glides after release, knob `drift` (0 = off).
3. Navigation: 3-finger swipe pans anywhere; Mod+scroll pans anywhere; Mod+left-drag pans; pinch and Mod+wheel zoom at the pointer; plain scroll over a window goes to the window; dragging a window into the output edge pans the camera.
4. Zoom range 0.05..8 hard limits, config clamped with a warning; `ocean-fit-all` and `ocean-frame-window` through the shared action path.
5. Fixes: no recentre of a fully visible window on activation; directional focus considers partly visible windows; default Ocean binds enabled; no Classic snap zones on the canvas.

## What changed

- `ocean_chase.rs`: closed-form chase `to + (from - to) * e^(-rate t)`, zoom on a log scale, sampled from elapsed time, so it is frame-rate independent. A retarget starts a new motion from the sampled camera, so position stays continuous. Anchored zoom keeps the pointer's world point fixed at every instant.
- `ocean_camera_ops.rs`: `camera_target`, `glide`, `zoom_by_at`, `frame_rect`, `scroll_rect_into_view`. Repeated pan/zoom steps build on the target, so no step is lost.
- `ocean_momentum.rs`: `PanTracker`, release velocity from an 80 ms window of samples (60 ms idle cutoff, 12000 px/s cap). Glide uses the same curve with a half-life of `drift` seconds and stops under 15 px/s.
- `ocean_framing.rs`, `actions/ocean_frame.rs`: framing maths and the two actions. Framing never magnifies past 1:1.
- `ocean_edge_pan.rs`, `state/ocean_nav.rs`: window drag into an output edge band pans the camera (20% dead fraction, linear speed ramp, edges shared with another output never pan). The window follows the camera during the drag.
- `input/canvas_nav.rs`, `input/axis.rs`, `input/gestures.rs`, `input/pinch_hold.rs`, `input/canvas_pan.rs`, `input/button.rs`: touchpad scroll pan, 3-finger swipe, pinch, Mod+drag, Mod+wheel zoom.
- `grabs/ocean_pan_grab.rs`, `grabs/move_grab.rs`: release velocity, camera-follow and edge pan.
- `state/focus.rs`, `state/ocean.rs`: `ocean_reveal_rect` (Full: camera stays, Partial: smallest scroll with `gaps` margin, Hidden or oversized: centre). Used by activation and directional focus.
- `config/ocean_nav.rs` and `spatial.rs`: new keys. `defaults.rs`: shipped binds.
- The Classic snap-zone item was already satisfied (`snap_eligible_surface` requires Workspaces ownership). Added a test only.

## Defaults chosen

| Key | Default | Range |
| --- | --- | --- |
| `camera_speed` | 12 | 1 to 60 |
| `drift` | 0.5 | 0 to 5 (seconds, glide half-life) |
| `scroll_pan` | true | |
| `touchpad_pan_speed` | 1.5 | 0.1 to 10 |
| `swipe_pan_fingers` | 3 | 0, 3 or 4 |
| `pinch_zoom` | true | |
| `modifier_drag_pans` | true | |
| `edge_pan` | true | |
| `edge_pan_zone` | 80 px | 10 to 400 |
| `edge_pan_speed` | 900 px/s | 50 to 6000 |
| `fit_padding` | 80 px | 0 to 400 |
| `min_zoom` / `max_zoom` | 0.1 / 4.0 (were 0.25 / 2.0) | clamped to 0.05..8 with a warning |

Shipped binds: `$mod+Alt+Left/Right/Up/Down` pan, `$mod+Alt+Equal` (also `plus`, `KP_Add`) zoom in, `$mod+Alt+Minus` (also `KP_Subtract`) zoom out, `$mod+Alt+0` reset, `$mod+Alt+A` fit-all, `$mod+Alt+F` frame-window, `$mod+Alt+C` center-focused. The depth binds stay commented.

`camera_sway` is retired (still parsed, ignored). `camera_animation_ms` is now only an on/off (0 = jump).

## Decisions for Fi3w0

- Mod+left-drag now pans over windows; Shift+Mod+drag moves the window. `modifier_drag_pans = false` restores the old behaviour.
- Touchpad Mod+scroll pans (it zoomed before); mouse Mod+wheel zooms. `scroll_pan = false` brings the old touchpad zoom back.
- A 3-finger swipe is claimed by Ocean by default (it went to clients before).
- Pinch and plain scroll move the camera only over empty canvas (or with the modifier).
- Edge pan covers floating windows only.
- Speed-dependent drift was not built.
- Default zoom limits are wider than before.

## Review fixes (second pass)

- Touchpad scroll stop: a lift is "at least one axis present and every present axis zero" (libinput leaves an axis that was not scrolling absent). The stop is swallowed whenever the camera took the gesture, even if the idle tick already released the pan, and the glide starts at the lift.
- Release judged at the real time: a stop event uses its own time, the idle tick uses last event plus elapsed time, and `OceanPanGrab` without a button uses the time since its last motion. A pause before the lift no longer glides from a stale velocity. No glide at all when navigation is off (session lock, other engine).
- `zoom_at` composes with a pending pan target; `camera_target` during a glide is the camera itself, not the curve's far end; a config reload only clamps motions' zoom and no longer cuts a motion or jumps the camera.
- Window drag crossing outputs banks the first camera's follow, so the window no longer snaps back.
- `ocean-frame-window` uses the output the focused window lives on. `ocean-fit-all` and the other Ocean actions already use `primary_output` (pointer output with focus-follows-mouse, else focused output); there is no separate "pointer-started" path, so nothing more changed there.
- Zoom-in also bound to `plus` and `KP_Add`, zoom-out to `KP_Subtract`.
- Ocean binds already fall through outside Ocean: the key matcher skips Ocean actions unless Ocean owns the spatial model, so the chord reaches the client. No change needed.

## Verification

- agy (Antigravity) was out of quota (429, resets in about 96 h), so Claude wrote all the code. Review was by tests and gates.
- Gates in this worktree, all exit 0: archcheck, `cargo fmt --check`, clippy `-D warnings`, `cargo test --all-features --all-targets -- --test-threads=1` (2384 + 132 + 19 + 9 passed, 0 failed, 1 ignored; rerun after the review fixes), release build, `cargo check --all-targets`.
- New tests: chase convergence, frame-rate independence, retarget continuity, anchored-zoom invariant, glide decay and `drift = 0`, framing, momentum tracker, edge-pan velocity, nav config parsing; handler tests for no recentre of a visible window, directional focus on a partly visible window, no snap zones, edge-band drag pan, fit-all / frame-window, Mod+drag pan vs Shift, Mod+wheel zoom accumulation and clamp, scroll-pan glide and idle release, swipe pan and cancel, pinch anchor.
- Nested (winit, real kitty clients, IPC): `ocean-fit-all`, `ocean-frame-window`, six `ocean-pan-right` then six `ocean-pan-left` (returns to the fit-all frame within 189 px of noise), eight `ocean-zoom-in` (magnified above 1:1), twenty `ocean-zoom-out` (clamps at the limit). No WARN from the movement code (only the usual shared-bus D-Bus name warnings and one Ebb sample-cost note). Captures: `/tmp/claude-1000/s/192474752595/scratchpad/png/01-baseline.png`, `02-fit-all.png`, `03-frame-focused.png`, `04-pan-mid.png`, `05-pan-settled.png`, `06-pan-back.png`, `07-zoom-in-magnified.png`, `08-zoom-out-limit.png`, `09-fit-all-after.png`.
- Not verifiable nested: real touchpad swipe, scroll, pinch and mouse feel. The input paths are covered by handler tests with synthetic events. Native feel is for Fi3w0.

### Nested session for Fi3w0

```bash
mkdir -p /tmp/ocean-nav && cp ~/.config/tidewm/config.wave /tmp/ocean-nav/config.wave
# edit the copy: remove any `spawn` line, set `engine = ocean`
cd ~/Documents/Proyects/TideWM-worktrees/ocean-movement
cargo build --locked --all-features
RUST_LOG=TideWM=trace target/debug/TideWM -c /tmp/ocean-nav/config.wave
```

Then open clients on the nested display and try a 3-finger swipe, Super+scroll, Super+drag, pinch, and dragging a floating window into the edge. `camera_speed` and `drift` tune the feel.

## Changelog draft

- Ocean: the camera now chases a target, so repeated pans and zooms never stall or lose steps. One knob, `ocean { camera_speed }`.
- Ocean: panning keeps gliding after you let go (`ocean { drift }`, 0 turns it off).
- Ocean: a 3-finger swipe, Super+scroll or Super+drag pans from anywhere, even over windows. Pinch or Super+wheel zooms around the pointer, and you can zoom in past 1:1 (range 0.05 to 8).
- Ocean: dragging a window into the edge of the screen pans the canvas.
- Ocean: new `ocean-fit-all` and `ocean-frame-window` actions, and default camera binds on Super+Alt.
- Ocean: focusing a window that is already fully visible no longer moves the camera, and directional focus now reaches partly visible windows.
- Ocean: a touchpad scroll that ends in a lift always releases the pan at once, a pause before the lift no longer throws the canvas, and zooming while a pan is still easing keeps that pan.
- Ocean: dragging a window across monitors no longer snaps it back, and the default zoom-in bind also works on layouts where `=` needs Shift (`Super+Alt+plus`, `KP_Add`).
