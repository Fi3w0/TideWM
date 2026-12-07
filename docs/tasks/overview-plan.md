# TideWM live overview and screencast picker: implementation plan

Branch checked: `test/integration-2026-12-02` at 0.92.12. Read-only exploration, nothing in the repo was changed.
Inputs: AGENTS.md, docs/tasks/overview-and-picker.md (Fi3w0's decisions), the Umbriel brief, SPATIAL_MODEL.md, TODO entries.
Writing note: no em dashes, per house rules.

## 0. What the code already gives us (findings that shape the plan)

1. **The placement seam is the right hook.** Every backend asks `Tide::render_placements(output)` (`src/tide_core/state/render.rs:~640`) for a `Vec<PlacedWindow>` and then derives everything from that list: desktop elements (`desktop_render_elements`), frame callbacks (`send_window_frames`, `state/session.rs:~550`), presentation feedback and dmabuf feedback (same file), redraw-on-commit (`tide_core/redraw.rs` `request_surface_changes`), Ebb cache protection (`state/ebb_trim.rs` `ebb_protected_surfaces`) and capture. If the overview swaps in its own placements, all of those follow for free. This is the plan's central trick.
2. **Live previews of hidden windows already exist.** `PlacedWindow::preview` (`placement.rs`, role `Preview`, `ContentSizing::FitPlacement`) is used by swim and the vertical workspace slide (`append_workspace_previews`, `render.rs:~560`). It draws a window of a non-visible workspace from its last committed buffer, with borders, shadow, rounding and glass, and no offscreen pass. `view_offset` and `view_scale` are already on the struct (Ocean uses `view_scale`).
3. **Gaps in that seam the overview must fix first:**
   - `view_scale` scales only the window rect and surface. Border width, corner radius and shadow are not scaled (`effects.rs:window_border_element`, `spatial.rs:window_surface_elements` use `output_scale` only). Umbriel scales all of them.
   - `placement_visual_sample` adds layout/open/move animation offsets in real pixels. On a scaled card that is wrong, so cards must skip lifecycle animation.
   - `send_window_frames` always uses `Some(Duration::ZERO)` (no throttle). Fine for one visible workspace, expensive for N live cards at 180 fps.
   - No clip primitive in `OutputRenderElements` (`backend/udev.rs:143`); there is no `CropRenderElement` anywhere. Scroll strips that spill past a card edge cannot be clipped today.
   - `Depth` sleep (`state/depth_sleep.rs`) skips frame callbacks for sleeping windows and may draw a covering look. Decide how cards treat it (plan: leave as is).
4. **Existing overview and pickers:**
   - `visual/overview.rs` (264 lines): CPU-drawn static schematic into one `MemoryRenderBuffer`, built on toggle by `Tide::toggle_overview` (`state/workspace.rs:2001`), field `Tide.overview`. Its raster helpers (`fill_rect`, `stroke_rect`, `draw_label`) are also used by `visual/minimap.rs` (1226 lines). Keep it as the "live = false" path.
   - `visual/source_picker.rs` (846 lines): compositor-drawn row list, modal input (hooks at ~8 places in `input.rs`), response over `mpsc::SyncSender<Option<SourceChoice>>`. Portal `Start` in `screencast/portal.rs` sends `ScreencastEvent::PickSource` and blocks on that channel.
   - Portal claims version 3, ignores `persist_mode`/`restore_data`/`multiple` (`portal.rs:206-300`).
5. **Capture path** (`capture.rs`, `PendingCapture`, `render_pending_captures`) renders to an offscreen target and reads pixels back to CPU/dmabuf. It handles hidden windows (explicit output, last committed buffer). Right for portals and external choosers. Wrong for compositing N live cards per frame (readback and queue limits: 8 pending, 4 renders per output per frame).
6. **Animation helpers:** `visual/spring.rs` `SpringCurve` is a zero-initial-velocity easing curve (progress to progress, validated, parsed from Wave as `spring(mass, stiffness, damping)`). It cannot carry swipe velocity or retarget mid-flight. `visual/animation.rs` is wall-clock based. Ocean camera has `OceanCameraMotion` (duration, ease), `zoom_at`, `center_on_rect` (`ocean.rs:598-660`). Vertical workspace camera `workspace_scroll_cameras` and swim camera exist for Classic.
7. **Input:** `input.rs` is 4165 lines (ratchet 4456, max file size 400 for new files, `archcheck.json`). Gestures live in `CompositorGesture` (`state/mod.rs:1012`: Scroll, Swipe, Pinch, ModifierMove) and `GestureSwipe*` arms at `input.rs:2738+`. Picker/minimap each patched ~8 sites. The overview must use ONE intercept in a new file.
8. **IPC:** `ipc.rs` is 2897 lines. `enum Request`, `EventKind` (15 kinds), `IpcEvent`, actions parsed by `config::parse_action` (`config/actions.rs`, parameterised actions like `screencast-stop:<id>`). `ipc_doc_tests.rs` fails the build if a Request or event name is missing from `DOCUMENTATION.md`'s IPC section. tidectl has a per-feature module pattern (`src/bin/tidectl_screencast/`, `tidectl_perf/`).
9. **Engines and rows:**
   - Classic and Scroll share `Layouts` (`layout.rs`, `layout_scroll.rs`): `layout(output, ws, area, gap)` already routes to `scroll_layout` when Scroll is on; per-workspace scroll offset via `scroll.offset(output, scroll_key(ws))`; `populated_workspaces()`; floating windows in `spatial.workspaces.floating_workspace` tags; pinned set; fullscreen/maximized maps.
   - Scroll `workspaces = sections` lays a monitor's workspaces end to end in one strip (one row only).
   - Ocean has no workspaces: per-output `OceanCamera {origin, zoom}`, reefs, bookmarks, `ocean.placements()` already camera-transformed.
10. **Hidden-window textures:** Smithay keeps the last committed buffer per surface; Ebb only trims rebuildable caches (backdrop, alpha masks, shader targets), never client buffers. A hidden window is therefore always drawable. It will be stale until the client gets a frame callback and commits again.
11. **Tests:** wire-level `Fixture` (`handlers/pointer_fixture.rs`, `Fixture::with_window()`, raw protocol requests), software GLES renderer for pixel readback (`shader_effect::software_renderer()`, used in `backdrop.rs` tests), idle redraw and redraw-source tests.
12. **No icon theme support** in the tree (no desktop entry or icon lookup, no SVG rasteriser; `image` crate has png/jpeg/gif/webp only).

## 1. Answers to the direct questions

### 1.1 Can live previews of non-visible workspaces reuse the capture paths?

No for the overview, yes for parts of the picker.

- **Overview cards: no offscreen rendering at all.** Build `PlacedWindow::preview` placements with a scale transform and let the normal desktop walk draw the real surface textures straight into the frame (GPU to GPU, no readback). This is what swim already does for neighbour workspaces, so hidden-workspace windows, floating windows, Scroll off-strip windows and Ocean far windows are all drawable without new texture plumbing. The capture path (`PendingCapture`, ext-image-copy, screencast) does a full readback and is limited to 8 pending and 4 renders per frame, so it cannot feed N live cards.
- **What does need new offscreen work:**
  - Blurred background (phase 3): reuse `BackdropCapture` (downscaled, damage-tracked) over Background and Bottom layers only, drawn with the existing `FrostGlassElement`. One small texture per output, freed on close.
  - Wallpaper inside each row: no offscreen. Re-emit the Background and Bottom layer elements with `RescaleRenderElement` per row (the `AnimatedSurface` variant already exists).
  - Screen thumbnails in the built-in picker (phase 9): one-shot snapshot per output via `capture_once` at reduced size. Window thumbnails in the picker use the same live-card path as the overview.
- **External choosers** (phase 7) take thumbnails themselves through `ext-image-capture-source` toplevel sources (supported, `handlers/capture.rs`). TideWM does not generate thumbnail files.
- **Frame callbacks:** automatic, because previews are in the placement list that `send_window_frames` walks. Needs a per-placement throttle (new `PlacedWindow.frame_throttle`) so hidden cards get ~30 fps and the selected or hovered card gets full rate. Without it, opening the overview wakes every hidden client at refresh rate.
- **Staleness:** a window on a hidden workspace shows its last frame for the first 1 to 2 frames after open. Acceptable; document.

### 1.2 Minimal first phase Fi3w0 can try natively early

Phase 1 (after the tiny phase 0 prep): **`overview { live = true }`, Classic and Scroll rows with live windows, critically damped spring zoom in and out, hover and click to pick, Esc and Enter and arrows, flat dim background, open/close/toggle actions + `tidectl overview` + state query + event.** No drag, no blur, no badges, no gestures, no Ocean (Ocean keeps the old minimap/schematic behaviour). Default stays `live = false`, so a plain emerge changes nothing until he flips one line in `config.wave`. Phase 0 is S and can land the same day.

### 1.3 Where to define the chooser-command protocol

In Rust as the single source of truth: `src/screencast/chooser/protocol.rs` (serde types, version constant, validation). Published artefacts for any shell: `share/tidewm/chooser/request.schema.json`, `response.schema.json` and `share/tidewm/chooser/examples/` (a `fuzzel --dmenu`/`jq` script, a minimal python one), installed by the packaging step next to the portal files, plus a "Screencast chooser protocol" section in `DOCUMENTATION.md`. A unit test round-trips the examples and checks the schema required-keys against the struct fields so they cannot drift. `tidectl chooser-schema request|response` prints the embedded schema and `tidectl chooser-test <cmd>` pipes a sample request into a script and validates the answer. Full schema in section 4, phase 7.

It is deliberately NOT part of the IPC socket protocol (`ipc.rs`): it is a child-process contract (stdin JSON in, one JSON line out), so any shell, script or toolkit app can implement it without a socket library. Abyssal can ship a thin wrapper that forwards to the running Quickshell and blocks until the user answers.

### 1.4 Umbriel behaviours that conflict with TideWM engines

| Umbriel behaviour | TideWM reality | How we handle it |
|---|---|---|
| Dynamic workspace list, gap drop creates a workspace | Classic/Scroll workspaces are fixed numbers created lazily, per-output slot labels, scratchpad is 0, `workspace_rule { output }` can bind a number to a monitor; "Dynamic workspaces" is still design-pending in TODO | Phase 5 drop-in-gap = renumber by inserting at index (reuse `workspace_reorder.rs` `move_workspace_to_index`) or append-only. Needs Fi3w0's call (section 6). Ocean: no gap concept. |
| Hide scratchpads and pinned windows while open | Pinned windows persist across workspaces, Ocean has screen pins, scratchpad is ws 0 | Scratchpad hidden. Pinned windows drawn once, on the active row, with a pin glyph. Ocean screen pins keep screen position and are drawn un-zoomed (decision 6). |
| Selecting a card focuses it, then closes | Classic focus of a window on another workspace goes through `switch_workspace` which queues the wave transition capture | Pick uses `switch_workspace_immediate` (exists, used by swim) plus focus, then the close spring lands on the new active row. No wave transition on top. |
| Scroll insertion preview beside real column edges | Scroll has `scroll_drop`, column consume/expel, `sections` mode | Phase 5, Scroll provider owns the slot geometry. Sections mode shows one row only. |
| Dwindle split-direction preview | Classic has BSP, master, cascade, floating | Phase 5: BSP shows split side, master shows stack slot, cascade and floating show swap target only. |
| Unmapping a window plays windows_out inside the overview | TideWM has closing-window snapshot animations in output pixels (`closing_window_frame_elements`) | Skip in phases 1 to 6 (card just disappears, rows reflow by spring). Optional later. |
| Rows clip to the output | No clip primitive in the render enum | Phase 1 draws unclipped (Classic rarely spills; floating windows can). Scroll strips spill sideways like niri. Phase 3 adds a clip variant if Fi3w0 wants Umbriel-style clipping. Decision needed. |
| Spring `spring:1,800` = damping ratio 1 | TideWM spring is `spring(mass, stiffness, damping)` absolute | Default curve `spring(1, 800, 56.6)` (critically damped: damping = 2*sqrt(k*m)). |
| Blur through SceneFX | Frost shader pipeline gated by `water_effects` master | Overview blur uses the frost pipeline and is gated by `water_effects`; off falls back to dim only (matches Fi3w0's decision). |
| Selection = `border.focused` | TideWM borders can be disabled, animated, gradient (`border.animation_fps`) | Selected card = real border config with `focused = true`; hover = 40% mix of focused and inactive. If borders are disabled, `overview.selection_ring` draws a fallback ring. |
| Hot corners, 4-finger swipe | TideWM has swim/workspace swipe fingers and `swipe_*` actions in `input { touchpad }` | New `overview_swipe_fingers` key (default 0 = off), phase 2. No hot corners (not in scope). |
| App icon on card | No icon lookup in tree | Phase 10, PNG-only first; SVG needs a new dependency (Fi3w0's OK). |
| Overview hides real window tree, mirrors bottom layer | TideWM draws windows from placements; layers come from the layer map | Rows re-emit Background/Bottom layer elements scaled. Top/Overlay layers (bars) stay at 1:1 on top and interactive, same as Umbriel. |

### 1.5 How each engine presents itself in rows

- **Classic:** one row per workspace on the output: every populated workspace, the active one, and (if Fi3w0 chooses) one trailing empty "new" slot. Card contents = `append_workspace_previews` output (tiled via `Layouts::layout`, floating via tags, fullscreen = output rect on the normal band, maximized, pseudo-tiled, group tab reserve), transformed by the row's scale and offset. Depth Deck parked windows are not shown in v1 (`close_depth_deck()` first, as today). Multi-monitor: each output gets its own filmstrip; the output under the pointer is the "current" one.
- **Scroll:** same rows, but each card shows that workspace's strip at its current scroll offset via `scroll_layout` (already used by `Layouts::layout` when Scroll is configured). Off-screen columns spill sideways (unclipped, niri-like) or are clipped (phase 3 option). In `workspaces = sections` there is one row; the vertical wheel does nothing, the horizontal wheel pans the strip. Wheel across the workspace axis pans the strip, along it switches row, like Umbriel. Vertical strip orientation just renders its own geometry in the card.
- **Ocean:** no rows. The canvas zooms out: a render-only lens (scale + offset on top of the real camera) fits all windows of the output (all windows of the world if `shared_canvas`), springs in and out, and a click recentres the real camera on the chosen window with the existing `center_on_rect`. Esc just releases the lens, so the camera never moved. Spread mode in Ocean maps to the same zoom-out. The existing minimap peek stays separate.

## 2. Architecture

### 2.1 Module map (each file one concern, all new files stay under the 400-line archcheck limit; ratcheted files may not grow)

Engine-neutral core, new directory `src/tide_core/overview/` (re-exported at crate root like other tide_core modules):
- `model.rs`: `OverviewMode {Rows, Spread}`, `Phase {Closed, Opening, Open, Closing}`, `Row {key: RowKey, rect_slot, active}`, `Card {surface, window, source_rect, kind, stack, pinned}`, `Selection`. Pure data, no Smithay state.
- `geometry.rs`: pure math. `row_transforms(output_size, rows, focus_index, progress, zoom, gap) -> Vec<RowTransform {scale, origin}>`, `transform_rect`, physical rounding helper that rounds once at the end (no seams at 1.25 and 1.5 scale). Heavily unit-tested.
- `motion.rs`: `SpringState {pos, vel, target}` with closed-form advance from wall clock (all three damping regimes, initial velocity, retarget), `settled(eps)`. Parsing and validation reuse `SpringCurve::try_new`. Respects `animations.enabled` (zero duration = snap).
- `nav.rs`: pure spatial navigation over cards (arrows, Tab, number keys, wheel row stepping, "next row" etc.).
- `session.rs`: `LiveOverview` struct held by `Tide` (one new field `live_overview`; the old `overview` field is untouched). Owns phase, motion, selection, hover, per-output row models, cached chrome handles. Open/close/toggle, close on lock/hotplug/engine switch/config reload.
- `scene.rs`: `impl Tide { fn overview_placements(&self, output) -> Option<Vec<PlacedWindow>> }` and the hook inside `render_placements` (one early return). Calls engine providers, applies `geometry`, sets `frame_throttle`.
- `input.rs`: single intercept `fn overview_intercept(&mut self, event: &InputEvent<..>) -> bool` called once at the top of `process_input_event` (one added line in `input.rs`). Handles pointer motion/button/axis, keys, touch, swipe gesture. Replaces the picker's 8-site pattern.
- `ipc.rs`: JSON for the `overview` query and event, action parsing helpers. Wired from `ipc.rs` with one match arm each.

Engine providers (engine-specific parts stay with the engine, in new small files beside the engine, because `layout.rs`, `layout_scroll.rs`, `ocean.rs` are ratcheted and cannot grow):
- `src/tide_core/layout_overview.rs`: `impl Layouts { fn overview_rows(&self, output, populated, active) -> Vec<RowKey> }` (Classic workspace list rules).
- `src/tide_core/layout_scroll_overview.rs`: `impl Layouts` strip row helpers: per-workspace strip rects at current offset, sections-mode single row, strip pan for wheel, drop slots (phase 5).
- `src/tide_core/state/overview_cards.rs`: `impl Tide { fn overview_row_cards(&self, output, row) -> Vec<PlacedWindow> }`, extracted from `append_workspace_previews` so swim and overview share one code path (refactor in phase 0).
- `src/tide_core/ocean_overview.rs`: `impl OceanSpace` lens fit (`fit_rect`, `lens_for(progress)`), pick-to-camera. No Ocean code in the neutral module.

Visual chrome, new directory `src/visual/overview_live/` (compositor-drawn, CPU raster into small `MemoryRenderBuffer`s, cached per card and invalidated by title/size/state change, same technique as `toast.rs`):
- `backdrop.rs` (P1 flat dim via existing `Dim` element, P3 blur+tint via `BackdropCapture` + `FrostGlassElement`)
- `row_wallpaper.rs` (P3): scaled Background/Bottom layer elements per row.
- `pill.rs` (title), `badge.rs` (number), `close_button.rs`, `ring.rs` (selection/hover/fallback ring), `icon.rs` (P10).
- `drag_ghost.rs`, `insertion.rs` (P5).
- Existing `visual/overview.rs` raster helpers move to `visual/raster.rs` in phase 0 (minimap imports updated). The schematic stays and is used when `overview.live = false`.

Placement additions (`src/tide_core/placement.rs`, 170 lines, room to grow):
- `frame_throttle: Option<Duration>` consumed by `send_window_frames`.
- `decoration_scale: f64` (default 1.0) consumed by border width, rounding radii, shadow size.
- `animate_lifecycle: bool` (false for cards) consumed by `placement_visual_sample`.
- `PlacedWindow::transformed(scale, origin)`.

State ownership: `LiveOverview` is owned by `Tide` (one field). It stores only surface handles, rects and small per-card chrome buffers. It never owns window or layout data; rows and cards are rebuilt per frame from the engine (cheap: bounded by `max_live_cards`). Anything workspace, scroll or camera specific is read through the engine provider files above.

### 2.2 Render flow in one frame

`render_placements(output)`: if `live_overview` is not Closed and this output participates, return `overview_placements(output)` (rows) or the Ocean lens placements; else the existing path. The backend then runs its normal pipeline. Chrome elements (pills, badges, close buttons, rings, ghost) are appended as `Composited` elements above the windows, next to where `overview_element` is chained today (`udev.rs:2554`, `winit.rs:488`). Top/Overlay layers stay on top. The legacy schematic element is not produced while live is active.

### 2.3 Redraw discipline ("zero frames while closed")

- Closed phase: `LiveOverview` is `Option`-like, adds nothing to `has_active_animation` (`physics.rs:1090`).
- Opening/Closing/drag: `has_active_animation` returns true while the spring is unsettled (add one `||` term via a method `live_overview.needs_frame()`), pruned on settle.
- Open and idle: no animation; frames come only from client commits (via `request_surface_changes` on the overview placements) and pointer hover changes. Frame callbacks for hidden cards are throttled, so a static overview does not spin at refresh rate.
- Add overview to `ebb_trim_busy` (`ebb_trim.rs`) so trimming does not run during motion.

## 3. IPC surface (all phases, introduced where noted)

Actions (keybind and IPC share `parse_action`):
- `overview-open`, `overview-open:rows`, `overview-open:spread`, `overview-close`, `overview-toggle[:rows|:spread]` (P1; spread values accepted in P6, before that `spread` returns an IPC error).
- Existing `toggle-overview` keeps its name. With `overview.live = true` it routes to the live overview, otherwise to the legacy schematic.
- `overview-select:<window-id>` and `overview-focus-row:<n>` (P2, for shells that draw their own chrome).
Query: `overview` (P1) returns `{"open":bool,"phase":"closed|opening|open|closing","mode":"rows|spread|ocean","output":"DP-1"|null,"selected":{"window_id":N|null,"workspace":N|null},"rows":[{"output":"DP-1","workspace":2,"active":true,"windows":[ids]}]}`. Ocean returns `rows: []` and a `zoom` number.
Event: new `EventKind::Overview` (`"overview"`, 16th kind) with `overview-changed` carrying `{"open":bool,"phase":"opening|open|closing|closed","mode":"...","output":"..."}` and, from P2, `overview-selection` carrying `{"window_id":N|null,"workspace":N|null}`. One event kind keeps filters simple for Abyssal.
tidectl: `tidectl overview [open|close|toggle|state] [--spread] [--json]` in a new `src/bin/tidectl_overview/mod.rs` (parse + format, ~150 lines, parse tests in `tidectl_parse_tests`), completions entry, help entry (`tidectl_help`).
Docs gate: `DOCUMENTATION.md` IPC section must name `overview` and `overview-changed` or `ipc_doc_tests` fails.
Wire changes in `ipc.rs` (ratcheted, 2897): add one `Request::Overview`, one `IpcEvent` arm, one `EventKind` entry; the JSON builders live in `overview/ipc.rs`. Ratchet may only go down, so offset by removing nothing and keep additions to a few lines (or move a small block out in the same PR to keep the count flat).

## 4. Phases

Branch base: `test/integration-2026-12-02` (Fi3w0's current test tree), one branch per phase, each leaves `overview { live = false }` and picker defaults unchanged so TideWM behaves as today. Each phase ends with the four gates (archcheck, fmt, test `--test-threads=1`, clippy `-D warnings`, release build), a nested smoke (copy of config with `spawn` removed, `grim -o winit-0`, grep log for WARN), updated `CHANGELOG.md`, `DEV_CHANGELOG.md`, `DOCUMENTATION.md`, `WAVE.md`, task card update and patch bump (Cargo.toml and Cargo.lock) when Fi3w0 approves. Native steps are reported as "native: owed to Fi3w0".

Dependency graph: P0 -> P1 -> P2 -> P3 -> (P4, P5, P6 in any order) -> P10. Picker track: P7 and P8 are independent of P0 to P6 and can run in parallel; P9 needs P1's card renderer and P8.

### Phase 0: `refactor/overview-seams` (size S, about 1 day, about 600 LOC mostly moves and tests)

Goal: prepare the render seam with zero visible change.
- Move raster helpers from `visual/overview.rs` to `visual/raster.rs`; update `minimap.rs` imports. Keep `Overview` schematic.
- Extract `append_workspace_previews` body into `state/overview_cards.rs` as a reusable "workspace scene" function, swim calls it unchanged.
- `PlacedWindow`: add `frame_throttle`, `decoration_scale`, `animate_lifecycle`, `transformed()`, defaults preserving behaviour. Thread `decoration_scale` into border width, rounding radii and shadow geometry; `animate_lifecycle` into `placement_visual_sample`; `frame_throttle` into `send_window_frames`.
- `overview/motion.rs` `SpringState` with velocity and retarget, plus tests (settles, no overshoot at critical damping, velocity carry, retarget continuity, zero-duration snap).
- Config skeleton `overview { live = false, mode = rows, zoom = 0.5, curve = spring(1, 800, 56.6) }` parsed in `config/overview.rs` (new, small), clamps, defaults test matching generated defaults, `WAVE.md` entry.
- Files touched: `placement.rs`, `state/render.rs` (extraction only, file only shrinks), `state/effects.rs` and `state/spatial.rs` (scale params, small), `state/session.rs` (throttle), `visual/overview.rs`, `visual/minimap.rs`, `config/mod.rs`.
- Config keys: `overview.live` (false), `mode`, `zoom` (0.5, 0.1..0.75), `curve`.
- IPC: none yet.
- Tests: identical-output guard (render a Classic scene with software renderer before and after, byte-equal at scale 1.0); decoration scale unit tests (radius, border width, shadow scale linearly; 1.0 is identity); throttle test: with `frame_throttle = Some(100ms)` a client gets at most one callback per 100 ms (wire fixture); config parse/clamp/defaults.
- Risks: refactor of `render.rs` is hot code (swim, workspace slide); keep diffs mechanical. `decoration_scale` must not alter Ocean (leave Ocean at 1.0).

### Phase 1: `feat/overview-live-rows` (size L, about 5 to 7 days, about 2200 LOC with tests)  <- Fi3w0's first native try

Goal: live scaled workspace rows for Classic and Scroll, spring zoom, pick by click or key, behind `overview.live`.
- New: `overview/{model,geometry,session,scene,input,nav,ipc}.rs`, `layout_overview.rs`, `layout_scroll_overview.rs`, `visual/overview_live/backdrop.rs` (flat dim), minimal `ring.rs` for selection.
- Touched (small edits): `state/mod.rs` (field `live_overview`), `state/workspace.rs` (`toggle_overview` routes by `overview.live`), `state/render.rs` (hook in `render_placements`), `input.rs` (one intercept call), `config/actions.rs` (3 actions), `ipc.rs` (query, event kind), `state/physics.rs` (needs_frame), `state/ebb_trim.rs` (busy), `backend/udev.rs` and `backend/winit.rs` (chain chrome elements; one line each), `bin/tidectl.rs` + new `bin/tidectl_overview/`, `DOCUMENTATION.md`, `WAVE.md`.
- Data model: rows rebuilt per frame from `Layouts`; selection stored as (output, row key, surface). Close target resolved at pick time, `switch_workspace_immediate` + focus, spring retargets to zoom 1 on the new active row. Open refuses when session locked or `exclusive_layer()` is Some; closes on lock, output hotplug, engine switch, window close of the only selection falls back to the nearest card.
- Interaction: motion hovers selects (faint ring), click picks and closes, Esc closes, Enter picks selection, arrows move selection (`nav.rs`), mouse wheel steps rows, Tab cycles. Click on empty background closes. Modal: nothing reaches clients (pointer enter/leave sent as the picker does, keyboard focus left alone, restored on close).
- Config keys (`overview { }`): `live` (false), `mode` (rows), `zoom` (0.5), `curve` (spring(1,800,56.6)), `gap` (24 logical px between rows), `dim` (0.45, flat dim 0 disables), `live_fps` (30, 0 = full rate, for non-selected cards), `max_live_cards` (32, extra cards get a flat placeholder), `selection_ring` (true, fallback when borders off). Honors `animations.enabled`.
- IPC: actions `overview-open|close|toggle`, query `overview`, event `overview-changed`, `tidectl overview`.
- Tests:
  - geometry/nav/motion pure tests (rounding at scales 1.0, 1.25, 1.5, 2.0: card rects tile without 1 px seams).
  - Wire fixture with real clients: two workspaces (client A on ws1, client B on ws2). Open overview; assert `render_placements` contains both windows, B as Preview with scale 0.5. Pixel test with software renderer: B's committed red buffer appears inside row 2's rect.
  - Frame callbacks: B (hidden) receives no `wl_callback.done` before open, receives them within the throttle window while open, none after close.
  - Presentation feedback and dmabuf feedback lists include B only while open.
  - Pick: click B's card -> active workspace becomes 2, focus on B, phase returns to Closed, no wave transition queued (`workspace_transitions` empty).
  - Zero-frame idle: after settle, `take_redraw_requests` is empty and `has_active_animation` false (idle_redraw_test pattern); opened and idle with throttle does not request per-refresh redraws.
  - Scroll: columns off-strip appear at correct positions; sections mode gives one row.
  - Lock: opening while locked is refused; locking while open closes without a frame of desktop content.
  - Exclusive layer (launcher open) refuses open; open overview survives a layer-shell bar.
  - Two outputs: each gets its own rows; pointer on output 2 selects there; closing restores both.
  - IPC: query shape, event order (opening, open, closing, closed), action errors, `ipc_doc_tests` green.
  - Config: parse, clamp, defaults == generated defaults; `live = false` leaves `toggle-overview` byte-identical to today (legacy schematic test kept).
- Nested smoke: `tidectl overview open` with 3 `foot`/test clients over 3 workspaces, `grim -o winit-0` screenshots at open, mid, settled, closed; `tidectl overview state --json`; grep `WARN`.
- Risks: see section 5 (live textures, frame callbacks, scale seams, NVIDIA composition).

### Phase 2: `feat/overview-chrome-nav` (size M, 3 to 4 days, about 1400 LOC)

Goal: card chrome and richer navigation, each its own switch.
- New in `visual/overview_live/`: `pill.rs`, `badge.rs`, `close_button.rs`, hover ring in `ring.rs`; `overview/nav.rs` extended (number keys with multi-key labels when more cards than keys, Backspace edits, normal keybinds win over badge keys); touchpad gesture `CompositorGesture::Overview` in `overview/input.rs` with progress following the fingers and release velocity fed to `SpringState`; two-finger and wheel row stepping with axis lock (16 units, 300/500 units per row like Umbriel); middle click and close button close the window (`close_window` path used by `Action::Close`).
- Config keys: `titles` (true), `shortcuts` (true), `shortcut_keys` ("1234567890"), `close_buttons` (true), `hover` (true), `card_radius`, `swipe_fingers` under `input { touchpad { overview_swipe_fingers = 0 } }` (0 = off), `swipe_velocity` (true), `scroll_row_units` (300), `scroll_fingers_units` (500).
- IPC: `overview-selection` event, `overview-select:<id>`, `overview-focus-row:<n>` actions.
- Tests: wire fixture for close button (client receives `xdg_toplevel.close`), badge key picks card, key bound in config wins over badge, too-small card hides overlays (pure test on layout rules), gesture begin/update/end with synthetic `GestureSwipe*` events including cancelled, velocity carry (fast release overshoots no more than 0 px and lands faster than slow release), chrome cache invalidates on title change only, `animations.enabled = false` snaps.
- Risks: text raster cost per card (cache by title+width; cap by `max_live_cards`); CJK/zero-width titles (reuse the guarded raster from `overview.rs`); gesture precedence with swim and `workspace_swipe_fingers` (decided at Begin, same rule as swim).

### Phase 3: `feat/overview-backdrop` (size M, 3 days, about 900 LOC)

Goal: blurred tinted background, wallpaper inside rows, card shadows, optional clip.
- New: `visual/overview_live/backdrop.rs` (extend), `row_wallpaper.rs`, `clip.rs` (new `OutputRenderElements` variant wrapping Smithay's `CropRenderElement` for leaf element types, only for overview rows when `clip = true`).
- Data: one `BackdropCapture` per participating output (downscale 4), created on open, dropped on close; shared with Ebb accounting (`texture_bytes` in `ebb/mod.rs` sample).
- Config: `background_blur` (true, requires `water_effects`; otherwise dim only), `blur_strength`, `tint` ("#10101430"), `workspace_wallpaper` (true), `card_shadow` (true), `clip` (false).
- Tests: blur off and water_effects off both fall back to dim only (pixel test); capture texture freed on close (`render.gpu` accounting returns to baseline); wallpaper layer drawn once per row and not at all when `workspace_wallpaper = false`; crop variant clips a Scroll spill (pixel test); NVIDIA-safe path: no use of `glBlitFramebuffer` outside what backdrop already does.
- Risks: GPU cost of full-output frost at 4K and 180 Hz (measure `tidectl perf`); layer-shell background clients that animate (live wallpapers) now drawn N+1 times; `clip` variant touches the central enum in `backend/udev.rs` (ratcheted, 3101 lines, keep the variant addition to 2 lines and put the type in `visual/overview_live/clip.rs`).

### Phase 4: `feat/overview-ocean` (size M, 3 days, about 800 LOC)

Goal: Ocean's overview is a spring zoom-out of the real canvas.
- New: `tide_core/ocean_overview.rs` (fit rect of all windows on the output or world, margin, min lens scale), `overview/scene.rs` Ocean branch (lens applied on top of `ocean.placements()` before the fullscreen/maximized fixups, which are skipped in overview), pick = `center_on_rect` then lens release; Esc releases lens only.
- Config: `ocean_fit_margin` (0.08), `ocean_min_scale` (0.05). Uses same `curve`, `zoom` is ignored in Ocean (fit decides).
- Tests: wire fixture with 4 windows far apart on the Ocean canvas; lens contains all; camera unchanged after Esc (compare `camera_revision`); click recentres; two-output with `shared_canvas = true` and false; Ocean screen pins stay un-zoomed; minimap peek and overview are mutually exclusive.
- Risks: windows far off-camera have never been rendered at that size (committed size may be tiny or stale); `decoration_scale` must apply here too (borders at 0.05 scale). Zoom-out shows hundreds of windows: honour `max_live_cards` (nearest-first) and frame throttle.

### Phase 5: `feat/overview-drag` (size L, 5 to 6 days, about 1900 LOC)

Goal: drag cards between rows, monitors and into gaps, with an insertion preview per engine.
- New: `overview/drag.rs` (state machine: threshold 10 px, ghost at `drag_opacity`, edge-hold scroll, drop target resolution), `visual/overview_live/{drag_ghost,insertion}.rs`, drop providers: Classic `layout_overview.rs` (`overview_drop_target`), Scroll `layout_scroll_overview.rs` (column edge slots using `scroll_drop`/`scroll_insert_target`), Ocean none (drag disabled in Ocean overview for now).
- Actions used (existing, not new logic): `move_to_workspace`, `move_window_to_output_workspace`, scroll drop, `workspace_reorder::move_workspace_to_index` for gap creation.
- Config: `drag` (true), `drag_opacity` (0.75), `drag_threshold` (10), `edge_scroll` (true), `gap_create` (true, semantic per decision 4), `insertion_preview` (true).
- IPC: `overview-drag` event (`started`, `dropped {window_id, to_workspace, to_output}`), no write actions.
- Tests: wire fixture drag across workspaces (window ends on ws2, layout tree and `floating_workspace` tags updated, focus follows), cross-output with a `workspace_rule { output }` binding, gap drop creates and renumbers workspaces without losing windows, Scroll drop beside a column vs consume into column, cancel with Esc restores, closing overview mid-drag cancels, client disconnect mid-drag.
- Risks: workspace numbering semantics (decision 4); per-output slot labels; `workspace_rule` binding; interacting with scratchpad (ws 0, never a drop target); undo when the drop is refused.

### Phase 6: `feat/overview-spread` (size M, 3 to 4 days, about 1000 LOC)

Goal: the flat window spread, separate action.
- New: `overview/spread.rs` (grid layout, never upscale past real size, minimal total travel assignment, deterministic), providers read the window set per scope (decision 5), fade of non-active-workspace cards over first quarter of travel; reuse chrome from P2.
- Config: `spread_padding`, `spread_max_upscale` (1.0), `spread_scope` (`output-workspace` default, or `all-workspaces`), `spread_fade` (true).
- Ocean: `overview-open:spread` equals the Ocean zoom. Scroll: spread ignores strips and lays out all columns' windows.
- Tests: layout pure tests (no overlap, assignment minimises travel, stable under re-entry), wire fixture with 7 windows, keyboard nav in a grid, close all but one, 0 windows (shows wallpaper and hint), Esc and click-on-background close.
- Risks: many windows on one workspace in Scroll, tab groups (only the visible tab, matches `group_tab_reserve`).

### Phase 7: `feat/screencast-chooser-cmd` (size M, 3 to 4 days, about 1000 LOC)  (picker track, independent)

Goal: portal runs a configurable chooser command; JSON in, JSON out.
- New: `src/screencast/chooser/{protocol,runner,mod}.rs`, `share/tidewm/chooser/{request,response}.schema.json`, `share/tidewm/chooser/examples/*`, `bin/tidectl_chooser/`, packaging install lines (`packaging/`, ebuild notes for Fi3w0).
- Flow: `open_screencast_picker` (`visual/source_picker.rs`) builds the choices as today; if `screencast.chooser_cmd` is set, hand them to `runner`, which spawns the child on a worker thread (no blocking of the event loop), writes the request, reads one bounded line with timeout, validates against the offered list, and answers on the existing `SyncSender<Option<SourceChoice>>`. Fallback to the built-in picker when the command is missing, exits non-zero without `cancelled`, or times out is configurable.
- Request (version 1, one JSON object on stdin, then stdin closed):
```json
{
  "version": 1,
  "type": "pick-sources",
  "app": {"app_id": "com.obsproject.Studio", "pid": 4242},
  "source_types": ["monitor", "window", "virtual"],
  "multiple": false,
  "cursor_modes": ["hidden", "embedded"],
  "remember": {"supported": true, "default": true},
  "preselect": {"kind": "monitor", "output": "DP-1"},
  "outputs": [{"name": "DP-1", "description": "...", "make": "...", "model": "...",
               "width": 2560, "height": 1440, "scale": 1.25, "x": 0, "y": 0,
               "focused": true, "pointer": true}],
  "windows": [{"id": 12, "identifier": "ext-foreign-id", "app_id": "firefox", "title": "...",
               "pid": 999, "width": 1200, "height": 800, "output": "DP-1",
               "workspace": 2, "focused": false}]
}
```
- Response (one JSON line on stdout, exit 0):
```json
{"version": 1, "selections": [{"kind": "monitor", "output": "DP-1"}, {"kind": "window", "id": 12}], "remember": true}
```
  Cancel: exit non-zero, empty stdout, or `{"version":1,"cancelled":true}`. Rules: request at most 256 KiB and 256 windows; response at most 16 KiB; selections must match an offered output name or window id (anything else is treated as cancel and logged); one selection unless `multiple`; unknown fields ignored; `version` mismatch is cancel with a warning. Child env: `TIDEWM_CHOOSER=1`, inherits `WAYLAND_DISPLAY`; stderr goes to the log; killed (SIGTERM then SIGKILL) on timeout, on a newer request, and when the portal session closes. One chooser at a time.
- Config (`screencast { }`): `picker` (`auto`: chooser if set else builtin; or `chooser`, `builtin`, `list`), `chooser_cmd` (empty), `chooser_timeout` (120 s), `chooser_fallback` (true).
- IPC/events: `screencast-picker-opened/closed` (inside the existing `screencast` event kind) so shells can dim. Optional.
- Tests: protocol round-trip and schema-vs-struct drift test; runner with scripted children (valid answer, cancel, garbage, oversize, timeout, slow-then-killed, invented id, `multiple` violation, child that never reads stdin); real portal D-Bus test using the existing portal test harness (`portal_tests.rs`, `dbus_tests.rs`) with a stub chooser; tidectl parse tests; example scripts shellchecked in CI only if tooling exists (otherwise a smoke).
- Risks: spawning a child from the compositor (use the existing spawn helper that cleans env and reaps; no shell interpolation of app-supplied strings); window titles are client-controlled strings going to a chooser (it is a user-configured trusted command, but cap sizes and escape properly via serde); capture permission for the chooser's own thumbnails (`trusted_client` in `state/client.rs`; capture permissions are still design-pending in TODO); Abyssal is the integration test, no Abyssal knowledge in TideWM.

### Phase 8: `feat/portal-restore-tokens` (size M, 3 days, about 800 LOC)  (picker track)

Goal: portal ScreenCast v4 (and v5 `multiple` left single): `persist_mode`, `restore_data`, so "remember" survives a relog.
- Files: `screencast/portal.rs` (ratcheted 599, so extract new code to `screencast/restore.rs`), `screencast/portal_session.rs`, `screencast/mod.rs`. Bump advertised `version` to 4 only when restore is implemented.
- Design: backend is stateless. `Start` returns `restore_data` = `("tidewm", 1, variant)` where the variant encodes the selection (monitors by connector name and EDID make/model/serial when available; windows by `app_id` plus title pattern, resolved to the best live match at restore). On `Start` with valid `restore_data` and `persist_mode != 0`, resolve it against live sources; if it resolves, skip the picker; otherwise open the picker. The frontend stores the token in the permission store, so no new file in TideWM's state dir.
- Config: `screencast { restore = true }`, `remember_default = true` (the toggle default in the built-in picker and `remember.default` in the chooser request).
- Tests: restore resolves a monitor by name and by EDID after rename; window restore by app_id with 0, 1, 2 matches (2 matches opens picker); invalid or foreign-vendor data ignored; `persist_mode = 0` never returns data; D-Bus level test; version property is 4.
- Risks: window sources are not stable across sessions (only app_id matching), monitor connector names change on replug; security: a token must never let an app capture something the user did not previously approve (never widen a window token to the whole output); `block_capture` rules still apply at capture time.

### Phase 9: `feat/screencast-picker-builtin` (size L, 5 to 6 days, about 1800 LOC)  (picker track, needs P1 card renderer and P8)

Goal: built-in fallback dialog: centred, Screens | Windows tabs, 3-column preview card grid (title, size), check mark on selection, remember toggle, Cancel and Share. Abyssal style: monospace, square corners, hairline borders.
- New directory `src/visual/picker/`: `state.rs`, `layout.rs` (pure grid maths), `card.rs`, `tabs.rs`, `footer.rs`, `input.rs` (uses the overview-style single intercept pattern, replacing the 8 hook sites in `input.rs`), `thumbs.rs` (window previews as live card placements inside the slot rect, output snapshots via one-shot `capture_once` at reduced size, refreshed at 1 Hz and freed on close). The old `source_picker.rs` row list stays available as `picker = list` (one switch), the new dialog is `builtin`.
- Config: `screencast { picker, picker_columns (3), picker_live_previews (true; false = static snapshots), picker_font }`. Remember default from P8.
- IPC: none beyond P7 events.
- Tests: grid layout pure tests (1 to 20 cards, scroll), keyboard (arrows by column count, Space toggle in multiple mode, Enter shares, Esc cancels), single-source request preselects the pointer output, tab hidden when only one type requested, Share disabled until selection, wire fixture checking that a window thumbnail updates while the picker is open (a client commits a new colour), thumbnail memory freed on close, session lock refuses and cancels, remember toggle value reaches `restore_data`.
- Risks: monospace font availability (fontdue loads what `toast::font()` loads; the plan assumes it can load a monospace face or bundles one, needs a check and maybe an embedded font under `assets/`, Fi3w0's look call); output snapshots cost a full-output render per screen (one shot, reduced scale); multi-monitor placement (pointer output); fractional scale text sharpness.

### Phase 10: `feat/overview-icons` (size S to M, 2 days, optional)

Goal: app icon on each card.
- New: `visual/overview_live/icon.rs`, `src/icon_lookup.rs` (freedesktop lookup: desktop entry by app_id, `Icon=` key, theme dirs from `XDG_DATA_DIRS`, PNG only first; SVG only if Fi3w0 approves a rasteriser dependency, which must be optional behind a Cargo feature).
- Config: `icons` (true when found, silently absent otherwise), `icon_size` (48), `icon_theme` (empty = system default).
- Tests: lookup against a temp XDG tree, missing icon returns none, cache bounded, huge icon files rejected (size caps at the client-controlled boundary: app_id strings go into paths, so reject separators and `..`).
- Risks: path traversal through app_id, icon cache memory, theme inheritance rules.

## 5. Cross-cutting risks

1. **Live textures of off-screen or hidden windows.** Always drawable (last committed buffer, Ebb never drops client buffers), but stale until they get a callback. Cards beyond `max_live_cards` fall back to a flat placeholder. SHM windows upload a GL texture on first draw (hidden windows that never rendered cost one upload at open); dmabuf windows import via EGLImage without copies. Measure PSS and VRAM in a release build with 20 windows over 5 workspaces (acceptance: delta while closed is zero, open delta is bounded by textures of windows that had never been drawn).
2. **Frame callbacks to windows in the overview.** Callbacks flow automatically through the placement list. Throttle (`live_fps`, default 30; selected and hovered card at full rate) is mandatory, otherwise 20 clients redraw at 180 Hz. Depth-asleep windows keep their one-per-second trickle and look. Presentation feedback must be collected for cards (they are in the list) but the primary-scanout output logic already dedups by surface. Closing the overview must stop callbacks for hidden windows at once (test it).
3. **Memory and VRAM.** Per output: one backdrop texture at quarter resolution (about 1/16 of the output pixels), chrome buffers per card (small, capped), nothing while closed. Account the backdrop in Ebb's `texture_bytes`.
4. **NVIDIA.** Overview forces composition: direct scanout and async flip/tearing for a fullscreen game are off while open (restore on close, and refuse to open over a tearing fullscreen client if it proves flaky). Many simultaneous dmabuf imports can be slow on NVIDIA; test with `max_live_cards` low. Avoid new GL extension use; reuse existing shaders. Not testable nested; native owed to Fi3w0 and any NVIDIA tester.
5. **Multi-monitor.** Each output has its own filmstrip and its own backdrop; animation state is global (one spring) but placements are per output. Cards on an output with a different scale (1.0 vs 1.25) must round in that output's physical space; test a two-output fixture with mixed scale. Dragging across outputs and `workspace_rule { output }` in P5. Hotplug while open closes the overview.
6. **Fractional scale.** One rounding step at the end (`geometry.rs`), tests at 1.25, 1.5, 1.75. Downscaled surfaces use the renderer's default filter; if small cards look shimmery at zoom 0.25, add mipmapped or linear downscale filter (`TextureFilter::Linear` is already supported by the multigpu wrapper) as a follow-up config key, not in P1.
7. **Ocean.** Lens must not mutate the camera; `decoration_scale` must apply; `view_scale` clamps at 0.05; far windows may have stale tiny sizes; minimap interplay.
8. **Session lock.** Overview and picker never render over a lock (all chrome gated like the existing `if locked { None }` pattern), refuse to open while locked, close on lock; the picker cancels on lock (already true for the list picker).
9. **Input regression risk.** `input.rs` is the largest hot file. One intercept call, state machine in new files, no behaviour change when `LiveOverview` is Closed (one `is_open()` branch), covered by the existing input sequence tests.
10. **Capture during overview.** Screencasts and screenshots of an output while the overview is open capture the overview (consistent with other compositor UI). Document; no special handling.
11. **Archcheck.** New files stay under 400 lines; `ipc.rs`, `input.rs`, `udev.rs`, `portal.rs`, `layout*.rs`, `ocean.rs` cannot grow. Every addition there is a one-line hook and the logic lives in the new files above. Keep ratchet numbers from rising in the same PR.

## 6. Decisions Fi3w0 still has to make

1. Default for `overview.live` and when to flip it (plan: false until native approval, flip in a one-line follow-up, keep the schematic as `live = false`).
2. Scroll rows: strips spill sideways (niri, no clip primitive needed) or clip to the card (Umbriel, needs the P3 crop variant).
3. Pinned windows, scratchpad and Depth Deck parked windows in rows: plan is pinned once on the active row, scratchpad and parked windows hidden.
4. Gap drop creating a workspace: renumber (insert at index, later workspaces shift up, interacts with `workspace_rule` bindings) or append-only new number. Also whether Classic shows a trailing empty "new workspace" row. This overlaps the open "Dynamic workspaces" TODO.
5. Spread scope: current workspace only, or all workspaces of the output with the others faded (Umbriel fades minimised and inactive cards, which suggests all).
6. Ocean screen-pinned windows: stay un-zoomed on screen (plan) or zoom with the canvas.
7. Blur gated by the `water_effects` master (plan) or independent.
8. App icons: PNG-only lookup, or approve an optional SVG rasteriser dependency, or skip icons.
9. Picker: keep the old row list as `picker = list`, default remember toggle on (matches TODO "KDE-style Remember, default on"), and whether chooser failure falls back to the built-in dialog.
10. Overview swipe: finger count default (plan: 0 = off until set) and direction.
11. Monospace font for the built-in picker: system lookup or an embedded face.

## 7. Verification matrix per phase

| Gate | How |
|---|---|
| archcheck | `python3 scripts/archcheck.py` |
| fmt, test, clippy, release | the four commands from AGENTS.md, niced, `--test-threads=1` |
| nested | `RUST_LOG=TideWM=trace target/debug/TideWM -c <copy>` with `spawn` stripped; real clients (foot, a GL client, a shm test client); `tidectl overview ...`; `grim -o winit-0`; grep WARN |
| perf | `tidectl perf --json` twice around an idle open overview (redraw sources must show no steady per-refresh source) |
| memory | release build, PSS before/after open/close cycles x20 (no growth) |
| native | owed to Fi3w0 (`! sudo emerge -1 gui-wm/tidewm`, relog): touchpad gestures, 4K blur cost, NVIDIA, real OBS/Discord for the picker |

## 8. Order and sizing summary

| Phase | Branch | Size | Depends on |
|---|---|---|---|
| 0 | refactor/overview-seams | S | none |
| 1 | feat/overview-live-rows | L | 0 |
| 2 | feat/overview-chrome-nav | M | 1 |
| 3 | feat/overview-backdrop | M | 1 |
| 4 | feat/overview-ocean | M | 1 (2 optional) |
| 5 | feat/overview-drag | L | 2 |
| 6 | feat/overview-spread | M | 2 |
| 7 | feat/screencast-chooser-cmd | M | none |
| 8 | feat/portal-restore-tokens | M | none (7 helpful) |
| 9 | feat/screencast-picker-builtin | L | 1, 8 |
| 10 | feat/overview-icons | S to M | 2 |

Rough total: about 4 to 6 weeks of single-agent work for everything; usable native overview after P0 + P1 (about 1.5 weeks), full Fi3w0 decision set covered by P9.
