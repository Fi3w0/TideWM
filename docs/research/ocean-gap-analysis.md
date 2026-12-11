# Ocean gap analysis: today vs driftwm and other canvas WMs

Date: 2026-12-10. Read-only analysis for the 0.93.0 -> 0.94.0 Ocean rework. TideWM claims come from the code at `541b61e` (0.92.75) with file:line. Reference claims come from `docs/research/ocean-driftwm.md` and `docs/research/ocean-canvas-survey.md`; where I could check them against the real driftwm source (read from `malbiruk/driftwm` main on 2026-12-10: `src/canvas.rs`, `src/state/viewport_animation.rs`, `src/layout/auto_placement.rs`) I say "verified in source". Everything else about the references is a lead.

Tags: **[look]** changes look or feel, Fi3w0 must pick. **[behaviour]** is a bug or missing mechanic fix whose result is not in dispute.

## 0. What Ocean is today, in one page

- The world is integer coordinates (`i32` rects, `ocean.rs`), one `OceanCamera { origin: f64 point, zoom: f64 }` per output (`ocean.rs:43`). Windows live in two kinds of place: **reefs** (BSP tiling zones, `ocean.rs:148`) and **floating** world rects (`ocean.rs:202`).
- New windows are inserted into the nearest reef's BSP tree (`ocean.rs:749 insert`). The implicit reef is one viewport in size and starts at the camera. So by default Ocean tiles exactly like Classic until you drag a window out. Reefs only grow to satisfy client minimums (`grow_reef_to_fit`, `ocean.rs:1365`).
- Camera motion is a fixed-duration tween: `OceanCameraMotion` (`ocean.rs:59`), `smoothstep` (`ocean.rs:91`), zoom interpolated geometrically, optional perpendicular "sway" arc (`ocean.rs:106`). Direct pointer pan bypasses it (`ocean.pan`, `ocean.rs:493`, duration zero).
- Config defaults (`config/spatial.rs:686-713`): `camera_step 480`, `camera_animation_ms 260`, `camera_sway 18`, `min_zoom 0.25`, `max_zoom 2.0`, `zoom_step 1.2`, `canvas_pan_button left`, `canvas_pan_requires_modifier false`, `freeform_windows true`, `smart_tiling true`, `shared_canvas false`, `canvas_guides true`, `canvas_grid_size 240`, `canvas_grid_alpha 0.10`, `canvas_marker true`, `canvas_marker_fade_ms 4200`. Docs: `DOCUMENTATION.md:789-905`.
- Ocean camera keybinds are **commented out** in the shipped keybinds (`config/defaults.rs:187-193`), so a fresh Ocean session has no keyboard pan or zoom.
- Minimap default chord is `Super+Space` (`config/spatial.rs:474`), hold to peek.

## (a) Camera pan: mouse, touchpad, keyboard, momentum

**Ocean has**
- Mouse: left-drag on **empty canvas only** (`canvas_pan.rs:21`, `under.is_none()`), 1:1 with the pointer, divided by zoom (`grabs/ocean_pan_grab.rs:111`). Optional modifier requirement and button choice.
- Touchpad: `pointer_modifier` + N-finger swipe pans over empty canvas or moves a window (`swipe_nav.rs:189-210`, `gestures.rs`). Plain two-finger scroll over empty canvas does nothing in Ocean (`input/axis.rs` has no pan branch; only Mod+vertical wheel zooms, `axis.rs:57-83`). Pinch is a discrete `pinch_in`/`pinch_out` action at scale <= 0.8 / >= 1.2 (`pinch_hold.rs:76-86`), not continuous.
- Keyboard: `ocean-pan-<dir>` moves `camera_step / zoom` (480 logical px) with a 260 ms smoothstep plus 18 px sway (`actions/ocean.rs:84-119`). Not bound by default.
- Momentum: none. `OceanPanGrab` keeps no velocity and release just stops (`ocean_pan_grab.rs:66-79`).

**References**
- driftwm: 3-finger swipe pans anywhere, trackpad scroll pans on canvas, Mod+LMB pans (even over windows), Mod+Ctrl+arrow keyboard pan, `trackpad_speed 1.5 / mouse_speed 1.0`. Momentum verified in source: sliding 80 ms velocity window using libinput event times (`canvas.rs:815-870`), exponential decay with half-life from the `drift` knob (default 0.5), speed dependent (slow scrolls stop sooner), stop under 15 px/s (`canvas.rs:880-965`), auto launch 50 ms after the last event for pads that send no axis stop (`viewport_animation.rs:25`).
- CanvasWM: example `friction 0.94`. Eagle Mode: inertia plus "magnetism".

