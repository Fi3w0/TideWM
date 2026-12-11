# driftwm research for Ocean

Sources are the project's README, docs, Cargo.toml, issue tracker and project site, all primary. I did not read the Rust source beyond the file tree, so anything about curves, easing or internal math is marked "not verified".

Repository: https://github.com/malbiruk/driftwm (mirror: https://codeberg.org/WgpArch/driftwm, listed as a mirror in search results, not verified as the same project). Project site: https://malbiruk.github.io/driftwm/ . README: https://raw.githubusercontent.com/malbiruk/driftwm/main/README.md . Config reference: https://raw.githubusercontent.com/malbiruk/driftwm/main/docs/config.md . CLI reference: https://raw.githubusercontent.com/malbiruk/driftwm/main/docs/cli.md

## 1. Navigation

- Pan: 3-finger swipe pans anywhere, trackpad scroll pans on-canvas, `Mod` + LMB drag pans, `Mod+Ctrl` + arrow pans. Touch: 1 and 2 finger swipe pan on-canvas, 3-finger pans anywhere. Source: README above.
- Focus: 4-finger swipe focuses the nearest window in that direction (`Mod` + 3-finger on small trackpads). `Mod` + arrow focuses nearest in direction; inside a cluster it scrolls the window into view, from outside a cluster it centres it. `Mod+Ctrl` + LMB drag focuses nearest. Source: README.
- Cycling: `Alt-Tab` / `Alt-Shift-Tab` in most-recently-used order, commit on release. Source: README.
- Centring: `Mod+C` centres focused window; `Mod+X` or 4-finger hold centres and focuses window under pointer. Source: README.
- Bookmarks: `Mod+1-4` jumps to saved canvas slot, `Mod+Shift+1-4` saves. Defaults at (-1750, 1750) etc. Source: config reference `[navigation.bookmarks]`.
- Anchors: `[navigation] anchors` are canvas points used as navigation targets even without a window. Source: config reference.
- Edge pan: pushing the pointer against a screen edge pans (`[navigation.edge_pan]`: zone 100, speed_min 4.0, speed_max 10.0, cursor_pan false by default, latency_ms 120 at shared monitor edges). Source: config reference.
- Momentum: "A quick flick carries the viewport on, decelerating until friction stops it." `[navigation] drift = 0.5` ("momentum coast; 0 is off"). `camera_speed = 0.3` is the camera easing factor. Source: README, config reference.
- Speeds: `trackpad_speed 1.5`, `mouse_speed 1.0`, `touch_speed 1.0`. Source: config reference.
- Auto-navigate: `auto_navigate_on_close = true` pans to a newly focused off-screen window; `auto_navigate_on_click = false`. Source: config reference.
- Snapping of the camera: not documented. `focus` pans the camera unless the window is already fully visible (CLI doc).
- Overview: `Mod+W` zooms to fit all windows; `Mod+Shift+W` fits only the snapped cluster; 4-finger pinch in does the overview. `fit_padding = 80` screen px. Source: README, config reference.
- Edge behaviour: no infinite-clamp described. Not verified whether the camera is bounded.

## 2. Window movement

- Move: 3-finger doubletap-swipe or `Alt` + LMB drag moves one window; `Alt+Shift` + LMB drag moves the snapped cluster. Source: README.
- Snapping: enabled by default (`[snap] enabled = true`). Windows snap as edges approach. `gap = 12` canvas px, `outer_gap = 12`, `distance = 24` screen px to start snapping, `break_force = 32` screen px to break, `corners = true` aligns parallel edges, `centers = false` aligns midpoints. Snapped windows form an implicit cluster. Source: config reference, README.
- Grid: no grid snapping described. Snap is edge-to-edge against neighbours.
- Throwing with momentum: not documented. Not verified whether a released drag carries inertia.
- Auto-pan while dragging past the viewport edge: yes (README).
- Resize: `Alt` + 3-finger swipe or `Alt` + RMB resizes snapped window; `Alt+Shift` resizes alone. `resize_step = 20` px for keyboard. Source: README, config reference.
- Fit/fill: `Alt` + MMB or `Mod+M` fits snapped window (maximise/restore); `Mod+Shift+M` fits alone; `Mod` + MMB fills free space. Source: README.
- Collisions/overlap: the README says "window overlaps happen only on purpose". Snapping avoids overlap for snapped neighbours; non-snapped overlap is allowed. Not verified what happens on drop onto another window.
- Placement of new windows: `window_placement = "auto"`. Options described: snapped next to what is in view (default), viewport centre, or under cursor. `[[window_rules]]` can set `position` and `size`. `zoom.reset_on_new_window = false`. Source: README, config reference.
- Fullscreen: `Mod+F` fills screen with focused window; any canvas action (launch, navigate) exits it. Source: README. `Mod+M` fit-window centres viewport, resets zoom to 1.0 and resizes to screen; snapped neighbours move out of the way; toggling restores. Source: README.
- Widgets: `widget = true` (fixed to canvas, immovable, below normal windows, out of Alt-Tab) and `widget = "movable"`. `pinned_to_screen = true` ignores pan and zoom and floats above (toggle `Mod+T`). Source: README.
- Suspend: `suspend-window` (`Mod+Shift+Q`) replaces a window with a placeholder at the same canvas spot. Source: README.

