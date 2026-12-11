# TideWM: Technical Report

The quick technical picture: what TideWM is built from, what works, what's been tested on real hardware, and how to build it. For the pitch, see [README.md](README.md). For every config key, action and IPC request, see [DOCUMENTATION.md](DOCUMENTATION.md).

## What it is

A Wayland compositor written in Rust on [Smithay](https://github.com/Smithay/smithay). Underneath is a complete tiling window manager: BSP, master/stack and cascade layouts, workspaces, multi-monitor, layer shell, IPC and XWayland. On top sits the water look (ripples, waves, glass, shadows, physics), and every piece of it is a config toggle.

Current version: **0.93.0**, beta. 1.0 waits for a wider real-hardware pass (Intel, hybrid laptops, more distros).

## Architecture

- **Two backends.** `winit` runs TideWM nested inside your current desktop (safe to try, the main dev loop). `udev`/DRM is the real standalone session you log into.
- **Three spatial engines**, switchable live with `tidectl engine` or a config reload, carrying every open window across:
  - **Classic:** numbered workspaces per monitor, with the Depth Deck for parking tiles.
  - **Ocean:** one zoomable 2D canvas with a camera per monitor.
  - **Scroll:** a scrolling strip of apps per monitor, niri-style.

  How they relate: [SPATIAL_MODEL.md](SPATIAL_MODEL.md). Scroll is covered [below](#scroll-engine).
- **XWayland** through [`xwayland-satellite`](https://github.com/Supreeeme/xwayland-satellite), so X11 apps arrive as ordinary Wayland windows. Override-redirect overlays without an X11 parent (Steam toasts, recorder overlays) use a read-only observer to recover their map position and avoid compositor decoration or focus on map. Matching is best-effort; see the [XWayland reference](DOCUMENTATION.md#xwayland--).
- **One render pipeline.** Glass, shadows, rounding, borders and animations are drawn once per frame from a shared window-placement snapshot. The same path feeds both backends, screenshots, screen sharing and workspace transitions, so an effect never needs a second implementation.
- **Monitor navigation:** directional or named `focus-monitor` actions restore recent window focus; `move-window-to-monitor` actions transfer the focused window to the destination active workspace, and Scroll adds whole-column transfers with `move-column-to-monitor`. Classic/Scroll also support whole-workspace transfers, keeping the number when free or selecting the first free slot. Focus and pointer follow using live logical output geometry. Multi-output protocol tests cover all three engines, groups, floating/pinned and fullscreen/maximized windows; the actions were also checked natively on two monitors (2026-11-02).
- **Config:** [Wave](WAVE.md), data on the surface and Lua underneath. It's hot-reloaded, and a broken edit never half-applies.
- **Memory:** about 50 MB PSS for plain tiling and 60–70 MB with the full water stack on AMD. About 100 MB on NVIDIA, a third of which is the driver's own mappings. 2 GB is a hard ceiling for feature growth, not a target.
- **Depth (background-window screensaver):** after `depth.after` without focus a window falls asleep. Rendering stops answering its frame callbacks and the Depth tick trickles one per second (niri's offscreen throttle), and the deep looks also set `xdg_toplevel.suspended`; waking clears both. Busy clients (idle inhibitor, capture target, fullscreen, a window whose dialog has focus, a running PipeWire audio or video stream matched by pid) never sleep. Looks (`dim`, `desaturate`, `last-frame`, `color`, `image`) reuse the border shader, the rounded-surface shader and the shared artwork loader. It does not pause processes or reduce app memory. See [`depth { }`](DOCUMENTATION.md#depth--).

## Scroll engine

Scroll gives every monitor its own strip of apps that you slide along, niri-style. New apps join the strip instead of shrinking the ones already there, and an app never ends up half on one monitor and half on another. Apps are also only ever told they are on their own monitor: a column scrolled off the edge does not count as being on the neighbouring screen, so it keeps that monitor's scale and size. Groups, glass, shadows, animations, screenshots and screen sharing work exactly as in Classic and Ocean.

### Switching

```sh
tidectl engine scroll
tidectl engine classic   # or ocean, to go back
```

This switches the running session without touching your config. To make Scroll your default, set `engine = scroll` in `config.wave`. You can also bind it, for example `bind $mod+Ctrl+S { engine:scroll }`. A switch is refused while the screen is locked, while a launcher or other exclusive-keyboard layer is open, during a drag or gesture, while a pointer button or grab is held, or when no output is live; `tidectl engine` returns the reason. When a config reload requests an engine change while one of those blocks is active, TideWM shows a toast naming the reason and retries every 250 ms for up to 60 s until the block clears.

### Configuration

Every key is optional, reloads live and is measured against the monitor's usable area. These are the defaults:

```wave
scroll {
    workspaces           = separate               # or sections
    orientation          = horizontal             # or vertical
    tile_proportion      = 0.5                    # 0.1 – 1.0 of the viewport
    center_focused       = never                  # always, on-overflow
    always_center_single = false
    preset_widths        = [0.333, 0.5, 0.667]
    preset_heights       = [0.333, 0.5, 0.667]
    pages                = false
    gesture_distance     = 1200
    gesture_invert       = false
    float_anchor         = screen                 # or strip
    float_rescue         = true
    stack                = hybrid                 # fit, scroll, hybrid
    stack_height         = 0.5
    stack_min_height     = 0.33
    workspace_scroll     = true                   # vertical workspace camera
    workspace_scroll_duration = 220ms
}
```

- **`tile_proportion`** is how much of the screen a new app takes:
  - `1.0` fills the screen;
  - `0.94` leaves a narrow peek of the neighbors;
  - `0.5` fits two apps side by side.

  Apps you resized by hand keep their own size.
- **`center_focused`:**
  - `always` keeps the focused column in the middle, even the first, last or only one;
  - `on-overflow` centers a column only when it isn't already fully on screen;
  - `never` moves the strip only as far as needed.

  `true` and `false` mean `always` and `never`.
- **`always_center_single`:** a workspace with just one column keeps it centered.
- **`preset_widths`:** the widths `switch-preset-width` steps through.
- **`orientation`:** horizontal or vertical strips. A `workspace_rule { workspace = N  orientation = vertical }` overrides it for one workspace number (ignored under `workspaces = sections`, which shares one strip). For a free 2D layout, use Ocean.
- **`stack`:** horizontal Scroll can keep a column's windows readable and let the column overflow: `hybrid` divides the height until `stack_min_height`, then scrolls; `scroll` uses `stack_height` per window; `fit` always divides. The stack camera is per column and remembers its position; `focus-up`/`down` reveals a window, `scroll-up`/`down` pans half a viewport, and `Super+wheel` up/down pans continuously. Workspace scrolling is a separate vertical axis and is not involved.
- **`workspace_scroll`:** `workspace-down`/`workspace-up` slide vertically between workspaces (the previous one stays live underneath) while the columns keep scrolling horizontally. `workspace_scroll = false` makes those actions switch instantly; `workspace_scroll_duration` sets the slide length. Only `workspaces = separate`; scratchpads and Ocean do not participate. No keybinds are added automatically.
- **`workspaces`:** `separate` gives each workspace its own strip and scroll position. `sections` lays a monitor's workspaces end to end in one strip, and switching workspace jumps to its section. In both modes, scratchpads stay separate, and floating windows float above the strip or stay on it (see `float_anchor`).
- **`gesture_distance`:** how far a touchpad swipe travels per screen. The swipe uses your workspace-swipe finger count.
- **`gesture_invert`:** reverses which way that swipe pans the strip, for touchpads or habits where it feels backwards.
- **`float_anchor`:** `screen` keeps floating windows where they are on the monitor while the strip scrolls. `strip` leaves each one at its spot on the strip, so it scrolls away with the columns and comes back when you return. Pinned windows and scratchpads always stay on screen. `toggle-float-anchor` flips it until the next reload.
- **`float_rescue`:** with `float_anchor = strip`, a floating window the strip can no longer scroll to (because the apps around it closed) comes back onto the screen. Set `false` to leave it off-screen. Switching to an off-screen floating window with the keyboard or Alt+Tab scrolls the strip to it.
- **Spacing** comes from the global `gaps`.

A nearly full-width setup with neighbor peeks:

```wave
scroll {
    tile_proportion = 0.94
    center_focused  = always
}
gaps = 8
```

### Pages

`pages = true` turns the strip into pages for a tiling feel that still scrolls. A page is as wide as a column (`tile_proportion`; `1.0` gives full-screen pages, `0.94` with `center_focused` keeps the neighbors peeking in) and holds one or two windows that always fill it: side by side, or top and bottom in a vertical strip. New apps open on a new page; the view always shows whole pages, moving focus between the two windows of a page never moves it, and `scroll-left/right` flips whole pages. `swap-*` along the strip swaps the two windows, moves a window out of its page at the edge, or joins it to a neighbor page with room; `resize-*` moves the divider (each window keeps at least 20%). Nothing moves between pages on its own. Details: [DOCUMENTATION.md](DOCUMENTATION.md#scroll-pages).

```wave
scroll {
    pages = true
}
```

### Moving around

Scroll uses your existing binds. It adds none of its own.

A column holds one app or several stacked ones. The table is for horizontal strips; on vertical strips the two directions trade places.

| Action | In Scroll |
| --- | --- |
| `focus-left/right` | Focus the next column, on the app you last used there, and slide it into view |
| `focus-up/down` | Focus the app above or below in the same column |
| `swap-left/right` | Move the whole column along the strip |
| `swap-up/down` | Move the app up or down inside its column |
| `resize-left/right` | Make the column narrower or wider |
| `resize-up/down` | Make the app shorter or taller inside a shared column |
| `consume-or-expel-left/right` | Alone: join the column on that side. Sharing a column: leave it for a new column on that side |
| `consume-into-column` | Pull the next column's first app into this column |
| `expel-from-column` | Move the app out into its own column, right after |
| `switch-preset-width` | Step the column through `preset_widths` |
| `switch-preset-width-back` | The same, the other way |
| `set-column-width:<v>` | `50%`, `800` (pixels), or `+10%`/`-10%`/`+100` from the current width |
| `switch-preset-height` / `switch-preset-height-back` | Step a window in a shared column through `preset_heights` |
| `set-window-height:<v>` / `reset-window-height` | Set or adjust a window's share of its column, or restore equal weights |
| `move-column-to-workspace:<n\|name>` | Move the whole focused column to another workspace |
| `move-column-to-monitor-*` / `move-column-to-monitor:<name>` | Move the whole focused column to another monitor |
| `maximize-column` | Full width, and back to the old width |
| `expand-column` | Fill the space the other fully visible columns leave |
| `center-column` | Center the column once, even at the ends of the strip |
| `focus-column-first/last` | Jump to the first or last column |
| `focus-column-right-or-first` / `focus-column-left-or-last` | Next or previous column, wrapping at the ends |
| `focus-window-top/bottom` | Jump to the first or last app in the column |
| `move-column-first/last` | Move the column to the start or end |
| `toggle-column-tabbed` | Turn the column into tabs (one app shown, a tab bar on top), and back |
| `scroll-left/right/up/down` | Slide the strip half a screen |
| `toggle-float-anchor` | Floating windows follow the screen or stay on the strip, until the next reload |
| Mod + right-drag | Drag sideways to resize the column, up/down to resize the app in a shared column |
| Mod + left-drag | Drop near a tile's left or right edge for a new column there, near its top or bottom to join that column, or in the middle to swap. A highlight shows where it lands |
| Touchpad swipe | Slide the strip with your fingers |

New apps open as their own column right after the focused column, never in the middle of it. If a new app slid the strip and you close it without scrolling or focusing anything else, the strip goes back to where it was. Closing the top app of a column keeps the rest of the column and its width.

Focusing with the mouse never moves the strip: hovering with `focus_follows_mouse`, clicking, touch and tablet pens all leave it alone. You can cross to another monitor or click a neighbor's peek without anything sliding away. Keyboard focus, `tidectl focus-window` / `focus-app` and notification clicks do bring the app into view. When the strip slides under a still mouse, the app now under the pointer gets the wheel and clicks right away.

Switching between Classic and Scroll keeps your layout trees intact. Switching to or from Ocean converts the layout, and Ocean's camera history and bookmarks don't carry over.

For tools: each `tidectl outputs` entry has a `scroll` object (`offset`, `orientation` of the active workspace, `workspaces`), each `workspaces` entry has a `scroll_orientation`, each `windows` entry says which column and row it's in, and `tidectl subscribe scroll` streams the strip's columns whenever they move or change. The full key reference is in [DOCUMENTATION.md](DOCUMENTATION.md#scroll-spatial-engine).

## Feature status

| Area | Status |
| --- | --- |
| Tiling: BSP, master/stack, cascade, floating layout, snapping | Done; first-map floats center within usable output bounds, dialogs (parented directly or through `xdg-foreign-v2`, or `xdg-dialog-v1` modal) float on their own and center over the parent on its output in every engine, browser Picture-in-Picture floats; `output = focused` resolves retained focus independently of the pointer. |
| Workspaces, scratchpads, pinning, window groups (tabs), fullscreen, maximize | Done |
| Classic, Ocean and Scroll engines, live switching | Done. Classic's BSP fit search is bounded (`layout_fit.rs`), so 100 windows switch in without a hang (verified live, 0.92.65; Scroll->Classic took 0.66 s at 100 windows). Subtree minimums are memoized once per layout pass (`layout_minimum.rs`), so that switch is now about 0.5 ms in the release test fixture (native recheck pending). Classic ignores client minimum sizes (`ClientMinimums::Ignore`): its only floors are one pixel per tile, the gaps and the 5 to 95 % split ratio band. A client that draws past its tile is cropped to it in `window_surface.rs` (`PlacedWindow::tile`, popups exempt) and its input is cut at the tile edge (`state/tile_clip.rs`). Ocean reefs still lay out with client minimums (`layout_honouring_client_minimums`). |
| Multi-monitor, hotplug, mixed scale, dragging tiles between monitors | Done |
| Workspaces return to their home monitor on replug | Classic and Scroll: automated (unit and fixture tests), nested with virtual outputs, and verified natively on DP-4 (three unplug/replug cycles, 0.92.55). Ocean keeps no homes (design pending). |
| Monitor mirroring | One output shows another's picture, scaled to fit with black bars (`output { mirror }`, `mirror-output`, `unmirror-output`). Automated tests, nested winit verification, and verified natively on NVIDIA (DP-4 onto HDMI-A-2 and unmirror, 0.92.55); AMD still unverified. |
| Monitor identity and preferred mode | Make, model and serial come from TideWM's own bounds-checked EDID base-block parser (`src/backend/edid.rs`, no libdisplay-info) and reach `wl_output`, xdg-output, wlr-output-management heads and `tidectl outputs`. A connector that flags no preferred mode falls back to the EDID's first detailed timing, then the automatic mode (`src/backend/native_mode.rs`). Unit tested with synthetic EDIDs; native check pending. |
| Layer shell (bars, launchers, wallpapers, lock screens) | Done; includes runtime `hide-layer`/`show-layer`/`toggle-layer` actions and `tidectl hidden-layers` (verified natively with Abyssal bar, 0.92.55) |
| Client blur (`ext-background-effect-v1`) | Done (`background_effect = true` by default). Serves blur regions for toplevels and layer surfaces through the frost pipeline (capped at 64 region ops); live reload adds/retracts the global. Protocol-tested and verified nested; native check under Abyssal pending. |
| XWayland | Via xwayland-satellite. Native 0.91.32 retest exposed client moves after mapping; 0.91.33 follows owner moves through optional RECORD support. Native acceptance, late-record association and Ocean/Scroll anchoring remain follow-ups. X11 apps get the largest output scale through a helper that owns XSETTINGS and pins `Xft.dpi` (`pin_x11_scale`, default on; nested readback verified, native retest pending). |
| Screenshots, per-window capture, clipboard, session lock | Done; per-window capture canvas and rendering use the same source-output scale, preserving client subsurfaces/popups. |
| Screen sharing (OBS, Discord) through TideWM's own portal | Done with `--features screencast`. Supports built-in redesigned picker (live previews, Screens desk layout and Windows card tabs, desktop-entry names and PNG icons, Remember switch, fade animation; verified live with OBS on DP-4, 0.92.55), external `screencast { chooser_cmd }`, and shell IPC mode (`screencast { chooser_ipc }`, `screencast-choose` event, `screencast-answer`). Portal ScreenCast v6: restore tokens (`screencast { restore, remember_default }`, OBS remember verified across relog, 0.92.59; list tokens for several sources), `multiple` with one PipeWire stream per chosen source, per-stream `mapping_id` and `pipewire-serial` (nested over a private bus; real multi-stream clients pending), and chooser-supplied region sources cropped from the output readback, MemFd only (nested, frame matched a grim crop pixel for pixel), also picked in the built-in picker through its "Share part of a screen" button, which runs the `pick-region` drag (`tide_core/region_pick.rs`, `state/region_pick.rs`, drawn by `visual/region_overlay.rs`; fixture-tested and checked nested, native check pending), plus `tidectl screencast forget` / `screencast-forget` epoch invalidation (verified live with Discord, 0.92.63). Casts offer a framerate range up to the shown output's refresh (`screencast { max_fps }` caps it) and pace at the negotiated rate. Cursor modes Hidden, Embedded and Metadata (`SPA_META_Cursor`, 64x64 default up to 256x256 BGRA, resent on change and every 60 frames; verified live with Discord, 0.92.55). Streams offer DMA-BUF first (`screencast { dmabuf = true }` default) and fall back to MemFd when unsupported, disabled, or for output casts while a `block_capture` layer rule exists. Hidden-window casts (other workspace, off-strip in Scroll, off-camera in Ocean, parked tab) resolve `owner_output_of_surface` and pace frame callbacks via `state/hidden_cast.rs` until 250 ms after the last capture (verified live with Discord hidden workspace on 0.92.59 and off-strip on 0.92.63; OBS hidden-window and AMD checks pending). Live retarget (`screencast-target`), resize/mode renegotiation (250 ms rate limit) and `rule { is_cast_target }` verified live with Discord (0.92.55). A blocked window capture clears to opaque black; adding or removing `rule { block_capture }` by live reload during a window share takes effect at once (verified live with Discord, 0.92.65). |
| Global shortcuts portal (Discord push-to-talk, OBS hotkeys) | `org.freedesktop.impl.portal.GlobalShortcuts` version 1 with `--features screencast`, on the same D-Bus connection as the ScreenCast backend (`src/screencast/global_shortcuts_portal.rs`). Sessions and triggers live on the compositor thread (`src/tide_core/global_shortcuts/`); press and release emit `Activated` and `Deactivated`. Unit tested and checked nested over `busctl`; native check with real Discord pending. |
| Screenshot portal (Flatpak screenshots, colour pickers) | `org.freedesktop.impl.portal.Screenshot` version 2 with `--features screencast`, on the same D-Bus connection (`src/screencast/screenshot_portal.rs`). `Screenshot` queues one monitor-stream capture per output on the compositor thread (`screenshot_request.rs`), joins them by layout (`screenshot_compose.rs`) and writes a private PNG under the cache directory (`screenshot_file.rs`). `PickColor` hands a socket pair to the `pick-color` flow. An `interactive` `Screenshot` hands one to the `pick-region` flow the same way (`screenshot_region.rs`) and then captures only the picked output, cropped to the rectangle (`Shot::crop`, `screenshot_compose::crop`); the drag is the consent for sandboxed apps (response 1 on Escape, close or timeout). Unit tested and checked nested over a private D-Bus session (drag, right click cancel, `Request.Close` mid-drag, crop pixel-equal to the full screenshot); native check with a Flatpak app and a browser pending. |
| Input binds: hold (`:hold`), pointer buttons (`BTN_*`), devices, lid/DPMS | Hold keybinds (`:hold`, `:hold=<ms>`, `input { hold_delay = 400 }`) and pointer-button binds (`BTN_*`, `:click`/`:drag`/`:release`, `begin-move`/`begin-resize`, `input { bind_drag_threshold = 8 }`) verified live (0.92.55). Key flags `:release`, `:locked`, `:repeat`, `:cooldown=<ms>` and wheel binds (`WheelUp`..`WheelRight`) are implemented (unit, fixture and nested tests; native check owed), as is `focus_time_ms` in window snapshots and the `focus-changed` event. Trackpoint/trackball config, `cursor { theme, size }`, lid-close panel disable and DPMS input wake are implemented. |
| Wave scripting: timers, `lua_memory_limit`, pattern bounds, error lines | `tide.after`, `tide.every`, `tide.cancel` verified live (0.92.55). Lua heap cap `lua_memory_limit` (default 256 MiB), bounded string pattern matcher (1,000,000 step budget), one-line Wave blocks, and Wave-accurate Lua error line mapping are done. |
| IPC and `tidectl` | Queries (`outputs`, `workspaces`, `windows`, `layers`, `hidden-layers`, `devices`, `binds`, `screencasts`, `global-shortcuts`, `overview`, `diagnostics` with `config_error`, `perf` with per-output redraw sources, `ebb-stats`), actions (`reload` exits 1 on failure, `screencast stop/target/answer/forget`, `shader list/new`), event stream (`window`, `workspace`, `focus`, `urgent`, `depth`, `config` with `{ok, error}`, `layout`, `device`, `output`, `mode`, `engine`, `scroll`, `ebb`, `bell`, `screencast`, `screencast-choose`, `overview`), plus `doctor`, `report`, and panic `crash.log`. Done. |
| Window scopes (`on <criteria>: <action>`) | One grammar in `config/window_scope.rs`, parsed by `parse_action`, so binds, `tidectl`, IPC and Wave share it. Identity criteria reuse the window rule matcher. Window actions run once on a subject surface (`actions/subject.rs`); every-match and most-recent-match semantics, bounded criteria and values. Unit and protocol-fixture tested. |
| Accessibility (`--features accessibility`) | `org.freedesktop.a11y.KeyboardMonitor` (Orca caller ACL on `org.gnome.Orca.KeyboardMonitor`, works on lock screen with Ctrl/Alt VT protection, skips while shortcuts-inhibited) and AccessKit AT-SPI tree (`src/accessibility/`). Automated tests; native Orca check pending. |
| System-font / CJK text fallback | `fontconfig` (`fc-match`) + `ttf-parser` glyph rasterizer for compositor-drawn text when the bundled font lacks a script (verified live with CJK titles in overview, 0.92.55). |
| Water stack: ripples, wave transitions, water/frost glass, shadows, gradient borders, viscosity, sway, buoyancy, caustics, currents | Done |
| Animated border pacing | `border { animation_fps }` (default 60, `0` follows refresh): an output whose only animation is a border draws one frame per border step, woken by the udev maintenance timer (one wake per step, at the step boundary) or the winit tick, with the border clock quantized to `1/fps`; any other animation keeps the output's full-rate chain. Unit tested and checked nested; native retest pending. |
| Frame-only commits | A window commit that changes nothing the renderer reads (no new buffer or damage, same size, viewport, subsurface layout, opaque region, alpha, blur region and window geometry), such as Firefox ticking its refresh driver, asks for no frame. Its frame callbacks are answered by the `max_fps` timer one retrace (or one overview card slot) after the last answer. Commits with presentation feedback or a FIFO barrier render as before. Fixture-tested and checked nested (Firefox: 71 to 0 frames/s on the desktop, 30 to 0 in the overview); native retest pending. |
| Custom GLSL shaders (up to four chained passes) and experimental presets | Done; includes embedded `preset:` files (`gauss-h`/`gauss-v`, `acrylic`, `tinted-frost`, `gradient-tint`, `prism`, `grayscale`, `crt`) and `tidectl shader list`/`new` (presets verified live on kitty, 0.92.63). |
| Full-screen output shaders (`shader { scope = output }`, `toggle-output-shader`) | One offscreen frame per active output drawn with damage tracking, then one shader pass per stage; the output leaves direct scanout and async flips while an effect is on. Static effects add no frames, a `u_time`/`u_delta` effect draws every refresh. Unit tested (software EGL pass tests), checked nested, and verified live on NVIDIA (grayscale toggle, 0.92.55); AMD still unverified. |
| Ocean canvas: camera, placement, overview | Done. The camera chases a target at `ocean { camera_speed }` per second with pan momentum (`drift`), so repeated input never stalls (`ocean_chase.rs`, `config/ocean_nav.rs`). Touchpad swipe, scroll and pinch, `drag_modifier`+drag, edge panning and `ocean-fit-all` / `ocean-frame-window` navigate the canvas. New windows open beside the focused one at their own size (`ocean { placement = beside }`, default; `reef` keeps tiling) and wrap into rows. `ocean-overview` zooms out to every window with type-to-find (`ocean { overview { } }`). Automated (unit and fixture tests) and nested; the 0.92.84 build was confirmed natively by Fi3w0 (2026-12-11). |
| Floating-window ocean physics, Ocean compass and minimap | Done; compass and minimap confirmed live (2026-12-10, 0.92.55); `full` physics updated in 0.92.56 to exact frame-time substepping and single-rounded zoomed Ocean drags, retested live on 0.92.59 ("better, some stutter; good enough"). |
| Live workspace overview (`overview { live = true }`, Classic and Scroll) | Done; fixture-tested, tested nested, and verified live on NVIDIA (0.92.55). |
| Overview spread (`toggle-overview:spread`, flat grid of every window, Classic and Scroll) | Done; fixture-tested, tested nested, and verified live on NVIDIA (0.92.29 close fade, 0.92.55 open/close); Ocean keeps the schematic overview. |
| Hardware cursors, explicit sync, direct scanout, tearing, VRR | Direct scanout verified natively on fractional-scale fullscreen (2,094/2,094 clear frames); atomic async page flips (tearing) implemented behind opt-in `allow_tearing` via a raw `drm-rs` `FB_ID`-only commit beside `DrmCompositor` (native retest pending). `tidectl perf` reports DRM async flip capabilities, submitted async flips, and fallback counts by reason. Position-only hardware cursor changes keep tearing through the legacy cursor move ioctl (`async_cursor_move`, default on, `Transform::Normal` outputs with one cursor plane); ioctl time is counted (native retest pending). |
| Open-file limit (`src/fd_limit.rs`) | Done; soft `RLIMIT_NOFILE` raised to the hard limit at startup (cap 1048576), original limit restored in every spawned child, `tidectl perf` open fds, `tidectl doctor` `file descriptors` check, rate-limited EMFILE warning, and failed accepts on the Wayland and IPC sockets pause the source for 250 ms (`tide_core/accept_backoff.rs`) instead of ending or spinning the event loop. Nested only; native retest with about 100 clients pending |
| Multi-GPU client offload | Done; not yet tested on a hybrid laptop |
| AUR package | Not yet |

## Ebb resource monitoring (0.91.2–0.91.24)

Ebb adds bounded in-memory PSS/fd/texture-estimate history, growth and
retained-reference findings, `tidectl ebb stats`, and a generic `ebb-warning`
IPC event. Native idle maintenance can return free glibc heap pages; musl skips
that operation. Phase 2 adds out-of-view eviction of rebuildable `render.gpu`
caches, map shrinking, per-mode hidden delays, caps that gate both cache and
heap trimming, per-app `rule { ebb = ... }`, generated `ebb.wave` with
`tidectl ebb init`, manual `tidectl ebb run [--deep]` passes, and optional kernel
PSI pressure triggers. Phase 3 (0.91.24) adds a per-app "who holds what" list
to `tidectl ebb stats`, an `ebb-pressure` event shells can react to, and two
report-only findings (constant redraws with nothing to draw, costly pointer
motion). It adds no dependency. Since then, a sample's PSS and open-file
reads run on one idle worker thread that returns plain numbers through a
calloop channel (nested NVIDIA: main-loop sample cost fell from a median
1.5 ms to under 0.1 ms). Multi-day soak evidence
remains planned. Phase 2 passes were exercised on a native session (manual
light/deep runs); pressure delivery was fixed in 0.91.24 and checked with real
kernel pressure in a nested session, while real eviction of a surviving cache,
native pressure and screens-off passes remain unverified. See
[the Ebb reference](DOCUMENTATION.md#ebb) for settings,
scopes and limitations. No memory-saving or cross-compositor performance claim
follows from the implementation.

The optional NVIDIA driver profile is now packaged (0.91.3), with a host-side
`tidectl doctor` installation check. One live-desktop screenshot comparison
settled at 109 MiB without versus 49 MiB with it in driver-reported process GPU
memory; RAM growth was unchanged. That is scoped hardware evidence, not a
universal or long-session guarantee. See [profile setup and rollback](packaging/README.md#nvidia-profile).

## Hardware

| Hardware | Status |
| --- | --- |
| **AMD** | Main development hardware. Standalone session, the whole water stack, touchpad gestures and Ocean are verified here. |
| **NVIDIA** | Daily driver on an RTX 3060 (proprietary driver, open kernel modules) with two monitors at mixed scale (1.0 and 1.25). Glass, shaders, screen sharing, XWayland, games and all three engines work. Idle: about 0.5% of one CPU core and 69 MB of compositor VRAM. |
| **Intel** | Untested. Reports welcome. |
| **Hybrid AMD + NVIDIA laptops** | GPU selection and offload are implemented and unit-tested, but not yet run end to end on a laptop. |

**Distros:** Arch and Gentoo are fully supported and tested. On Gentoo, both systemd and OpenRC work. Fedora, Debian/Ubuntu, openSUSE, Void and NixOS have build instructions or packages and should work, but they get less testing. TideWM needs no particular init system: libseat and libudev are enough, so it runs under OpenRC, runit, s6 or systemd alike.

## Building

**Rust:** stable, 1.88 or newer.

| Library | Notes |
| --- | --- |
| `pkg-config` | Build only |
| `wayland` | Client, server and EGL libraries |
| `libudev` | `systemd-libs` on systemd distros, `eudev` or `libudev-zero` elsewhere |
| `libinput`, `libxkbcommon`, `libdrm` | |
| `mesa` | `libEGL`, `libgbm` |
| `pixman` | Scales the hardware cursor on fractional-scale outputs |
| `libseat` | `seatd`, or systemd-logind |
| `libpipewire` | Only with `--features screencast` (`install.sh` always enables it) |
| `clang` / `libclang` | Build only, and only with `--features screencast` (`install.sh` always enables it) |

```bash
# Arch (add clang and pipewire for screencast)
sudo pacman -S pkg-config wayland systemd-libs libinput libxkbcommon mesa libdrm pixman seatd

# Gentoo, systemd or OpenRC (skip sys-fs/eudev if systemd is installed; add llvm-core/clang and media-video/pipewire for screencast)
sudo emerge --ask dev-util/pkgconf dev-libs/wayland dev-libs/libinput \
    x11-libs/libxkbcommon media-libs/mesa x11-libs/libdrm x11-libs/pixman sys-auth/seatd sys-fs/eudev

# Fedora (add clang and pipewire-devel for screencast)
sudo dnf install pkgconf-pkg-config wayland-devel systemd-devel libinput-devel \
    libxkbcommon-devel mesa-libEGL-devel mesa-libgbm-devel libdrm-devel pixman-devel libseat-devel

# Debian / Ubuntu (add libclang-dev and libpipewire-0.3-dev for screencast)
sudo apt install pkg-config libwayland-dev libudev-dev libinput-dev \
    libxkbcommon-dev libegl1-mesa-dev libgbm-dev libdrm-dev libpixman-1-dev libseat-dev

# openSUSE (add clang and pipewire-devel for screencast)
sudo zypper install pkgconf-pkg-config wayland-devel libudev-devel libinput-devel \
    libxkbcommon-devel Mesa-libEGL-devel Mesa-libgbm-devel libdrm-devel libpixman-1-0-devel libseat-devel

# Void (add clang and pipewire-devel for screencast)
sudo xbps-install -S pkg-config wayland-devel eudev-libudev-devel libinput-devel \
    libxkbcommon-devel MesaLib-devel libdrm-devel pixman-devel libseat-devel seatd
```

If a package name is wrong on your distro, the library list above is what matters, and an [issue](https://github.com/Fi3w0/TideWM/issues/new/choose) helps everyone.

**Without systemd** (Void, Artix, Gentoo OpenRC, ...), libseat needs a seat manager: run seatd and add your user to its group, or use elogind. On Void with runit:

```bash
sudo ln -s /etc/sv/seatd /var/service/
sudo usermod -aG _seatd "$USER"   # log out and back in
```

There is no systemd user bus, so start TideWM from a TTY as `dbus-run-session TideWM` if portals, screen sharing or tray apps need a session bus. The systemd environment export and `tidectl doctor`'s journal and core-dump checks quietly skip when systemd isn't there.

Optional: [`xwayland-satellite`](https://github.com/Supreeeme/xwayland-satellite) for X11 apps (`xwayland.enabled = false` turns it off).

```bash
git clone https://github.com/Fi3w0/TideWM.git
cd TideWM
cargo build --release --locked --features screencast   # add `,accessibility` for Orca/AT-SPI support
```

Or skip all of this and install a real package: [packaging/README.md](packaging/README.md).

### Running

```bash
cargo run --locked --features screencast
```

TideWM picks the backend itself: nested when `WAYLAND_DISPLAY` or `DISPLAY` is set, standalone otherwise.

To log in from a display manager (SDDM, GDM, greetd), run `./install.sh`. It installs the `TideWM` binary (capitalized: the session file expects exactly that name), `tidectl`, the session entry and its icon, the portal files, chooser schemas/examples, license notices, and the optional NVIDIA profile (build `wavefmt` separately with `cargo build --release --locked --bin wavefmt` if needed). Run it again after pulling to update.

### Screen sharing

TideWM owns the screencast and portal D-Bus names (`org.gnome.Mutter.ScreenCast`, `org.freedesktop.impl.portal.desktop.tidewm` and `.TideWM`, and with `accessibility` also `org.freedesktop.a11y.Manager`) as a single owner per session bus. A second TideWM on the same bus, such as a nested test session, joins the bus queue and logs a warning for each occupied name; it never replaces the running one and takes the names over only if the owner exits. A nested session on a host bus with another compositor takes only names nobody holds. Run a nested TideWM inside its own `dbus-run-session` anyway if you want to test sharing in it.

Discord, OBS and other screen-sharing apps go through `xdg-desktop-portal`. TideWM ships its own ScreenCast backend, so you don't need the GNOME portal stack:

```bash
cargo build --release --locked --features screencast
sudo cp share/xdg-desktop-portal/tidewm.portal /usr/share/xdg-desktop-portal/portals/
sudo cp share/xdg-desktop-portal/tidewm-portals.conf /usr/share/xdg-desktop-portal/
```

The same build and files also route the GlobalShortcuts and Screenshot portals to TideWM, so Discord push-to-talk and OBS hotkeys work while another window has focus, and screenshot tools and colour pickers work. Everything except screen sharing, global shortcuts and screenshots (file chooser, settings, printing) goes to `xdg-desktop-portal-gtk`, so install it too. Log in through TideWM's own session entry so the portal sees `XDG_CURRENT_DESKTOP=tidewm`. Streams offer DMA-BUF first (`screencast { dmabuf = true }` by default) and fall back to shared memory (MemFd) when the consumer or driver cannot import DMA-BUF, when `dmabuf = false`, or for output casts while a `block_capture` layer rule is configured.

## Roadmap

- **Wider hardware coverage:** Intel GPUs and an end-to-end hybrid-laptop run.
- **Scroll:** feel-tuning of the new column features on real hardware.
- **Ocean physics on real hardware:** compass and minimap confirmed live (2026-12-10); `full` floating physics was smoothed in 0.92.56 and confirmed usable in live retest (0.92.59).
- **Feel tuning:** viscosity, sway, depth timing and transition presets get refined against real use.
- **Lower VRAM:** measure large glass windows before considering a shared blur buffer per monitor.
- **Design-pending ideas:** tide contexts and workspace depth-moods, which need a design conversation first.
- **AUR package.**

## Docs map

- [README.md](README.md): the pitch and quick start
- [DOCUMENTATION.md](DOCUMENTATION.md): every config key, action and IPC request
- [WAVE.md](WAVE.md): the config format
- [SPATIAL_MODEL.md](SPATIAL_MODEL.md): Classic, Ocean and Scroll
- [Scroll engine](#scroll-engine): the Scroll guide, in this file
- [CHANGELOG.md](CHANGELOG.md): what changed, in short; [DEV_CHANGELOG.md](DEV_CHANGELOG.md) has the full detail
- [packaging/README.md](packaging/README.md): distro packages
- [CONTRIBUTING.md](CONTRIBUTING.md), [SECURITY.md](SECURITY.md), [LICENSING.md](LICENSING.md)