**Gap and why it feels bad**
1. With the default BSP reef, the viewport is completely covered by tiles, so there is usually **no empty canvas to grab**. Mouse panning is effectively unavailable unless a gap or a free area exists. This is the single biggest "I cannot move around" cause. [look: mapping]
2. No scroll or swipe-anywhere pan, so a touchpad user must hold a modifier. [look]
3. No momentum. A drag ends dead; every pan is a precise drag, which is tiring on a large canvas. [look]
4. No default keyboard pan, no Ocean binds shipped. [behaviour to add actions, look to pick keys]

## (b) Zoom: range, anchor, smoothness, fit-all, magnify

**Ocean has**
- Range 0.25 to 2.0, step 1.2, hard `0.05..8` config bounds (`DOCUMENTATION.md:895-896`). So default is 8 steps down to 0.25 and magnifies up to 2x.
- Anchor: wheel zoom anchors on the pointer (`axis.rs:76-82`, `ocean.rs:598 zoom_at`); keyboard zoom anchors on viewport centre (`actions/ocean.rs:121-149`). `zoom_at` derives the origin from the anchor invariant every frame (`ocean.rs:132`), which is correct and was clearly fought for.
- Wheel zoom motion is `min(camera_animation_ms, 120)` ms (`axis.rs:80`); keyboard uses the full 260 ms.
- Windows render live and scaled (`PlacedWindow::view_scale`, `placement.rs:105,192`; `ocean.rs:1928`), pointer hit-testing follows scale. Good.
- `zoom_reset` (1.0) and bookmarks. **No fit-all, no fit-window, no "zoom to overview"** action exists (action list `config/actions.rs:416-429`). The minimap is the only overview and it is a schematic of coloured boxes with titles, not live windows (`visual/minimap.rs`, doc `DOCUMENTATION.md:963-995`).
- No `interact_min` (windows stay interactive at 0.25).

**References**
- driftwm: `Mod+W` fit-all (`fit_padding 80`), zoom clamped between fit-all and 1.0, no magnification, `interact_min 0.5` (windows below that take no pointer input), `step 1.1`, `reset_on_activation true`, `reset_on_new_window false`. Wheel zooms on canvas, Mod+scroll at cursor.
- Phantomat: Ctrl+wheel/pinch, `min_zoom/max_zoom/zoom_step`, `Ctrl+0` fit all, `Ctrl+F` frame selected, zoom-out overview with type-to-find.
- Eagle Mode: content live at every depth.

**Gap and why it feels bad**
1. **Retarget bug in the tween.** `zoom_at`, `center_on_rect` and `pan` all start from the *sampled* current camera (`ocean.rs:437-463`, `current = ensure_camera`) and restart a smoothstep whose derivative is zero at t=0. With a touchpad or fast wheel sending an event every 8-16 ms, each new 120 ms segment advances only a few percent before the next retarget replaces it. The result is a mushy, laggy, stop-start zoom whose effective speed depends on event rate. A held zoom key (30 Hz repeat) accelerates and stalls in waves. Also, `target = current / step^n` is computed from the sampled value (`axis.rs:73-75`), not the previous target, so fast notches lose steps. [behaviour]
2. No fit-all / frame-window means the only way out of a lost state is the hold-minimap or bookmarks. [behaviour for actions, look for key]
3. Default magnification to 2.0 plus no `interact_min` is a policy question (see Q3). [look]

## (c) Focus navigation

**Ocean has**
- `focus-<dir>` uses camera-projected world rects and a directional score (`state/ocean.rs:1165`, `state/mod.rs:1344 directional_score`). The camera moves only if the target is not in `render_placements` at all (`focus.rs:2242`, `already_visible`); a partly clipped window is "visible" so the camera does not move and focus lands on a window with its edge off-screen. When it moves it **centres** the target (`center_on_rect`, `ocean.rs:630`) over 260 ms with 18 px sway, and never changes zoom, so a window bigger than the viewport at current zoom is still cropped.
- `ocean-center-focused`, `workspace:N` app slots (jump to Nth opened window, `DOCUMENTATION.md:808-826`), named bookmarks, minimap click-to-travel (`state/ocean.rs:185`), compass edge glow toward off-screen windows (`DOCUMENTATION.md:~935`), new-window reveal (`state/ocean.rs:81`, centres only when not fully visible).
- **Activation recentres unconditionally** (`focus.rs:1855-1880`): any xdg-activation, including a window that is already fully visible, runs `center_on_rect`. The camera jumps under the user, which is "camera fighting the user".
- No type-to-find, no most-recently-used cycle that moves the camera, no focus-nearest-by-drag.

