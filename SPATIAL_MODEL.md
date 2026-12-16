# TideWM spatial model

TideWM is one compositor with three spatial engines. The engine decides where windows live and how you move between them; everything else (water effects, glass, animations, rules, IPC, protocols) works the same in all three.

Set your default with `engine = classic|scroll|ocean` in `config.wave`, or switch live with `tidectl engine <name>` without closing any windows.

| Engine | Mental model | Workspaces | Highlights |
| --- | --- | --- | --- |
| **Classic** | Tiled workspaces per monitor | Numbered per monitor | BSP, master/stack, cascade, floating, Depth Deck |
| **Scroll** | Endless strip of columns (niri-style) | Separate strips or one sectioned strip | Stacked/tabbed columns, pages, vertical workspace scroll, Depth Deck |
| **Ocean** | Infinite 2D zoomable canvas | None (bookmarks & reefs instead) | Free placement, local BSP reefs, pan/zoom camera, compass, minimap |

## Classic

Numbered workspaces per monitor, each with its own tiling layout (BSP, master/stack, cascade, or floating).

### Depth Deck (Classic & Scroll)

An opt-in per-workspace parking spot (`depth_deck { enabled = true }`):

- **Surface:** normal tiled and floating windows.
- **Shallows:** untouched windows dim visually (`depth { }`) without changing layout.
- **Deep Deck:** windows parked out of the layout. They stay alive on that workspace.

Use **Depth Down / Up** to rotate the focused tile through the deck, **Dive** to view the whole deck, and **Recall** to swap a parked window into the focused tile (or bring it back onto an empty workspace). Nothing parks itself automatically.

### Home monitor (Classic & Scroll)

A workspace belongs to the monitor it was created on (or explicitly moved to). If that monitor unplugs, its workspaces move whole to a fallback monitor (keeping their number if free, otherwise taking the lowest free slot) and TideWM remembers their home by monitor identity (connector, or EDID make/model/serial). When the monitor returns, even under a different connector name, those workspaces return with their layout trees, order, and Scroll column sizes intact. `workspace_rule { output }` takes priority. Ocean does not track workspace homes.

## Scroll

Each monitor gets a scrolling strip of columns, niri-style. Under the hood Scroll shares Classic's per-monitor, per-workspace window registry and only adds scroll position and per-app sizes, so switching between Classic and Scroll preserves trees, insertion order, and groups.

- **Workspaces:** separate strip per workspace by default, or `scroll { workspaces = sections }` to lay a monitor's workspaces end to end in one strip. Scratchpads always stay separate.
- **Floating windows:** float above the strip by default, or stay anchored on the strip with `scroll { float_anchor = strip }`.
- **Full config & binds:** [tidewm.fiwlabs.dev](https://tidewm.fiwlabs.dev) and [DOCUMENTATION.md](DOCUMENTATION.md#scroll-spatial-engine).

## Ocean

Ocean has no numbered workspaces. It is a continuous 2D canvas where each monitor has its own pan-and-zoom camera.

- **Per-monitor by default:** each monitor sees its own windows. Set `ocean { shared_canvas = true }` to let cameras travel across monitors (monitor-pinned windows stay put).
- **Axes:** **X** moves sideways between working areas; **Y** is depth, not stacked workspaces.
- **Placement:** new windows open beside the focused window at their own size without shrinking neighbors, wrapping into rows as the view fills (dialogs center on their parent). Set `ocean { placement = reef }` to tile every new window into a reef instead.
- **Reefs & smart tiling:** local BSP tiling areas placed on the canvas (opt-in via `toggle-floating`, a `tile` rule, or `placement = reef`). Dragging a tile lifts it into free placement; dropping a floating window near a tile snaps it back in; dragging empty canvas pans the camera.
- **Navigation & orientation:** `ocean-overview` zooms out with type-to-find, bookmarks save named places, optional guide grid/center marker orient you in empty space, the **compass** glows at the screen edge toward off-screen urgent or deep windows, and the **minimap** shows the whole canvas. `modifier_pan_fingers` gives touchpad equivalents for mouse drags.
- **Depth travel:** Depth Down/Up visits reef origins and explicitly placed/sunk windows. Sinking and surfacing are always manual.

## Switching engines

- **Classic ↔ Scroll:** same underlying trees, laid out differently. Nothing is lost.
- **Classic or Scroll → Ocean:** each monitor's workspaces become spaced reefs on its area of the canvas, with the camera landing on the active workspace. Floating windows, screen pins, groups, and fullscreen/maximized states carry over; parked Depth Deck windows are recalled first. Master/stack and cascade workspaces become BSP reefs inside Ocean.
- **Ocean → Classic or Scroll:** reefs (left to right) become workspaces `1..N` on the closest camera's monitor, beside-placed windows tile in reading order, and floating windows land clamped on the nearest reef. Bookmarks and camera history are dropped; previous Classic layouts are restored where possible.

> [!NOTE]
> Engine switches are refused while the screen is locked, while a launcher or exclusive-keyboard layer is open, or during an active drag. If no monitor is connected, the switch waits rather than guessing a screen size.

## What's shared

All three engines share the compositor core, window registry, Wayland protocols, rendering, effects, input, IPC, and accessibility. Each engine only owns its spatial state and hands the renderer the same list of placed windows (`src/tide_core/placement.rs`), which is why every effect works identically across all three.

Windowed fullscreen is a client-facing state only and keeps the window's existing tile or floating rect.

Keybinds always come from your config; picking an engine or enabling Depth Deck never adds hidden shortcuts. `Ctrl+Alt+Escape` stays reserved as an emergency exit if a config locks you out.