## 3. Looks

- Zoom rendering: live scaled windows, not thumbnails, is what the README implies ("windows at their native size on an infinite 2D canvas, and your display is a camera"). Zoom is clamped between fit-all and native resolution, with no magnification (CLI doc). Note: an open issue, #37 "Magnifying zoom" (enhancement), asks for the opposite. Source: https://raw.githubusercontent.com/malbiruk/driftwm/main/docs/cli.md , https://github.com/malbiruk/driftwm/issues .
- Zoom details: `[zoom] step = 1.1` per keypress, `interact_min = 0.5` (windows below this zoom take no pointer input, 0 disables), `reset_on_activation = true`. Zoom min is effectively fit-all, not a number. Mouse wheel zooms on-canvas; `Mod` + scroll zooms at cursor. Source: config reference, README.
- Background: infinite, scrolls and zooms with the viewport. Modes: `default` (built-in dot grid), `shader` (GLSL, animated or static, optional texture), `tile` (PNG/JPG tiled, pyramidal TIFF, `mirror_tile`), `wallpaper` (single image, does not scroll or zoom), `none`. `cache_shader`, `cache_budget_mb = 128`, `animate_fps = 0` (every frame). Source: README, config reference.
- Decorations: server-side title bar, `Adwaita Sans` font if installed, `default_mode = "client"` (also `minimal`, `none`), `corner_radius = 10`, `shadow = true`, `title_bar_height = 25`, `bg_color #ffffff`, `fg_color #333333`, `border_width = 0`, opacity options, `blur = false` (frosted backdrop, Kawase blur with `blur_radius = 5`, `blur_strength = 1.5`, `animate_blur_fps = 20`). Source: config reference.
- Animations: `[effects] animation_speed = 0.5` ("Window animation easing factor"), `animation_scale = 0.95` (open and close grow or shrink amount). Camera pan and zoom are animated. Curves, durations and whether it is spring or easing: not verified (source tree did not reveal a named animation module; `src/render/` exists, `canvas.rs` exists, `src/shaders/`).
- Feel: the README emphasises trackpad-first design and "every gesture has a mouse or keyboard equivalent". No explicit design doc on feel.

## 4. Multi-monitor and regions

- Each monitor is an independent viewport on the same canvas. An outline per monitor shows the other viewports (`[output.outline]` colour, thickness 1, opacity 0.5). Source: README, config reference.
- Cursor crosses monitors; dragged windows move to the target viewport's canvas position. `Mod+Alt` + arrow sends window to adjacent output. Source: README.
- Per-output config: `[[outputs]]` with `name`, `scale`, `transform`, `position`, `mode`, `focus_placement`, `outer_gap`, hot corners (`threshold = 4`, actions default `none`, `disable_when_fullscreen` and `disable_while_dragging` default `true`). Source: config reference.
- Restore: `[session] restore_camera = true` restores each output's view. Source: config reference.
- Regions: a `src/region.rs` file exists (file tree). Issue #180 "Virtual Display/Canvas Regions" (enhancement) is open. Not verified what region.rs does. Source: https://github.com/malbiruk/driftwm/tree/main/src , https://github.com/malbiruk/driftwm/issues .
- Workspaces: none. Bookmarks are exported as workspaces over `ext-workspace-v1` for docks and taskbars; this is an export for tooling, not real workspaces. Source: README.

## 5. Config (main knobs and defaults)

Source: https://raw.githubusercontent.com/malbiruk/driftwm/main/docs/config.md