**References**
- driftwm: Mod+arrow focus nearest and "scroll into view" in a cluster or centre from outside; Alt-Tab MRU with commit on release; `auto_navigate_on_close true`, `auto_navigate_on_click false`; `Mod+C` centre; bookmarks 1-4; anchors. Pans unless the window is already fully visible.
- Phantomat: Super+arrow focus + camera follows; Super+Ctrl+G zoomed overview with title/app search then Enter jumps; clickable undistorted minimap.
- CanvasWM: Super+arrow jumps to nearest window.

**Gap**: partial-visibility handling, activation recentre, no search/jump list, no MRU. [behaviour for the first two; type-to-find and MRU are look/feel additions]

## (d) Window movement: drag, throw, snapping, clusters

**Ocean has**
- Mod+left-drag moves a floating window; zoom-aware (`move_grab.rs:67-70` divides by `view_scale`); tiled windows swap inside the reef (`ocean_tile_move_grab.rs`) or detach per `freeform_windows`/`smart_tiling` (`DOCUMENTATION.md:~870`). Drop near a tile re-attaches (`smart_attach_ocean_floating`, `state/ocean.rs:23`). Move/resize use integer world positions (`to_i32_round`, `move_grab.rs:68`).
- Snapping is Classic's **screen-zone** snap (halves/quarters/fullscreen at the output edges, `snap.rs`, `move_grab.rs:61`) reused in Ocean. It snaps to the *monitor* edge, which is meaningless on a canvas where the monitor is a moving camera. No window-to-window edge snap, no gap/break force, no clusters.
- No auto-pan when the pointer reaches a screen edge during a drag (TODO item 22 "Edge scrolling during drag", unticked). A window can only be carried within the current view; moving it far means drop, pan, grab again.
- "Throw": only render-only cosmetic float physics (`float_physics { tier }`, `state/physics.rs`); logical position does not coast. Fi3w0 judged the full tier "good enough" (TODO ledger).
- Ocean refuses `move-window-to` / `resize-window-to` until the rework (TODO `Milestone 0.93.0 -> 0.94.0`). There is no keyboard nudge or keyboard resize equivalent for free windows.

**References**
- driftwm: Alt+LMB moves, Alt+Shift+LMB moves the snapped cluster; snap `gap 12`, `distance 24` screen px, `break_force 32` screen px, `corners true`, `centers false`; auto-pan while dragging past the edge (`edge_pan zone 100, speed 4-10`, 180 px/s per unit, `viewport_animation.rs:28`); `resize_step`/`nudge_step 20`. Throw with inertia: not documented.
- Phantomat/CanvasWM: grid snap (`snap_size`) or edge snap (`gap 10`, `activation_distance 20`, `break_force 50`), Super+Shift+arrow nudge, undo/redo, tidy-by-app.

**Gap**: the missing edge-pan makes large-canvas arrangement a chore; screen-zone snap on a canvas is a mismatch (and can fire accidentally when dragging near a monitor edge while the camera is panned); no keyboard move. [edge-pan: behaviour; window snapping model: look; keyboard nudge: behaviour]

## (e) Placement of new windows

**Ocean has**: BSP insert into the reef nearest the camera centre or beside the focused window (`ocean.rs:749-840`), with the reveal pan if it ended up off-camera (`state/ocean.rs:81`, called from `xdg_shell.rs:1552`). Rules can float/pin a window (`xdg_shell.rs:1455-1485`). No placement policy option.

**References**: driftwm `window_placement = auto` puts the window snapped beside the focused window's cluster, preferring the free side nearest the viewport centre (verified in source: `auto_placement.rs`, BFS of the cluster, full-fit then partial-fit, `VIEWPORT_DEADZONE 8`), alternatives viewport centre / under cursor, rules can set `position`/`size`. Phantomat `canvas.auto_place` with `placement_gap`.

**Gap**: this is the core of why Ocean does not feel like a canvas. Opening a 4th terminal shrinks three others, nothing ever uses the canvas, and pan/zoom have nothing to navigate. Reefs are a Classic-in-a-box model. [look: whole-model decision, Q1]

