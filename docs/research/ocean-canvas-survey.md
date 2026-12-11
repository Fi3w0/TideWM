# Ocean canvas survey: infinite-canvas and zoomable desktops

Research date: 2026-12-10. Primary sources only (repos, READMEs, project pages, GitHub API metadata). Stars, push dates and licences come from the GitHub API unless noted. "Not verified" marks anything I could not confirm from a primary source.

driftwm is excluded on request (another agent covers it). Dropped from the shortlist: EndlessWM (https://github.com/peterfajdiga/EndlessWM, a horizontal scrolling WM, not a canvas), LaikaWM (https://github.com/ianmartinez/laikawm, snapping only, "all screenshots are mockups"), InfiniteGlass (https://lists.freedesktop.org/archives/xorg-devel/2019-November/058325.html, 2019 X-era, no longer maintained as far as I can tell; not verified), and niri's built-in Overview (https://github.com/niri-wm/niri/wiki/Overview, a zoomed-out workspace view, not a canvas).

## 1. Phantomat (Hyprland plugin)

- **What it is:** "A zoomable, infinite-canvas window manager for Hyprland" (repo description). Windows sit on one 2D plane instead of workspaces. Origin is a fork of hyprland-scroll-overview by yayuuu, per the README. https://github.com/kaolti/phantomat
- **Requirements:** README says Hyprland 0.56 or newer with the Lua config, GCC 15 or newer, and Hyprland dev headers. Plugin must be rebuilt after Hyprland updates (`scripts/install.sh`). The README also has a troubleshooting line implying each build targets one exact Hyprland version. Contradiction noted, not resolved. https://github.com/kaolti/phantomat
- **Navigation:**
  - Pan: middle-drag (primary). Space + left-drag is optional, off by default (`canvas.space_pan`). `input.pan_sensitivity` sets speed.
  - Zoom: CTRL + wheel, or pinch. `canvas.zoom_step`, `canvas.min_zoom`, `canvas.max_zoom`.
  - Keyboard: SUPER + arrows focus the nearest window in that direction, and the camera follows.
  - Zoomed-out view on SUPER + CTRL + G: arrows select, CTRL + arrows pan, CTRL + = / - zoom.
  - Inertia: not described.
  - Source: https://github.com/kaolti/phantomat (README; the wiki URL redirects to the same README)
- **Moving, placing, snapping:**
  - SUPER + left-drag moves, SUPER + right-drag resizes. SUPER + SHIFT + arrows nudges one grid step (hold to repeat).
  - Snap to grid: `canvas.snap_enabled`, `canvas.snap_size`. Grid look via `canvas.grid_*`.
  - `canvas.auto_place` puts new windows near the active camera, gap from `canvas.placement_gap`.
  - CTRL + A tidies all windows onto the grid, grouped by app (`canvas.arrange_context_grouping`, `canvas.arrange_size_similarity`, `canvas.arrange_resize_limit`).
  - CTRL + Z / CTRL + SHIFT + Z undo and redo. CTRL + F frames the selected window; CTRL + 0 fits all. SUPER + T fills the screen; SUPER + O pins a window to the screen.
  - Source: https://github.com/kaolti/phantomat
- **Overview and minimap:** SUPER + CTRL + G zooms out with a search bar. Typing matches titles and app names, Enter jumps. `canvas.minimap_*` controls size, margin and opacity; the minimap is undistorted and clicking it jumps the view. https://github.com/kaolti/phantomat
- **Zoomed windows:** README says "transformed Wayland windows", menus and fullscreen work "as on a normal desktop". Whether zoomed windows are live surfaces or snapshots is not stated. Inference: live. Not verified.
- **Look:** `wallpaper`, `blur`, `blur_strength`; `canvas.background_dim` in navigation mode; `parallax.enabled` / `parallax.strength` / `parallax.depth` (wallpaper moves slower than windows, shrinks when zoomed out). Lens: `distortion.enabled`, `distortion.strength` (0 is flat), edge blur, vignette, chromatic fringing, custom shader path. Animation: `animation.enabled`, `animation.speed`, `animation.bezier`. https://github.com/kaolti/phantomat
- **Multi-monitor:** `canvas.linked_screens` (default on per README): screens show adjacent parts of one canvas and move together; a window can span two screens. Off gives each screen its own camera. SUPER + F fullscreens on one screen only. https://github.com/kaolti/phantomat
- **Config names/defaults:** README gives defaults only for `canvas.linked_screens` (on), `canvas.space_pan` (off), `canvas.places` (off, experimental). Others are listed without defaults; the defaults are probably in `examples/spatialoverview.lua` (not checked).
- **Maturity:** 252 stars, 25 forks, 597 commits on main, 7 open issues, 10 PRs. Last push 2026-10-08, last repo update 2026-12-09. Language C++. Licence BSD-3-Clause. https://api.github.com/repos/kaolti/phantomat

## 2. CanvasWM (standalone Smithay compositor)

- **What it is:** "An infinite canvas Wayland compositor — arrange windows freely on a zoomable 2D surface." Rust, built on Smithay 0.7 (per README badge). https://github.com/Fanaperana/canvaswm
- **Navigation:**
  - Pan: SUPER + left-drag. SUPER + arrows jump to nearest window. `pan_step = 100`.
  - Zoom: SUPER + = / -, or SUPER + scroll zooms at cursor. README claims "smooth zoom (scroll + pinch)" but the roadmap lists touchpad gestures (three-finger pan, pinch) as unchecked. Pinch support is therefore unclear. Not verified.
  - Inertia: "physics-based pan with natural deceleration". Example config: `scroll.speed = 1.5`, `friction = 0.94`. The page labels these as example values, not defaults.
  - Source: https://github.com/Fanaperana/canvaswm
- **Placement:** free placement, 8-direction resize. ALT + LMB move, ALT + RMB resize. SUPER + C centres focused window, SUPER + Shift + arrows nudges, SUPER + Home toggles a home position. Snap: `snap.enabled`, `gap = 10`, `activation_distance = 20`, `break_force = 50` (example values).
- **Overview:** a "live overview panel" (minimap) showing all windows and the viewport. Zoom-to-fit SUPER + W with `zoom.fit_padding = 100.0`.
- **Look:** rounded corners, shadows, server-side borders. Background modes: shader, image, dots, solid. Shader receives `u_time`, `u_camera`, `u_zoom`, `u_resolution`. Camera animation speed `navigation.animation_speed = 0.3`.
- **Multi-monitor:** not covered on the page. Not verified.
- **Config:** `~/.config/canvaswm/` in TOML, JSON or YAML, hot-reload, `--check-config`, window rules (`app_id`, `pinned`, `opacity`).
- **Maturity:** 5 stars, 1 fork, 27 commits, 1 open PR. Last push 2026-10-29. Licence MIT. https://api.github.com/repos/Fanaperana/canvaswm

## 3. Dragonfruit (Mango-based canvas compositor, wlroots)

- **What it is:** "An infinite-canvas Wayland compositor forked from Mango." Removes Mango's tiling layouts and replaces them with a canvas. Inspired by vxwm. Model: "your screen being a camera looking at part of [an infinite plane]". https://codeberg.org/central-lambda-group/dragonfruit
- **Navigation:** README describes panning to windows and zooming out. No keybindings or gestures on the repo page. The canvas docs (`docs/window-management/canvas.md`) were not reachable (404 via two URLs), so bindings, inertia and placement are not verified.
- **Other features from the repo page:** per-tag canvas (each tag has its own canvas); draggable workspace overview where windows can be dragged between tags; Mango's easymotion-style label jump; "logarithmic app switcher"; GLSL background shaders so camera motion is visible with no windows; "infinite borders"; hot-reload config compatible with stock Mango config; IPC via `dfmsg`. https://codeberg.org/central-lambda-group/dragonfruit
- **Multi-monitor, zoomed rendering:** not stated on the repo page. Not verified.
- **Maturity:** Codeberg, 5 stars, 3 watchers, 1 fork, 6 releases. Last commit 2026-12-10 (very recent, but a CI tweak). Language C 97%. Licence GPL-3.0. https://codeberg.org/central-lambda-group/dragonfruit

## 4. Nourish (Rust, Smithay/WGPU-based desktop, Vulkan)

- **What it is:** repo description "Nourish OS. The modern way of using a computer." Site describes "A simple next-gen desktop for work." Wayland compositor with an infinite zoomable canvas ("worlds"); X11 apps run through XWayland per the site. https://nourish.snowies.com and https://github.com/y5-snowies/nourish
- **Navigation:** site says "Glide across all your work instead of digging through stacks." Gesture: with MX Master mice, hold the gesture button and flick to fly across the canvas. A keyboard shortcut opens the world picker. Pan/zoom keys, inertia: not described. Not verified.
- **Placement:** windows can be grouped, lined up and spaced evenly. A window can be fullscreened within its group, or the group collapsed to its name. Snapping not described.
- **Zoomed windows:** "Zoom into any window — video stays crisp, text stays readable." Rendering uses Vulkan with a GLES fallback. Suggests live surfaces; not verified.
- **Overview, multi-monitor, config:** not described on the site. Layouts saved automatically. Not verified.
- **Source caveat:** Phoronix (https://www.phoronix.com/news/Nourish-Wayland-Compositor) reports it as a Vulkan, Rust, Smithay/WGPU compositor with "infinite" zoom and pan. The Phoronix page returned 403 to my fetch, so I used the search snippet only. Abit (https://abit.ee/en/soft/operating-systems/nourish-wayland-compositor-rust-linux-window-manager-open-source-vulkan-en) reports a 1.0.0 release in late June 2026 and mixed licensing; AUR (https://aur.archlinux.org/packages/nourish-bin) lists 1.5.0. Version conflict, not resolved.
- **Maturity:** 240 stars, Apache-2.0, Rust, last push 2026-09-04. https://api.github.com/repos/y5-snowies/nourish

## 5. Eagle Mode (precedent: zoomable user interface, not a WM)

- **What it is:** "a zoomable user interface (ZUI) with file manager, file viewers, games, and more." Runs on X11/desktop, not a Wayland WM. Latest release 0.96.4 (per tarball name). Page "Last Update: 2026-01-10". https://eaglemode.sourceforge.net/ and https://sourceforge.net/projects/eaglemode/
- **Navigation:** "the user can visit almost everything simply by zooming in"; "virtually unlimited depth of zooming"; "animated navigation with kinetic effects (inertia, friction, and magnetism)". Magnetism means the view settles on a sensible zoom level. Keyboard/mouse specifics not captured. Not verified.
- **Why it matters:** the best-documented precedent for inertia with magnetism and content that is live at every zoom depth.
- **Licence:** GPLv3. Maturity: long-running; exact star counts not checked.

## Comparison

| Project | Stack / form | Licence | Stars | Last push | Pan / zoom | Zoomed windows | Multi-monitor | Overview |
|---|---|---|---|---|---|---|---|---|
| Phantomat | Hyprland plugin, C++ | BSD-3 | 252 | 2026-10-08 | Middle-drag / CTRL+wheel, pinch | Not verified (probably live) | `linked_screens`, one shared canvas by default | Zoom-out + search, clickable minimap |
| CanvasWM | Standalone, Rust, Smithay 0.7 | MIT | 5 | 2026-10-29 | SUPER+drag / SUPER+scroll, momentum | Not stated | Not covered | Live minimap, zoom-to-fit |
| Dragonfruit | Standalone, C, wlroots/Mango base | GPL-3.0 | 5 | 2026-12-10 | Not stated on repo page | Not stated | Not stated | Draggable tag overview, label jump |
| Nourish | Standalone, Rust, Vulkan | Apache-2.0 | 240 | 2026-09-04 | Flick gesture (MX Master), pan/zoom not detailed | Live-looking, not verified | Not stated | World picker |
| Eagle Mode | Desktop ZUI app, not a WM, C++ | GPLv3 | not checked | 2026-01-10 (page) | Zoom into anything, kinetic inertia + magnetism | Content live at every depth | Not stated | n/a |

## Ideas worth considering for Ocean

1. **Directional focus, camera follows** (Phantomat, `SUPER + arrows`; CanvasWM also). Focus the nearest window in the pressed direction and pan the camera to it. Cheap, and matches a canvas model better than workspace cycling.
2. **Zoom-out search** (Phantomat, `SUPER + CTRL + G` then type). Typing filters by title or app name, Enter jumps the camera. Works without a minimap.
3. **Tidy by app, with undo** (Phantomat, `CTRL + A` tidy and `CTRL + Z` / `CTRL + SHIFT + Z`). Grid-tidy grouped by app, with undo and redo.
4. **Inertia with magnetism** (Eagle Mode, "kinetic effects (inertia, friction, and magnetism)"; CanvasWM, friction 0.94 as an example). Momentum pan that settles on a sensible zoom or window edge.
5. **One shared desk, per-monitor opt-out** (Phantomat, `canvas.linked_screens`). Default-on shared canvas, windows that can span monitors, with a switch to independent cameras. Ocean's `ocean { shared_canvas = true }` is the opposite default; worth comparing.
6. **Parallax wallpaper tied to camera zoom** (Phantomat, `parallax.*`; Dragonfruit, GLSL backgrounds that move with the camera). Makes motion readable when the canvas is empty. Needs its own config switch per house rules.
7. **Flick gesture to travel** (Nourish, MX Master gesture button flick). A single gesture to jump across the canvas. Gesture source is hardware-specific; treat as optional.
8. **Per-workspace canvas, with a draggable overview** (Dragonfruit, per-tag canvas plus overview where windows are dragged between tags). Maps onto Ocean's reefs idea. Not verified in detail.
9. **Clickable undistorted minimap** (Phantomat, `canvas.minimap_*`; CanvasWM live overview panel). Click to jump; the minimap stays the same aspect ratio.
10. **Frame and fit shortcuts** (Phantomat `CTRL + F` frame selected, `CTRL + 0` fit all; CanvasWM `SUPER + W` zoom-to-fit). Two keys: frame the focused window, fit the whole canvas.

Not verified: Dragonfruit canvas bindings (docs URL 404), Nourish pan/zoom details and config, Phantomat zoomed-window rendering. Re-check before designing against them.