- `[navigation]`: `trackpad_speed 1.5`, `mouse_speed 1.0`, `touch_speed 1.0`, `drift 0.5`, `camera_speed 0.3`, `auto_navigate_on_close true`, `auto_navigate_on_click false`, `nudge_step 20`, `resize_step 20`, `pan_step 100.0`, `anchors []`.
- `[zoom]`: `step 1.1`, `trackpad_speed 1.0`, `mouse_speed 1.0`, `touch_speed 1.0`, `fit_padding 80.0`, `reset_on_new_window false`, `reset_on_activation true`, `interact_min 0.5`.
- `[snap]`: as in section 2.
- `[effects]`: `blur_radius 5`, `blur_strength 1.5`, `animate_blur_fps 20`, `animation_speed 0.5`, `animation_scale 0.95`.
- `[background]`: `type "default"`, `mirror_tile false`, `cache_shader false`, `transparent_shader false`, `cache_budget_mb 128`, `animate_fps 0`.
- `[touch]`: `swipe_threshold 15.0` mm, `pinch_in_threshold 0.85`, `pinch_out_threshold 1.15`, `tap_time 250` ms, `double_tap_time 300` ms, `hold_time 350` ms, `tap_travel 2.0` mm.
- `[gestures]`: `swipe_threshold 12.0` px, pinch thresholds as above.
- `[session]`: `suspend_on_close false`, `restore_windows true`, `restore_camera true`, `restore_bookmarks true`.
- `[backend]`: `wait_for_frame_completion false`, `disable_direct_scanout false`, `max_capture_fps 0`.
- Validation: `driftwm --check-config`. Missing file uses defaults, partial files merge. Bindings can be unbound with `"none"`. `driftwm msg` can run any action and inspect state (`state`, `bindings`, `subscribe`, `camera`, `zoom`, `bookmark`, `screenshot`), over a `0600` Unix socket. Source: config reference, CLI reference.
- Not found: zoom maximum, friction constant, spring stiffness. Not verified.

## 6. Known pain points and limits

- README "Limitations": experimental, "primarily built with AI"; X11 apps need xwayland-satellite (>= 0.7); build needs Rust 1.88+; nested sessions do not save or restore state unless `--session-file` is passed; some features need grim, slurp or xdg-desktop-portal backends. Source: README.
- Open issues (22 shown, zero closed shown on the issues page, so closed history not verified): https://github.com/malbiruk/driftwm/issues
  - #347 bug: X11 games (Dota 2) fail to create a render device on NVIDIA + XWayland after monitor changes.
  - #339: option to disable the internal panel when external monitors connect.
  - #331: cursor pinning or confinement for fullscreen apps.
  - #332: "adaptive-pan gesture that combines directional navigation and free panning".
  - #293 bug: blur cache invalidation and mask edge for layer-shell widgets.
  - #190 and #91: cross-GPU / PRIME support for outputs on secondary GPUs (help wanted).
  - #180: "Virtual Display/Canvas Regions".
  - #183: "Canvas settings (home position, size limit)".
  - #37: "Magnifying zoom".
  - #202: "Headless mode".
  - #145: window-specific scroll speed multiplier.
- Author-stated limits: the README says it is experimental. Not verified: performance or memory numbers (none found).

## 7. Compositor stack and licence

- Smithay: pinned git dependency `https://github.com/Smithay/smithay.git` at rev `4cf0b62028039661477d482ec4758b687d8f4392`, features include winit, udev, drm, gbm, libinput, libseat, egl, renderer_gl, wayland_frontend, desktop. Source: https://raw.githubusercontent.com/malbiruk/driftwm/main/Cargo.toml . The README says "Built on smithay" and "Borrows implementation details from niri" (README). Not wlroots.
- Other crates: cosmic-text 0.17 (fonts), image 0.25, tiff 0.11, calloop 0.14, toml 0.8, clap 4, tracy-client optional.
- Protocols: wlr-layer-shell, ext-workspace-v1, session lock, idle notify, 40+ protocols (README).
- Licence: GPL-3.0-or-later (README, Cargo.toml, repo page).
- Rust 1.88, edition 2024.

## Ideas worth considering for Ocean

1. Zoom bounds from fit-all to native with a hard no-magnify rule, plus `interact_min` (windows below a zoom threshold ignore pointer input). Consider a per-engine `interact_min`.
2. One scalar `drift` for momentum (0 disables) and a separate `camera_speed` easing factor, so coast and follow can be tuned independently.
3. Snap config with explicit `gap`, `outer_gap`, `distance` (screen px) and `break_force` (screen px), with `corners` and `centers` as separate toggles. Snapping to a cluster rather than to single windows, with `Alt+Shift` for cluster moves.
4. Fit-window that keeps snapped neighbours attached and restores on toggle (`Mod+M`), and a separate cluster-fit (`Mod+Shift+W`).
5. Bookmarks as canvas slots (`Mod+1-4` jump, `Mod+Shift+1-4` save) and exporting them as workspaces over `ext-workspace-v1` for docks, without real workspaces.
6. Per-output viewports on one canvas with an outline showing the other viewports, and `restore_camera` per output.
7. Widget and pinned-to-screen window classes (`widget`, `widget = "movable"`, `pinned_to_screen`) as window-rule flags, not separate engines.
8. Background modes (`default` dot grid, `shader`, `wallpaper` that does not scroll, `none`) with `cache_shader` and a memory budget (`cache_budget_mb`).
9. `driftwm msg`-style IPC that can subscribe to per-frame camera/zoom snapshots while animating, and a `--check-config` validator.
10. Animations: `animation_speed` and `animation_scale` (open/close grow or shrink to 0.95) as the only effect knobs, each with a default; avoid undocumented curves (driftwm's curves are not verified).