## (f) Fullscreen, maximise, fit

**Ocean has**: fullscreen renders at the output rect, ignores camera and zoom, own stack layer (`state/render.rs:578-587`). Maximize renders at the tiling area, also camera-independent (`render.rs:589-598`). Both are screen-space overlays that leave the window's world rect untouched. Reveal skips fullscreen/maximized (`state/ocean.rs:84-86`). Fit-window: none.

**References**: driftwm fullscreen fills the screen and any canvas action exits it; `Mod+M` fit-window centres the viewport, resets zoom 1.0, resizes to screen and moves snapped neighbours out of the way, toggle restores; `Mod+Shift+M` fit alone. Phantomat `Super+T` fills screen, `Ctrl+F` frames.

**Gap**: sound for fullscreen. Maximize being a screen overlay means panning with a maximized window leaves a stuck floating panel; a canvas "fit window to view" (camera moves, window does not) is missing. [behaviour for maximize semantic; fit-window is look]

## (g) Multi-monitor

**Ocean has**: independent camera per output; `shared_canvas = false` default so each monitor has its own window set and reefs; `true` lets cameras see each other's windows (`DOCUMENTATION.md:789-826`, `ocean.rs:1003-1062`). Minimap shows other outputs' viewports as frames in shared mode. Keyboard actions use `primary_output()` (pointer or focus output, `output_owner.rs:143`), which is sensible. Islands: Classic->Ocean spreads outputs on disjoint worlds.

**References**: driftwm: each monitor an independent viewport on **one** canvas, outline of other viewports, windows cross monitors, `restore_camera`. Phantomat: `linked_screens` default on, adjacent parts of one canvas, windows span monitors, opt-out for independent cameras.

**Gap**: Ocean's default is the opposite of both references; two monitors behave as two separate Oceans, so the "infinite canvas" feeling and cross-monitor drag do not exist unless `shared_canvas` is turned on, and even then there is no viewport outline on the canvas itself. Camera and bookmarks are not persisted across restarts or engine switches (documented, `DOCUMENTATION.md`). [look: Q5]

## (h) Visuals

**Ocean has**
- Guide grid (analytic shader, `visual/ocean_canvas.rs`): world anchored, hard-coded cyan `[0.25,0.78,0.92]` (`state/ocean.rs:~170`), line grid of 240 world px, density changes in x4 jumps below 32 screen px (`ocean_canvas.rs:43-46`) with **no cross-fade**, so lines pop as you zoom. Opacity 0.10 (`canvas_grid_alpha`). A centre marker appears after movement and fades in 4.2 s. Both are dormant when idle (zero frames). The wallpaper is a fixed layer-shell or compositor wallpaper; **no parallax** and no dot/grid style choice.
- Caustics overlay is wallpaper-level and unrelated to the camera (`visual/caustics.rs` has no camera input).
- Windows scaled live; positions rounded to whole logical pixels in view space with a residual to avoid 1 px shifts (`ocean_view.rs:11-55`, fix in 0.92.64). TODO notes residual: sub-pixel placement and physics/anchor unit mismatch (`TODO.md:402-410`).
- Animations: camera is smoothstep 260 ms plus sway; window open/close effects are the shared engine (`window_animation.rs`). Compass glow and minimap are bioluminescent themed.

**References**: driftwm: dot-grid default background that scrolls and zooms, shader/tile/wallpaper modes, `cache_budget_mb`, animated blur. Phantomat: parallax wallpaper (`parallax.*`), `background_dim` during navigation, optional lens distortion. CanvasWM: dots/image/shader/solid backgrounds, shader gets `u_camera`/`u_zoom`.

**Gap**: the grid is the right idea, but pops at zoom thresholds and has no style choice (dots vs lines), no colour option, no wallpaper parallax. The camera tween shape (smoothstep + sway) is the opposite of the "springy chase" feel in driftwm. [look: all of it]

## (i) Gesture parity with mouse and keyboard

| Action | Mouse | Touchpad | Keyboard |
| --- | --- | --- | --- |
| Pan | empty canvas drag only | Mod + N-finger swipe, empty canvas only | `ocean-pan-*` (unbound) |
| Zoom | Mod+wheel (pointer anchored) | Mod + scroll, or discrete pinch action | `ocean-zoom-*` (unbound), centre anchored |
| Move window | Mod+LMB | Mod + N-finger swipe | none (refused) |
| Resize | Mod+RMB | none | none |
| Overview | hold chord, click | none | hold chord |
| Focus nearest | none (click) | swipe action possible | `focus-<dir>` (unbound in Ocean section) |

Gaps: no pan or zoom from a plain scroll or 3-finger swipe, no continuous pinch zoom, no pan-over-windows. driftwm promises "every gesture has a mouse or keyboard equivalent"; Ocean has gestures that only exist as modifier chords. [look]

## (j) Pinned and widget windows

**Ocean has**: screen pins (`OceanScreenPin`, `ocean.rs:173`, `pin_to_screen` `ocean.rs:1762`, `toggle-pin`, window-rule `pin`): the window ignores pan and zoom and stays on its monitor, view scale preserved. Pins are dropped from the minimap (`DOCUMENTATION.md:975`).

**Missing**: world-fixed widgets (immovable, below normal windows, out of focus cycling; driftwm `widget = true` / `"movable"`), and a "canvas layer" for layer-shell clients. [behaviour for the class; rule syntax is look-adjacent]

## Rough edges and likely bugs in current code paths

1. Retarget velocity break and lost steps (see (b)). `ocean.rs:437-463`, `axis.rs:73-80`, `actions/ocean.rs:84,121`.
2. `activate_toplevel` always centres, even when fully visible (`focus.rs:1855-1880`).
3. `focus_direction` treats partly clipped windows as visible (`focus.rs:2242`), so focus can land on an off-screen edge.
4. Window-sized targets ignore zoom: `center_on_rect` never zooms, so a big window at 2x stays cropped.
5. Floating drag uses monitor-edge snap zones in Ocean (`move_grab.rs:61`), which depend on the screen, not the canvas.
6. No edge pan during drag (TODO item 22).
7. `OceanPanGrab` pointer-focus churn: focus is cleared during the pan and re-resolved at release (`ocean_pan_grab.rs:66-79`); `camera_revision` bumps every motion event and wakes buoyancy/compass resyncs (`physics.rs:520-527`). Probably fine, but worth a perf look with 20+ floating windows.
8. Known and still open (TODO ledger `TODO.md:402-410`): window positions rounded to whole logical px (a 1.25x display shows 0.8 px steps); animations sample `Instant::now()` several times per frame instead of presentation time; in physics, bounce amplitude and edge test are about 1/zoom off.
9. Grid pops at density thresholds (`ocean_canvas.rs:43-46`).
10. History note (`docs/agents/history.md:1138`): Ocean's camera was already called "comparatively primitive next to DriftWM" with edge-pan, momentum, `interact_min`, `reset_on_*` and session persistence all absent. None of them has landed since.
11. Reef coordinate quirk: configured reefs and bookmarks are startup-owned (`DOCUMENTATION.md:~820`), so the Ocean cannot be arranged at runtime beyond dragging.

Known complaints in the repo: TODO milestone line (`TODO.md:128-133`), the physics stutter ledger, and `docs/agents/history.md:1138`. `docs/tasks/` has no Ocean card yet.

## Ranked improvements

Scored by comfort impact over effort. Effort: S under a day, M a few days, L a week or more.

### Tier 1: fix first (feel problems, low and medium effort)

| # | Item | Effort | Tag |
| --- | --- | --- | --- |
| 1 | Make camera motion retargetable and velocity-continuous (target-chasing lerp or critically damped spring, frame-rate independent). Fixes stalled wheel/touchpad zoom, key-repeat pan, stacked presses. Wheel/key zoom compute from the previous *target*, not the sampled value. | M | [behaviour] (curve choice is [look], Q2) |
| 2 | Plain two-finger scroll / 3-finger swipe pans the canvas, including over windows; Mod+LMB-drag-anywhere or a pointer bind that pans over windows. Add a separate config switch for speed. | S-M | [look] |
| 3 | Pan momentum on release, speed-dependent decay, single `drift` knob, off switch (driftwm model, verified). | M | [look] |
| 4 | Ship Ocean binds and add `ocean-fit-all` and `ocean-frame-focused` (fit window with padding, zoom-aware), plus `ocean-home`. Sensible defaults, no Ctrl+arrow collision. | S | [behaviour] actions, [look] default keys |
| 5 | Activation and focus-follow: move the camera only when the target is not fully visible; minimal "scroll into view" when partly clipped; never recentre a fully visible window; optional zoom-to-fit when target exceeds the view. | S | [behaviour] |
| 6 | Edge pan while dragging a window (zone, speed range, off switch). Already queued as TODO 22. | M | [behaviour] |
| 7 | Stop applying Classic's screen-zone snap to Ocean floaters (it depends on the monitor, not the canvas); window-to-window edge snap comes later with the snapping model. | S | [behaviour] |
| 8 | Grid cross-fades between density levels; colour/style in config; keep zero idle cost. | S | [look] |
| 9 | Keyboard nudge and resize for free windows, and unblock `move-window-to`/`resize-window-to` in Ocean (world coordinates). | M | [behaviour] |

### Tier 2: core rework (large impact, needs design)

| # | Item | Effort | Tag |
| --- | --- | --- | --- |
| 10 | New-window placement policy: free placement beside the focused window or at the viewport centre without resizing others, reefs become opt-in zones. | L | [look] |
| 11 | Window-to-window snapping with gap, distance, break force, clusters and cluster move; auto-placement that fills free space next to the cluster. | L | [look] |
| 12 | Overview/zoom-out mode: fit-all with live windows, type-to-find, Enter jumps; the minimap stays as schematic or becomes live (reuse `PlacedWindow::preview`, `docs/tasks/overview-plan.md` P4 "Ocean lens"). | L | [look] |
| 13 | Shared canvas by default with per-output viewport outlines, cross-monitor drag, per-output `restore_camera`. | M-L | [look] |
| 14 | Session persistence of cameras and runtime bookmarks across restart and engine switch. | M | [behaviour] |
| 15 | `interact_min`, `reset_on_new_window`, `reset_on_activation` zoom policies as config switches. | S-M | [look] |
| 16 | Widget and world-fixed window classes via window rules. | M | [behaviour] |

### Tier 3: nice later

- Parallax wallpaper tied to camera and zoom (Phantomat), `background_dim` while navigating. [look]
- Tidy by app grid with undo/redo (Phantomat). [look]
- Magnetism / zoom settle points (Eagle Mode). [look]
- Flick-to-travel gesture, hold gestures. [look]
- Bookmarks exported as `ext-workspace` groups (already partly via app slots). [behaviour]
- Sub-pixel window placement (needs a decision, TODO ledger residual (a)). [look]
- Lens distortion, blur strength during zoom. [look]
- Throw with real inertia for released windows (logical, not cosmetic). [look]

## Design questions Fi3w0 must answer before any code

1. **How should a new window be placed?** (A) keep BSP reef tiling as today (Classic/niri-like), (B) free placement beside the focused window's cluster, never resizing others, with snap (driftwm `window_placement = auto`, verified in source), (C) viewport centre or under cursor (driftwm alternatives, Phantomat `auto_place`). Reefs could stay as an opt-in per-window or per-rule zone.
2. **What should the camera feel like?** (A) chase-a-target exponential lerp, always retargetable, `camera_speed` knob (driftwm, verified), (B) fixed-duration ease kept but made velocity-continuous, with or without the sway arc (today's feel fixed), (C) critically damped spring (Eagle Mode style kinetic, also the style the overview plan already uses). And separately: momentum on pan release on or off by default, one `drift` knob (driftwm) versus a friction multiplier (CanvasWM 0.94).
3. **How far in and out, and how do you get an overview?** (A) driftwm: zoom between fit-all and 1.0, no magnification, `interact_min 0.5`, `Mod+W` fit-all. (B) Phantomat: free min/max range, magnify allowed, `Ctrl+0` fit all, zoomed-out search overview (type to find). (C) keep 0.25 to 2.0 and add only fit-all and frame-window, minimap stays schematic.
4. **What drives mouse and touchpad navigation by default?** (A) driftwm: 3-finger swipe pans anywhere, plain scroll pans, Mod+LMB pans, Mod+scroll zooms, pinch zooms. (B) Phantomat: middle-drag pans, Ctrl+wheel zoom, optional Space+drag. (C) current: Mod chords, empty-canvas drag, scroll goes to the client. Includes whether window drag past the screen edge auto-pans.
5. **One canvas across monitors, or one per monitor?** (A) keep independent, `shared_canvas` opt in (today). (B) driftwm: each monitor a viewport on one canvas, outlines of other viewports, windows cross over. (C) Phantomat `linked_screens` default: monitors show adjacent parts of one canvas and move together, window can span two screens, opt out for independent.
