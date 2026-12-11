# Developer changelog

Every TideWM release in full technical detail, newest first. For a short summary of what changed for users, see [CHANGELOG.md](CHANGELOG.md). Format loosely follows [Keep a Changelog](https://keepachangelog.com/).

## Unreleased

## 0.93.0: Ocean as a canvas, region picking, window scopes and calmer Classic

- Release cleanup: docs audited against the code (TECHNICAL_REPORT at 0.93.0 with an Ocean canvas row, `camera_animation_ms` note corrected); `image` unpinned to ^0.25 now that the MSRV is 1.88 (lock: image 0.25.9 -> 0.25.10, moxcms 0.7.11 -> 0.8.1; gates green on rustc 1.99, the 1.88 floor not rebuilt locally); README links the docs site under the tagline and at the end.
- 0.92.84 Ocean overview (card `docs/tasks/ocean-overview.md`; Sonnet-written, agy out of quota; NOT yet independently reviewed, Fi3w0 approved merging the look as is, review owed before master). Toggle action `ocean-overview` (refused outside Ocean): fits every window of the output's canvas with live content through the movement camera API (`view_set.rs`: `set_view`, `windows_on_output`), holds keys as a modal, filters by title and app id (case-insensitive substring), dims non-matches (`dim` 0.6), selects the best match, arrows move spatially, Tab cycles, Enter focuses and frames, Escape restores the camera; query chip in the picker's chip style. Config `ocean { overview { dim padding } }` (padding 64). Open/close events reuse the `overview` channel with `mode: "ocean"`. Known: a window mapping while open does not refit; fullscreen/maximized ignored while open; gestures during the overview unverified. 12 handler tests.
- 0.92.83 Ocean beside placement (card `docs/tasks/ocean-placement.md`; `ocean/place.rs` by agy Gemini, rest Sonnet; Sonnet review, fixes applied). `ocean { placement = beside | reef }`, default `beside`: a new window maps as a free window at its own size (fallback 50% x 60% of the output) beside the focused window, `gaps` away, sides right, below, left, above (aligned both ways), then the cluster, its bounding box, then a march right; rows wrap under the whole cluster, left-aligned, once the row would exceed the view width; empty canvas or a focused window out of view = view centre; the camera reveals only an off-screen window. Placed size is capped to the visible canvas (at least the output, at most 16384) and `from_hints` caps every client and rule minimum at 16384 (also fixes the same overflow for ordinary floats). `OceanSpace::placed` tracks beside-placed windows: leaving Ocean tiles them in reading order (rule floats, dialogs and user floats stay floating); returning to Ocean gives reef tiles. Placement is not re-evaluated when a window grows after map (documented). Dialogs centre on their parent; float rules, `rule { tile }`, toggle-floating and reefs unchanged. Tests: 200 random scenes without overlap, protocol tests, huge/zero sizes, migration both ways; `ocean_movement_test` and five older tests pin `placement = reef`.
- 0.92.82 Ocean movement (card `docs/tasks/ocean-movement.md`; Sonnet-written, agy out of quota; Sonnet review, fixes applied; native feel owed). The camera chases a target every frame (exponential, frame-rate independent, `OceanCameraMotion` settles and stops requesting frames), replacing the fixed-duration tween that restarted on retarget; `camera_speed` (12) is the one knob, `camera_animation_ms` is now an on/off and `camera_sway` is parsed and ignored. Pan momentum from sampled velocity (`PanTracker`, `drift` 0.5, 0 = off), released by real elapsed time so a pause before the lift does not glide and nothing glides while locked or under another engine. Touchpad scroll stop = every present axis zero, swallowed when the camera took the gesture. `input/canvas_nav.rs`, `state/ocean_nav.rs`, `OceanPanGrab`: 3-finger swipe (`swipe_pan_fingers`, yields to configured swipes), Mod+scroll and Mod+left-drag pan over windows (`modifier_drag_pans`; Shift+Mod+drag moves), pinch and Mod+wheel zoom anchored at the pointer and composed with a pending pan. Edge pan while dragging a floating window (`edge_pan_zone` 80, `edge_pan_speed` 900; edges shared with another output never pan; cross-output drags bank the follow). Zoom 0.1..4 by default, clamped to 0.05..8 with a warning; reload pulls out-of-range zooms in without cutting a motion. `ocean-fit-all`/`ocean-frame-window` (`fit_padding` 80). `activate_toplevel` skips recentring a fully visible window; directional focus considers partly visible windows. Default Ocean binds on `$mod+Alt` (arrows, `equal`/`plus`/`KP_Add`, `minus`/`KP_Subtract`, `0`, A, F, C), skipped by the key matcher outside Ocean. Finger-scroll test backend `handlers/finger_scroll_fixture.rs`.
- 0.92.81 Classic crowded insertion (card `docs/tasks/classic-fixes.md`; found natively on 0.92.78: 16x1 px tiles at 12-13 windows, 2926 overlapping pairs at 100). `split_areas` keeps one pixel per child (`both_children_visible`): past ~21 halvings a child rounded to 0 px and `inset` pinned it to a 1x1 tile over its sibling. `layout_crowded.rs`: `BspLayout::insert_fitted`, `TilingContext`, `MIN_TILE_SPAN` (2 * gap + 64 px), `Layouts::{note_tiling, retain_tiling, fitted_insertion, repack_crowded}`; for Classic bsp trees `Layouts::insert` splits the largest tile (ties: nearest the focus, then tree order) when the focused one would fall below the floor, using the area and gap of the last retile; a tree of 12+ windows holding an empty tile (Scroll strip switched to Classic) is repacked in window order (split ratios are not kept). Nested 1100x720: 13/40/70/90 windows, 0 overlaps, smallest side 74/74/53/53. `tidectl_completions::EVENTS` gained `region-pick`; `tidectl_event_channels_match_event_kind` ties it to `EventKind::ALL`.
- 0.92.80 region picker review fixes (Sonnet review of 0.92.78, nothing blocking; card `docs/tasks/region-picker.md`). Portal `interactive` requests answer 2 while any pick runs or the screencast picker is open and never replace a pick; a 5 s per-app cooldown follows a cancel; the overlay shows "Screenshot requested by <name>" on every output for portal requests only (desktop entry name, else app id, else "An app"; control characters stripped, 48 chars max). A pen leaving proximity releases its drag (`ProximityState::Out`); `start_region_pick` unsets a running pointer grab; replacing the picker cancels a `RegionRequester::Picker` pick; touchpad swipe/pinch/hold that begin during a pick are swallowed with their update/end; a scale or transform change mid-drag cancels. Tests in `pick_region_guard_test.rs` (pen proximity has no event-level test).
- 0.92.79 clamp-warn review fixes, which the 0.92.76 merge missed (they were committed on a detached worktree HEAD): float parsing without `.trim()` (`parse_f32_clamped`, `set_f64_clamped`, parity with 0.92.75), animation clamp warnings named by block, and tests for edge values, ignored non-positive values, `shadow.offset` pairs and layer-rule `dim_amount`/`ignore_alpha`. `config/mod.rs` back under its archcheck ratchet (`set_f64`/`set_f64_clamped` imported where used).
- 0.92.78 region picker (card `docs/tasks/region-picker.md`; Fi3w0 approved the look from nested PNGs; independent review owed before master). New `pick-region` IPC request and `tidectl pick-region`: a compositor-drawn drag (`tide_core/region_pick.rs` model, `state/region_pick.rs` modal, `visual/region_overlay.rs` drawing) answering `{output,x,y,width,height,layout_x,layout_y}`; release or Enter accepts, Escape, other buttons or the timeout cancel; one pick at a time with `pick-window`/`pick-color`; refused while locked or while the screencast picker is open; `ModalOwner::RegionPick` beats the other modals. `RegionPick` carries `source: DragSource` (`Pointer`, `Touch(slot)`, `Pen`); `state/region_pick_begin.rs` starts picks (IPC, action, picker), `state/region_pick_contact.rs` runs touch and pen contacts routed by `modal_touch_motion`/`modal_touch_up` and the tablet handlers. `Action::PickRegion` uses `RegionRequester::Event` and emits `IpcEvent::RegionPicked`/`RegionPickCancelled` on `EventKind::RegionPick` (`region-pick`, in the default subscription); only action-started drags emit events. The built-in screencast picker gains `ItemKind::Region` and opens for a lone monitor unless an external `chooser_cmd`/`chooser_ipc` is set without `chooser_regions`; the answer becomes `ScreencastSource::Region` through `region_choice` (restore token `kind=region`). `RegionView::stream`/`label_text` give the logical and physical size label. New `region_picker { dim, border_width, border_color, size_label }`. Screenshot portal: `interactive` runs `ScreenshotRequest::PickRegion` (a socket pair into `begin_ipc_region_pick`, shared with `PickColor` via `screenshot_pick::pick_reply`), then `CaptureRegion` queues one output frame with a `Crop` from `output_capture_rect`, cropped in `screenshot_compose::crop`; timeout, a newer pick and hang-up answer 1, locked, picker open or a vanished output answer 2; the permission gate applies only to non-interactive requests; the file stays in the cache dir. Size-ratchet moves: `tide_core/ipc_pick.rs`, `tidectl_picks/`, `source_picker/tabs.rs`, `IpcState::default`, `tidectl_parse_tests/picks_tests.rs`. Nested-verified over a private D-Bus (pixel-identical crop, cancel, `Request.Close` mid-drag); touch/pen only with fixture events.
- 0.92.77 Classic ignores client minimums (card `docs/tasks/classic-ignore-min.md`, Sonnet-reviewed, review fixes applied). Removed the 0.92.73 min-grow settle (`layout_min_grow.rs`, `state/spatial/min_grow.rs`, `Layouts::minimum_refusals`, `MinimumRefusal`) and the Classic use of client minimums from 0.92.70. `layout_minimum.rs` gained `ClientMinimums::{Honour, Ignore}`: Classic passes `Ignore` (1x1 leaf footprints), Ocean reefs keep `Honour` through `BspLayout::layout_honouring_client_minimums` and `resize_target_by`; floating windows unchanged. `PlacedWindow::tile`, `frame_size` and `tile_crop` crop a Classic window's surfaces to its tile and size border, shadow and rounding to it; the cut is per axis (`PlacedWindow::tile_fit` in `placement_tile.rs`), so animations crop an overflowing axis instead of rescaling it and a fitting axis keeps CSD shadow and input margins. `WindowSpace::element_under_admitted` and `Tide::tiled_element_under` (`state/tile_clip.rs`) cut pointer input at the tile edge on an overflowing axis (popups exempt). The close snapshot carries the clip and applies it to its damage in `WindowSnapshotElement::draw`. `classic_tile_size` ignores empty tiles and `retile` clamps configures to 1x1. Window capture of a clipped window stays whole and drops the tile-sized glass layer. `note_tiled_size_refusal` no longer retiles and still never floats a window held at its minimum. `close_snapshot_evictions` moved to `window_animation_budget.rs`. Tests: `classic_ignore_min_test.rs` replaces `classic_min_settle_test.rs` (100 windows with 200x100 and 900x700 minimums settle in one round with equal shares; 300-window crowding; animation fit and crop; degenerate tiles).
- 0.92.76 clamp warnings (card `docs/tasks/clamp-warn.md`, Sonnet-reviewed, parity checked against 0.92.75). About 85 silent numeric clamps now warn through `config::values::clamp_warn` (key, given value, used value); `set_f32_clamped`, `set_opt_f32_clamped` and `set_f64_clamped` wrap it for field assignment. Window and layer rule values (opacities, weight, viscosity, `dim_amount`, `ignore_alpha`) use `config/rules/clamp.rs` (`rule_clamp`, `rule_unit`) so the warning lands in the rule lowering list, once per block per reload. Window animation warnings name their block (`animations.open.from_opacity`). Ranges, inclusive edges, NaN/inf rejection and the ignore-non-positive guards (`animations.slowdown`, `compass.size`, wave `wavelength` and others) are unchanged; float parsing stays strict (no trim). Already-warning keys (ebb, screencast, `backdrop_capture_scale`, gaps) untouched.
- 0.92.75 window scopes (card `docs/tasks/selectors.md`, Opus-reviewed). Added `Action::Scoped(Box<ScopedAction>)` and `Action::FocusSubject`, parsed by `config/window_scope.rs` (`parse_scoped`, `scope_kind`, `WindowScope` reusing `WindowRule::matches`/`matches_tags` for identity criteria; values bare or `"`/`'` quoted with `\` escaping only the quote or a backslash; at most 16 criteria, 256-byte values, regexes with a 1 MiB size limit; `unparsed_action_error` returns the scope's reason). Window actions now run once on a subject surface in `actions/subject.rs` (`try_subject_action`, `run_focused_subject_action`, `try_scoped_action`), replacing the per-action `focused_window_surface()` arms in `run_action`; `ScopeKind::Every` runs in window id order, `ScopeKind::One` takes the first match in `focus_history`, signals are sent once per client, and refusals are counted as `<n> of <m> windows refused`. `state/window_scope.rs` matches mapped toplevels (`foreign_toplevel_numeric_ids`, `mapped_toplevel_window`) by id, focus, floating, output (`output_matches_selector`), workspace (`workspace_owner`, names resolved on the window's monitor) and rule facts (`with_rule_facts`); `pick=recent` narrows every-match actions to the first match in `focus_history`. Moving a window away refocuses only when it held focus (`refocus_after_moving_away`), so a scoped move never steals focus from another monitor; fullscreen and maximize toggles refuse windows that are not shown. Bind warnings for an invalid scope carry its reason (`unparsed_bind_warning`). Fullscreen/maximize toggles, `center_floating_window`, `move_floating_to`, `resize_floating_to`, `signal_window_client`, `change_urgency` and the move-to-workspace actions take the surface; `run_ipc_action` runs scoped actions after the inner action's target checks.
- 0.92.74 open-file limit (card `docs/tasks/nofile-limit.md`, Opus-reviewed). Found natively on 0.92.73: ~100 kitty clients hit EMFILE at the default soft `RLIMIT_NOFILE` 1024 (19 clients dropped with "file descriptor expected", Abyssal and mpvpaper lost their connections). New `fd_limit` module raises the soft limit to the hard limit (capped at 1048576, `to_rlim`/`from_rlim` for 32-bit `rlim_t`) before the event loop starts and stores the originals in atomics; `child_command` gets a second `pre_exec` hook restoring them, and `fc-match` now goes through `child_command`. `accept_backoff.rs`: any accept error on the Wayland listening socket (`AcceptGuard`) or the IPC listener (`AcceptBackoff`) logs one rate-limited warning, returns `PostAction::Disable` and re-enables the source from a 250 ms one-shot timer (previously Smithay's accept error ended the loop; level-triggered retry would spin). EMFILE/ENFILE at client insertion and explicit-sync fences warn with the limits. `tidectl perf` reports `fds`; `tidectl doctor` has a `file descriptors` check read from procfs whenever the socket's pid is alive, even if IPC does not answer.
- 0.92.73 Classic minimum settle (card `docs/tasks/classic-min-size-settle.md`, Opus-reviewed). A tiled window rendering at its XDG minimum made `note_tiled_size_refusal` grow the nearest split from its stored ratio, which sits inside the layout's minimum clamp and, when minimums cannot all fit, only moved the shortfall to a neighbour that refused in turn (92 to 96 of 100 fixture windows reconfigured every round). `Layouts::grow_for_client_minimum` (`layout_min_grow.rs`, Tide side in `state/spatial/min_grow.rs`) grows from the ratio the layout actually uses and keeps a grow only when the workspace's total squared shortfall below client minimums drops, so grows end and never crush a neighbour; `tile_nearer_minimum` still retiles for a raised minimum. Both judge the tile as retile trims it (`tile_presentation`: tab band, pseudo-tile scale, fullscreen skipped); a refusal that changed nothing is cached per surface (`Layouts::minimum_refusals`, keyed on every decision input) so identical commits skip layout work; refusals from hidden Classic workspaces wait until shown. Crowded workspaces settle in 2 to 3 rounds. `Minimums<'tree>` borrows its tree (`PhantomData`) and debug-asserts on a memo miss. Pure layouts unchanged (48k-answer golden comparison).
- 0.92.72 pacing (card `docs/tasks/perf-idle-redraws.md`, Opus-reviewed). The udev maintenance timer slept one retrace after a due `border.animation_fps` step only to learn the next deadline (two wakes per step, ~100/s for a 60 fps border on 180 Hz); `border_step_delay` now returns `BorderWake { delay, next_step }` and a due step sleeps to the boundary after now, and the timer samples `output_animates_besides_paced_borders`. Commits that change nothing the renderer reads (`state/frame_only_commit.rs`: per-surface commit counter, size, scale, transform, viewport, subsurface offset and order, opaque region, alpha multiplier, blur region, window geometry) no longer request a redraw; their frame callbacks are held on the `frame_cap` timer (`frame_cap_hold.rs`: not before one retrace or one overview card slot after the last answer) and answered without a render, only on powered-on outputs of an active session (`set_frames_paused` from the udev pause/resume handlers). Presentation feedback and FIFO barriers keep the render path; popups, layers, cursor, DnD and lock surfaces are unchanged. `CompositorHandler::destroyed` calls `frame_cap_forget`. Removes the live overview's ~26 empty frames/s from an off-workspace Firefox and Firefox's empty desktop frames (nested: 71 -> 0 fps desktop, 30 -> 0 overview). Animated Depth artwork frames request only outputs with a sleeping window (`state/depth_artwork.rs`). Nested "Nested frame finished" trace line for frame counts.
- 0.92.71 ScreenCast streams and regions (card `docs/tasks/screencast-streams-region.md`, Opus-reviewed). Portal ScreenCast backend claims interface version 6. `SelectSources` honours `multiple`; `Start` opens one PipeWire worker per chosen source (`portal_streams.rs`; a failed start drops the ones already started) and each stream reports `mapping_id` (v5) and `pipewire-serial` from the node's `object.serial` (v6). `PickSource` answers a list (`PickResponse`). New `ScreencastSource::Region` (`CastRegion`, logical output-local, edges 1..32768, must overlap an offered output) streamed by cropping the output readback directly (`capture/region.rs::screencast_pixels`, excluded `block_capture` rects shifted into the crop; `region_frames.rs`), MemFd only, region-relative metadata cursor. Chooser protocol v1 gains `regions` and a `region` selection; `choices_for` dedups after clamping. Restore tokens add a `region` kind and a format 2 list token (max 16 entries); single-source tokens stay format 1. `screencast { chooser_regions }` (default off, `chooser::offers_regions`) offers regions to a chooser and asks it even for a lone monitor; off keeps the old auto-select. `output_capture_rect` moved from `handlers/screencopy.rs` to `capture.rs` unchanged.
- 0.92.70 Classic switch stall (card `docs/tasks/classic-switch-stall.md`, Opus-reviewed). Classic's split-axis choice recomputed subtree minimums at every fit-search visit, walking the subtree and locking each leaf's surface state each time (100 windows: 28 ms release, 127 ms debug per layout; 660 ms seen natively). `layout_minimum.rs` builds every subtree minimum once per layout, hit-test or resize pass (`Minimums`, iterative post-order keyed by node address), read by `split_node`, `split_areas`, `split_axis_for_node` and `fits_node`. The fit search and its budget are unchanged, so layouts are identical (golden comparison of 48k answers; cached vs uncached test for 1-12, 40 and 100 windows). Scroll->Classic at 100 windows: 0.52 ms release, 5 ms debug; 200 windows 0.77 ms release; a pass over N windows reads exactly N client minimums.
- 0.92.69 bind primitives (card `docs/tasks/bind-primitives.md`, Opus-reviewed). `config/bind_flags.rs` splits stacked `:` flags into `BindFlags` on `Keybind` (`drop_repeat_beside_hold` warns and drops `:repeat` on a chord that also has `:hold`); `input/key_flags.rs` owns armed release binds, the single calloop repeat timer and the locked press path (`locked_key_press` replaces the unconditional forward under a session lock; only `:locked` binds match while locked, on press, release, repeat tick, hold and wheel). The key release path runs hold, `:release`, global-shortcut and helper-key handlers every time and intercepts if any asked to. Hold taps carry `Timed` actions so `:cooldown` survives deferral. `matching_keybind_locked` and `matching_release_bind` extend `keybind_match.rs`; modifier-key release triggers ignore extra held modifiers. `config/wheel_bind.rs` and `input/wheel_bind*.rs` add wheel binds (v120 or pixel accumulator, capped steps) ahead of the built-in Mod+wheel handling. `input/cooldown.rs` is the pure per-bind cooldown. `state/focus_stamp.rs` stamps a monotonic focus time; `focus_time_ms` joins `focus_rank` in window snapshots and `focus-changed`. `binds` IPC entries and `tidectl binds` carry the flags.
- 0.92.68 small dispatchers (card `docs/tasks/small-dispatchers.md`, Opus-reviewed). `Action::Window(WindowAction)` (`config/window_action.rs`: move, resize, signal, urgency; `args_of` accepts `name`, `name:args` and `name args`; bounds at parse, usage lines through `unparsed_action_error`), `Action::FocusMonitorStep(MonitorStep)` with a two-name `MonitorHistory` on `Tide` sampled from `reconcile_keyboard_focus` and `focus_monitor`, and `Action::MoveToWorkspaceFollow` (`Tide::move_to_workspace_follow_action`, warps the pointer when the window changes monitor). `Tide::try_window_action` is the single implementation: keybinds log a refusal at debug, `run_ipc_action` returns it as an IPC error. Exact move and resize reuse `apply_floating_placement` with the pending configure size (`intended_size`), never `retile`, and refuse in Ocean. Signals use a per-connection `PeerProcess` (`state/peer_process.rs`: pidfd from `SO_PEERPIDFD`, else `pidfd_open` at accept; `pidfd_send_signal`, ESRCH reported as exited; plain `kill` only without a pidfd) and refuse pid <= 1, the compositor and the xwayland-satellite client. `clear_urgent` is shared with the focus path, `floating_owner_output` with `center-window`, and `unresolved_action_target` moved from `ipc.rs` to `ipc_action_targets.rs`.
- 0.92.67 Screenshot portal (card `docs/tasks/screenshot-portal.md`, Opus-reviewed). `org.freedesktop.impl.portal.Screenshot` v2 on the screencast DBus connection (`screenshot_portal.rs`). `Screenshot` queues a `Hidden`-cursor monitor-stream capture per powered-on output via `ScreencastEvent::Screenshot` (`screenshot_request.rs`), drops outputs that yield no frame, polls frame targets off the DBus executor, joins them by layout at the highest output scale with edges rounded per output so fractional neighbours abut (`screenshot_compose.rs`), and writes a 0600 PNG under `$XDG_CACHE_HOME/tidewm/screenshots`, newest 16 kept (`screenshot_file.rs`). `may_capture(app_id, permission_store_checked)` gates sandboxed callers (xdg-desktop-portal >= 1.18 skips its own check for interactive requests); refusals answer 2. `PickColor` gives the `pick-color` flow one end of a socket pair (`ConnectionLease::detached`, renamed from `for_test`), calls `pick_waiting()` right after `begin_pick` to close a cancel race, and `Request.Close` shuts the socket. `tidewm.portal` and `tidewm-portals.conf` route `Screenshot` to `tidewm`.
- 0.92.66 hardware-audit fixes (c)(d)(e), card `docs/tasks/audit-small-2026-12-10.md`. `release_caustics_textures` (`state/caustics.rs`, split from `ocean.rs`) drops `render.motion.caustics` from the caustics render path when `water_effects`, `caustics.enabled` or `intensity` turn the effect off; textures rebuild lazily. `try_reload_config` stamps `last_config_reload` at start and restores the previous stamp on failure; the watcher debounce (`state/config_debounce.rs`) skips its trailing reload when that stamp is not older than the last file event, so an explicit reload after a save does not reload twice and a failed `load-config-file` does not cancel a pending reload. `values.rs` gains `clamp_f32_warn`, `clamp_i32_warn`, `parse_i32_clamped`, `set_i32_clamped` and `GAP_RANGE` (-64..=256, `gaps`, `workspace_gaps`, `output { gaps }`); `parse_f32_clamped` now warns when it clamps. Tests: `range_warning_tests.rs`, `config_debounce` (4 steps), `caustics_release_tests.rs`.
- 0.92.65 Classic hang: `fits_node` tried both axes at every split with no memo, O(2^depth) when a deep BSP tree cannot meet every leaf minimum (`split_axis_for_node` calls it on every relayout). Now in `layout_fit.rs`: rejects a subtree whose gapless `subtree_minimum` exceeds the area and caps each query at `FIT_SEARCH_BUDGET` (256) visits, answering "does not fit" on exhaustion so the aspect-driven axis stays. Debug test `bsp_layout_of_many_unfittable_windows_stays_bounded`: 30 windows 7.8 s -> 15 ms, 100 never -> 95 ms, 200 -> 215 ms.
- 0.92.64 small fixes from the 0.92.63 docs audit and live ledger.
  `render_one_capture` (`capture.rs`) clears a blocked toplevel capture to `[0,0,0,1]` (was transparent) and logs `Window capture frame blacked out by block_capture` on `TideWM::screencast` at trace. Rules are already resolved per frame; `hidden_capture_test::block_capture_follows_a_live_reload_for_a_mapped_window` covers live-reload add and remove. The live 0.92.63 report (window stayed visible 15 s after the rule was added) is not reproduced; root cause unconfirmed.
  `wave_lua.rs`: `TEXT_ONLY_LOADERS` wraps `load` only; `loadfile` and `dofile` are nil (`config_lua_has_no_file_loaders`).
  `Toast::message` is compiled for `cfg(test)` too, so the default-feature test build links.
  `tidectl_shader::run`/`new` accept `--json`/`-j` after the subcommand (`is_json_flag`).
  `run_ipc_action` returns an error for `ScreencastForget` without the `screencast` feature (`ipc_tests`).
  `try_migrate_spatial_engine` clears `engine_retry` on the same-engine early return (`engine_reload_retry_test`).
  `ocean_view::world_to_view_residual` clamps to +-(0.5 - 1e-6) so `translated_rect` and the renderer round a tie to zero.
  `cancel_pointer_bind` runs from `try_reload_config` and the new `input_host_focus_lost` (winit `Focus(false)`, also `release_stuck_keys`); `pointer_bind_motion` hit-tests `PointerBindMachine::origin()` (`pointer_bind_test`).
- `screencast-forget` (restore token epochs). Restore tokens stay stateless (`tidewm`, format 1) but may carry an optional `epoch` string in their `a{sv}` payload, written only when the epoch is not 0, so tokens before any forget are byte-identical to before. `restore_epoch.rs` (new) keeps a process-wide epoch loaded once from `$XDG_STATE_HOME/tidewm/screencast-restore-epoch` (fallback `$HOME/.local/state/tidewm/`, absolute paths only; skipped under `cfg(test)`); `forget()` bumps it in memory, then writes the file through a temp file and rename. `decode_restore_data_at(value, epoch)` ignores a token whose epoch (missing = 0) differs from the current one or is not a number, so the portal falls back to the picker; `encode_at` and the old `encode`/`decode_restore_data` wrappers use `current()`. `Action::ScreencastForget` (`screencast-forget`, exact match) runs through `Tide::forget_screencast_restore` for binds and IPC (a state-file write failure is logged, the request still succeeds); note that `run_ipc_action` currently lacks a non-`screencast` guard for `ScreencastForget` (logs a warning instead of returning an IPC error). `tidectl screencast forget`, help text. Per-app forgetting is not offered: `restore_data` carries the app only for window tokens and xdg-desktop-portal keys tokens by app, so the epoch is global. Tests: `restore_epoch_tests.rs` (key omitted at epoch 0, older and newer epochs rejected for every target kind, bad epoch, state path, file round trip), action parser and `tidectl` request tests.
- Config reload outcome over IPC. `Tide::reload_config` is now `try_reload_config() -> Result<(), ConfigError>` (`state/config_error.rs`, new; `reload_config` stays as the unit wrapper for the watcher, binds and tests, and `load_config_file` moved there and returns `Result<(), String>`). `ConfigError` keeps the loader text and splits `in file <path> at line <n>: <message>` into `{message, file, line}` (other shapes keep the whole text, `file` and `line` null). `Tide.config_error` is set by a failed reload or startup load and cleared by a successful reload, before `ConfigReloaded` is emitted. `run_ipc_action` answers `reload-config` and `load-config-file` with the error (`{ok:false, error:<full loader text>}`, so `tidectl` exits 1; batches stop on it like any failing action); keybinds still call `run_action` and ignore the result, so both paths run the same reload. `diagnostics` gains `config_error` (object or `null`); the `config-reloaded` event data changes from `null` to `{ok, error}`. `tidectl doctor` fails the `config` check on a `config_error` (moved to `bin/tidectl_diagnostics/config_check.rs`) and `tidectl report` prints it. Tests: `handlers/config_reload_error_test.rs` (broken reload via IPC, diagnostics, event payload, clear on fix, `load-config-file` with a broken and a missing file), `ConfigError::parse` and doctor check unit tests.
- Single-owner D-Bus names. zbus 5.18 requests a name with `AllowReplacement | ReplaceExisting | DoNotQueue` by default (`RequestNameFlags::default`; `Builder::name` can only drop the first two, never `DoNotQueue`), so two instances on one bus replaced each other and the loser was never queued: a nested `target/debug/TideWM` took `org.gnome.Mutter.ScreenCast` and the two `org.freedesktop.impl.portal.desktop.*` names from the live compositor (`Connection :1.632 lost name`), and after it exited the names had no owner. New `dbus_names.rs` (shared by `screencast` and `accessibility`): `claim` calls `request_name_with_flags` with no flags (no `AllowReplacement`, so a running owner cannot be replaced; no `ReplaceExisting` or `DoNotQueue`, so a second instance is queued and the bus hands the name over on exit), and `serve` subscribes to `NameOwnerChanged` before requesting, logs the hand-over (info), and re-requests a name this connection lost or that became free (it calls `release_name` first to clear zbus's stale record). The queued case logs one warning per name. No polling. `screencast/dbus.rs` and `accessibility/dbus.rs` no longer use `Builder::name`; names are claimed after the objects are served. Tests (`dbus_names_tests.rs`, each on a private `dbus-daemon --session --print-address`, skipped when the binary is missing): second instance queued and zbus-default thief refused, queued instance acquires when the owner exits, `serve` reclaims after a forced `release_name`, `serve` queues behind a foreign owner and takes over.
- Shader preset blur and retune. New `share/shaders/gauss-h.frag` and `gauss-v.frag` (17-tap Gaussian in 9 linear fetches, weights from a `sigma` param in texels, registered in `shader_presets::FILES`) replace `blur-h`/`blur-v` in the presets; those two files keep their behaviour. The old radius-scaled taps sat several texels apart and, on a `render_scale = 4` capture that bilinear-skips thin lines, showed stripes and grid ghosts, so the presets now run at the default scale 2 (`tinted-frost` at 3). `acrylic` sigma 2, tint `#20262E` at 0.10, saturation 1.15, grain 0.03; `tinted-frost` sigma 2.5, tint `#6FD6C0` at 0.28; `gradient-tint` sigma 1, `#FF5FA8` to `#3F8CFF` at 0.34. The documented blocks still match `definition_block` (`documentation_lists_every_preset_block`).
- Full-tier floating physics stutter. `update_float_physics_full` carried a 1/120 s accumulator and dropped the remainder, so a frame shorter than the step got no update and the others drew a body up to one step stale by a varying amount (deterministic replay of a 6 px/event, 300 ms fling: worst per-frame displacement error 0.24 to 0.30 px at 144 Hz and 180 Hz, about 20 percent of the frame's travel; 0.02 px after). It now advances exactly to the call time (`visual/float_clock.rs`: `plan_substeps` splits the elapsed time into equal substeps no longer than 1/120 s, capped at 8 of them; `advance_for` skips calls under 250 us so a second output rendering in the same moment does nothing). `FloatPhysicsState.float_physics_accum` is gone, `update_float_physics_full_at(now)` takes an instant for replays. Ocean placements carry the rounding residual of `world_to_view_rect` as their fractional `view_offset` (`tide_core/ocean_view.rs`, which now also holds `world_to_view_rect`), so the interactive follower's world offset is added to the exact view position and rounded once; at zoom != 1 a drag rounded the corner and then the sum, up to 1 px of jitter (0.95 px at zoom 0.76, 0.5 px after, the floor for one rounding). Resting windows are unchanged. Tests: `visual/float_fling_tests.rs` (fling replay at 144, 180, mixed 144+180 and with a dropped and a late frame against a 0.25 ms reference), `handlers/float_physics_frames_test.rs` (real state, replayed frame instants), `ocean_view` tests.
- Engine switch refusals carry their reason. `state/spatial/engine_switch_block.rs` (new) adds `EngineSwitchBlock` (`Locked`, `ExclusiveLayer(namespace)`, `Gesture`, `PointerGrab`, `NoLiveOutput`) and `Tide::engine_switch_blocker`; `try_migrate_spatial_engine` returns `Result<(), EngineSwitchBlock>` and `migrate_spatial_engine` stays as the logging bool wrapper for keybinds and tests. The IPC `engine:*` error is `engine switch refused: <reason>` (was one fixed string naming a live output). A refused reload switch no longer pushes into `warnings` (the persistent panel, which the old comment said it avoided): `reload_config` shows an Info toast and `state/engine_retry.rs` (new) keeps `Tide.engine_retry` and polls every 250 ms for up to 60 s; any successful migration, a reload whose file engine already runs, or a newer refused reload replaces or clears it. Found with a `kitten panel --focus-policy=exclusive` layer open during `tidectl reload`; the old code reported every refusal as a missing output. Tests: `handlers/engine_reload_retry_test.rs`.
- Shader presets (experimental). New `tide_core/shader_presets.rs` embeds every `share/shaders/*.frag` (`FILES`, with a test that the list matches the directory) and describes four stage chains (`PRESETS`: acrylic, tinted-frost, gradient-tint, prism; the blur ones set `render_scale = 4`, which also smooths the 5-tap blur) plus `TEMPLATE`; `definition_block` and `rule_block` render the Wave text. The file depends on `std` only and is shared by path with `tidectl` (`bin/tidectl_shader/`). `Config::load_shader_sources` treats a stage `file` that starts with `preset:` (`FILE_PREFIX`) as an embedded file: `file_source` (extension optional) feeds the same contract check and wrap as a disk file, the stage `path` keeps the literal text, nothing is added to `source_paths` (embedded files are not watched), and an unknown name warns with the available list. New fragments `acrylic.frag` (saturation, tint, screen-pixel interleaved-gradient grain, no clock), `gradient-tint.frag` and `prism.frag` (edge-weighted inward bend with per-channel offsets, no clock) plus `template.frag` for `tidectl shader new`. `tidectl [--json] shader new <name> [--from <preset>] [--config <path>]` runs before socket discovery: name check (letter first, `[a-z0-9_-]`, at most 48 bytes, not `none`, lowercased), `create_new` write of `<config dir>/shaders/<name>.frag` (mode 0600, refuses an existing file, never touches `config.wave`), then prints the definition (earlier stages stay `preset:` references, the last points at the new file) and a `rule` block. `shader list` prints the presets. Tests: every preset block loads with no warnings through `load_shader_sources`, unknown preset warning, DOCUMENTATION.md contains each generated block verbatim, tidectl name, overwrite and flag parsing. Nested: each preset on a kitty window, screenshots checked by eye.
- Hidden window cast pacing. `state/hidden_cast.rs` (new) keeps a `Kept` entry per hidden window a capture answers (`send_hidden_capture_frame` calls `hidden_cast_note` after its `block_capture`, lock and visibility guards and `hidden_cast_forget` when one fails). A calloop timer (`hidden_cast_tick`) answers each entry's frame request with the same `frame_gap` as the capture answer, every `max(output retrace, smoothed capture interval / 2)`, and lets an entry go `LINGER` (250 ms) after its last capture, on a session lock, or when `block_capture` starts to match (rechecked every 100 ms). Before, the only answer came at queue time, so the capture read the window one cycle before its reply and a late reply showed as a repeated frame. Nested 60 Hz release A/B over alternating sessions (visible reads 55.5 changed/s): two of the three timer-off sessions dipped when hidden (42.9 and 44.1, 43.6 and 45.1), the two timer-on sessions that dipped read 48.1 and 52.5, 47.6 and 51.5, and the sessions that did not dip read 55.4 or 55.5 in both arms. The dip is per-session timing, so the sample is small. The existing hidden pace test now allows up to one answer per render. Also at `TideWM::screencast` trace level: `FrameProducer::process` logs how long the compositor took to answer each DMA-BUF request (`waited_us`, `outcome`) and `send_hidden_capture_frame` logs each answer with whether a callback was waiting.
- Screencast retarget review fixes. DMA-BUF frame requests answer with `DmabufOutcome` (`Rendered`, `Failed`, `Resized`) instead of a bool; a `Resized` answer (the source changed size, a renegotiation is queued) no longer counts toward `MAX_DMABUF_FAILURES`, so an interactive resize keeps a DMA-BUF cast on DMA-BUF. `FrameProducer::process` skips DMA-BUF buffers while the pool offers no modifiers (DMA-BUF withdrawn, renegotiation pending) as it does for a size mismatch, so a window-to-output retarget under a `block_capture` layer rule no longer closes the cast. `FrameTarget::complete` checks the generation under the frame lock and `switch_source` bumps it under the same lock, so a late frame of the old source cannot land after a retarget.
- Pointer-button binds. `config/pointer_bind.rs` (new) parses `modifiers+BTN_*[:click|:drag|:release]` (`parse_pointer_bind`, `is_pointer_combo`, `button_name`, `PointerBind`, `PointerTrigger`, `PointerAction::{Run, BeginMove, BeginResize}`) from the same `bind` entries as keybinds; `Config::from_raw` routes them to `Config::pointer_binds` (top level only, sorted by combo then flag, warns and skips inside modes, with no modifier, with helper keys or with an unknown flag) and out of `keybinds`. `input.bind_drag_threshold` (1..=200 px, default 8) is the drag threshold. `input/pointer_bind_state.rs` is a pure generic state machine (`PointerBindMachine<A>`: one pending press, `press`/`motion`/`release`/`cancel`) with unit tests; `input/pointer_bind.rs` is the glue. `handle_pointer_button` runs the release path before the lock check and the press path after the `drag_modifier` grab attempt and before the Ocean canvas pan, so `drag_modifier` wins overlaps. The press resolves binds on exactly the physically held modifiers, is skipped while a pointer grab, session lock, modal owner, rescue table or active pointer constraint (`input/pointer_constraint.rs`, which now also holds `root_with_constraint`) is present, focuses and raises the window under the pointer, and consumes the press and release. Motion (`handle_pointer_motion*`) feeds the machine after `send_pointer_motion`; a modal motion, `end_input_sequences` (lock, picker, minimap) and `input_session_paused` (VT) cancel it and add the button to `suppressed_pointer_buttons` unless a grab the bind started is live. `begin-move` and `begin-resize` call `try_drag_grab_as` (new split of `try_modifier_drag_grab`: role button picks move or resize, the physical button owns the grab). Actions run through `run_action`. IPC `binds` appends pointer binds with `button` and `trigger`; `tidectl binds` prints `<combo>:<flag>`. `canvas_pan.rs` and `config/layer_queries.rs` are pure moves out of ratcheted files. Covered by `handlers::overview_live_test::pointer_bind_test` (real client: unbound passthrough, click, moved click, drag once, release, lock and overview cancel, begin-move grab, locked-pointer passthrough). Not covered: native devices, wheel binds (left out), Ocean/Scroll grab variants beyond what `drag_modifier` already exercises.
- `ext-background-effect-v1` (blur capability). Smithay's `wayland::background_effect` helper owns the protocol objects and the double-buffered `BackgroundEffectSurfaceCachedState`; `handlers/background_effect.rs` adds the client-boundary bounds (`sanitize_region`: first `MAX_REGION_OPS` = 64 add/subtract operations, empty rects dropped, coordinates clamped to +-2^20 through i64 maths) and `committed_region`, and implements `ExtBackgroundEffectHandler` (`capabilities` is `Blur` only while `background_effect_active`). `visual/region_mask.rs` is a pure CPU rasterizer (`rasterize` to `Coverage::{Empty, Full, Partial}`, span fills per operation, no per-pixel loop over operations). `state/background_effect.rs` joins the request to the existing pipeline: `backdrop_effect_for_surface` and `capture_layer_backdrops` also select surfaces with a committed region, and `glass_layer_elements` / `layer_glass_elements` build a `FrostGlassElement` with `with_coverage_mask` from the rasterized region (mask texture at capture resolution, cached per surface and output by a content key, version bump for the element commit hash, pruned with the surface and in `trim_surface_cache`). A window with its own glass mode keeps it. The capture rectangle is the xdg window geometry, so the region is mapped relative to `geometry.loc`. New top-level `background_effect` (default true); the global is created or retracted on reload (`sync_background_effect_global`, reusing `retract_output_global`'s disable-then-remove). `layer_glass_elements` moved from `effects.rs` to `state/layer_glass.rs` because `effects.rs` sits on the file-size ratchet. Tests: wire-level protocol tests (double buffering, copy semantics, null region, destroy, `background_effect_exists`, `surface_destroyed`, 64-op cap, global advertised or not), rasterizer unit tests, config default. Nested check (winit over the live compositor, private runtime dir, `grim -o winit-0`): a test client with a translucent window and a translucent top layer bar over a checkerboard Background layer showed full, inner-rect and no blur correctly, live reload of `background_effect` removed and restored the global and the blur, and an idle static scene logged no frames.

- Monitor mirroring (task card `docs/tasks/monitor-mirroring.md`). `state/mirror/` (declared inside `output_heads.rs`, state in `OutputHeads.mirrors`) holds `MirrorEntry {target, source, origin Config|Runtime, position}`. Attach calls `disconnect_output(target)` (the unplug path: windows and workspaces keep their home, layers close, the output leaves the space), retracts the `wl_output` global (now owned by Tide in `state/output_globals.rs`, replacing `SurfaceData.global` and the winit local) and warps a pointer that was inside the target to the source. Detach calls `connect_output` with the saved position, so `recall_output_residents` returns the workspaces unchanged. A target cannot be a source, so cycles and chains cannot form; self-mirror, unknown names and virtual targets are refused; selectors are validated (`valid_output_selector`, at most 128 UTF-8 bytes, no control characters, moved with the other output parsers to `config/output_parse.rs`). Config mirrors (`OutputConfig.mirror`) reconcile at the end of `connect_output`, `create_virtual_output` and `reconcile_config_virtual_outputs`; `unmirror-output` on one suppresses it until a reload. Actions `mirror-output:<t>:<s>` and `unmirror-output:<t>` parse in `config/mirror_action.rs`. Render: new `CaptureCompletion::Mirror {target}` (the enum moved to `capture/completion.rs`) renders the source's offscreen capture (cursor drawn) into a reused `GlesTexture`; `finish_mirror_capture` stores it as the target's `MirrorFrame` and wakes the target through `request_output_redraw_uncounted` (the scoped request skips outputs outside the space). The target draws it as a `TextureRenderElement` with an explicit whole-texture source, letterboxed in physical pixels on black (`letterbox()`, unit tested). udev: `render_surface` branches to `udev_mirror::render` for targets and calls `feed_targets` after the source's own scene is prepared; winit: `winit_mirror::render`. Virtual sources feed from `take_redraw_requests`. `outputs` adds `mirror_of`, lists mirrored targets last with `active_workspace` null, and the output fingerprint includes the mirror so an `output-changed` event fires. DPMS toggles include mirrored targets (`powered_outputs`). Tests: letterbox maths, config key and action parsing, and five fixture tests (removal and restore, refusals, source or target leaving, config reconcile and reload, source arriving late), hosted in `workspace_home_test.rs` because `handlers/mod.rs` is at its size cap. A source frame reaches the target one frame late when the target renders before the source.
- Output-scope custom shaders (`shader { scope = output }`), reusing the window-shader pipeline (config lowering, contract check, `CustomShaderPrograms`, `run_chain`, `CustomShaderElement`). Config: `ShaderDefinition::scope` (`ShaderScope::{Window, Output(OutputShaderScope { output, enabled })}`, new `config/shaders/scope.rs`), `ShaderStage::reads_clock` (set by `ShaderStage::set_source` from the user section of the wrapped source, `u_time` or `u_delta` as a whole identifier), `output` and `enabled` keys, `render_scale` refused for output scope, `source = "shader:"` refused across scopes in `expand_shader_sources`, and `Config::shader_for` filters output definitions out of window and layer resolution. `Config::pick_output_shader` chooses one definition per output (those on, matching, drawable; matcher before no matcher, then name). Session state is `Tide::output_shaders` (`state/output_shader.rs`: toggle overrides of `enabled`, `toggle_output_shader`, `output_shader_for`, `output_shader_animated`, `output_shader_action_error` for the IPC pre-check, `output_shader_rows` for `tidectl perf`). Action `ToggleOutputShader(Option<String>)` (`config/output_shader_action.rs`) goes through the usual bind and IPC action path. Rendering: `visual/output_shader.rs` `OutputShaderPass` keeps one scene `GlesTexture` and one `OutputDamageTracker` per output (age 1 after the first frame, so only damaged regions redraw), runs `run_chain` for stages before the last, and returns a `CustomShaderElement` covering the output whose commit is `custom_shader_commit` over a content version that moves only on scene damage (and every frame for a clock-reading effect), so a static effect produces no frame damage downstream. `u_time` uses `ShaderInstance::with_epoch(start_time)` so live frames and captures agree. `backend/output_shader.rs` is the glue: it splits `Kind::Cursor` elements out (they stay on the cursor plane), replaces the rest of the element list with the shader element, and merges the scene's `RenderElementStates` (after `report_surface_identities`) into the frame's states so frame callbacks, presentation feedback and dmabuf feedback still see the windows. The udev path calls it between element assembly and `render_frame`; the winit path before `bind()`. Direct scanout and async flips are off while an effect is active because the only non-cursor element is the shader element: `tearing_requested` also requires `allows_direct_scanout`, so an armed async state exits through the existing `AsyncExitReason::Other` arm and `sample.fullscreen` is not computed. `output_rearms_frame`, `finish_nested_frame` and `OutputPacing::sample` include `output_shader_animated`. Captures (`render_one_capture`, output sources only) run `apply_to_capture` with a one-frame pass, skipped while a `block_capture` layer is drawn. Housekeeping for the file-size ratchet: the `mod tests` bodies of `udev.rs`, `winit.rs` and `shader_effect.rs` moved to `udev/tests.rs`, `winit/tests.rs` and `shader_effect/tests.rs` unchanged apart from two `include_str!` paths, and `is_depth_action`, `depth_action_enabled` and `is_ocean_action` moved from `config/actions.rs` to `config/action_class.rs` (re-exported, bodies unchanged), and the compile-failure suffix "rendering the window without it" became "drawing without it". Tests: config parsing and rejection, the output selector (connector, description, precedence, session toggle), action parsing, the clock check, scanout gating, cursor split, state-merge, and software-EGL pass tests (upright output, grayscale, static versus changed commit, clock-driven commit, a chain, failure leaves the frame alone, the two shipped examples). Nested evidence: `grim -o winit-0` shows the effect; an inner TideWM drawn inside an outer nested one shows the live winit frame processed; with the border animation off, a static effect rendered 0 frames in 5 s and a `u_time` effect about one per host refresh. DRM/udev hardware not exercised.

- Live screencast retarget and the `is_cast_target` rule matcher (TODO: Dynamic screencast target, Switch the shared window without restarting, Visually indicate a shared window, generic part). `screencast/retarget.rs` is the pure state machine: `Retarget{source,width,height}`, `RetargetSlot{explicit,resize}` with `post_retarget`, `post_resize` and `take(current, allow_resize)`; a resize applies only when its source is still the current one, an explicit retarget clears a pending resize. `FrameTarget` carries the slot plus an `Arc<AtomicU32>` generation: per-request copies from `for_request()` carry the generation they were asked under, a stale `complete()` is dropped and a stale `close()` ignored (`UNVERSIONED` never goes stale). `stream_retarget.rs` (`Retargeter`) runs in the PipeWire loop after the closed check: swap source (`Rc<RefCell<ScreencastSource>>`), `switch_source`, drop DMA-BUF when `dmabuf_caps::current(window)` is `None` (block_capture layers on an output cast), `BufferPool::resize`, shape update (`Rc<Cell<StreamShape>>`), `stream_format::offer_again` (`update_params(EnumFormat)`, the path `fall_back` already used), resizes rate-limited to `RESIZE_INTERVAL` (250 ms). `FrameProducer::process` skips DMA-BUF buffers whose size is not the shape and memfd buffers of the wrong length until the consumer renegotiates. Size mismatches in `stream_process.rs` (shm) and `dmabuf_request.rs` now `post_resize` instead of `close()`; a gone window, no size or an excluded output still close. `ScreencastRegistry` keeps `ActiveEntry{info, stop, control}` and an `AtomicUsize window_casts`; `retarget(id, Retarget)` updates the info and sends `ScreencastEvent::SessionChanged{info, previous}` (`ipc_changes.rs`), which emits `IpcEvent::ScreencastChanged` (`screencast-changed`, kind `screencast`, payload a `screencasts` entry) and refreshes rule state. The control handle reaches the registry through `ExitSlot` (now a tuple) so `dbus.rs` and `portal.rs` are unchanged. Action: `Action::ScreencastTarget(Target{id, spec: TargetSpec::Window(Option<u64>)|Output(Option<String>)})`, `None` = focused, parsed by `config/screencast_action.rs`, shared by binds, IPC (`run_ipc_action`) and `tidectl screencast target`; resolution in `screencast/target_action.rs`. Rules: `WindowRule::is_cast_target: Option<bool>`, `WindowMatchFacts::cast_target`, matcher in `config/rules/cast.rs`, fed by `Tide::is_cast_target` in `with_rule_facts`; `refresh_cast_target_rules` re-resolves opacity and glass (borders and shadows already resolve rules per frame) and redraws on start, stop and retarget. Only window casts count (like niri's `is-window-cast-target`). `TearingPolicy` moved to `config/rules/tearing.rs` to keep `rules.rs` under its archcheck cap. Known limits: the D-Bus `RecordedStream` source and the stream's rate (`StreamRate`), node name and the portal `Start` size property keep their start values; no clear-target action and no portal-visible Dynamic source (follow-up). Tests: action parsing, retarget state machine, stale frame handling, rule matching, registry and a handler test that retargets by action and watches a rule follow the cast. Checked nested with Mutter `RecordWindow`, a PipeWire probe and two kitty windows on MemFd and DMA-BUF: window to window, to the output (1274x735 to 1375x900 and back) and window resize (`toggle-fullscreen`) all renegotiate on the same node and frames carry the new content; `block_capture` still blanks the target.
- Per-workspace Scroll orientation. `WorkspaceRule::orientation` (`workspace_rule { orientation = horizontal|vertical }`, merged last-match-wins) overrides `scroll.orientation` for a workspace number on every output. One pure resolver, `scroll::resolve_orientation(global, mode, rule, scratchpad)` (new `scroll/orientation.rs`, which also now holds `Orientation`), backs both `Config::scroll_orientation(workspace)` (config side, used by `Tide::scroll_orientation` and IPC) and `Layouts::scroll_orientation(workspace)` (layout side, from `ScrollState::orientation_overrides`, refreshed from `Config::workspace_orientation_overrides` in `sync_scroll_layout_inputs` on every retile, so a reload or an engine switch re-resolves on the next layout). Under `workspaces = sections` the resolver returns the global value for non-scratchpad workspaces because the monitor has one strip (`scroll_key == 0`); `config::workspace_rules::checked` warns once when a rule sets an orientation there. `Layouts::scroll_viewport` takes the workspace (new `layout_scroll_orientation.rs`); `scroll_layout`, `scroll_stack_metrics` (the vertical stack camera only exists on horizontal strips) and the fullscreen extents use the workspace's own axis. The Tide-side readers (`state/scroll/orientation.rs`: `scroll_drop_orientation(workspace)` for the tile move grab, `scroll_axis_step(surface, direction)` for focus, swap and keyboard resize) and every site in `state/scroll.rs` that read `config.scroll.orientation` (strip floaters, anchor and rescue, `scroll_view`, wheel and gesture panning, `SetHeight`, resize start) now ask for the orientation of the workspace they act on. A whole-workspace transfer between workspaces with different axes drops the strip-anchored floater shift (`strip_anchor_survives_transfer`), since an offset on one axis means nothing on the other. IPC: `outputs[].scroll.orientation` is the active workspace's value, `workspaces[].scroll_orientation` is new (null outside Scroll). Tests: resolver precedence, config parse/merge/warning, mixed-orientation layouts on one and two outputs, a window moved between orientations, rule changes between layouts, and a handler test through the real action, IPC and reload paths.
- Workspaces return to their home monitor on reconnect (TODO: "Return workspaces to their original monitor after reconnection"). New `workspace_home.rs` (pure, generic over the window handle) holds `OutputIdentity` (connector plus make, model and serial, matched through `config::output_selector_matches`; when both sides report a known serial the description decides regardless of connector, otherwise the connector name does) and `WorkspaceHomes<S>`: displaced workspace sets (home identity, original number, member surfaces), up to 16 departed outputs with the workspace each showed, and the fallback output's view at first displacement. Only displaced workspaces are stored, keyed by member surfaces instead of `(output, slot)`, so renumbering or swapping slots on the fallback cannot misdirect a return, and a workspace created on the fallback or moved by the user (`move_workspace_to_monitor`, `swap_workspaces` call `forget`) simply is not in any set. `migrate_output_windows` now moves each non-scratchpad workspace whole under Workspaces ownership (`Layouts::move_workspace_to`, Depth Deck `move_workspace`, group retag, floating tag renumber): own number when vacant on the fallback (pass 1), else `workspace_transfer_slot` (pass 2), so workspaces are never merged and the fallback keeps its active workspace. Scratchpads and Ocean keep the old merge-by-number path; Ocean records no homes and `engine_switch` clears the memory when entering Ocean. `adopt_orphaned_output_windows` moved to `spatial/output_adopt.rs` and adopts orphans whose departed identity matches the new output first (same monitor, new connector) without recording displacement. `recall_output_residents` (replaces the direct `recall_pinned_windows_to` call in `connect_output`, also called by `create_virtual_output`) runs `recall_home_workspaces`: take the departed view, take the returning sets (located through tiles, floaters, deck and groups), skip numbers a `workspace_rule { output }` binds elsewhere, move each workspace to its original number (or `workspace_transfer_slot`), retag overrides through `retag_cross_output_overrides`, set the returning output's view without moving focus or the pointer (`set_workspace_view`), move any fallback whose active slot left back to its saved view, and refocus only when the focused window became invisible. `prune_workspace_output` now also forgets a disconnected output's active workspace so a different monitor on the same connector starts at workspace 1. Helpers `occupied_workspaces`, `workspace_residents`, `workspace_window_count` and `output_matches_selector` live in `workspace_home/slots.rs` (`move_workspace_to_monitor` and the IPC `workspaces` query use them). IPC `workspaces` entries gain `home_output` while displaced; `tidectl workspaces` appends `home=<connector>`. Known limits: runtime workspace names (`set-workspace-name`) are pruned with the output and do not return; strip-anchored floaters (`scroll { float_anchor = strip }`) are translated by output origin like a plain disconnect, not re-anchored. Tests: `tide_core/workspace_home_tests.rs` (13 pure) and `handlers/workspace_home_test.rs` (7 fixture tests, including Scroll column order and widths). Nested: three virtual-output unplug/replug cycles with kitty windows across two workspaces kept every window, restored the returning output's view and reported `home=`. Not run: native DRM hotplug.

- Long-press (hold) keybinds. `config/hold_suffix.rs` (new) defines `BindHold { delay_ms: Option<u32> }`, `split_hold_suffix` (`:hold` / `:hold=<ms>`, case-insensitive, 100..=5000 ms; invalid suffixes warn via `warnings::push` and skip the bind) and `set_hold_delay` (`input { hold_delay }`, default 400 ms, 100..=5000 ms, warns via `tracing::warn!` and keeps the previous value). `Keybind` gains `hold: Option<BindHold>` and `effective_hold_ms`, keeping `combo` suffix-free so tap and hold coexist in Wave bind maps without merge changes. `input/hold_state.rs` (new) implements the pure, clock-free `HoldTracker<A, C>` state machine (Pending/Fired/Cancelled phases, repeat swallowing, modifier/helper cancellation, clear); `input/hold.rs` (new) wires `HoldRuntime` into `InputState` using calloop `Timer::from_duration` + `RegistrationToken` cleanup, helper-key specificity (`select_tap_hold` in `keybind_match.rs`, which adds a `hold: bool` filter to `matching_keybind`), lazy `HoldContext` validation (focus target, active mode, rescue flag, unlocked session, no active shortcuts inhibitor) at timer fire and tap-on-release, and dispatch through `Tide::run_action`. `keyboard.rs` calls `resolve_keybind_press` on press and `hold_release` before global-shortcut release; `release_stuck_keys`, `config_reload.rs` and udev `SessionEvent::PauseSession` (`input_session_paused`) clear tracked holds and timers. `binds_json` moves from `ipc.rs` into `tide_core/ipc_binds.rs` (new), adding `hold` and `hold_ms` with deterministic tap-before-hold sorting, and `tidectl` `format_bind_line` prints `<combo> (hold <ms>ms) -> <action>`. Tests: `input/hold_state_tests.rs`, `config/hold_tests.rs`, `ipc_tests.rs`, `tidectl_parse_tests/binds_tests.rs`, and `handlers/hold_bind_test.rs`.
- Wave timers (`tide.after`, `tide.every`, `tide.cancel`). `tide_core/wave_timers.rs` holds the pure `TimerRegistry` (BTreeMap of id to due instant, optional interval and failure count; bounds `MAX_TIMERS` 64, `MIN_EVERY` 16 ms, `MAX_DELAY` 24 h; `finish` reschedules on `due + interval` or `now + interval` after a stall so ticks never burst, stops an `every` after 3 consecutive errors, and rate-limits warnings through `warn_gate`, one per 5 s with a suppressed count) and the Lua binding. The registry lives in the Lua state's app data and the callbacks in a Lua named-registry table keyed by id, so dropping the Lua state on reload frees both; `resolve_with_lua` calls `wave_timers::clear` after the lenient collect round so a `script { }` timer is not registered twice. The functions hang off a metatable `__index` of the rebuilt `tide` table, not raw keys, so `pairs(tide)` and `tidectl eval "tide"` stay JSON-clean; `build_tide_table` moved to `wave/tide_table.rs` to make room under the `wave.rs` size ratchet, and `DurationValue` is `pub(crate)` so a duration variable such as `@delay = 500ms` is accepted in Lua. `state/lua_timers.rs` owns `LuaRuntime` (the old `handler_depth` plus the single calloop `Timer` source and the instant it is armed for) and `Tide::sync_lua_timers`, which re-arms for `next_due` after each Lua entry that can change the registry (event handlers, timer callbacks, `tidectl eval`, config swap, startup via `LuaRuntime::start`). `run_due_lua_timers` runs each due callback under the Handler budget with the handler-active flag set, then drains `_actions` through `drain_lua_actions` (extracted from `run_lua_handlers`), stops a wake after 25 ms of callbacks and breaks if the Lua state was swapped mid-dispatch. Tests: `wave_timers_tests.rs` (registry, bounds, failure policy, rate limit, Lua API, round-one discard) and `state/lua_timers_tests.rs` (real calloop dispatch through `Tide::new`: one-shot, self-cancelling `every`, source removed when the Lua state is replaced).

- ScreenCast cursor mode Metadata (portal bit 4, Mutter `cursor-mode` 2). `AvailableCursorModes` is now 7 (`screencast/cursor_mode.rs`: `CursorMode`, portal and Mutter parsing; an unadvertised `cursor_mode` option returns response 2 as the spec says closes the session, an absent one is Hidden; Mutter `RecordMonitor` keeps defaulting to Embedded and `RecordWindow` to Hidden for a missing or unknown value). `pipewire_thread::start` and `FrameTarget::new` take the mode; `ScreencastSessionInfo.draw_cursor` became `cursor_mode`, so `tidectl screencasts` reports `metadata`, and the chooser request's `cursor_modes` lists `metadata` (schema and sample updated, additive). Metadata streams add a `SPA_PARAM_Meta` for `SPA_META_Cursor` next to `Buffers` (`stream_pods::cursor_meta_param`, range 52 B to 48+256*256*4 B, default 64x64) and the cursor is never composited into their frames. Per frame request, `Tide::update_cursor_slot` (`screencast/cursor_source.rs`, called from the SHM and DMA-BUF queue paths) fills the stream's `CursorSlot`: pointer position in stream pixels (output: `(pointer - output origin) * scale` inside `output_capture_size`; window: `placement_local_point` minus the bbox origin, scaled, inside `window_capture_size`; widened from `pub(super)`), the same effective cursor status as the embedded path (`capture/cursor_status.rs`, extracted from `render_one_capture`), and a CPU copy of the image: `Theme::bitmap` for xcursor frames (each `PreparedFrame` keeps an `Arc<CursorBitmap>` next to its render buffer), the fallback dot, or a client `wl_shm` cursor read through `bitmap_from_shm` (checked offsets, 256 px cap; anything else falls back to the default arrow). Changed images get a new serial (`ImageKey`: frame `Arc` identity, or surface id plus commit, scale and hotspot). The PipeWire thread finds each buffer's cursor meta once in `add_buffer` (`stream_cursor_meta.rs`, the only `unsafe` besides the existing buffer code, one slice-from-raw-parts guarded by `remove_buffer`) and `FrameProducer::process` (`stream_process.rs`, moved out of `pipewire_thread.rs`, as is `copy_shm_frame` into `shm_copy.rs`) clears the meta before each frame and, after a published frame, `CursorWriter` packs id, position, hotspot and, when the serial changed or 60 frames passed, a BGRA bitmap (shrunk to the negotiated meta size). Frames are already paced by the stream timer, so pointer motion over static content needs no extra scheduling. Not verified against real Chromium or Discord here; see the task card.
- Window casts of hidden windows (TODO "Capture hidden windows"). Two causes, both fixed. (1) `capture_output_for_screencast` called `rendered_output_for_surface`, which is `None` for a Classic or Scroll window outside `Space` (hidden workspace) and for an Ocean window with no overlap with the output (off camera); the `FrameRequested` and DMA-BUF handlers then `close()`d the target and the stream ended. It now falls back to the new `Tide::owner_output_of_surface` (`state/spatial/output_owner.rs`: `layout.output_of`, then the floating tag's output, then the window group's output, then `ocean.entry_output`). `window_capture_target`, the picker list and the `RecordWindow` snapshot use it too, so windows on other workspaces are listed. (2) A hidden window is in no output's placements, so `send_window_frames` never answered its `wl_surface.frame` and callback-driven clients stopped painting. `queue_capture` now calls `Tide::send_hidden_capture_frame` (`state/frame_cap.rs`) for window captures: stateless, a no-op when the window is in the output's `render_placements`, has `block_capture` or the session is locked, otherwise `Window::send_frame(output, now, Some(frame_gap(surface, None) or 0), |_, _| None)`. Captures are pulled at the stream rate (PipeWire thread, or per ext-image-copy request), so the callback rate equals the cast rate and stops with it; the Smithay throttle keeps a second consumer and the `rule { max_fps }` cap honest. `FrameTarget::new` is `pub(crate)` for the tests. Tests in `handlers/hidden_capture_test.rs`: owner output for a hidden window, paced callbacks only while captured, visible windows left alone, `block_capture` not woken, and the real `queue_window_screencast_frame` path. Nested with a C PipeWire consumer and a Mutter-style `RecordWindow` cast of a kitty redrawing continuously: Classic 30 distinct frames/s visible and 300 frames (247 distinct) in the 10 s on another workspace, versus 0 frames before the fix; Ocean and Scroll (four columns) likewise keep streaming. Native Discord and OBS pending.

- `retile_filtered` hands the scroll layout its inputs through one method (trim audit T6, first conversion). `sync_scroll_layout_inputs` (new `state/spatial/retile_scroll.rs`) now holds the scroll config and fullscreen-extent assignments that used to sit at the top of `retile_filtered` behind two separate `projection() == Scroll` checks; it computes the check once. `retile_filtered` calls it, then dispatches Ocean to `retile_ocean` as before. Pinned by `handlers/retile_engine_test.rs` for Classic (scroll config absent, no render placements), Scroll (config present, one placement) and Ocean (config absent, one placement), written and passing before the change. The remaining branch in the body (the Scroll fullscreen translation around line 150 of `retile.rs`) is inside the Classic/Scroll shared workspace layout loop, and `toggle_floating`, `move_focused_window_to_monitor` and `keyboard_resize` interleave their engine branches the same way, so they are left for a design decision on where the per-engine seam goes.

- Split `state/spatial.rs` (3,433 lines) into `state/spatial/` (trim audit split proposal), a pure move of 58 methods with token-identical bodies. `mod.rs` (97) keeps the rule resolver, the `spatial_*` ownership queries and the small UI-id helpers. New files: `retile.rs` (retile and `assert_state_invariants`), `floating.rs` (toggle, pseudo-tile, hidden tiles, following outputs), `floating_place.rs` (size limits, initial placement, rescue, keyboard move, centering), `snap.rs`, `float_body.rs`, `output_owner.rs`, `output_move.rs`, `output_migrate.rs`, `engine_switch.rs` (`migrate_spatial_engine`, fullscreen reconcile) and `resize.rs` (resize handles, layout algorithm, master ratio, keyboard resize). `jump_to_app_slot` moved to `handlers/ext_workspace/app_slot.rs` next to the app-slot numbering it shares with ext-workspace. Methods that were `pub(super)` (visible to `state`) became `pub(in crate::tide_core::state)` so callers did not change. Four files are still over 400 lines because one method each is large (`retile_filtered`, `toggle_floating`, `move_focused_window_to_monitor`, `keyboard_resize` live in them); they have ratchet entries and shrink with the `SpatialState` dispatch work.

- One modal intercept for compositor-owned input UI (trim audit T8). `input/modal.rs` (new) owns `ModalOwner` (screencast picker, live overview, minimap peek, resolved in that fixed order by the pure `ModalOwner::resolve`) and one method per event kind: `modal_pointer_motion` (relative and absolute motion, location computed lazily), `modal_button` (picker, overview and minimap press, then a waiting `pick-window` or `pick-color`), `modal_wheel` (picker, then overview after the same `refresh_scroll_pointer_focus` as before; the minimap peek never took the wheel), `modal_touch_down`, `modal_swallows_contact` (touch motion and up, tablet tip), and `modal_key` (the picker, then the overview, each only when it takes the key). The 27 `screencast_picker`, `live_overview` and `minimap_peek` mentions spread over the keyboard, motion, button, axis, touch and tablet handlers collapse to one call each (11 remain, nine of them inside `modal.rs`); the minimap hold-to-peek chord and the `release_stuck_keys` cleanup still look at `minimap_peek` themselves because they open and close it rather than gate input. Gate order is unchanged: session lock, then (for keys) the rescue chord, `pick` Escape and the client's shortcut inhibitor, then the modals, then global shortcuts and the keybind table. `axis.rs` gains `vertical_scroll_amount`, the former inline computation, shared with the overview wheel path. New tests: `input::modal::tests` pins the precedence (all picker, overview and minimap combinations), and `handlers/modal_order_test.rs` drives the real `process_input_event` path for an open overview swallowing motion, wheel and buttons (and returning them to the client once closed), the session lock gate winning over the overview for presses and keys, and a Super chord reaching the keybind table while the overview is open. The three input tests pass against the code before the change as well.

- `tide_core/input.rs` (4,253 lines) is split into `tide_core/input/` and `tide_core/actions/` (trim audit split proposal, pure moves checked token by token against the old file). `input/mod.rs` (200 lines) keeps `MappedInputDevice`, `process_input_event` and `dispatch_input_event`, which is now one `match` that calls one method per event arm: `keyboard.rs` (`handle_keyboard`), `pointer.rs` (relative and absolute motion, `absolute_location`, `clamp_input_device_position`), `button.rs` (`handle_pointer_button`, `suppress_consumed_pointer_release`), `grab_start.rs` (the four `try_*_grab` methods the button arm used to inline, each returning `true` when a grab was started so the caller returns, plus `floating_resize_edge`), `axis.rs`, `touch.rs`, `tablet.rs`, `gestures.rs` (swipe) and `pinch_hold.rs`, `devices.rs` (registration plus device added/removed and switch toggle), `keybind_match.rs` (keysym matching, `held_modifiers`, `a11y_process_key`, `release_stuck_keys`), `swipe_nav.rs` (workspace swipe, swim camera, gesture modifier move) and `tests.rs`. `input_device_config.rs` and `input_pointer_class.rs` move in as `input/device_config.rs` and `input/pointer_class.rs`. `run_action` leaves input for `actions/mod.rs`; the six workspace, layout and virtual-output arms become methods in `actions/workspace.rs`. The only non-move edits are the call-site wiring: each arm is now `self.handle_x::<I>(event)`, the four grab blocks in the button arm return `true` instead of `return;`, and `end_input_sequences` names `smithay::input::tablet::tool::MotionEvent` in full because `input::tablet` is now a module name. `keyboard.rs` (442) and `grab_start.rs` (461) get ratchet entries until phase 2 of the audit splits their per-engine branches; `archcheck.json` also lists `actions/mod.rs` as legacy for the flat `toast::` import it inherited. Comment and doc pointers to `input.rs` now name `tide_core/input/`.
- Ocean and depth action bodies leave `run_action` (trim audit T7). New `tide_core/actions/` module (private, `actions/mod.rs` plus `actions/ocean.rs`) holds one `impl Tide` method per arm: `run_sink_window`, `run_depth_step(down)`, `run_ocean_pan`, `run_ocean_zoom(OceanZoomStep)`, `run_ocean_center_focused`, `run_ocean_dredge_window`, `run_ocean_surface_window`, `run_ocean_bookmark` and `run_ocean_save_bookmark`; `run_action` keeps one-line calls. `DepthDown` and `DepthUp` share `run_depth_step`, and the three zoom actions share `run_ocean_zoom`, with the same early returns and the same sway signs as before. Placed under `actions/` instead of `state/` so that `state/mod.rs` does not grow past its size ratchet; the later `run_action` move lands in the same module. The stale ratchet entries were also tightened. No behaviour change.

- CPU raster helper dedup (trim T4). `visual/raster.rs` now owns `put_pixel`, `blend_color_pixel` (BGRA straight-alpha blend, `as u8` truncation, alpha is `max(old, coverage)`), `draw_text_run` with `TextRun` and `TextStop` (`Never`, `BeforeGlyph(limit)`, `AfterAdvance(limit)`), `rounded_rect_coverage` (the signed-distance one that was `toast::rounded_rect_coverage_local`), `rounded_rect_coverage_corner_only` (error_overlay's formula, kept as its own named variant because it returns 0.5 inside a `radius < 0.5` rect) and `rounded_rect_distance` (from minimap). `toast`, `error_overlay`, `depth_deck`, `minimap` and `wallpaper` drop their private copies of `put_pixel`, the blend functions and the glyph loops; `depth_deck` also drops its `fill_rect` and `stroke_rect` (its border was always alpha 255), and `raster::draw_label` is a wrapper over `draw_text_run`. The wallpaper blend now goes through `blend_color_pixel`, which also raises alpha to `max(old, coverage)`; the buffer is already opaque, so the bytes do not change. `welcome.rs` keeps its premultiplied, rounded, float-pen `blend`, `coverage` and `draw_text` (different output), and `text.rs` its premultiplied blend. Callers of `toast::rounded_rect_coverage_local` (`tab_strip`, `compass`, `minimap`, `source_picker/paint.rs` and `thumb.rs`) switched to `raster::rounded_rect_coverage`. Output is unchanged; new `visual/raster_tests.rs` pins the helpers on small buffers.
- The archcheck rule "core works without effects" now catches the crate-root re-exports (trim audit T5, part a). `archcheck.json` gets a second `tide_core/` boundary that forbids the flat visual names from `main.rs` (`crate::toast::`, `crate::ripple::`, ...) in single-line paths, one-line `use crate::{..}` imports and continuation lines of multi-line `use crate::{..}` blocks. Test-only files (`tests.rs`, `*_tests.rs`, `*_test.rs`) are excepted. The 21 files that already reach visual through flat names are listed as `legacy` debt (mostly `state/`, plus `config/shaders*.rs`, `config/spatial.rs`, `input.rs`), so any new file that leaks fails the check; a new leak inside a legacy file is not caught. Part b (moving the effect parameter types config needs out of `visual/` and dropping the flat re-exports, about 1,500 paths) is not done: it collides with every open branch.
- The bundled font is parsed once (trim audit T3). `visual/bundled_font.rs` (new, so `text.rs` stays under its size limit) owns the only `Arc<Font>` (`bundled_font_arc`, with `FONT_BYTES` moved there); `bundled_font()` clones the `Arc` and the new `bundled_font_ref()` borrows it, both re-exported from `text.rs` so `crate::text::bundled_font()` callers are unchanged. `toast::font()` now forwards to `bundled_font_ref()`, so its many call sites are unchanged and no longer hold a second fontdue glyph table next to the one the minimap and Ocean labels used (before, `bundled_font()` deep-cloned `toast::font()`). Test `bundled_font_is_one_shared_parse`. RAM saving not measured (release PSS not run).
- `OceanConfig::smart_tiling_snap_distance` and its `apply_ocean_block` arm are removed (trim audit T2, approved by Fi3w0). Nothing read the field since the release attach moved to pointer containment (`state/ocean.rs`); the struct's `PartialEq` derive hid it from the dead-code lint. The key now falls through `warnings::match_names!` as an unknown `ocean` key, so an old config still loads and logs one warning. Removed the `DOCUMENTATION.md` row and the field's assertions in `world_block_tests.rs` and `tests.rs`; new test `old_ocean_snap_distance_key_is_ignored_without_failing_the_load`.
- Grab forwarding boilerplate (trim audit T1). `grabs/mod.rs` defines `forward_relative_motion!` and `forward_pointer_events!` (axis, frame and the eight `gesture_*` methods) as `macro_rules!` ahead of the grab modules, so they are in textual scope for every grab file. All nine `impl PointerGrab<Tide>` blocks invoke them instead of repeating the one-line `handle.*` forwards (about 710 lines removed). `OceanPanGrab` keeps its own `relative_motion` (forwards `None` focus). No behaviour change.
- Classic to Ocean migration seeds `OceanSpace::app_order`. `push_migrated_reef` and `push_migrated_floating` now call `record_app_opened` for every window they take in (idempotent), so `app_slot_on_output`, `has_open_apps`, the ext-workspace list and the `workspace:N` slots cover windows that were already open at the switch, in migration order (reefs per output and workspace, then floaters; Classic's open order is not kept). `drain_for_classic` still clears the order. Tests moved with the existing round-trip test into `tide_core/ocean_migration_tests.rs` (new, keeps `ocean.rs` on its size ratchet): `migrated_reef_windows_seed_the_app_slot_order` and `migrated_floating_windows_seed_the_app_slot_order`.
- Persistent panic crash log (`src/crash_log.rs`, installed in `main` after the internal X11 helper branches): appends Unix time, version, thread, location, message and backtrace to `$XDG_STATE_HOME/tidewm/crash.log` (default `~/.local/state/tidewm/crash.log`, mode `0600`), rotates to `crash.log.1` past 256 KiB, discards I/O errors, and chains to the previous panic hook.
- Window screencast DMA-BUF crash fix and config switch. Window casts that negotiated DMA-BUF reached the
  shared-memory readback path in `render_one_capture` and hit `unreachable!()` in `finish_capture_readback`
  (exit 101, dropping the session to the login manager). The window path now submits the render fence like the
  output path (`submit_direct_completion`), the readback path fails the capture instead of panicking, capture
  rendering is wrapped in a panic guard, a panic hook writes crash reports to the state directory, and
  `screencast { dmabuf }` (default `true`, hot-reloaded) gates DMA-BUF offers in `screencast/dmabuf_caps.rs`.
- `accessibility/lock_gate.rs` and `AccessibilityState::process_key_gated` are removed (Fi3w0 2026-12-09: match GNOME and KDE): `a11y_process_key` calls `process_key` directly, so watchers and grabs work in every `SessionLock` state. The lock-screen password exposure that gate guarded against is closed by the caller ACL (only the owner of `org.gnome.Orca.KeyboardMonitor` can register). Kept: `SetKeyGrabs` never grabs `Control_L/R` or `Alt_L/R` as bare modifiers (VT switching). The pinned tests `a_locked_session_hides_keys_from_watchers_and_fails_open` and `a_key_grabbed_before_the_lock_is_not_stuck_after_it` are replaced by `watchers_and_grabs_keep_working_while_the_session_is_locked`. Supersedes the 0.92.29 lock note. Tests for the ACL and inhibitor: `access.rs`, `inhibit_gate.rs`, `accessibility/tests.rs`. Not run: a live Orca on the session bus.
- `org.freedesktop.a11y.KeyboardMonitor` caller check (audit finding 1, Fi3w0 2026-12-09: match Mutter and KWin). `accessibility/access.rs` (new): every method (`GrabKeyboard`, `UngrabKeyboard`, `WatchKeyboard`, `UnwatchKeyboard`, `SetKeyGrabs`) calls `screen_reader_sender`, which asks the bus `GetNameOwner("org.gnome.Orca.KeyboardMonitor")` and compares the owner with the message sender through the pure `sender_is_screen_reader`; no owner, a different owner, a failed lookup or a missing sender is `org.freedesktop.DBus.Error.AccessDenied` ("Only screen readers may use this interface"). Per call, so a name that changes hands takes effect at once; no cache. The methods take `#[zbus(connection)]` for the lookup. `watch_disconnects` moved here from `dbus.rs` and now also listens to `NameOwnerChanged` for the screen reader name (second stream, `futures_util::stream::select`): `drops_client` removes a client whose connection leaves the bus (as before) or that loses or releases the name, so a replaced screen reader keeps no phantom grab. The per-client and list limits are unchanged and now apply after the check.
- Shortcuts inhibitor. `Tide::a11y_process_key` asks `AccessibilityState::skips_inhibited_key` (`accessibility/inhibit_gate.rs`, new) first: when the focused surface has an active `zwp_keyboard_shortcuts_inhibit` the monitor is skipped, so nothing is grabbed or queued and the key reaches the client. A release is skipped only when the monitor never tracked its press (`suppressed_keys` or `pressed_recipients`), so a grab made before the inhibitor appeared still pairs its release. `toggle-keyboard-shortcuts-inhibit` is untouched (it runs in the input filter).
- a11y caller check tests: `access.rs` (owner allowed, other sender and no owner denied, `drops_client` cases), `inhibit_gate.rs` and `accessibility/tests.rs` (inhibited press and release pairing). Not run: a live Orca on the session bus (nested or native).
- Configurable Lua heap cap (audit finding 2c). `wave_lua::DEFAULT_LUA_MEMORY_LIMIT` is 256 MiB (was the private 64 MiB `LUA_MEMORY_LIMIT`) and `new_lua` still applies it to every state. The new top-level key `lua_memory_limit` is a size (`config/lua_limit.rs`, 1 MiB up to below 4 GiB, otherwise warned and ignored), lowered into `RawConfig::lua_memory_limit` and applied with `apply_memory_limit` at the end of `load_raw_config_in`. That runs on the session VM at startup and on the staged VM of every reload, so eval and `on` handlers (which share it) run under the new cap and a removed key falls back to the default on the next reload. `with_execution_budget` calls `log_memory_error_once`, which warns the first time a Load, Handler or Eval run ends in a memory error. Tests: key parsing and range, default, a `string.rep` past a 2 MiB cap erroring while the state stays usable, and the error recognition.
- ext-workspace under Ocean (audit finding 4). `Tide::refresh_ext_workspaces` built an empty list under Ocean and `apply_ext_workspace_activation` returned early. The desired list now lives in `handlers/ext_workspace/desired.rs`: Ocean advertises `OceanSpace::app_slot_on_output(output, 1..)` as workspaces `1..=n`, named by window title, then app id, then the number (cut at 256 bytes on a char boundary), active for the focused window. `Activate` always runs `Action::SwitchWorkspaceOn`, which already turns the number into `jump_to_app_slot` under Ocean; `activation_blocked()` still gates it. `emit_ipc_event` now calls `notify_event_listeners` (Wave handlers plus, under Ocean, a refresh on `WindowOpened`/`WindowClosed`/`WindowChanged`/`FocusChanged`). The wlr-foreign-toplevel lock gate was already on the base (`wlr_foreign_toplevel_lock.rs`). (The live Classic-to-Ocean gap in `app_order` is fixed in the entry below.) `workspace_created_empty_fired` is `pub(crate)` for the test that asserts no Classic `on_created_empty` runs.
- `org.freedesktop.impl.portal.GlobalShortcuts` backend, interface version 1, behind the `screencast` feature. `screencast/global_shortcuts_portal.rs` serves it at `/org/freedesktop/portal/desktop` on the existing portal connection (`dbus.rs` adds one `serve_at`), validates every string and count (`tide_core/global_shortcuts/validate.rs`: 64 shortcuts per session, ids 256 B, descriptions 1024 B, triggers 128 B, app ids 255 B, session handles 512 B; bad entries dropped, duplicate ids keep the first, control characters in descriptions become spaces) and forwards `PortalRequest`s over the screencast calloop channel (`ScreencastEvent::GlobalShortcuts`), waiting for the answer with `blocking::unblock`. `global_shortcuts_session.rs` registers an `org.freedesktop.impl.portal.Session` object per session (the frontend polls `GetAll` on it before it will `Close`), drops a vanished caller's sessions from a `NameOwnerChanged` watcher, and after setup the DBus service thread drains a bounded (256) `PortalSignal` queue instead of parking, emitting `Activated`/`Deactivated`/`ShortcutsChanged` unicast to the session owner (the frontend). `share/xdg-desktop-portal/` lists and routes the interface.
- The compositor thread owns sessions (`tide_core/global_shortcuts/registry.rs`, 64 sessions, 8 per app id, owner-checked). Resolution runs in two passes in session-creation order: shortcuts keep a held trigger unless a Wave bind now claims it, then unbound ones try `preferred_trigger`. Claimed chords are every Wave bind (base and modes, matched on mods plus keysym), `Ctrl+Alt+Escape`, `Ctrl+Alt+F1..F12` and the minimap chord when enabled. `trigger.rs` parses the shortcuts-spec form (`CTRL`, `ALT`, `SHIFT`, `LOGO`, keysym name; `NUM`/`CAPS` refused because lock state is ignored when matching; modifier keysyms refused) and Wave spellings, prints Wave style (`Super+Shift+F9`), and only auto-binds chords with Ctrl, Alt or Logo unless the key is an F-key, an XF86 keysym, Pause, Scroll_Lock or Print. Bind, close, owner loss and config reload re-resolve and send `ShortcutsChanged` to other sessions whose `trigger_description` changed.
- Input: `input.rs` tries `press_global_shortcut` in the keybind filter's `None` arm (after the lock, inhibitor, picker, overview and minimap gates, so the same rules apply) and records the keycode; the release branch swallows that keycode's release and emits `Deactivated` before helper-key handling. A Wave bind whose action is `Action::GlobalShortcut(ShortcutTarget)` (`global-shortcut:<app_id>:<id>`, also `global-shortcut <app_id>:<id>`; first `:` splits) is that shortcut's trigger with the same press/release tracking, and its combo becomes `trigger_description`. `release_stuck_keys` ends held shortcuts. `run_action` fires a tap (Activated then Deactivated); IPC `action` answers an error when no live session has the target. Timestamps are input-event milliseconds.
- IPC `global-shortcuts` query (`session`, `app_id`, `shortcuts[]` with `id`, `description`, `preferred_trigger`, `trigger`, `source`, `unbound_reason`), `tidectl global-shortcuts` (`src/bin/tidectl_shortcuts/`) and `tidectl global-shortcut <app_id>:<id>`, plus completions and help. `config/chord.rs` takes `parse_modifiers` and `parse_simple_chord` out of `actions.rs` unchanged, to keep that file under its size ratchet.
- System-font fallback for `text::rasterize_glyph`. When the font in use has no glyph for a character, `visual/font_fallback.rs` asks `fc-match -f '%{file}\n%{index}\n' :charset=<hex>` (750 ms kill timeout, no hardcoded font paths, soft failure when the binary is missing) and draws the glyph from that file. `fontdue` was not used for the fallback face: parsing Noto Sans CJK Regular costs about 213 MB PSS and 200 ms because it loads every glyph outline, so `ttf-parser` (already locked through fontdue; now also a direct dependency with the same version and features, one new line in `Cargo.lock`) reads a single glyph and `visual/outline_raster.rs` draws it with an accumulation-buffer rasterizer into the same metrics and bitmap shape. The file is read once per drawn line and dropped by `font_fallback::release` at the end of `rasterize_line`; drawn glyphs are cached (2048, `(char, size)`), known fallback fonts are kept as paths (4), a character without a font is remembered (512), `fc-match` runs are capped at 32 per epoch, and `clear_font_cache` (config reload) resets all of it. Whitespace, controls, joiners and combining marks never trigger a lookup. Tests: the cache and parsing logic with fake fonts, the rasterizer against fontdue on the bundled font, and a title test that runs when the machine has a CJK font.
- Layer visibility by namespace. `Action::LayerVisibility(LayerVisibilityRequest)` (`config/layer_visibility.rs`, parsed ahead of the other prefixed actions in `parse_action`) carries `hide-layer`, `show-layer` and `toggle-layer`. `state/layer_visibility.rs` keeps session-only hide rules (namespace plus optional output, capped at 64) and parks covered `desktop::LayerSurface`s outside their output's `LayerMap` (`unmap_layer`, later `map_layer`), so drawing, input, focus, capture and the exclusive zone ignore them with no change to those readers. A new surface whose namespace is covered is parked in `new_layer_surface`; `handlers/layer_shell.rs::handle_commit` hands commits of parked surfaces to `commit_hidden_layer`, which sends the initial configure (requested size, zero axes filled from the output) and keeps the unmapped-surface tracking in step with the buffer. `layer_destroyed` and `remove_layer_output` drop or close parked surfaces. Show maps the layer back, which re-arranges and configures it, then retiles and reconciles keyboard focus. IPC: the action path returns errors (unknown output, show for one output after a hide on all), `hidden-layers` request, `hidden` flag and hidden entries (`geometry: null`) in `layers`. No IPC event: there is no layer event channel. Tests: parsing in `config/layer_visibility.rs`, rule matching in the state module, and `handlers/layer_visibility_test.rs` with a real layer client (zone release, windows reclaiming space, hidden-at-creation configure, destroy while hidden, exclusive keyboard handoff).
- `config::unparsed_action_error` (`config/workspace_actions.rs`) builds the IPC error for an action string `parse_action` rejected. A `set-workspace-name` with arguments reports `invalid workspace name`; everything else keeps `unknown action: ...`. Used by both the `action` and `batch` requests in `ipc.rs`. Tests: `workspace_action_tests.rs` and the Classic rename test in `handlers/workspace_actions_test.rs`.
- PipeWire DMA-BUF screencast export. The backends publish the render GPU through `screencast::publish_renderer` (udev: the selected primary render node's renderer; winit: the host EGL display's render node), recording the node path from `EGLDevice::try_get_render_node` and the ARGB8888 modifiers of `dmabuf_render_formats()` in `screencast/dmabuf_caps.rs`. A stream reads that once at start (`current`; output streams get nothing while any layer rule sets `block_capture`, kept in sync by `set_capture_exclusions` from init and config reload, because those blackouts need the CPU readback). `stream_pods.rs` builds the `EnumFormat` list: BGRA with a `VideoModifier` Long enum (`MANDATORY`, plus `DONT_FIXATE` when there is more than one), then BGRA without a modifier, both with the existing framerate ranges. The stream now connects with `DRIVER | ALLOC_BUFFERS` (was `DRIVER | MAP_BUFFERS`) and owns its buffers: `stream_buffers.rs` opens its own GBM device on the render node per stream and, in `add_buffer`, either exports a GBM bo (`RENDERING`, explicit modifiers through `create_buffer_object_with_modifiers2`, the implicit path only for `DRM_FORMAT_MOD_INVALID`) into the `spa_data` planes, or creates a sealed, mapped memfd for MemFd. Buffers are keyed by their first plane's fd and freed in `remove_buffer`. `stream_negotiation.rs` is the pure decision on each `Format`: no modifier means MemFd; `DONT_FIXATE` test-allocates over the offered modifiers and offers the picked one back (`[fixated, dma, shm]`); a confirmed modifier reuses the fixated allocation or test-allocates it; any failed or mismatched allocation (and a failed `add_buffer`) drops DMA-BUF for the stream, logs one warning and re-offers the MemFd format only, so PipeWire renegotiates instead of the cast ending. The `Buffers` param carries `dataType` DmaBuf with `blocks` = plane count and no size/stride, or MemFd with size/stride as before. `process` looks the dequeued buffer up in the pool: a DMA-BUF is sent as `DmabufFrameRequested` (now with the stream's `FrameTarget` instead of a bare `draw_cursor`) and published with per-plane offset/stride once the compositor reports the fenced render; MemFd copies the latest readback into the mapping as before. Ten failed DMA-BUF renders in a row (`note_dmabuf_render`) also fall back: nested on NVIDIA an implicit-modifier GBM bo allocates but `GlesRenderer::bind` refuses it, which before this check left the stream sending empty frames. The compositor-side handler moved to `screencast/dmabuf_request.rs`; it now ends the stream (closing the target, as the MemFd path does) when a window is gone, the capture size no longer matches the negotiated buffer, or a `block_capture` layer rule appeared, keeps a missing monitor's stream, draws the cursor only for output casts, and registers the target as live. Neither path emits SPA cursor or damage metadata (the cursor is composited, `cursor_mode` stays embedded/hidden). Unit tests cover the pods, modifier parsing, the negotiation steps and fallbacks, and memfd buffer add/remove on a fake `pw_buffer`.
- IPC chooser mode (Fi3w0, 2026-12-09). `config/screencast.rs` gains `chooser_ipc` (bool, default off, wins over `chooser_cmd`). `screencast/chooser/ipc_mode.rs` (new) is the transport: `Tide::start_ipc_chooser` builds the same `Request` as the spawned mode, encodes it with the new `Request::encode_within(128 KiB)` (half of `SUBSCRIBER_PENDING_CAP`, so a maximal request cannot get the shell dropped as a slow subscriber), parks it in the existing single `Slot` as `Pending { ipc: Some(Awaiting { request, timer }) }`, arms a calloop `Timer` for `chooser_timeout_ms` (the `Awaiting` drop removes it, so a replaced or answered request leaves no source) and emits `IpcEvent::ScreencastChoose { id, request }`, where `id` is the slot token (monotonic, never reused, one pending request at most). `answer_screencast_chooser` runs `parse_response` and `validate` against the stored request (plus the 16 KiB `MAX_RESPONSE_BYTES` check) and feeds the verdict to the unchanged `finish_screencast_chooser`, so cancel, selection, remember and every fallback (warning, toast, built-in picker) are shared with `chooser_cmd`. A bad answer returns an IPC error and also falls back; an unknown or answered id returns an error and changes nothing. No subscriber at request time, or none left after the event write, falls back at once.
- New `EventKind::ScreencastChoose` channel (`screencast-choose`) with events `screencast-choose` and `screencast-choose-closed` (`superseded` from `cancel_screencast_chooser`, `timeout`, `rejected`). It is opt-in: `event_matches` excludes it from an empty filter and the "all" ack list leaves it out, and only subscribers that name it count as a shell (`has_chooser_subscriber`), so a logger running `tidectl subscribe` is never mistaken for a picker. `Slot::clear` now returns the id of an IPC request it dropped.
- New action `Action::ScreencastAnswer(Answer { id, response })` parsed by `config/screencast_action.rs` (new, it also took over `screencast-stop` so `actions.rs` does not grow), run from `run_ipc_action` and the keybind path, with a not-built stub like `stop_screencast`. `tidectl screencast answer <id> <json>` and `tidectl screencast-answer <id> <json>` check the id and that the response is one JSON object, then send the action. `screencast-choose` joins `tidectl_completions::EVENTS` and the help text.
- Protocol: `OutputInfo::refresh_mhz` (optional, from `SourceChoice::refresh_mhz`) in `protocol.rs`, `request.schema.json` (not required) and `sample-request.json`; old requests without it still parse. The request still has `app.app_id`, per-output size and scale, per-window `app_id` and `title`, `virtual_display` and `remember`. The portal gives no display name or pid, so a shell derives the app name from the desktop entry of `app_id`.
- Example `share/tidewm/chooser/examples/ipc-chooser.py` (stdlib python3; installed by `install.sh` and the Gentoo ebuild). Tests: `chooser/ipc_mode_tests.rs` (isolated fixtures with a fake subscribed shell: request content and select through the real IPC action path, quiet cancel, seven invalid answers falling back with the closed event, unknown and stale ids, supersede, no subscriber including logger and wrong-channel subscribers, shell disconnect mid-event, timer fallback and timer removal on answer), `protocol_tests.rs` (`refresh_mhz`, `encode_within`), `action_small_tests.rs`, `ipc_tests.rs` (opt-in channel) and `tidectl_parse_tests`.
- Portal picker redesign (option E, approved by Fi3w0 2026-12-09). `visual/source_picker.rs` holds the picker state only (`SourcePicker`, `PickerSetup`, `CardText`, tabs, previews, `finish`) and does not read `crate::state`. Modules under `visual/source_picker/`: `geometry.rs` (pure layout in logical px: panel `min(920, out - 48)` wide and height-capped for small outputs, header with a 44 px app icon and a 36 px close button, underline tabs with counts, a content viewport widened by the ring's room, a bottom bar with the switch, Cancel and the primary button whose label is capped at 260 px, `item_rect`, `label_rect`, `desk_rect`, `max_scroll`, `hit`), `desk.rs` (`arrange`: monitors at their real relative size and position, scaled to fit a 250 px desk with gaps and a label row under each), `model.rs` (selection per tab, scroll, hover, pressed button, switch; keys as before; Close, Cancel, Share and the switch act on release over the same control; Share does nothing with no selection), `paint.rs` (premultiplied canvas with crisp `hline`, `dashed_ring` and image drawing), `glyphs.rs` (only close and plus are left), `icon.rs` (`AppIcon`: PNG decode with a 2 MiB file and 1024 px side limit, kept at most 128 px, premultiplied, bilinear `sample`; `initials`), `shadow.rs` (a low-resolution separable Gaussian shadow buffer, 0 24 px 64 px at 0.5), `draw.rs` (header, tabs, bar, switch, button hover and pressed states) and `draw_content.rs` (desk, monitors with labels, the dashed virtual button, window cards, and the 36 px icon badge drawn over a card's thumbnail). Every app icon, real or initials, sits on the same #262626 rounded tile (32 px with a 2 px #171717 frame on cards, 44 px in the header), with a real icon inset to 22 px or 30 px, so icons with and without their own padding look alike. The palette is neutral greys with no blue. Semibold is faux bold, since only AdwaitaSans-Regular is bundled.
- App names and icons. `screencast/app_info.rs` reads `Name=`, `Icon=` and `StartupWMClass=` from `<app_id>.desktop` (also lower case) under `applications/` in `$XDG_DATA_HOME` (or `~/.local/share`) and `$XDG_DATA_DIRS` (or `/usr/local/share:/usr/share`), falling back to a `StartupWMClass` scan of at most 4096 entries; entries are read up to 64 KiB, names bounded to 256 bytes, ids containing `/` or NUL refused, and each answer cached for the picker. `screencast/icon_theme.rs` finds the icon in the theme named by `gtk-4.0`/`gtk-3.0` `settings.ini` or `kdeglobals` `[Icons]`, its `Inherits` (at most 8 themes), then `hicolor`, then `/usr/share/pixmaps`, picking the smallest application directory at least as big as needed, else the biggest. PNG only: no SVG renderer is added, so an app with only an SVG icon gets the initials tile. The portal's own app falls back to its app id, then "An app".
- Live previews. Window cards render the window's surface tree through `RoundedSurfaceElement` (radius 8), `RescaleRenderElement` and `CropRenderElement`, wrapped in `visual/picker_thumb.rs` `PickerThumbElement`, which namespaces the element `Id` so the damage tracker does not confuse the thumbnail with the same window on the desktop; `OutputRenderElements` gains the `PickerThumb` variant. Monitor previews go through the capture path: `screencast/picker_thumbs.rs` runs a calloop timer every 250 ms while the picker's serial is alive, queues a `CaptureCompletion::Screencast` capture per visible monitor (so `block_capture` blackouts apply and the picker itself is left out), downsamples the finished frame on the CPU into a `MemoryRenderBuffer`, and sends frame callbacks to windows on hidden cards so their previews stay current. A failed capture shows "Preview unavailable" and the source stays selectable. Monitor titles are the EDID make and model (the make dropped when the model already starts with it), falling back to the connector, with "W × H · R Hz".
- Dim and fade. `screencast_picker_frame` draws a black `SolidColorBuffer` at 0.55 alpha (`OutputRenderElements::Dim`) on every output, and the panel, shadow, thumbnails and badges only on the picker's output. With `animations.enabled` the whole picker fades in over 160 ms times `animations.slowdown` with a cubic ease-out, and an answered picker moves to `Tide::screencast_picker_closing` to fade out, so the modal checks on `screencast_picker` end at once. With animations off it appears and disappears at once.
- Request context. `PickSource` carries `persist` (`persist_mode != 0`), and the chooser path keeps the app id and persist flag in a new `PickerPrompt` through `Slot::begin`, `Pending`, `Handoff` and the built-in fallback. The switch appears only when `persist && screencast.restore`, starts from `remember_default`, and decides `remember` when the picker answers.
- Modal input. Absolute pointer motion (the nested winit backend, VMs) and pointer axis events no longer reach clients while the picker is open; button presses and releases both go to the picker, and presses skip the Scroll pointer-focus refresh while it is open (`refresh_scroll_pointer_focus_unless_modal`).

## 0.92.29: Live overview, spread, portal restore, refresh-rate casts and Wave upgrades

- Spread cards with no place on the real desktop (windows of other workspaces, and Depth Deck parked ones) fade with the zoom. `PlacedWindow` gets `fade` (`0`-`1`, default `1`, `with_fade`): `placement_visual_sample` multiplies the window opacity (and so border, shadow and glass) by `(1 - dim) * fade`, and `window_dim_backing` draws the black backing with `inactive_opacity = fade` and skips it at `fade = 0`. `spread_scene` sets `fade = progress.clamp(0, 1)` for those cards, so on close it follows the zoom spring (`1 - spread_fade` at the open end, `0` at the closed end) and the card is already invisible when the overview ends instead of popping off at half size; the open mirrors it (cards used to pop in at half size at the first frame). Cards of the current workspace keep `fade = 1` and fly back to their real rectangles as before. No new key: it reuses the overview spring, and `animations.enabled = false` still snaps. Tests in `handlers/overview_spread_fade_test.rs`.
- Screencast frame rate. `pipewire_thread.rs` offered a fixed `VideoFramerate` of 30/1 and paced its trigger loop at 30. `screencast/stream_rate.rs` (new) now computes a `StreamRate` per stream from the source output's live refresh (`OutputSnapshot`, `WindowSnapshot` and `SourceChoice` gained `refresh_mhz`; a window uses the output it was on at start) and the `screencast.max_fps` cap: the limit is `min(refresh, cap)` in millihertz (30 when the refresh is unknown, further bounded by the cap), the offered top of the range is that limit rounded up to whole fps (a client asking a fixed 60 on a 59.95 Hz output still intersects) and never above the cap. `stream_rate_pod.rs` builds `VideoFramerate` as a fraction range `0/1..N/1` and `VideoMaxFramerate` as `1/1..N/1`, both defaulting to N. On `param_changed(Format)` the negotiated `VideoInfoRaw` is read: a non-variable `framerate` wins, a variable one defers to `max_framerate`, neither means the limit; the result is clamped to the limit (never faster than the output repaints) and stored in an atomic that the trigger loop reads for `frame_clock::next_frame_delay`. `STREAM_FRAMERATE` is gone; the portal and Mutter paths report `StreamRate::offered_fps()` as `fps` (the offered maximum, not the negotiated rate). The cap is a process atomic (`set_configured_max_fps`) because streams start on DBus worker threads; it is set in `Tide::init_screencast` and after every config reload, so it applies to the next cast. Config: `screencast { max_fps }`, 1 to 1000, invalid values warn and keep the previous one. The rate is fixed when the stream starts: a later refresh-only mode change is not followed (a size change still ends the stream as before). Tests: `screencast/stream_rate_tests.rs` (offer follows refresh, cap, unknown refresh, client choices, 144 and 60 grids), `pipewire_thread_tests.rs`, `config/screencast_tests.rs`. Nested/native not run.
- `clamp_split_ratio` panicked in `f32::clamp` (`min > max`, seen as `min = 0.9722922, max = 0.95` on a workspace switch): the minimum-footprint range `low..=high` was intersected with the 5%-95% band by clamping each bound separately, so a range lying wholly above 0.95 (or below 0.05) produced an inverted pair. The math moved to `tide_core/split_ratio.rs` (`clamp_ratio(span, ratio, first_min, second_min)`), `layout.rs` keeps a thin axis wrapper. Behaviour: empty span or minimums that cannot share the span keep the band as before; a satisfiable range outside the band returns its edge nearest the band (the minimums win); a non-finite ratio becomes 0.5; negative minimums count as 0. Tests: the crash values, a grid of spans (scale 1.0 to 2.0 including 1.25, tiny outputs), huge minimums, NaN and infinite ratios, `i32` extremes. The other `.clamp(` sites with runtime bounds were reviewed and are safe (ocean zoom bounds are ordered at config load, floating size constraints use `max.max(min)`, the overview row, compass and tab strip bounds are ordered by construction).
- Portal ScreenCast restore tokens, interface version 4 (`version` was 3). `screencast/restore.rs` (new) encodes and decodes `restore_data` as `("tidewm", 1, a{sv})` with `kind` `monitor` (`name`, plus `make`, `model`, `serial` when known; `Unknown`, empty strings and a model equal to the connector are left out), `window` (`app_id`) or `virtual`. Decode is strict and bounded: foreign vendor, version other than 1, wrong shapes, strings over 256 bytes and more than 16 entries return `None` and the picker opens. `SessionRestore::from_options` reads `persist_mode` (only 1 and 2 count) and `restore_data` in `SelectSources`; with `persist_mode` 0 any supplied token is dropped. `restore_resolve.rs` (new) resolves a token against the offered `SourceChoice`s: monitors by EDID identity (survives a rename), by name only when the live monitor has no serial and no contradicting make or model, windows only on exactly one `app_id` match, never across source types. `open_screencast_picker` takes the token, runs the resolver after `build_choices` and before the chooser or picker, and answers the portal directly on a match. `SourceChoice` gained `identity` (set by `build_choices` when `restore` is on) and `remember`; `Start` returns `persist_mode` and `restore_data` only when `restore` is on, `persist_mode` is 1 or 2, `remember` is true and an identity exists. The chooser `remember` answer now rides in `Verdict::Selected { selections, remember }` and overrides `screencast.remember_default`; the chooser request reports `remember.supported = restore`. Config: `screencast { restore = true, remember_default = true }`. `block_capture` is enforced at capture time as before; restore only picks the choice the picker would have returned.
- Overview spread (plan phase 6, Fi3w0 2026-12-09). `tide_core/overview/spread.rs` is the pure layout: `layout(items, params)` picks the column count that maximises the summed card area (fit = `min(cell_w / w, (cell_h - title_room) / h, max_upscale)`, ties to the shape nearest the area's aspect, then the narrower), lays out equal cells with an unfinished last row centred, then assigns windows to cells by the Hungarian method on centre-to-centre distance (`hungarian`, `O(n^3)`, deterministic ties; past `ASSIGNMENT_LIMIT = 120` windows they take cells in reading order). `spread_tests.rs` covers no overlap, no upscale, aspect, title room, determinism, 1/2/3/7/12/20/33/150 windows and assignment. `state/overview_spread.rs` builds the scene: `spread_candidates` walks the current workspace first, then the others ascending (`populated_overview_workspaces`, the old `overview_workspaces` minus its Scroll sections shortcut), through `append_overview_previews` (so parked Depth Deck windows come with `parked`), with `overview_pinned_previews` first on the current workspace, deduplicated by surface, tab-group hidden members skipped (`group_hides_member`), capped at `MAX_CARDS = 256`. `spread_scene(output, progress)` maps each preview to its slot with one uniform `PlacedWindow::transformed(scale, origin)`: current cards start at `scale = 1` at their real rect, other workspaces' cards start at half their slot scale centred on the slot (`EMERGE_SCALE`), both blended by the zoom progress; fade is `placement.dim = spread_fade * progress` for other workspaces (the existing dim-over-black-backing path, max with `parked_dim` for parked cards); stack is forced to `Normal`; frame throttle reuses `card_throttle`. `Card.row` is the grid row, so `overview/nav.rs` serves the grid unchanged (`Left`/`Right` within a row, `Up`/`Down` nearest in the next row, `Tab` in reading order). `OverviewMode` gains `Spread` (config `mode` still accepts only `rows`), `LiveOverview` gets `mode` and a `TitleCache`, `open_overview_as(mode)` replaces the old body of `open_overview` (the rows still need `live = true`, the spread does not; both fall back to the schematic overview when the engine is unsupported, i.e. Ocean, exactly as before; an open overview of the other mode is replaced), `tick_live_overview` keeps a spread alive when `live` is false, `close_overview` closes any live session, and `toggles_live_overview` routes a bare `toggle-overview` to the live path whenever a session exists so it closes a spread instead of stacking the schematic on it. Actions: `config::OverviewRequest { Toggle(mode), Open(mode) }` parsed by `parse_overview_action` from `toggle-overview:<rows|spread>` and `overview-open:<rows|spread>` into `Action::OverviewAs`, handled by `Tide::overview_request` (`state/overview_action.rs`) from both `input.rs` and `ipc.rs run_ipc_action`; the bare actions are untouched. `tidectl overview open|toggle [rows|spread]` builds the colon form. Pointer: `Tide::overview_button` (`state/overview_pointer.rs`) replaces the inline button branch in `input.rs` (left picks, middle on a spread card closes its window and stays, anything else closes), and `close_window_surface` now serves `Action::CloseWindow` too (space first, then `mapped_toplevel_window`, then the Depth Deck entry, so a hidden or parked card closes). An empty spread (`overview_spread_is_empty`) closes on any plain key. Titles: `visual/overview_title.rs` rasterises one centred line with `text::draw_line` (ellipsis by advance, every glyph at least one pixel wide, input cut at 1 KiB, buffer refused above 16384 px) into a `MemoryRenderBuffer`; `overview/title_cache.rs` keys it by title, width, scale bits and colour; `state/overview_titles.rs` draws it under each placement through `OutputRenderElements::Composited` just after the pin marks, with the width rounded down to 16 px steps and an alpha that fades in over the second half of the zoom and falls with the card's dim (floor 0.4). Report: `overview` gains `mode` (`null` when closed). Config: `spread_scope` (`output`), `spread_padding` (48, 0-400), `spread_max_upscale` (1.0, 0.25-4), `spread_titles` (true), `spread_fade` (0.3, 0-0.9). Tests in `handlers/overview_spread_test.rs` (scope, fade, scratchpad and pinned, `live = false`, action values and mode swap, grid keys, pick of a faded card with no wave queued, background click, middle click sending `xdg_toplevel.close` on the wire, empty spread, one window, zoom endpoints and `animations.enabled = false` snap, Scroll columns, Ocean fallback, tab group, title cache and elements), `config/overview.rs`, `tidectl_parse_tests`, `visual/overview_title.rs`. Nested only; native not run.
- Wave Lua error lines. Lua reported compiled-chunk lines, which drift from the Wave source: the chunk starts with a prelude comment (+1), and blank lines, comments, `script {`, `include` and `on` headers emit no line (-1 each) while blocks and `fn` emit extra ones, so a syntax error was commonly one or more lines off (found with 0.92.16 by the TideWiki checker, which compensated with `WAVECHECK_LUA_LINE_OFFSET=1`; that offset is now wrong). Fixed at the source instead of patching a number: `EntryStack::register_source` loads every compiled file under a fresh short chunk name, `=tidewm-wave-N`, and `remap_error` rewrites every `tidewm-wave-N:LINE` in an error message (error text and traceback lines, `in function <...>` too) to `[string "<file>"]:SOURCE_LINE` through the emitter's existing line table (`CompiledSource::source_line`; lines past the end clamp to the last, the prelude maps to 1). Short names matter: with the path as chunk name Lua truncates the id at 45 bytes, which made two long paths with a common prefix indistinguishable. The message keeps the `[string "..."]:N:` shape and now carries the full path. `wave/error_lines.rs` (new) owns the naming and the pure `rewrite`. Applied in `evaluate`, `resolve_uncycled` (strict round; the lenient collect round only logs) and therefore `--validate`. `on` handlers: `Emitter::handler` wraps the body as `function() ... end`, keeps its line table (header line first) and `_on(event, source, ordinal)` loads it as `return <source>` under `=tidewm-wave-N-onK` (`EntryStack::handler_chunk` finds the calling chunk through `inspect_stack`), so a handler syntax error names its own Wave line instead of the confusing `<name> expected` from `Lua::eval`'s second attempt. The line table of each loaded handler is also kept in Lua app data (`HandlerSources`, reset by `install_env`), and `wave::remap_handler_error` is used by `run_lua_handlers` so a handler failing on an event logs the Wave line too. The compiled text is unchanged except the third `_on` argument. Not changed: errors for an include that fails are still warnings (now with the right line), and Lua runtime errors from `tidectl eval` keep their own chunk (`eval`). Tests: `wave/error_line_tests.rs` (line 1, leading comments and blank lines, `--[[ ]]` block comments, multi-line and nested blocks, inline blocks, `script`, `fn`, after `include`, inside an included file, `on` handlers at load and after load, runtime errors and traceback lines, `evaluate`, entry positions) and `wave/error_lines.rs` unit tests; the syntax and runtime line cases failed before the change.
- `scripts/native-verify.sh` (new): interactive native-session walkthrough for the doc claims marked unverified on hardware (`docs/tasks/native-verify-checklist.md` lists them). Each step prints its command, runs it after Enter, asks y/n/skip and appends `id | claim | result | note` to `$XDG_STATE_HOME/tidewm/native-verify-<time>.txt` (`~/.local/state/tidewm/` without it). Safe steps run first; steps that blank or change the screen are marked `[SCREEN]`, and `--safe-only`, `--only`, `--list` and `--dry-run` (prints the plan, runs, asks and writes nothing) are the only flags. Missing tools (`wlsunset`/`gammastep`, `wlr-randr`, `jq`) skip a step with a note. An exit trap stops the gamma client by PID, runs `power-on-monitors` and restores the original output mode; the mode step also reverts by itself after 15 s without an answer. It refuses to run against a nested (`winit`) session. Two comment-only edits drop the word legacy from the implicit `opacity < 1` glass trigger.
- Wave inline blocks. A leaf whose value holds an unmatched `}` (`width = 2 }`) now fails at its own line instead of as a Lua syntax error (`has_stray_close`). `tide_core/wave_inline.rs` (new, dependency-free, pulled into `wave_fmt.rs` with `#[path]` so the `wavefmt` binary shares it) owns the one-line grammar: `expand_inline_block(line)` returns `Ok(None)` for anything that is not `keyword [header] { ... }` (leaves, calls, `bind`, other reserved words, lines ending in `{`), `Err` for an unclosed block, text after the closing `}`, a reserved word or an ambiguous `leaf nested {` inside the braces, and otherwise the opener, one line per entry (nested blocks expanded recursively) and `}`. Entries split on `;`, after the `}` of a nested block, and in front of every bare `ident =` that follows whitespace outside quotes, parentheses and brackets (`==`, `<=`, `>=`, `~=` do not count). `is_reserved_word` moved there from `wave.rs`. `wave.rs` `emit_body` replaced its empty-`{ }` special case with the general expansion: the expanded lines are emitted by a recursive `emit_body` over a local line slice, and `Symbols::line_override` makes every expanded line report the source line of the block, so compile errors, `Emitter` line marks and `Located` entry positions point at the right line. `script { }` bodies are consumed raw before dispatch and are never expanded. `color_token_len` also accepts `;` after a color so `#8EDDFF;` is not read as a comment. `format_source` expands non-empty inline blocks (not `script` bodies, not empty `name { }`, not lines the expander rejects) to the multi-line form through the new `push_line`, with the trailing comment on the opener line; the output is stable under a second pass. Tests: `wave/inline_tests.rs` (separators, nesting, strings, colors, comments, headers and match keys, errors, line numbers, inline equals multi-line for Lua and entries), `config/inline_block_tests.rs` (identical lowered `Config`), `wave_inline_tests.rs` (expander and formatter). The old test that required `vessels { enabled = true }` to fail now expects it to parse.
- Overview parked slot (Fi3w0, 2026-12-08), replacing the bottom-left tray of the entry below. `classic_depth_overview::slot_rects(area, tiles_right, natural, max_right)` lays the parked windows of a row out as a trailing slot: cards are `CARD_HEIGHT` (0.3) of the row height, keep their window's aspect ratio (16:9 with no size), start `SLOT_GAP` (24) after the right edge of the row's last non-floating tile and `CARD_GAP` (12) apart, centred on the row's height, newest first. `append_overview_previews` takes the tiles' right edge from the placements `append_workspace_previews` just produced, so the slot cannot overlap a tile at any scale (the 24 px gap survives the rounding of both edges under the row transform; unit-tested over several zooms). Unclipped rows pass `max_right = Tide::overview_slot_limit(...)`, the output's right edge seen through the row's scale and origin, and the slot shrinks as a whole to end there (never below 16 px a side); clipped Scroll rows pass `None`, the slot follows the strip and every card is cropped to the row as before. The slot is appended after the tiles, so the nav cards built in `overview_input.rs` reach parked cards after them in reading order with no nav change. Dim: `PlacedWindow::dim` (`with_dim`), set from `classic_depth_overview::parked_dim(overview.dim, progress)` = `min(dim * 1.25, 0.9) * progress`; `placement_visual_sample` multiplies the window's opacity by `1 - dim`, and `Tide::window_dim_backing` draws a black backing behind the surface and in front of the shadow, the border shader filled to the middle (`width` 10000, inside, black), so it takes the card's own rounding (cut-side corners squared, cropped like the border when the row clips). This replaces `overview_parked_dims`, the flat 0.55 `SolidColorBuffer` and `LiveOverview::parked_buffers`, and the square-cornered overlay. `borders_possible` is true for any live overview so the border program exists for the backing. Pick over an exclusive layer: `InputState::yielded_exclusive` is set by `pick_overview` (only when it has a surface) to the exclusive layer in charge before the close starts; `exclusive_layer_in_charge`, used by `reconcile_keyboard_focus` instead of `exclusive_layer`, ignores that layer, and clears the yield when that layer is gone, when another exclusive layer is in charge, or when `focus_layer` focuses a layer again. Escape and a toggle never set it, so the layer gets the keyboard back as before. Tests: `classic_depth_overview` (slot geometry, zoom no-overlap, aspect, shrink, dim formula), `overview_parked_test` (slot after the tile and inside the row, `dim` against the config, backing only on parked cards, Tab and arrow order over two parked windows, clipped Scroll slot clip), `overview_keyboard_test::a_pick_focuses_the_window_even_over_an_exclusive_layer` (real layer-shell client and `wl_keyboard` enter events; the layer never gets the keyboard on the way, and a later layer map takes it again).
- Live overview decisions (Fi3w0, 2026-12-08). Clipped Scroll cards: every card of a clipped row now carries `PlacedWindow::clip = Some(row_rect)` (the row, no longer the card's visible part), and the renderer crops the card's whole decoration to it. `window_surface_elements` builds the usual `RoundedSurfaceElement` and wraps it in `RescaleRenderElement` plus `CropRenderElement` (`OutputRenderElements::CroppedRoundedSurface`, under `SurfaceRenderIdentity` so presentation feedback follows the alias; plain surfaces keep `CroppedSurface`), and `window_border_element` and `window_shadow_element` now return `OutputRenderElements` themselves, `CroppedBorder` or `CroppedShadow` when clipped (their pixel shaders take `src` and the full `size`, so a cropped `src` keeps `v_coords` right with no shader change). The rounding shader's matrix is built from the inner element's own geometry and texture coordinates, which a crop does not change, so the old "assumes it draws the whole element" limit does not apply. `overview/crop.rs` (`Cut::of(rect, region)`, `rounded_corners`, `square_cut_corners`) squares the radii of corners on a cut side before the surface and border shaders run, so a cut just inside an arc leaves a straight edge rather than a notch; corners on uncut sides keep their radii. Shadow radius is left alone (it is cropped away on the cut side). Effects off falls back to the plain `CroppedSurface`. Depth Deck cards: `classic_depth_overview.rs` (pure `tray_rects`: bottom-left tray, 22% of the row height, aspect kept, shrinks as a whole to fit) and `state/overview_parked.rs` (`append_overview_previews` puts the workspace's parked windows in front of its tiles as `PlacedWindow::with_parked(true)` previews; `overview_workspaces` also lists workspaces that only hold parked windows; `overview_parked_dims` draws a flat black `SolidColorBuffer` fill (`PARKED_DIM` 0.55, scaled by the zoom) over each parked card, buffers kept in `LiveOverview::parked_buffers`; `overview_shows` counts parked windows so their paced frame callbacks keep running). `pick_overview` calls `recall_parked_window`, which selects the slot with the deck's public `open` and `cycle`, then runs `select_depth_deck`, the same path as the deck's own pick (including its swap with a compatible focused tile). `open_overview` still closes the deck's picker overlay, which never unparks. The `overview` report rows gain `parked`. Keyboard: `Tide::overview_takes_keyboard`, applied at the end of the priority chain in `reconcile_keyboard_focus`, turns a `Layer` target into `None` while a live overview is open and not closing and the session is unlocked. The layer's own intent (`on_demand_layer_focus`, the exclusive derivation) is untouched, so `reconcile_keyboard_focus` after the overview closes or is dropped (`begin_overview_close`, `tick_live_overview`, re-opening a closing overview, `open_overview`) hands the keyboard back to the layer if it still exists and still wants it, and otherwise to the window intent. `focus_window` still clears an OnDemand intent, so a pick wins over a launcher; an exclusive layer keeps its priority as everywhere else. A window's focus is not released. `open_overview` no longer refuses on `exclusive_layer()`; the lock refusal stays and the lock takes the keyboard first in `reconcile_keyboard_focus`. Tests: `overview::crop`, `classic_depth_overview` (pure), and `handlers/overview_crop_test.rs` (software GLES: cropped element kinds, geometry inside the row at scales 1.0, 1.25, 1.75, plain fallback, unclipped rows), `overview_parked_test.rs` (inclusion, dim, report, click and Enter recall, a workspace with only parked windows, `live = false`), `overview_keyboard_test.rs` (real layer-shell client with a `wl_keyboard`: enter and leave events for an exclusive layer and an on-demand one, pick over a launcher, launcher gone, session lock).
- Bounded Lua string functions (`tide_core/wave_strings/`). `with_execution_budget` runs a hook every 1,000 VM instructions, which cannot fire inside C, so `string.find(string.rep("a", 50000), string.rep("a*", 40) .. "b")` ran for over 20 s on the compositor thread (`a*a*a*a*b` over 5,000 bytes ran for minutes). mlua has no way to interrupt a C call and the vendored Lua 5.4.8 `lstrlib.c` has no step limit, so `new_lua` now calls `wave_strings::install` (after the loader restrictions), which replaces `string.find`, `match`, `gmatch`, `gsub` and `rep`; `s:find(...)` uses the same `string` table. `matcher.rs` is a port of lstrlib's `match`, `max_expand`, `min_expand`, `start_capture`, `end_capture`, `matchbalance`, the `%f` frontier, back references, `classEnd`, bracket classes and `get_onecapture`; `classes.rs` holds `match_class` (C locale, `%z` included), `nospecials` and `lmemfind` (as `plain_find`). `find.rs` has `str_find_aux` and `gmatch`, `gsub.rs` has `str_gsub`, `add_value` and `add_s`, `args.rs` the `luaL_check*` argument handling and `posrelatI`, `rep.rs` `string.rep`. Every `do_match` call, every character a repeat tries, every character `%b` scans and every byte a plain find compares costs one step in a `Budget`; a call that spends `STEP_BUDGET` (1,000,000) fails with `string.<name>: pattern too complex (over N match steps)`. A gmatch iterator call gets its own budget. The recursion limit of 200 (`MAXCCALLS`) stays and reports lstrlib's own `pattern too complex`. `with_execution_budget` stores its deadline in app data (`wave_strings::Deadline`) and the matcher reads the clock every 4,096 steps, so a loop of calls near the step limit stops at the 50 ms handler or 500 ms load deadline rather than at the next 1,000-instruction hook (the hook alone allowed about 170 near-limit calls). Other limits (`mod.rs`): subject 256 KiB, pattern 256 bytes, `gsub` and `string.rep` results 4 MiB (`gsub` also checks while it builds), because a Rust `Vec` is not counted by the Lua heap cap. `string.rep` returns `""` for an empty unit and separator without looping (Lua 5.4.8 took 2.3 s for `string.rep("", 2^31)`). Errors: a Rust callback can only throw error userdata, so the Rust functions return `false, message` and `wave_strings.lua` raises it with `error(message, 2)`, giving a plain string error at the caller's file:line like the C library; a wrong-type argument has lstrlib's wording, and an error inside a `gsub` callback keeps its text. Timing: in a release build the maximal backtracking refusal (including building the 50,000-byte subject) takes 11 ms, 0.4 million steps take 0.9 ms (about 2 ns each), `^(%w+)%s*=%s*(.*)$` on 10 KiB takes 0.16 ms and splitting 50 KB with gmatch 1.5 ms; a debug build is about 100 ns a step, so `cargo test` refuses the pathological call in about 100 ms. 5,000,000 steps took 481 ms in debug, which broke the 250 ms test limit, hence 1,000,000. `config_lua_memory_is_capped` now doubles a string in a loop, because a 512 MiB `rep` is refused by the `rep` cap before the heap cap. Tests: `wave_strings_diff_tests.rs` runs about 40,000 cases (22 subjects by 70 patterns by every find, match, gmatch and gsub form: init including negative and out of range, plain, anchors, `%b()`, `%f[%w]`, position and 33 captures, back references, malformed patterns, string, table and function replacements, `%0` to `%9`, max counts, bad arguments) plus 1,500 random pattern and subject pairs against a stock `Lua` with only the string and table libraries, and compares results and error messages with locations; `wave_strings_tests.rs` covers the pathological pattern failing in under 250 ms with the script line, every function and method form refusing it, the execution deadline cutting a loop of calls, the size limits, `rep`, ordinary uses and `^(%w+)%s*=%s*(.*)$` on a 10 KiB subject; `staged_reload_refuses_a_backtracking_pattern_and_keeps_the_previous_config` checks that a failing reload leaves the active runtime and its script globals alone.
- Live overview rows (P1). `tide_core/overview/` holds the engine-neutral parts: `geometry.rs` (`RowLayout::transform` blends the closed arrangement, rows one screen apart with the current one at the desktop, into the open one, rows at `zoom` stacked with a gap and scrolled to the focus row, by the spring's progress), `nav.rs` (pure keyboard and wheel stepping over card rectangles), `session.rs` (`LiveOverview`: progress and focus-row springs in `Cell`s so `&Tide` readers see the spring at read time, selection, hover, the dim and pin-mark fill buffers) and `model.rs`. `state/overview_scene.rs` builds the scene: `overview_workspaces` (populated plus current, scratchpads out, one row for Scroll sections), then per visible row `append_workspace_previews` placements run through `PlacedWindow::transformed`, with `without_lifecycle_animation`, an emphasis (`CardEmphasis`), a pin mark, a clip and a `frame_throttle`. `render_placements` returns that scene while `live_overview_owns(output)`, so the backends' elements, frame callbacks, presentation feedback and redraw-on-commit follow without a second path. `state/overview_live.rs` opens, closes and picks (a pick is `begin_overview_close`, then `switch_workspace_immediate`, then `focus_window`, so there is no wave transition); `tick_live_overview` runs from `has_active_animation`, advances the springs, finishes a close and drops the overview on lock, engine change, hotplug, a disabled setting or a workspace switch that did not come from the overview. `state/overview_input.rs` handles keys (modal for plain keys; Ctrl, Alt and Logo chords fall through to the keybind table), pointer motion, buttons, wheel and touch. `overview_decoration.rs` forces the selected card's border to focused, fades a hovered one to 40% and draws the stock ring when borders are off; `overview_dim.rs` and `overview_marks.rs` draw the flat dim (behind the cards, in front of the wallpaper) and the pin dot from `SolidColorBuffer`s. A card cut by a Scroll row edge (`clip = true`) draws its plain surface in a `CropRenderElement` (`OutputRenderElements::CroppedSurface`) and loses its border, shadow and rounding, because the rounding shader assumes it draws the whole element. `frame_cap_wanted` also keeps the pacing timer answering a held card (`overview_shows`). `PlacedWindow` gains `emphasis`, `clip` and `pin_mark`. The `physics_prune.rs` split moves the stale float-ambient prune out of `physics.rs` to keep it under its ratchet. IPC: `Request::Overview`, `EventKind::Overview`, `IpcEvent::OverviewChanged` (`overview-changed`, payload from `Tide::overview_report`), `Action::OverviewOpen`/`OverviewClose` (errors over IPC when locked or a layer surface holds the keyboard), `tidectl overview [open|close|toggle]`. Config: `overview { gap, dim, live_fps, max_live_cards, selection_ring, clip }` join the P0 keys. Tests: `handlers/overview_live_test.rs` and `overview_scene_test.rs` (open, selection, keyboard and click picks, close, lock, events in order, frame pacing numbers, budget, zoom, outside switch, pinned, scratchpad, Scroll clip and spill, sections, seams at 1.0 to 1.75), plus unit tests in `overview::{geometry, nav, session}` and `config::overview`.
- Live overview seams (no visible change). `visual/raster.rs` takes the CPU raster helpers out of `visual/overview.rs` (minimap imports follow). `state/overview_cards.rs` owns `append_workspace_previews`, the one workspace scene swim, the vertical slide and the overview share. `PlacedWindow` gains `frame_throttle`, `decoration_scale`, `animate_lifecycle`, `with_*` builders and `transformed(scale, origin)`, whose `scaled_rect` rounds each edge once so tiles that shared an edge still share it at any scale. `config/decoration_scale.rs` adds `BorderConfig`/`RoundingConfig`/`ShadowConfig::scaled`, and `window_border_element`, `window_shadow_element` and `window_surface_elements` moved to `state/placement_decoration.rs` and `state/window_surface.rs` to apply it (1.0 skips the clone, Ocean stays at 1.0). `placement_visual_sample` skips lifecycle and physics offsets when `animate_lifecycle` is false. `send_window_frames` passes the placement's `frame_throttle` to `frame_cap_allows`, which takes the longer of the rule cap and the throttle on the same slots and timer; a throttle holds a focused window too. `tide_core/overview/motion.rs` adds `SpringState` (position, velocity, target; closed-form advance in all three damping regimes; retarget, kick, snap). `config/overview.rs` parses `overview { live, mode, zoom, curve }` (zoom clamped to 0.1..0.75, curve is a validated `"spring(m, k, c)"`). Tests: `handlers/frame_throttle_test.rs`, `config::decoration_scale`, `placement`, `overview::motion`, `config::overview`.
- D-Bus introspection XML: zbus copies each `#[interface]` method and property doc comment into the introspection data as an XML comment, and `--` is illegal inside one. Doc comments with a spaced double dash (`portal.rs` `version`/`select_sources`, `portal_session.rs` `version`, `dbus.rs` Mutter `version`, `accessibility/dbus.rs` `watch_keyboard`) made `/org/freedesktop/portal/desktop`, `/org/gnome/Mutter/ScreenCast` and the objects above them unparseable (first error at line 53, column 73 for the portal object), so dbus-python needed `introspect=False`. Those notes are now plain `//` comments (text unchanged), which zbus does not export. `tide_core/dbus_introspection_test.rs` (test only) renders each exported interface (`Portal`, portal `SessionObject`, `Mutter`, `Session`, `Stream`, `KeyboardMonitor`) with `Interface::introspect_to_writer`, no bus needed, and parses it with `quick-xml` (new dev-dependency, already in the lock through wayland-scanner) with comment and end-tag checks on.
- `screencast/chooser/` (new, `screencast` feature): external source chooser for portal `Start`. `protocol.rs` is the single definition of protocol version 1 (serde types, limits, `Request::encode` which caps lists, cuts text to 256 characters and drops trailing windows until the JSON fits 256 KiB, `parse_response`, `validate`); it depends on serde only and is included by path into `tidectl`. `runner.rs` runs the program (no shell: `crate::split_command`, same argv rules as `spawn`; `crate::child_command` for session env and signal mask) in its own process group with `TIDEWM_CHOOSER=1`, piped stdio and one thread each for stdin, stdout and stderr, so a child that ignores stdin or floods stderr cannot stall it. It reads one line up to 16 KiB, requires exit status 0, enforces the deadline and a cancel flag by SIGTERM, a 300 ms grace and SIGKILL to the group (one narrow `unsafe` `libc::kill` on the unreaped child's group), and returns typed errors. `offer.rs` moved the choice list out of `visual/source_picker.rs` unchanged and builds the request from compositor state (outputs with make, model, scale, pointer and focus; windows with app id, title, stream size, output, workspace; virtual display; `preselect` = pointer output, then focused, then first). `mod.rs` owns the pending request (`Slot` on `ScreencastState`, dropped = portal cancelled and chooser stopped), runs the chooser on a worker thread that validates the answer against the request it sent and reports through the new `ScreencastEvent::ChooserFinished { token, result }`, and answers the portal on the compositor thread. Failure paths log one warning, show an error toast and call `Tide::show_builtin_screencast_picker`, which re-checks the lock and primary output. Cancel answers the portal with `None`. `PickSource` now carries the normalized portal `app_id`. Seams for later phases: `remember { supported: false, default: false }` in the request and `remember` accepted in the response (restore tokens), `multiple` always false (one stream per session). Not done: stopping the chooser when the portal session closes while it runs (the timeout bounds it).
- `config/screencast.rs` (new): `ScreencastConfig { chooser_cmd, chooser_timeout_ms }`, timeout parsed with `parse_duration_ms` and clamped to 1 s to 10 min with a warning; default 120 s, empty command. `tidectl_chooser/` adds `chooser-schema` and `chooser-test`, which run the compositor's own `protocol.rs` and `runner.rs`. Schemas and examples live in `share/tidewm/chooser/`; `protocol_tests.rs` checks every schema property and required list against the serialized structs and the limit constants.
- Tests: `chooser/protocol_tests.rs` (round trips, schema drift, hostile answers, limits), `chooser/runner_tests.rs` (scripted children: valid, no newline, non-zero exit, silence, non-UTF-8, oversize, endless stream, timeout, partial line, answer then hang, grandchildren killed with the group, huge request ignored, stderr flood, cancel), `chooser/mod_tests.rs` (compositor fixture with scripted choosers: window, monitor and virtual picks and the request they received, cancel without fallback, ten failure modes each ending in the built-in picker, toast and a working Escape, replacement, stale results, no command, the shipped example script), `config/screencast_tests.rs`, `tidectl_chooser/tests.rs`.
- `config/frame_cap.rs` (new) validates `rule { max_fps }` (whole number, `1..=1000`); `WindowRule::max_fps` is last-match-wins in `resolve_window_rules`, and a bad value goes through `rule_warn`, so the warning carries file and line. `state/frame_cap.rs` (new) paces `send_window_frames`: for an unfocused window with a cap and a queued frame callback anywhere in its surface tree or popups, `frame_cap_allows` compares compositor time with the window's last callback time plus `1/N` (minus an eighth when a render is already drawing, so the rate rounds to the nearest output frame). A refused window keeps its callbacks queued on the surface (nothing is drained) and a calloop one-shot timer, armed for the full interval and shared by all held windows, answers it with `Window::send_frame`, skipping dead or hidden windows. Focus is read live; the resolved cap is cached per surface for 250 ms and cleared on `reload_config`. Presentation feedback, commit timing and FIFO are not touched, and a `wp_fifo`-only pacer is not limited. `handlers/frame_cap_test.rs`: rate and focus switching, timer answer with no render, subsurface callbacks, hot reload; config tests in `rule_lowering_tests.rs` and `tests.rs`.
- `max_fps = off` and layer focus. `config/frame_cap.rs` gains `MaxFps { Fps(u32), Off }` (re-exported from `config`); `parse_max_fps` accepts `off` in any case plus the old `1..=1000` whole numbers, and `max_fps_warning` appends a `warnings::suggestion` did-you-mean when the value is within edit distance of `off` (`of`, `offf`; `OFF` and `Off` are accepted as they are). `WindowRule::max_fps` is now `Option<MaxFps>`; `resolve_window_rules` keeps last-set-wins over the matching rules in config order, so `Off` replaces an earlier `Fps` and a rule that leaves the key unset changes nothing. `state/frame_cap.rs` resolves `Off` like unset (no gap), and `frame_cap_in_use` only counts `Fps` rules. The focus exemption in `frame_cap_interval` reads `intended_window_surface()` (`InputState::window_focus`, the window `reconcile_keyboard_focus` restores under a layer) instead of `focused_window_surface()` (the keyboard target, `None` under an Exclusive or OnDemand layer or a lock surface). Focus is still read live per frame, so layer to window needs no hook: `focus_window` rewrites `window_focus`, and a closing window goes through `forget_window_focus` then `repair_keyboard_focus`, which picks the fallback. A held request of the window that gains the exemption is answered by the next render or by the timer, which re-reads the gap and finds none. Tests: `config/frame_cap_tests.rs` (lowering of `off`, cap then off then cap, a later silent rule, per-app isolation, did-you-mean and plain warnings) and `handlers/frame_cap_layer_test.rs` (two windows plus an exclusive overlay layer over the wire: the last window stays uncapped under the layer, the cap follows `focus_window` under it and after the layer closes, and closing the focused window uncaps the fallback; it fails with `focused_window_surface()` in place).
- `state/cursor_redraw.rs` scopes native pointer-motion damage to the previous and current cursor footprints. The bound includes cursor-surface hotspots, themed frames and fractional-scale rounding. The two-output fixture checks local motion, seam overlap and clearing the old output after a jump.
- `visual/backdrop.rs` checks damage before binding the capture texture. Damaged captures replay the preflight damage from Smithay's history and reset that history after a bind or render failure. An EGL readback test covers a partial update after an unchanged frame.
- `config/devices.rs`, `tide_core/waves.rs`: `InputConfig::trackpoint` and `InputConfig::trackball` reuse `MouseConfig` and its lowering (`apply_mouse_block`); `trackpoint`, `trackball` and `cursor` are keyed blocks so include merging works as for `mouse`. `InputDeviceConfig::scroll_method` folds in config order like the other per-device fields.
- `tide_core/input_pointer_class.rs` (new): `apply_pointer_class_config` runs `apply_mouse_config` for `mouse`, then for the pointing-stick or trackball block, chosen from udev `ID_INPUT_POINTINGSTICK`/`ID_INPUT_TRACKBALL` through `Device::udev_device` (one documented `unsafe` call, read once and dropped). It skips the udev lookup when both blocks are unset, so the default path is unchanged. Called from device registration and from `reapply_input_device_config`. `input_device_config.rs` applies the per-device `scroll_method` through `device_scroll_method`.
- `config/cursor.rs` (new): `CursorConfig` (`theme` rejects empty, `/`, `=` and NUL and over 255 bytes; `size` is 1..=512). `Config::from_raw` folds it into `Config::env` as `XCURSOR_THEME`/`XCURSOR_SIZE`, replacing explicit `env { }` entries, so startup (`apply_user_env`), the session environment export, child spawning and the live cursor reload on `XCURSOR_*` changes all work with no extra path.
- Tests: `config/pointer_class_tests.rs`, `config/cursor.rs`, `input_pointer_class.rs`, `input_device_config.rs`. libinput devices cannot be faked, so the apply functions are covered through their pure helpers (flavour choice, block selection, scroll-method parsing).
- `config/workspace_actions.rs`, `config/actions.rs`, `config/rules.rs`, `config/devices.rs`: added `Action::SetWorkspaceName`, `Action::UnsetWorkspaceName`, `Action::MoveWorkspaceUp`, `Action::MoveWorkspaceDown`, `Action::MoveWorkspaceToIndex`, plus `WorkspaceRule::output` and shared `output_selector_matches` (used by both `OutputConfig::matches` and `workspace_rule { output }`). Runtime workspace names are bounded to 64 bytes and reject empty/whitespace-only strings and control characters before trimming.
- `state/workspace_names.rs`, `state/workspace.rs`, `state/config_reload.rs`, `handlers/ext_workspace.rs`, `handlers/ext_workspace/sync.rs`, `ipc.rs`, `bin/tidectl.rs`: added session-only per-`(output, workspace)` name overrides (`WorkspaceState::workspace_name_overrides`, capped at 256 entries, cleared on `reload_config` and output disconnect). `resolve_workspace_name_on`, `workspaces` JSON (`name` field), `ext-workspace-v1` (live `name` event updates), accessibility snapshots, and Classic-to-Ocean migration all read the effective workspace name. Ocean refuses all five new actions over IPC with `"Ocean has no workspaces"`.
- `layout_swap.rs`, `scroll/strips.rs`, `state/workspace_reorder.rs`: added same-output workspace swap (`Layouts::swap_workspaces_on_output`, `ScrollState::swap_strips`, `Tide::move_workspace_step`, `Tide::move_workspace_to_index`) moving tiled trees, floating tags, parked Depth Deck entries, tab groups, swallowed windows, `on_created_empty` flags, previous-workspace history, workspace names, layout algorithms/master ratios/cascade state, and independent Scroll strip views together, then emitting `workspace-changed`/`window-changed` and refreshing `ext-workspace-v1`.
- `state/workspace_output.rs`, `handlers/xdg_shell.rs`, `input.rs`: wired `workspace_rule { output = "<name or description>" }` through `Tide::output_matching_selector` and `Tide::workspace_rule_output` for `workspace:<ref>`, `move-to-workspace:<ref>` (including cross-output single-window transfer), and new windows matching `rule { workspace = N }`, falling back to the focused output when the target output is disconnected.
- `config/workspace_rules.rs` (new, `WorkspaceRule` and its lowering moved out of `rules.rs`) and `bin/tidectl_help/mod.rs` (new, the `tidectl --help` text and its tests moved out of `tidectl.rs`, now listing the new workspace commands) keep the ratcheted files from growing.
- Tests: `tide_core/config/workspace_action_tests.rs` and `handlers/workspace_actions_test.rs`.
- Wave maps Lua registrations back to their original file and line, including
  nested and included entries. Include merging preserves the position of the
  surviving value, and reload diffs compare config values independently of
  their positions.
- Config lowering attaches those positions to collected and directly
  reported warnings. Keys and block names get section-specific edit-distance
  suggestions through `closest_match` (distance up to 2 or a third of the
  name length, and a wrong-case name now suggests the right case). The
  warning collector keeps up to 512 distinct diagnostics instead of 64.
  Lowering code moved into `config/lower.rs`, `config/workspace_settings.rs`
  and `config/shaders/lowering.rs` to keep the size ratchet.
- udev identifies internal panels from DRM connector types (eDP, LVDS and
  DSI). Lid policy reuses the output-management disable path and restores
  only panels it disabled, using the current Wave output block for mode
  selection. It also checks for a usable panel after hotplug, config reload
  and VT resume.
- DPMS tracks the origin of each power-off. Input wakes outputs powered off
  by `power-off-monitors` or `toggle-dpms`, preserving the session lock.
  Virtual keyboard and pointer events (matched by backend type) never wake.
  The waking key and its release are consumed before XKB. Pointer and
  touch events continue through normal dispatch.
- `visual/depth_background.rs`: the artwork decoder is one lazily started,
  long-lived `depth-artwork` thread instead of a thread per asset, so its
  malloc arena (which glibc cannot trim) is reused across reselections and
  reloads. A single pending-request slot coalesces rapid reselections; a reset
  drops the result receiver and sends `Cancel`, which frees GIF state. The
  per-asset decode gate and cancel flag are gone because one thread already
  serialises decodes. Stills no longer round-trip their encoded bytes through
  an `Arc<[u8]>` copy (only GIFs keep them to loop) and the source is dropped
  as soon as its frame is produced. Frames are still decoded at full source
  size: a display-size downscale was left out because it cannot be airtight
  (windows spanning outputs, Ocean zoom, later mode or scale changes) and
  would change how the artwork is sampled.
- Register `wp_alpha_modifier_v1` for every client. Smithay applies the
  committed multiplier to each surface render element. Route cursors with
  changed opacity through composition so the DRM cursor-plane cache cannot
  reuse pixels from before a multiplier-only commit.
- Register `wp_pointer_warp_v1` for every client, since it only acts on the
  client's own focused surface. Check the pointer resource, current focus,
  enter serial, surface bounds and destination hit before dispatching
  motion. Active pointer constraints take precedence.
- Register `wp_commit_timing_manager_v1` for every client. The pinned
  Smithay stores the raw timestamp fields, so the pre-commit hook ignores
  malformed ones and over-budget ones (256 per client, 2048 total). It also
  ignores targets more than one second ahead, so a commit is never parked.
  The rest wait on monotonic calloop timers, whose expiry wakes the Smithay
  client transaction queue even when no output is painting, on both
  backends. Dropping the client from inside a commit hook is avoided.
- Register `wp_fifo_manager_v1` for every client, since Flatpak games need
  it. Match applied barriers to visible native frames and signal on DRM
  VBlank or estimated VBlank for an unchanged frame. Winit signals after
  the nested frame tick. Hidden, unpowered and disconnected surfaces
  progress through the backend tick fallback.
- Move `ClientState` and `trusted_client` to `state/client.rs`, the Wayland
  socket setup to `state/wayland_socket.rs`, the security-context handler
  to `handlers/security_context.rs` and the fullscreen scanout label to
  `backend/udev_scanout_label.rs`, to keep the ratcheted files from growing.
- `state/depth_sleep.rs`: `depth_busy_windows` now also returns
  `depth_focus_chain`, the focused window and every `dialog_parent` above
  it (`xdg_toplevel.set_parent` or an xdg-foreign import; xwayland-satellite
  maps X11 `WM_TRANSIENT_FOR` onto `set_parent`, so X11 dialogs are
  covered). A repeated surface ends the walk, so a parent cycle cannot
  loop. Before, Depth slept an editor while its modal Save dialog held
  focus. Test: `handlers/depth_sleep_test.rs`
  `depth_keeps_the_parent_of_a_focused_dialog_awake`.
- `handlers/ext_workspace.rs`: Ocean has no workspaces, so
  `refresh_ext_workspaces` advertises none while Ocean owns the layout
  (the IPC `workspaces` query already answered `[]` there), and
  `migrate_spatial_engine` already re-advertises on every engine switch.
  The check sits in the ext-workspace refresh, not in
  `advertised_workspaces`, because `state/workspace.rs` is on the
  archcheck size ratchet and IPC gates Ocean itself.
  `apply_ext_workspace_activation` returns early under Ocean (a client can
  still hold a handle from before the switch) and while
  `activation_blocked()` (session locking or locked, or an exclusive
  layer), then runs `Action::SwitchWorkspaceOn(output, Number(n))` through
  `run_action`, the entry keybinds and IPC use, instead of calling
  `switch_workspace` directly. The inline tests moved to
  `handlers/ext_workspace_tests.rs`, with two new ones: an Ocean switch
  empties every group and a stale activation leaves the active workspace
  alone, and a locked session ignores an activation that works once
  unlocked. Audit finding 4 (gemini-code-audit-2026-11-30).
- `handlers/wlr_foreign_toplevel_lock.rs` (new): `close`,
  `set_maximized`/`unset_maximized` and `set_fullscreen`/`unset_fullscreen`
  are dropped while `session_lock` is not `Unlocked`. `activate` was
  already refused by `activate_toplevel`; minimize is a no-op. IPC
  `action` stays allowed while locked on purpose: the socket is `0600`, so
  a caller is the session owner, the same trust niri gives its socket; the
  doc comment on `ipc::run_ipc_action` says so. Inline tests moved to
  `handlers/wlr_foreign_toplevel_tests.rs`, plus a raw-protocol test that
  binds the manager, locks, and checks that no `xdg_toplevel.close`,
  maximize or fullscreen reaches the window.
- `tide_core/wave_lua.rs` (new, split out of `wave.rs` with the text-only
  loaders): `new_lua` calls `Lua::set_memory_limit(LUA_MEMORY_LIMIT)`,
  64 MiB, an internal constant with no config key. It covers the session
  VM, staged reloads, `tidectl eval`, `on` handlers and the test
  `evaluate`, which all come from `new_lua`. The instruction budget never
  counted allocation, so `string.rep("x", 2^31)` was one instruction and
  2 GiB. Measured on a copy of a large real config (17 KiB of Wave over
  five files): 19 KiB for the empty state, 117 KiB after loading, 48 KiB
  after a full GC, so the cap is over 500 times the real need. Test:
  `config_lua_memory_is_capped` (a 512 MiB `string.rep` fails, the state
  stays usable). Audit finding 2c.
- `backend/seat.rs` (new): the `wl_seat` is named after libseat's
  `session.seat()` on the native backend and `winit` only when nested, as
  niri does. `main.rs` opens the libseat session before `Tide::new` so
  the seat is created with the right name; `Tide::new` takes the seat
  name, and `udev::init_udev` takes the already opened session. The
  smallvil comments around the seat creation went with it. Audit D3.
- `accessibility/lock_gate.rs` (new): `process_key_gated` skips the
  KeyboardMonitor while the session is not `Unlocked`: no `KeyEvent` is
  queued and the key passes (fail open, like the DBus backpressure path),
  so a lock-screen password never streams to a watcher. A release behind
  the lock drops the suppressed-key and recipient records, so a key
  grabbed before locking is not treated as held after unlocking. This
  also stops Orca shortcuts on the lock screen, the trade-off the audit
  named. `accessibility/dbus.rs`: `SetKeyGrabs` drops `Control_L/R` and
  `Alt_L/R` from the bare-modifier list, because a grabbed modifier's
  first press skips XKB and would break Ctrl+Alt+F<N>. A client that
  grabs a full keystroke or the whole keyboard can still swallow the VT
  key itself. Inline tests moved to `accessibility/tests.rs`, with tests
  for both. Audit finding 1.
- `devices` query and `device` subscription channel (`device-added`,
  `device-removed`); the IPC revision stays 1 because both are additive. The
  query reads live libinput settings and resolved output mappings from the
  tracked udev seat, or returns two name-and-type entries under winit.
  Additions emit after configuration and mapping. Removals carry the final
  device snapshot and emit after the device leaves the list.
- Screencast session IPC (`src/screencast/ipc.rs`, `portal_session.rs`,
  `dbus_session.rs`, `tide_core/ipc.rs`, `config/actions.rs`,
  `bin/tidectl_screencast/mod.rs`):
  - Added a thread-safe `ScreencastRegistry` shared between the DBus/PipeWire
    threads and the compositor main thread, plus `ExitSlot` wired into
    `pipewire_thread::start`'s `MarkStopped` drop hook with `SeqCst` liveness
    coordination so streams unregister cleanly on client close, D-Bus
    disconnect, PipeWire exit or IPC stop without double-emitting events.
  - Added the `screencasts` IPC query (`Request::Screencasts`,
    `tidectl screencasts [--json]`) returning `id`, `kind`, `target` (output
    name or `window_id` + live `app_id`), `client` (`pid`, `app`),
    `started_at`, `size`, `fps`, `cursor_mode` and `node_id`. Default builds
    without `--features screencast` compile cleanly and answer
    `screencast support not built`.
  - Added `Action::ScreencastStop(u64)` (`screencast-stop:<id>` /
    `screencast-stop <id>`, `tidectl screencast stop <id>`), shared by
    keybinds and IPC. IPC returns `unknown screencast id: <id>` for missing
    ids and tears down active streams asynchronously through
    `close_portal_session` (emitting `org.freedesktop.impl.portal.Session.Closed`
    and removing the D-Bus object) or `stop_mutter_stream` (emitting
    `Stream.Closed` and closing empty sessions).
  - Added `EventKind::Screencast` (`screencast` subscribe channel) with
    `IpcEvent::ScreencastStarted` (`screencast-started`) and
    `IpcEvent::ScreencastStopped` (`screencast-stopped`), plus `tidectl`
    completions and unit tests covering fake sessions, IPC query/stop/events,
    action/CLI parsing and default-feature behavior.
  - Kept the ratcheted files from growing: the Mutter `Stream` object and
    disconnect cleanup moved to `screencast/dbus_session.rs`, the portal
    `Session` object and cleanup to `screencast/portal_session.rs`,
    `parse_create_virtual_output` to `config/virtual_output_action.rs`, and the
    inline tests of `ipc.rs`, `screencast/mod.rs`, `dbus.rs`, `portal.rs` and
    `pipewire_thread.rs` to `*_tests.rs` files. No behavior changed in the
    moved code.
- `tide_core/redraw_sources.rs`: `RedrawSources`, one bounded counter map
  per output (32 keys, then `other`) of redraw requests by source.
  `RedrawSource` is Window (app_id, then title, then `unknown`), Layer
  (namespace), Role (the surface role of a root that is neither window nor
  layer: cursor, popup, lock, dnd icon) or Caller (`#[track_caller]`
  location). Entries are searched linearly and compared without
  allocation, so only a new key allocates. Display keys are the app_id,
  `layer:<ns>`, `role:<role>` and `call:<file>:<line>`.
- `state/render/redraw_requests.rs`: the redraw request functions moved out of
  `render.rs` with their comments. `request_redraw` and
  `request_output_redraw` are `#[track_caller]`; a global request records
  once for each output in `Space`. A commit records at its post-handling
  `request_surface_commit_redraw`; the pre-handling
  `request_surface_commit_predamage` damages the same outputs without
  counting, so one commit shows once. A window commit is recorded only for
  outputs that `request_surface_changes` newly marks, and not at all while
  a global request is already pending (the global's source shows instead).
  Subsurfaces count under their root's role or window.
- `redraw.rs`: the counters live in `RedrawRequests` beside the pending
  damage. `take` moves only the damage, so the counters outlive it.
  `perf_output.rs` (moved out of `perf_snapshot_json`) builds each `perf`
  output and adds `redraw_sources` (cumulative) on every backend, beside
  `native_render` (udev only). `forget_output_counters` drops both with
  the output in `remove_layer_output`.
- `bin/tidectl_perf/sources.rs`: `tidectl perf` text prints per-output
  rates and the top 8 sources per second over the window; `--json` adds
  `redraw_sources_window` (counts over the window). Counters that went
  backwards (a reconnected output) count their whole second value. The
  CPU% and summary code moved into `bin/tidectl_perf/mod.rs`. The
  fixture tests are declared from `idle_redraw_test.rs`, so the new
  code adds no lines to oversized files.
- Tests: `handlers/redraw_sources_test.rs` (window app_id, unknown, caller
  lines, layer namespace through a real client), the bounded counter unit
  tests and the window-delta tests.
- `config/decoration.rs`: `border.animation_fps` (`BorderConfig::animation_fps`,
  default `BORDER_ANIMATION_FPS` = 60; `0` follows the refresh rate; accepted
  `0..=1000`, anything else warns and leaves the field unset so the default or
  the outer scope applies). Part of `BorderOverrides`, so a `rule { border { } }`
  can override it. Tests in `config/border_fps_tests.rs`.
- `state/border_pacing.rs` (new): `BorderPacing` holds, per output name, the
  `Instant` of the next border step, plus a `Cell` with the earliest border
  clock sampled since the last frame. `window_border_element` samples
  `border_time_secs(fps)`, the wall-clock `start_time.elapsed()` quantized to
  whole `1/fps` steps (`quantize_border_time`), so a frame drawn early for
  other damage shows the phase of the current step and frames at the cap move
  by whole steps; the gradient angle and the pulse both read that clock.
  `note_border_frame` runs at the end of every frame (`output_rearms_frame` on
  udev's three render tails, `finish_nested_frame` on winit) and stores
  `start_time + next_border_step(sample, fps)` for the output, or clears it
  when the drawn scene has no paced animated border.
- `physics.rs`: `output_has_active_animation` asks `border_frame_due` instead of
  `surface_has_animated_border`. A border with `animation_fps = 0` is due
  always (today's behavior); a paced border is due once its output's stored step
  has passed, or when the output has no stored step yet. Every other predicate is
  unchanged, so any other animation on the output keeps the `surface.dirty`
  re-arm and full rate. `has_active_animation` (global) still reports
  `animated_borders_possible`.
- `backend/animation_pacing.rs`: `OutputPacing::border` is the time to the
  output's next border step when its scene holds a paced animated border
  (`ZERO` when due). `maintenance_delay` wakes at that deadline for an output
  with nothing else animating (a due step waits one retrace, like caustics) and
  no longer treats such an output as showing "unseen" animation, which would
  have stepped the timer at the slowest refresh. The udev maintenance tick
  requests a redraw of an output whose border step is due, even while a frame is
  pending (the VBlank then draws it). The winit tick marks an output dirty
  when `border_step_passed`.
- Tests: `handlers/border_pacing_test.rs` simulates a 180 Hz frame chain
  (cap 60 draws about 60 frames per second, cap 0 draws every retrace, a ripple
  restores the full rate and the paced rate returns once it ends, the clock is a
  whole step); `output_pacing_test.rs` now draws a frame before asking the timer
  for its delay; unit tests for the quantizer and `maintenance_delay`.
- Nested check (debug build, 144 Hz host, one focused kitty, animate = true,
  pulse on, 20 s of `Compositing frame` trace lines): `animation_fps = 60` drew
  60.7 frames/s, `20` drew 20.3, `0` drew 71.6 (the debug build does not reach
  the host refresh).
- `state/border_pacing.rs`: ride-along. `deadlines` now stores a `StepDeadline`
  per output (`due`, `step`, `ridden`). `note_border_frame` marks the output
  `ridden` when the frame was drawn before the previous deadline's `wake_at`,
  that is by other damage (a client commit, a wallpaper video) and not by the
  border wake. While a frame was ridden within the last two steps,
  `wake_at` is `due + step - step / 16` instead of `due`, so a frame drawn in
  that window advances the border and moves `due` on, and the border wake is
  skipped. With no such frame the late wake draws the step. When the other
  source stops, `ridden` ages out after two steps and the output wakes at each
  step as before. `border_step_passed`, `border_frame_due` and
  `border_step_delay` all read `wake_at`, so the udev maintenance timer, the
  winit tick and the re-arm check stay consistent. The phase is still the
  wall-clock quantized step, `animation_fps = 0` never has a deadline, and any
  other animation keeps the full-rate chain. Test:
  `border_rides_along_on_frames_other_damage_draws` in `output_pacing_test.rs`
  (144 Hz chain, cap 60, 63 fps client): about 96 frames per second before,
  63 to 64 after, and about 60 once the client stops.

## 0.92.0: Config diagnostics, monitor identity, IPC queries and new actions

- `state/focus.rs`: `refocus_after_hide` now skips windows whose owning
  workspace is not the active one on their output. Scroll keeps the
  outgoing workspace's windows mapped in `Space` (that is what slides),
  so the focus-history pick found the window that was just hidden; a
  `toggle-scratchpad` (and any Scroll switch that ran through
  `apply_workspace_switch`) left keyboard focus on it. The ownership
  lookup moved out of `activate_toplevel` into `workspace_owner` and
  `on_hidden_workspace` (pinned windows are never hidden; Ocean has no
  owner). Covered by `handlers/scratchpad_focus_test.rs` in Classic and
  Scroll.
- `ipc.rs`: `run_ipc_action` refuses, through `unresolved_action_target`,
  a `workspace:<name>`, `workspace-on:<o>:<name>`, `move-to-workspace:<name>`
  or `move-column-to-workspace:<name>` with no `workspace_names` entry
  (Classic and Scroll), a `workspace:<name>` with no Ocean bookmark
  (`OceanSpace::has_bookmark`, Ocean), and `mode:<name>` with no `mode`
  block. Checked when each action runs, so a batch stops at the bad step
  after the earlier ones ran (runtime bookmarks can be created mid-batch).
  The keybind path still warns and ignores. Test:
  `handlers/ipc_action_errors_test.rs` (via the new `#[cfg(test)]`
  `ipc::test_response`).
- `ipc.rs`: the connection-limit warning goes through
  `DroppedClientWarning`, at most once per 10 s with the number of clients
  dropped since the previous line (a 300-connection flood wrote 239 lines).
- `DOCUMENTATION.md`: `workspace_name = 3 web` and `workspace_gaps = 3 0`
  were Lua syntax errors; the examples now use the quoted string form.
- `OutputConfig::matches(connector, make, model, serial)` in
  `config/devices.rs`: exact connector name, or the whole
  `make model serial` string ASCII case-insensitively with `Unknown` for
  a missing serial (niri's `OutputName::matches` shape, whole-string
  only, never tokenised). Used by `backend/udev.rs`'s `create_surface`
  (identity read moved ahead of the lookup) and `disabled_in_config`
  (both callers now read the connector identity; a connector that goes
  on to create its surface reads the EDID twice, once per hotplug), and
  by `resolve_output_configuration`'s `configured` lookup, which takes
  facts from the live output's `physical_properties()`/`output_serial`
  or from the published disabled head. First match in config order wins
  (`OutputConfig::find`, also used by `disabled_in_config`, which
  previously used `any` so a later disabled description block beat an
  earlier enabled connector block); `output_lifecycle`'s virtual-output
  lookup stays name-only. `Tide::output_config_for(name)` resolves the
  block for a mapped output (name-only for virtual ones) and now backs
  `gaps_for`, `adaptive_sync_for` and `tearing_enabled_for_surface`;
  `apply_output_blocks_live` matches heads by description (a disabled
  head uses its published facts), and the startup VRR log line in
  `create_surface_in_mode` reads the block `create_surface` found.
- `config/rules.rs`: the three rule-block lowerings are now
  `lower_{window,workspace,layer}_rule_block_with(body, warnings)` and
  log through `rule_warn`, which also records the diagnostic for the
  error panel (via `warnings::report`: logged under the
  `TideWM::config_report` target, outside `config`, so the #28 capture
  does not list it a second time; the unknown key and block pushes in
  `config/mod.rs` use the same helper); `#[cfg(test)]` wrappers keep the old one-argument names
  for the direct-call tests. Every warning names the offending key and
  value; the three catch-all arms hint via `closest_match` against
  `RULE_KEYS`/`WORKSPACE_RULE_KEYS`/`LAYER_RULE_KEYS` (RULE_KEYS adds
  `shadow`/`rounding`/`border`, which the batch list missed).
  `rule { ripple = ... }` moved from a `"none"`-guarded arm to a nested
  match so a bad value warns about the value instead of "unknown key";
  `set_bool`/`set_opt_bool` value warnings stay log-only (no warnings
  access, unchanged).
- `config/values.rs` gained `closest_match` (case-insensitive Levenshtein,
  accepted at distance at most 2 and below the input's length; an exact
  case-insensitive match is not a typo). `RawConfig` carries
  `lowering_warnings`, appended to `from_raw`'s diagnostics after the
  shader and Ebb warnings, so lowering-time findings reach
  `config_warnings` (the error panel and `tidectl diagnostics`) instead of
  only the log. Fed today by unknown top-level keys, near-miss and
  renamed blocks (`classic_depth` to `depth_deck`, `corners` to
  `rounding`): `TOP_LEVEL_KEYS` (one list behind
  `is_known_top_level_key`) and `TOP_LEVEL_BLOCKS` also drive the "did
  you mean" hints. Computation blocks (`theme { }`) stay silent.
- Number-shaped color tokens keep their text (#27). The Wave rewriter
  checked `is_number` before anything else, so a bare `00000000` lowered
  to the Lua number `0` and serialized back as `"0"`; `00112233` came back
  as `112233` and parsed as an opaque color, and `1E0000` became the float
  `1`. A bare six- or eight-character hex token that parses as a number
  and starts with `0` or contains `e`/`E` (`is_number_shaped_color`) now
  lowers as a quoted string in all three classifiers (`rewrite_value`
  single tokens, `Rewriter::classify_word` in expressions and lists,
  `classify_literal` for variables). Shorter numbers like `08` stay Lua
  numbers, so comparisons, lists such as `offset = [00, 08]` and
  `tidectl eval` keep number semantics; `10203040` stays a number and
  parses as the same color.
- Config warnings logged during lowering reach `config_warnings` (#28).
  Only `shader_warnings`, `ebb_warnings` and the keybind/env pushes fed
  the list; the few hundred `tracing::warn!` sites in `config/` only hit
  the log, so IPC diagnostics, `tidectl doctor` and the warning panel said
  the config was clean. New `config/warnings.rs`: `capture` runs
  `load_raw_config_in` and `Config::from_raw` under a scoped `Tee`
  dispatcher that forwards every span and event to the active subscriber
  unchanged and keeps WARN/ERROR events whose target is in `config`, as
  `message (field=value, ...)`, deduplicated and capped at 64.
  `config::actions` is skipped because keybind parsing already pushes its
  own worded warnings; `switch_events` and touchpad gesture actions go
  through the new `devices::device_action`, which logs an unknown action
  from `config::devices`. The tee registers config warning callsites as
  `Interest::sometimes` with a WARN hint, and a drop guard calls
  `tracing::callsite::rebuild_interest_cache` after it is gone, so a
  stricter session filter (`RUST_LOG=error`) is restored. Used by the
  startup load, `reload_in` and `reload_staged_from`; `--validate` caps
  its own tracing at ERROR and prints the list once.
- Section globals follow the merged section. `_block` (`wave.rs`) only
  created the `name` table when the global was nil, so a second header-less
  `name { }` block (two includes defining `border`) left the first block's
  table in place and `tidectl eval "border.active_from"` returned the stale
  value while lowering applied the later one. A header-less block whose
  existing global is a table tracked in `_blocks` now copies its fields into
  that table (later fields win, earlier-only fields stay). Globals not
  created by a block (`math`, the registration functions) are still never
  touched, and headed blocks (`output "eDP-1" { }`) keep first-wins. The
  `tidectl` help and docs `eval` example is `tide.workspace`, valid on a
  config with no `theme { }` block. Tests: `repeated_section_blocks_merge_into_one_global_table`,
  `section_blocks_never_clobber_non_section_globals`.
- Ripples follow their window's drawn position. `spawn_ripple` stored the
  center in output-local screen space once, but placements move under it:
  the Scroll vertical workspace camera and swim previews add a
  `view_offset`, Ocean bakes its camera into the placement rect, and the
  Scroll strip reveal moves the column after map. The ripple stayed at the
  spawn spot while its window slid or panned away. `Ripple::follow`
  (`RippleFollow`: surface plus center offset from the window's drawn
  top-left) is bound at spawn from `rendered_rect_on_output`, or on the
  first frame that draws the window. `sync_ripple_anchors` re-centers it
  from the frame's own placements (`ripple_frame_elements` now takes them
  in winit, udev and capture), and sets `Ripple::hidden` while the window
  is alive but not drawn on that output; water glass ignores hidden
  ripples. `RippleAnchor::Cursor` ripples stay screen-fixed. Workspace
  engines also skip `spawn_ripple` for a window not in `Space` (hidden
  workspace, parked tab), which drew urgent pulses at the hidden window's
  layout slot over the visible workspace. Radius, timing and colours are
  unchanged; an Ocean zoom mid-ripple moves only the center. Tests:
  `ripple_position_test` (Scroll slide, cursor anchor, hidden workspace,
  Ocean pan, map ripple in each engine).
- DOCUMENTATION.md now lists every IPC error string and the request, connection, timeout and pick limits; `src/tide_core/ipc_doc_tests.rs` reads the request and event names from `ipc.rs` and fails when the IPC section of the documentation does not name one of them.
- DOCUMENTATION.md now tables every IPC event with its channel and `data` payload, lists the twelve `subscribe` channel names, and says the same events feed Wave `on` handlers.
- DOCUMENTATION.md now tables every `diagnostics` and `perf` key, including `memory_tier` selection, the split between `perf`'s top-level and per-output tables, byte-valued fields and the `tide_texture_estimate` / `custom_shaders` parts.
- DOCUMENTATION.md now tables the complete `windows` entry: floating, pinned, pseudo-tiled, fullscreen, urgent, maximized, focused, pid, geometry, the Scroll position object and the Ocean `entry_output`, with an example.
- DOCUMENTATION.md now tables the exact `outputs`, `workspaces` and `layers` IPC replies, and says that `native_render` belongs to `perf`'s output entries rather than the `outputs` query.
- Added 16 tests for window, layer and workspace rule lowering, covering
  every key group, the aliases, the opacity precedence table and the
  `matches` criteria.
- Added 20 tests for the Ocean, compass, minimap, float physics, Depth and
  Scroll blocks, including nested `wave`, `reef` and `bookmark` entries and
  duplicate-name replacement.
- Added 12 tests for the small effect blocks (`snap`, `vessels`, `sway`,
  `currents`, `buoyancy`, `swim`), covering every key, its aliases, the
  clamp and reject boundaries, and foreign or repeated entries.
- Added 14 tests for the spatial enum and workspace list parsers
  (`parse_viscosity`, `parse_layout_algorithm`, `parse_master_orientation`,
  `parse_split_bias`, `parse_workspace_gaps`, `parse_workspace_names`).
- Added 21 tests for the config value helpers (`parse_list_value`,
  `list_items`, `parse_u32_list`, the duration parsers, `parse_bool`,
  `parse_f32_clamped` and the `set_*` mutators).
- Added 14 tests for default output mode and scale choice in `src/tide_core/output_defaults.rs`: preferred and generated mode fallbacks, interlacing, 32:9, VGA, refresh ties, more panel sizes, and N/120 scale rounding.
- Added 12 tests for the logical desktop layout in `src/tide_core/output_layout.rs`: scaled and transformed mode sizes, layout validation, output deltas, and automatic position fallbacks.
- Added 11 tests for shared floating size limits in `src/tide_core/window_size.rs`: size-configure decisions, every anchor pair for grow and shrink, saturation, zero sizes, and client/rule limit intersection.
- Added 19 tests for Classic snap zones in `src/tide_core/snap.rs`: zone parsing, edge and corner detection, the fullscreen band, gap and size-constrained target rects, and fractional-scale preview rounding.
- Added 20 tests for Classic layout helpers in `src/tide_core/layout.rs`: gap insets, centered scaling, split-ratio clamping, cascade scoring, and exact master/cascade tiling.
- Added char-boundary-splitting non-ASCII hex regression cases to `parse_helper_tests.rs`.
- Removed the duplicate keysym helper and dangling comment in `keybind_parse_tests.rs`.
- Hardened action alias assertions and removed the suspected-bug empty-argument pin in `action_parse_tests.rs`.
- Added 21 tests for `tidectl` argument parsing and quoting.
- Added 17 tests for IPC request deserialization.
- Added 15 tests for the small config value parsers.
- Added 17 tests for the config keybind parser.
- Added 14 tests for the config action parser.
- Added 8 tests for Classic depth deck operations in src/tide_core/classic_depth.rs and 3 tests for MediaActivity busy pids in src/tide_core/media_activity.rs.
- Added 7 tests for Ocean camera, visibility, attachment, and reef distance helpers in src/tide_core/ocean.rs.
- Added 8 tests for Scroll tile, page, and stack geometry in src/tide_core/scroll.rs.
- Added 4 tests for Scroll preset widths and size changes in src/tide_core/scroll.rs.
- `visible_stack_at` checks opacity across the whole drawn surface tree of
  each window and layer (`surface_tree_opaque_at`): the root, its
  subsurfaces at their `SurfaceView` offsets, and its popups (with their
  subsurfaces) placed as Smithay's render elements place them. It admitted
  a layer by its popup-inclusive bounds but tested only the root's opaque
  region, so an opaque panel menu over a `block_capture` window still
  reached the window and read black. Test:
  `pick_color_over_a_blocked_window_follows_an_opaque_panel_menu` maps a
  translucent panel with an opaque `zwlr_layer_surface_v1.get_popup` menu
  under the pointer. Like the existing panel tests it hands the queued
  sample its pixel, so it checks which capture is queued, not composited
  output, which needs a GPU.
- Deferred fullscreen (S-I2) at map: `map_toplevel` now preempts the
  output's fullscreen owner before the new window joins the layout, and
  skips the window's first tile configure while its pre-map intent is
  pending. Evicting the old owner retiled through `do_unfullscreen`, and
  that retile, like the map retile itself, sent the new window a
  tile-sized configure whose pending state already carried `Fullscreen`.
  `do_unfullscreen` also clears the pending size when it cancels a pre-map
  intent, so the windowed configure no longer carries the output size the
  intent set. Test: `unmapped_fullscreen_request_defers_eviction_until_map`
  now checks every map-time configure of the new window and a pre-map
  set/unset pair.
- `SurfaceData::vrr_commit` (`backend/vrr_commit.rs`) tracks a VRR change
  from `use_vrr` until a `DrmCompositor` frame is queued. On pinned Smithay
  `840be4e` the non-modeset `use_vrr` path stops at a `TEST_ONLY` commit
  and marks the value current at once; only the next real atomic commit
  sends `VRR_ENABLED`. With no damage (an unchanged fullscreen buffer, for
  instance after leaving async flips), `queue_frame` returned
  `EmptyFrame`, the retry saw a clean output and KMS kept the old setting
  until the next damage. While the change is unsent, `EmptyFrame` now takes
  the same `reset_state` path as an async divergence, so the retry commits.
  That reset leaks one mode blob per VRR change on this Smithay revision,
  and enabling VRR goes out as one `ALLOW_MODESET` commit because the reset
  reads `VRR_ENABLED` back as off. Unit test only; native behavior on a VRR
  panel is unverified.
- Window screencast sizes come from `Tide::screencast_window_snapshot`,
  built on `window_capture_target`: the popup-inclusive bounding box at the
  output scale with the 16384 px cap, the same numbers `render_one_capture`
  and the per-window capture protocols use. The `RecordWindow` snapshots
  and the picker's window rows used uncapped `window.geometry()`, so a
  window with CSD margins, a subsurface past its geometry or an open popup
  negotiated a fixed PipeWire size its first frame did not match, and
  `pipewire_thread.rs` closed the stream; an oversized window was listed
  but could never produce a frame. Oversized windows are now left out
  (`ScreencastState::forget_window`), and an xdg popup commit refreshes its
  root window's snapshot. This also covers the GLM1-1 audit finding, same
  root cause. Test: the screencast snapshot fixture now sets a window
  geometry inside the buffer and opens a popup past the window's corner.
- `update_buoyancy` no longer requests a redraw for every moving floater on
  each resync. Ocean camera motion marks buoyancy dirty on every tick, and
  the `resynced && moving` branch pinged the redraw wakeup, whose callback
  runs `advance_frame_clocks` again before the CRTC's VBlank, so a glide
  over a settling floater kept the event loop busy until it ended.
  `PhysicsState::buoyancy_visible_on` records which outputs showed each
  eligible floater at the last resync; a resync now wakes only for a
  moving floater that appeared on a new output. An output already showing
  it re-arms through `output_has_active_animation`. Test:
  `camera_glide_does_not_rewake_a_settling_floater`.
- `migrate_spatial_engine` runs `reconcile_fullscreen_owners` after the
  engine migration and before the rebuild retile. Migrations move whole
  trees, so a dormant Classic tree re-homed onto the first live output kept
  its `FullscreenEntry` on the disconnected connector, and an Ocean reef
  holding fullscreen tiles from two outputs went to the first override's
  output while the other entry still named its old one (debug builds hit
  the `assert_state_invariants` ownership check). Each entry is compared
  with `owned_output_for_toplevel`, the ownership-only tail of
  `preferred_output_for_toplevel` split out for this: matching entries on
  live outputs stay, a mismatched one moves to its owner when that output
  is live and unclaimed, and otherwise `do_unfullscreen` runs and a
  `window-changed` event goes out. Tests: two engine-transition fixtures
  for the dormant tree and the shared reef.
- `Tide::end_input_sequences` (`input.rs`) ends every live touch and
  tablet-tool sequence. Smithay keeps each touch slot bound to the surface
  it went down on and sends later motion and up there whatever the hit test
  says, and `TouchHandle::cancel` only reaches slots with events since the
  last frame. `InputState::touch_slots` now tracks the live slots and their
  last location, so the helper sends each one a motion before `cancel`.
  Tablet tools get `unset_grab` and a motion onto no surface, which sends
  the tip and button releases and `proximity_out`. `lock_session`,
  `open_screencast_picker` and `open_minimap_peek` call it, and libinput
  `TouchCancel` goes through the same path. A tablet tip lift is no longer
  swallowed by the picker or the peek; Smithay only sends it where the tip
  went down. Test: `input_sequence_test.rs` drives a real client through
  lock (touch, pen, then a fresh touch on the lock surface) and the picker.
- `grow_reef_to_fit` adds its deficit through `grown_reef_edge`, which uses
  `saturating_add`, the neighbor ceiling and `MAX_REEF_GROWTH_EDGE`, so a
  client's huge `min_size` cannot overflow the addition. The cap also keeps
  a grown reef away from `i32::MAX`, where `growth_ceiling`'s
  `rect.loc + rect.size` would overflow on the next call.
  `growth_ceiling` itself now computes reef edges and neighbor distances in
  `i64` (two reefs at opposite accepted coordinate limits are more than
  `i32::MAX` apart) and limits each axis to `i32::MAX - origin`, so growing an
  implicit reef near the coordinate edge cannot push its far edge past
  `i32`. `grown_reef_edge` never shrinks an edge that is already past the
  cap. Tests: `growth_ceiling_survives_reefs_at_opposite_coordinate_limits`,
  `growth_ceiling_stops_where_the_far_edge_would_pass_i32_max`,
  `reattaching_a_huge_floating_window_near_the_coordinate_edge_does_not_overflow`.
- `lower_ocean_reef` bounds reef `x`/`y` to +/-1073741824 and
  `width`/`height` to 1..=1048576 before they reach the BSP split and
  float-placement arithmetic, so out-of-range config values are dropped
  with a warning instead of overflowing an `i32` sum in a debug build.
- `in_rounded_rect` (`src/visual/source_picker.rs`) clamps the corner radius
  with `(w - 1) / 2` and `(h - 1) / 2`, so the two `Ord::clamp` bounds stay
  ordered when a rectangle is narrower than twice the radius. A 20x20 picker
  panel used to panic there; odd sizes and every normal panel look the same.
- After `xwayland::setup` returns no satellite (disabled in the config,
  probe failure, spawn failure, no free display, or the new timeout
  bail-out), `main` calls `session_env::clear_runtime("DISPLAY")` so
  spawned children get no `DISPLAY` at all instead of the host's value,
  matching niri's "avoid spawning children in the host X11". TideWM's own
  process environment is untouched, so the winit backend still finds the
  host X server when nested on X11; helpers that set `DISPLAY` explicitly
  (`x11_overlay.rs`, `xwayland_settings.rs`) override the runtime map and
  are unaffected, and an explicit `env { DISPLAY = ... }` still wins. The
  precedence rule is the already-covered `ChildEnv::lookup` order tested
  by `runtime_values_sit_between_the_config_and_the_process`.
- `export_env_change` (`src/main.rs`) queues each reload's `env { }` change
  to one long-lived `tidewm-session-environment` worker
  (`start_env_export_worker`), so changes are published in reload order: an
  older removal can no longer run after a newer re-add. The worker builds
  its commands with `env_change_tasks(&change)`: new values go to
  `dbus-update-activation-environment --systemd`, removed keys go to
  `dbus-update-activation-environment KEY=` (empty value, no `--systemd`,
  same as the startup cleanup of foreign compositor variables, because D-Bus
  has no remove operation), then `systemctl --user unset-environment` removes
  them from the systemd manager. Trade-off: a D-Bus-activated service that
  distinguishes an empty variable from an unset one reads an empty value
  instead of absence. Startup export still has its own worker. Tests:
  `env_change_tasks_clear_removed_keys_in_dbus_and_systemd`,
  `env_exports_run_in_reload_order_so_a_readded_key_wins`.
  `DOCUMENTATION.md` describes the split (systemd unset, D-Bus cleared to
  empty) instead of claiming removed keys are unset in both.
- `xwayland::setup` now stops after the first timed-out satellite instead of
  retrying all 50 display numbers, so a wedged binary costs one
  `READY_TIMEOUT` (5 s) instead of up to 250 s of startup. The display loop
  is `try_displays`, driven by an `Attempt` result (`Skip`, `Ready`,
  `Failed`, `Stop`); `attempt_after_failure` maps the `TIMED_OUT` reason to
  `Stop` and an early child exit to `Failed`, which still moves on to the
  next display number (the raced-display case the loop exists for).
  `wait_until_ready_for(child, socket, timeout)` takes the socket path and
  deadline as parameters so tests use a private path and a short timeout;
  `wait_until_ready` remains a wrapper on `/tmp/.X11-unix/X<n>` and
  `READY_TIMEOUT`. Tests in `src/xwayland.rs` spawn `sleep` and `true` and
  assert the timeout kills and reaps the child, that an early exit is not a
  timeout, and that the loop attempts displays `[0, 1]` when display 0 exits
  early and display 1 hangs.
- `tidectl` help now lists the `keyboard-layouts` alias `layout`, the
  existing `eval <expression>` query, the `reload` shorthand
  (`build_request` already maps it to `reload-config`) and the `-w` / `-o`
  short flags. Test: `help_lists_every_query_and_shorthand`.
- `tidectl subscribe` help lists all 12 channels, including `ebb`, and says
  "Channel names"; the `cmd_subscribe` doc comment matches
  `EventKind::ALL`. Test: `help_lists_every_subscribe_channel`.
- `tidectl` help moved into `help_text()` (printed with `print!`, trailing
  newline included) so tests can assert on it. The FLAGS block now tells
  users to give `--socket` before the command (`tidectl --socket <path>
  outputs`) and calls `-h`/`--help` global help before the command, matching
  `main`'s global-flag loop; after a command each command decides what an
  extra argument means. Test:
  `help_says_global_flags_go_before_the_command`.
- `tidectl perf` parses `--window` through `parse_perf_window`, which accepts
  only `0 < seconds <= 86400`, so the `Duration::from_secs_f64` at the
  sampling sleep cannot panic on values such as `1e300`. Test:
  `perf_window_accepts_only_a_bounded_positive_span`.
- `focus-window-previous` added (`Action::FocusWindowPrevious`,
  `Tide::focus_previous_window`): walks `input.focus_recent`, the real order
  windows took keyboard focus (recorded in `reconcile_keyboard_focus`
  including `cycle-focus` and `toggle-tag` handoffs, which leave
  `focus_history` frozen), past the focused entry, keeps the first surface
  that is alive and `mapped_toplevel_window` still knows, and calls
  `activate_toplevel`, which reveals its workspace. Both lists are pruned in
  `detach_mapped_toplevel`. The pure selection is `previous_in_history`,
  re-exported under `cfg(test)` for its table test.
- `focus-workspace-previous` added (alias `workspace-previous`,
  `Action::FocusWorkspacePrevious`): reads `WorkspaceState::workspace_previous`
  for the action output and calls `switch_workspace`, which records the
  current workspace as the next previous. No-op in Ocean, from a scratchpad,
  with no history, under an exclusive layer, or when the entry equals the
  active workspace; only a press that switches records
  `workspace_step_output`. When the target is already pending in
  `pending_workspace_transitions` it selects the visible workspace instead,
  which cancels the pending switch.
- `power-off-monitors` / `power-on-monitors` added
  (`Action::PowerOffMonitors` / `PowerOnMonitors`). Both call the new
  `Tide::set_all_outputs_power`, which loops `set_output_power_state` over
  every output that is not already at the target (so a repeat never reaches
  the backend hook or the protocol broadcast); `toggle_dpms` now computes its
  target and delegates to it.
- `center-window` added (`Action::CenterWindow`,
  `Tide::center_floating_window`): centers the focused floating window's live
  `Space` rect in `output_tiling_area` of the output that owns it (the
  `FloatingTag` output under Scroll, the geometry lookup otherwise), updates
  its `FloatingTag` rect and retiles. Returns before mapping when the window
  is already centered, since `map_element` raises it. No-op on a tiled,
  fullscreen or maximized window, and under Ocean.
- `tidectl subscribe` validates every requested channel against
  `tidectl_completions::EVENTS` before socket discovery, so a typo fails
  with `unknown event '...' (known: ...)` and no connection; an empty list
  still subscribes to all. The help event list now includes `ebb`, and its
  body moved into `help_text()` so a test can compare the listed names with
  `EVENTS` exactly.
- `tidectl completions bash|zsh|fish` prints a completion script built from
  `tidectl_completions::COMMANDS` and `EVENTS` with no extra crate. Each
  script finds the command as the first word after the leading global flags
  (consuming the `--socket` value) and offers channels only after
  `subscribe`. Tests guard the script against the `QUERIES` list and run the
  bash and fish scripts to check the candidates offered (skipped when the
  shell is not installed); unknown shell names exit 1 with a usage line.
- `tidectl` global argument scanning moved into `scan_global_flags`, which
  now also accepts `-V`/`--version` and prints the client version without
  discovering a socket. Scanning stops at the first global help or version
  flag, so `tidectl --help --socket` still prints help. Flags after the
  first command word still pass through unchanged
  (`tidectl spawn mpv --version`).
- `TideWM --validate [-c <path>] [--strict]` runs `Config::reload` before
  tracing setup, backend, display and socket creation and exits through
  `validate_outcome`: 0 on a clean load, 1 on a reload error or (with
  `--strict`) a collected warning, with `ok`, `warning:` and `error:` lines
  split between stdout and stderr; log-only diagnostics print through the
  logger and never change the code. A missing file is reported as
  `tidewm: cannot read config` after a `stat` (never an `open`, which could
  block on a FIFO; `Config::reload`'s own nonblocking reader rejects
  non-regular files) instead of being created by `Config::load`. With
  neither `XDG_CONFIG_HOME` nor `HOME` and no `-c`, it exits 1 asking for
  `-c` rather than letting `config_path` create a temporary directory.
  Argument handling moved into testable `parse_arg_list`, which records
  `--config` without touching the process-global override; `--spawn`,
  `--help` and `--version` are refused with `--validate` and `--strict`
  without `--validate`. `tests/cli_flags.rs` drives both binaries as
  processes (FIFO, missing file, no config location, flag order).
- Docs: the Wave summary names `drag_modifier` (the removed
  `pointer_modifier` key no longer parses), the `welcome_hint` row gives the
  real `RawConfig` default of `false` and explains the shipped config, and
  the ripple/caustics default colors match the code floats (`8CD9FF` and
  `E8FAFF`).

- Docs: the animation examples quote `cubic-bezier(...)` values (a value
  containing parentheses is an expression), the one-line
  `animations { preset = silk }` example is now a multi-line block,
  `ripple.triggers` uses the list form `parse_triggers` accepts, and the
  depth example's one-line `rule` is a multi-line block with `app_id_regex`.
  The `app_id` row now says matching ignores ASCII case (`rules.rs`).

- Docs: the Depth Deck section uses `depth_deck { }` (the only block name
  the parser accepts since 13a8b15), the rounding section limits
  `corners { }` to `rule`/`workspace_rule` aliases, and `snap.preview_color`
  documents hex colors only, since the `rgb(...)` value function is gone.
- Docs: `DOCUMENTATION.md` gains a `physics { }` section (tiers, keys,
  `toggle-float-ambient`, `max_offset`/`radius`/`falloff` limits) and the
  `float_physics` rule row. The caustics section documents the `idle_fps` and
  `idle_after` decay tiers. `WAVE.md` examples use real border keys with a
  preceding `theme` block, a hardware conditional that overrides
  `allow_tearing`, `@mod` where `$mod` is used, `$mod+$i` workspace binds, and a
  literal combo in raw `script { }` binds.

- Advertised `wl_fixes` (`FixesState::new`), which lets a client destroy a
  `wl_registry` explicitly; `delegate_dispatch2!` supplies the required
  dispatch and no handler code was needed.
- `ext-workspace-v1` `activate` requests now queue per manager
  (`ExtWorkspaceState::pending`, keyed by the manager `ObjectId`) and apply
  on that manager's `commit`, in request order, through the existing
  `switch_workspace` path. Each workspace handle stores the `ObjectId` of the
  manager it was created for, so a client holding two managers commits each
  batch on the right one. A later `activate` for the same output replaces an
  earlier one in the batch, so a repeated request cannot toggle back through
  `workspace_auto_back_and_forth`. The batch is capped at 64 entries; `stop`
  and `destroyed` drop it. Capability-gated requests stay off. Tests bind the
  global over the raw wire in `handlers/ext_workspace.rs`.
- Added `zwlr_virtual_pointer_v1` (`VirtualPointerManagerState` behind
  `trusted_client`, `handlers/virtual_pointer.rs`). Its Smithay events go
  through `process_input_event` unchanged. `MappedInputDevice::configured_output`
  for `VirtualPointerDevice` returns the output the client attached, which
  places absolute motion on it (the first physical output when none is
  attached) and also clamps relative motion to it (to the whole layout when
  none is attached). Absolute motion does not check pointer constraints, like
  other absolute devices. No bypass of the session-lock checks in
  `process_input_event`.
- Advertised `ext_data_control_manager_v1` (`ExtDataControlState`, aliased
  on import because the name collides with the wlr `DataControlState`) next
  to `zwlr_data_control_manager_v1`. Both share the existing
  `SelectionHandler for Tide`, primary selection and the `trusted_client`
  filter.
- Added the `xdg-system-bell-v1` global (`XdgSystemBellState`, created in
  `Tide::new`) and `IpcEvent::SystemBell`/`EventKind::Bell` (`system-bell`,
  channel `bell`), carrying the ringing window's snapshot or `null`. Rings
  less than 50 ms apart are dropped so a client cannot flood subscribers.
  Served through `tidectl subscribe bell` and Wave `on "system-bell"`
  handlers through the existing `emit_ipc_event` path. The `ring` handler and
  the `SystemBell` window payload are covered by tests.
- Per-window XKB layout tracking (niri's `track-layout "window"`): new
  `InputConfig.track_layout: TrackLayout` (`global|window`, default
  `global`) parsed in `devices.rs`'s `apply_input_block` (unknown values
  warn and stay `Global`). `state/focus.rs`'s `reconcile_keyboard_focus`
  runs a `window_layout_transition` inside the `old_window != new_window`
  block: the active group is stored on the losing window's surface data
  map (`SavedLayout(Cell<u32>)` newtype, niri's `Cell<KeyboardLayout>`
  shape), the gaining window's saved group (default 0, the first layout)
  is restored through the pure `layout_to_apply(saved, current,
  num_layouts)` helper. Going to a layer surface or to no focus keeps the
  current layout (`window_layout_transition` returns `None` without a
  gaining window); a single-layout keymap is a no-op, and a saved group
  beyond the keymap's layouts (a reload shrank `xkb_layout`) falls back to
  the first layout. The switch happens with
  keyboard focus cleared first and before the final `keyboard.set_focus`
  (niri's ordering), so the leaving client never gets a modifiers event
  for the new group; `notify_keyboard_layout_changed` then emits
  `layout-changed` for focus-driven switches too. Tests:
  `tide_core::config::track_layout_tests`,
  `tide_core::state::focus::tests::layout_to_apply_switches_only_when_the_saved_group_differs`,
  and the two-window isolated state test
  `handlers::xdg_shell::track_layout_state_test`.
- Windowed (fake) fullscreen (niri's `windowed fullscreen`): new
  `Action::ToggleWindowedFullscreen` (`toggle-windowed-fullscreen`) and
  `Tide.windowed_fullscreen: HashSet<WlSurface>` in `state/mod.rs`. The
  toggle drives the same client-facing toplevel state niri's
  `request_windowed_fullscreen` does: set `Fullscreen`, unset `Maximized`,
  reconfigure, and nothing else. No `FullscreenEntry`, size, pin, placement
  or render-path change, so all three engines keep the window in its tile
  or float. Real fullscreen pre-empts it: `do_fullscreen_request` drops the
  membership on entry, and `do_unfullscreen` gained an early return that
  exits windowed mode for a client's own `unset_fullscreen` too (shared
  `leave_windowed_fullscreen` helper restores `Maximized` iff `self.maximized`
  still holds an entry). `detach_mapped_toplevel` forgets the membership on
  unmap/destroy. `ipc.rs`'s `window_json` reports `windowed_fullscreen`
  while `fullscreen` stays false. Wlr-foreign-toplevel state is unchanged:
  it mirrors `self.fullscreen` only. Tests:
  `tide_core::config::windowed_fullscreen_tests` and
  `handlers::windowed_fullscreen_test` (classic round trip plus scroll and
  ocean tile checks, `run_isolated` fixtures). `sizing_state` carries the
  windowed flag so a client's own `unset_fullscreen` emits `window-changed`;
  `retile`, `move_output_contents` and `do_maximize_request` keep
  `Fullscreen` (and `Maximized` unset) for a maximized floating window in
  windowed mode; `do_fullscreen_request` drops the membership only after its
  early returns.
- `InputDeviceConfig` gains `accel_speed`, `accel_profile`,
  `natural_scroll`, `left_handed`, `middle_emulation` and `enabled`;
  `resolve` folds them in block order and `apply_device_overrides` applies
  them after the class blocks at registration and on config reload.
  `toggle_touchpad` skips a device whose block sets `enabled`, so the toggle
  cannot undo it until the next reload.
- `input.numlock` defaults to false and is applied once in `Tide::new`
  through `apply_startup_numlock` after either `add_keyboard` path. Config
  reload swaps the xkb state, which clears the locks, so
  `configured_keymap_replaced` now puts back the Num Lock, Caps Lock and
  layout read just before the swap.
- `input { mouse { } }` lowers to `MouseConfig`; `apply_mouse_config`
  applies it at device registration and on config reload to pointer
  devices with zero tap fingers, leaving touchpads to `TouchpadConfig`.
- `Tide` owns a `ContentTypeState`, created in `init.rs` near the idle
  inhibitor global; no handler trait is needed because `delegate_dispatch2!`
  covers Smithay's `GlobalData` dispatch. `window_json` reads the committed
  `ContentTypeSurfaceCachedState` and maps the non-exhaustive
  `wp_content_type_v1::Type` to lowercase strings, defaulting unknown and
  `None` values to `"none"`.
- `Keybind` retains `combo` and `action_text` as written in the config,
  filled in `parse_keybind`; test literals in `input.rs` and
  `welcome.rs` pass empty strings. `binds_json` merges `config.keybinds`
  and `config.modes`, sorts by `(mode, combo)` with `None` first, and
  omits `rescue_keybinds`. `Config::test_default`/`test_keybind` are
  `cfg(test)` helpers for cross-module tests.
- `window_json` adds `focus_rank` from `state.input.focus_history`
  (`position` of the surface, null when absent), so `windows`,
  `focused-window`, `pick-window` and window events share it. A handler
  test helper seeds the history and checks 0, 1 and null.
- `Request::CursorPosition` replies with `pointer.current_location()` in
  global logical coordinates and `pointer_output()`'s name, or an error
  when the seat has no pointer. `tidectl` formats it to one decimal.
- `ipc.rs` gained `Request::Version` and `IPC_VERSION`, a constant that
  means an incompatible wire change, not an added field. `tidectl version`
  formats the four fields into one line.
- `buoyancy.settle`, `swim.snap_duration_ms`,
  `animations.interactive.half_life` and `depth_deck.animation_duration_ms`
  now lower through `parse_duration_ms_including_zero`, matching what their
  docs already promised. Each key keeps its existing upper bound (5000,
  `min(2000)`, 10000 and 3000). Consumer audit: `BuoyancyState::tick` already
  snapped on a zero settle; `SwimCamera::release` now snaps to rest on
  `Duration::ZERO` instead of arming a zero-length spring; zero half-life and
  zero depth-deck duration were already handled at their call sites. Tests in
  `config/zero_duration_tests.rs` and `visual/swim.rs`.
- Wired `xdg-toplevel-tag-v1`: `XdgToplevelTagManager` is created in
  `state/init.rs`, `Tide` implements the no-op `XdgToplevelTagHandler`, and
  Smithay keeps the tag in `XdgToplevelTagSurfaceData`. A surface-data helper
  (`handlers::toplevel_tag`, truncated to 256 characters with
  `chars().take`) feeds `WindowMatchFacts::toplevel_tag` and the `windows`
  query. `rule { toplevel_tag = ... }` compares exactly and case-sensitively,
  and a window with no tag never matches. It is gated like `tag` through
  `has_toplevel_tag_criteria`/`matches_toplevel_tag` so `matches` keeps its
  live-identity argument shape.
- Added the `window-rules` IPC query and `tidectl window-rules <ID>`. The
  per-rule test that `resolve_window_rules` used to inline moved into
  `WindowRule::applies`, shared with `Config::matching_window_rules`; the
  compositor gathers the same facts through `Tide::with_rule_facts` (a
  closure, so the borrowed app id/title and spawn-time snapshot are never
  cloned per rule) and `Tide::matching_rule_indexes`. The reply is
  `{"window_id", "matched", "total"}`, read-only and available for hidden
  windows. `resolve_window_rules` still returns the identical folded rule.
- Added `app_id_regex_not` and `title_regex_not` to `rule { }`. They accept a
  single regex or a list, compile once at lowering, and an invalid pattern is
  dropped on its own while the remaining entries stay active. A window whose
  app id or title matches any listed pattern fails the rule; a window with no
  app id or title still passes.
- Added `app_id_not` and `title_not` list matchers to `rule { }`. Both take a
  single string or a Wave list, repeated keys accumulate, and they compare
  case-insensitively (exact for app ids, substring for titles). They are part
  of `matches`'s blank guard and `has_live_criteria`, so a negative-only rule
  applies to every window except the excluded ones while a blank rule still
  matches nothing.
- The four exclusion keys share `rules.rs::matcher_items`. Wave serializes a
  list with every item quoted and a lone string bare, so only a value that
  opens with `["` and closes with `"]` is a list and `[]` is the empty list;
  anything else is one item. A lone `[Pp]rivate`, `[0-9]` or `[1] Inbox` is
  kept literally instead of being dropped or stripped to `0-9`. A scalar
  keeps its text unless it is an app id. `matches_toplevel_tag` now also
  requires a configured tag, like `matches_on_workspace`.

- Async flip handoff bookkeeping moved to `src/backend/async_handoff.rs`
  (`ScanoutHandoff<F, T>`, generic so it is unit tested without a DRM fd).
  It holds the in-flight async flip, the frame on screen and the frame
  held across a handoff, and a `diverged` flag for KMS state
  `DrmCompositor` did not commit (async `FB_ID` flips, legacy cursor
  moves). The handoff no longer calls `DrmCompositor::reset_state()` on
  every exit: a queued `DrmCompositor` frame always sends the full state of
  every plane it uses (Smithay `build_planes`), so it clears the flag.
  Only an `EmptyFrame` handoff with the flag set resets the compositor and
  marks the surface dirty for the retry. On pinned Smithay `840be4e`,
  `AtomicDrmSurface::reset_state` leaks the mode blob `current_state`
  creates and its CRTC property loop breaks after `ACTIVE`, so it reads
  `VRR_ENABLED` as off; with VRR on, every reset made `commit_pending()`
  true and the next frame a blocking `ALLOW_MODESET` commit. Both now only
  happen on that rare empty handoff and on VT resume.
- `UdevOutputBackend::set_mode` calls `AsyncFlipState::on_mode_change`
  instead of `reset_all`. The old call dropped the scanned-out async
  framebuffer (`RmFB` while KMS still showed it) and the pending flip, so
  its VBlank went to `frame_submitted()`, and it cleared the reset flag, so
  a mode rolled back by a failed transaction left `DrmCompositor` with
  stale primary and cursor plane state. The frame on screen now moves to
  the handoff hold, the in-flight flip stays pending, and the divergence
  flag survives.
- `ArmedScanout` records `VRR_ENABLED` from the arming frame and
  `try_async_flip` gates on `crtc_state_unchanged`: a VRR change Smithay
  accepted without a modeset (`use_vrr` sets current and pending, so
  `commit_pending()` stays false) now exits async mode so a
  `DrmCompositor` frame sends it, instead of waiting for the next exit.
- `snapshot_cursor` takes the output rectangle and leaves out cursor
  elements (surface, drag icon, theme glyph) that do not intersect it, as
  `DrmCompositor::render_frame` does. Every output builds the cursor
  elements wherever the pointer is, so a pointer on another monitor kept
  tearing from arming (surface cursor: `cursor_plane_matches` failed;
  theme cursor: `has_software_cursor`) and crossing to it sent a legacy
  move to off-screen coordinates. It now reads as `ArmedCursor::Hidden`.
- `armed_frame_plan` (Flip, Skip, Exit) replaces the eligibility match in
  `try_async_flip`. `SameBuffer` with no cursor move now returns
  `AsyncFlipOutcome::Skipped` (was `CursorOnly`, now carrying
  `cursor_plane`) and stays armed, instead of a synchronous frame of the
  same buffer and a re-arm.
- The arming `DrmCompositor` frame keeps its client buffer in Smithay's
  `current_frame` (`ScanoutBuffer::Wayland`) until its next frame lands, so
  during async flips a two-buffer client had one buffer on screen and one
  held there. `ScanoutHandoff` records when the last async flip completed
  (`release_due_in`); `try_async_flip` plans `Exit` for `SameBuffer` once
  three refresh periods passed with no new buffer, and
  `src/backend/udev_async_release.rs` arms one timer per CRTC after each
  VBlank (`async_release_check_pending`) that redraws when that window is
  due, so a starved client gets its buffer back after one synchronous
  frame. A client that just drew nothing new costs that one frame.
  `src/backend/async_buffers.rs` (`ClientBuffers`) remembers up to three
  distinct live `wl_buffer`s the fullscreen surface showed (arming and
  async flips, across armed sessions, pruned when destroyed or when the
  surface changes). With three, the client has a spare while one buffer is
  held and one is on screen, so `arming_buffer_release_in` and the
  `release_due` check skip the release; a slow triple-buffered game pays at
  most one release frame. The release timer now carries a generation
  (`async_release_check_pending: Option<u64>`,
  `DeviceData::next_async_release_generation`) so a timer from a replaced
  surface on the same CRTC does nothing.
- The VBlank handler no longer calls `on_compositor_vblank` for
  `frame_submitted() == Ok(None)` (no `DrmCompositor` frame pending), which
  could drop the handoff hold on a VBlank that replaced nothing.
- `UdevOutputBackend::disable` checks `require_active` like `enable` and
  `test_mode`, so a transaction cannot turn a head off without DRM master
  and then fail to turn it back on in the rollback.
- `commit_layout` in `output_config.rs` matches steps to outputs by name.
  It matched `step.output`, which is `None` for a head enabled in the same
  transaction, so when the backend placed that head elsewhere (another
  head's old position made the requested one exceed the `i32` desktop
  span) it stayed there. The wlr-output-management test's fake backend now
  places heads with `resolve_output_position` like `create_surface`.
- The two `Failed to destroy old mode property blob: No such file or
  directory` warnings at startup are a separate, harmless Smithay case:
  `DrmDevice::new(_, true)` turns every CRTC off, so each surface's current
  state has no mode and blob id 0, and the first modeset's
  `destroy_property_blob(0)` returns `ENOENT`. One per output; no blob
  leaks.
- Per-output animation pacing (`src/backend/animation_pacing.rs`, TODO
  "Global animation timer cadence", M-51 partial). Each output already
  re-armed its own frame from `output_has_active_animation` after a render,
  like niri's `unfinished_animations_remain` per `OutputState`, but the udev
  maintenance timer ran at the fastest live mode whenever the global
  `has_active_animation()` was true, so one animated border stepped physics,
  placement walks and `refresh_space()` on every output at up to 180 Hz.
  The timer now samples each powered output (`OutputPacing::sample`) and
  `maintenance_delay` returns 1 s while every animation is on an output that
  paces itself, the slowest powered output's retrace only for animation no
  output shows, and caustics deadlines as before (a due frame waits one
  retrace of its own output). An animating output whose chain is idle (no
  VBlank pending, no estimated-VBlank retry, e.g. after a failed queue) gets
  one `request_output_redraw` from the timer. `advance_frame_clocks` (depth,
  urgent pulses, float physics, currents, buoyancy) now also runs in the
  estimated-VBlank retry before rendering, so a chain of empty frames moves
  its own physics instead of relying on the fast timer.
- A frame that fails to render or queue (`EBUSY` around a modeset or VRR
  change) left no VBlank and no retry timer. With the 1 s maintenance
  cadence an animating output could freeze for up to a second; before, it
  waited for any unrelated redraw request. `render_surface` now schedules
  the estimated-VBlank retry after a failure: one retrace first, doubling
  per consecutive failure (`SurfaceData::failed_frames`,
  `animation_pacing::failed_frame_retry`) up to 1 s so a persistent
  failure does not warn at the refresh rate.
- Scoped damage: `spawn_ripple` requests only the ripple's output (urgent
  repeats no longer repaint every output every interval) and a settled
  workspace-scroll camera requests only its output's final frame.
- calloop's ping source drains the eventfd before its callback, so a
  redraw request made by `advance_frame_clocks` inside the redraw-wakeup
  callback re-armed that callback and spun the loop while float physics,
  currents or buoyancy moved. Float physics now requests redraws only for
  bodies `sync_float_physics_bodies` just created (a kick still requests its
  own); a request after every fixed step pinged the wakeup right before the
  render that path was about to do, walked every output again and inflated
  `redraw_requests`. Currents and buoyancy request only when an effect
  starts moving (`starts_moving`) or a buoyancy resync finds a moving
  window; a settle or a paused new drift no longer wakes the loop, since
  the output re-armed on its last moving frame.
- New counters: per output `native_render.animation_rearms` and
  `redraw_requests`; top-level `native_maintenance` (`ticks`,
  `animation_active_ticks`, `animated_outputs`). Tests: pure cadence cases
  in `animation_pacing.rs` and a two-output protocol fixture
  (`src/handlers/output_pacing_test.rs`) proving an animated border keeps
  only its own output animating with a 1 s maintenance delay, and a ripple
  requests only its output. The idle empty-frame wakeup item is not closed:
  idle maintenance still requests no frame (existing `idle_redraw_test`), and
  the new counters separate re-arms from external requests for the native
  trace.
- `pick-color` privacy check (`color_pick_blocked`, review finding 5) now
  follows the drawn stack instead of `window_under` before layers. New
  `state/visible_stack.rs` (`Tide::visible_stack_at`) walks what the frame
  shows at a point in `desktop_render_elements` order (fullscreen windows,
  Overlay and Top layers with `layer_rule` z-order, other windows, Bottom
  and Background), using visual bounds rather than input regions, skipping
  unmapped layers, and stops at the first surface opaque at the point:
  render alpha 1, outside a clipped rounded corner, no custom shader
  instance, inside the committed opaque region (`RendererSurfaceState::
  opaque_regions`, the whole surface for a buffer without alpha). A
  `block_capture` window anywhere in that list reads black, so an opaque
  panel on top is sampled and a translucent one is not. The window mapping
  is shared with hit testing through the new
  `Tide::placement_local_point` (split out of `surface_under_placement`).
  Blocked layers still read black over their whole rect, matching the
  output capture black-out. `Tide::blocked_layer_geometries` replaces four
  copies of the blocked-layer scan in `capture.rs` and leaves out
  `unmapped_layer_surfaces`; Smithay already gives a layer without a buffer
  an empty geometry, so this is defensive and pinned by a test.
- Grab end in a zoomed Ocean (review finding 4): TideWM's grabs end with
  `unset_grab(.., restore_focus: true)` and Smithay then sends the restored
  focus an enter or motion itself, without `apply_pointer_client_scale`.
  `Tide::dispatch_ending_pointer_grab` wraps every dispatch that can end a
  grab (the four `pointer.button` sites, the gesture move end and both
  popup grab releases) with the camera's client scale for the surface
  Smithay restores to. When nothing moved during the grab the
  `PointerContents` record stays true and takes the new enter serial, so
  the next refresh sends nothing; otherwise it is dropped and the refresh
  resends. `refresh_pointer_focus` also no longer returns early when
  clamping changed the pointer position, even if the window moved by the
  same offset and the client would hear the same local position.
- Nested winit (review finding 7): the post-draw tail moved into
  `backend::winit::finish_nested_frame`; when a workspace switch was
  queued it builds the switched scene once and uses it for frame callbacks
  and `output_has_active_animation`, which used the pre-switch scene.
- Window capture size cap (review finding 6): `window_capture_size` moved
  to `capture.rs`, and `render_one_capture` sizes a window capture through
  `window_capture_layout`, which applies the same 16384-pixel edge cap the
  protocols advertise and fails the frame with `BufferConstraints` when a
  client grew its bounding box past it after queueing. The PipeWire
  `SPA_PARAM_BUFFERS` size and stride come from `memfd_buffer_layout`,
  which saturates instead of overflowing `u64` on extreme `u32` sizes.
- `remembered_floating_sizes` grew without bound per `app_id`. New
  `remember_floating_size` truncates keys to 128 bytes on a char boundary and
  evicts one arbitrary entry at 256; the lookup uses the same truncation. Test
  `remembered_floating_size_caps_entries_and_key_length`.
- `toggle-scratchpad:<name>` and `move-to-scratchpad:<name>` parse through
  `valid_scratchpad_name` (non-empty, at most 64 bytes, no control characters).
  `toggle_scratchpad` only looks a name up; `scratchpad_workspace` (used by
  move) is the single place that allocates, and re-checks the name. The 4096
  cap stays and now bounds the table to 256 KiB. Tests
  `scratchpad_actions_reject_overlong_and_control_names` and
  `toggle_unknown_named_scratchpad_does_not_allocate`.
- `resolve_uncycled` used `read_to_string` on any path. New `read_source_file`
  opens with `O_NONBLOCK`, rejects non-regular files, and reads with a
  `take()` bounded by the remaining aggregate budget (model:
  `visual/text.rs::read_font_file`); `resolve_walk` only counts regular files'
  length. Test
  `load_raw_config_rejects_fifo_without_blocking_while_regular_include_still_loads`.
- `migrate_spatial_engine` cleared the sibling animation maps but not
  `render.motion.workspace_scroll_cameras`. Test
  `engine_switch_clears_workspace_scroll_cameras`.
- `migrate_classic_to_ocean` dropped trees whose output was gone after
  `unindex_tree_owners` had removed their owners (all heads removed, then
  `create_virtual_output`, which does not adopt orphans). Remaining trees are now
  pushed as reefs on the first live output at free workspace slots, with room
  reserved on its island so they cannot overlap the next island, and a warning
  is logged. Whether `create_virtual_output` should adopt orphans stays an open
  owner decision. Test
  `classic_to_ocean_rehomes_dormant_trees_after_zero_output_virtual_output`.
- `migrate_ocean_to_classic` picked the reef's output from the nearest camera in
  shared-canvas mode, which could differ from `FullscreenEntry.output` and
  trip the `layout.output_of` invariant. A tree holding a fullscreen (then
  maximized) window now goes to that entry's live output first; floaters prefer it
  over their pin and entry output. The entries are not edited. Test
  `ocean_to_classic_keeps_fullscreen_window_on_its_output` (red through the
  existing debug assertion).
- `swap_workspaces` retagged trees, floaters and groups but not the Depth Deck or
  `output_pins`. New `ClassicDepthDeck::swap_workspaces` retags entries and the open
  view in one pass (two `move_workspace` calls would collide), and pins that
  named the old output follow their window, as in `move_workspace_to_monitor`.
  Test `swap_workspaces_moves_classic_depth_deck_and_output_pins`.
- `move_to_workspace`'s tiled branch never retagged `WindowGroup.workspace` (nor
  cleared `strip`), so `activate_toplevel` of a parked tab and `ungroup` used the
  old workspace. Test `move_to_workspace_retags_group_workspace_cache`.
- `toggle_floating` (also reached by `toggle_pin`, rules and Ocean drag-detach)
  removed a grouped active leaf while the group still named it, leaving the
  parked client with no owner. It now calls `ungroup` first when the window is
  a tiled group member. `leave_group` also removes a stale active member in
  Classic and Scroll and re-homes the promoted tab instead of returning with
  the group unchanged; Ocean keeps the old early return. Tests
  `floating_or_pinning_grouped_tile_promotes_parked_tab_{classic,scroll}`.
- `update_currents` and `update_float_physics_full` early-outed on Classic's
  `floating_workspace` alone, so Ocean floaters (kept in `ocean.floating`) never
  ran. New `Tide::has_floating_windows` checks both registries, like
  `is_floating`. Test `ocean_currents_run_for_ocean_floating_windows`.
- EDID monitor identity without libdisplay-info. `src/backend/edid.rs`
  parses the base block only (header, EDID 1.x, checksum; extension
  blocks and any bytes past 128 are ignored, short or garbled blobs are
  rejected with an `EdidError`): PNP ID (top bit clear, letters 1 to 26),
  product code, serial number field, the product name (0xFC) and serial
  (0xFF) display descriptors, and the first descriptor as the preferred
  detailed timing. Descriptor text stops at 0x0A or NUL, keeps printable ASCII,
  is trimmed and capped at 64 bytes. Make/model/serial follow
  libdisplay-info's rules so descriptions match wlroots compositors and
  niri: manufacturer name from hwdata's full
  `pnp.ids` embedded as `src/backend/pnp_ids.rs` (generated by
  `scripts/gen_pnp_ids.py` from hwdata 0.401, 2557 IDs, sorted for a
  binary search in `pnp_vendors.rs`; no runtime read of a distro path;
  hwdata is GPL-2.0-or-later, noted in `LICENSING.md`), else the PNP ID; product
  name, else `0x%04X` product code; serial string, else a non-zero
  serial number as `0x%08X`. `src/backend/connector_identity.rs` reads
  the connector's `EDID` blob property and keeps the old placeholders
  (make `Unknown`, model the connector name) when there is none or it
  does not parse (warned). An unknown serial is `None`: `HeadState` and
  `DisabledHead` carry `Option<String>` and the wlr handler skips the
  optional `serial_number` event, like wlroots and niri. Smithay's
  `PhysicalProperties` still needs a string, so mapped outputs keep
  `Unknown` there and carry an `UnknownSerial` user-data marker
  (`output_heads::mark_serial_unknown`, also set by winit) that
  `output_serial` reads for heads and IPC (`serial: null`). The udev backend feeds it to `PhysicalProperties`
  in `create_surface_in_mode` (so `wl_output`, xdg-output description and
  wlr-output-management heads carry it) and to `publish_disabled_heads`.
  The IPC `outputs` entries gain `make`, `model`, `serial` and
  `description`; `tidectl outputs` prints them at the end of each line.
  Unit tests build synthetic EDIDs (no real EDID or serial in the tree),
  including a 2000-iteration pseudo-random block run.
- Preferred mode fallback (`src/backend/native_mode.rs`). The native mode
  is the first kernel `DRM_MODE_TYPE_PREFERRED` mode, else the mode
  matching the EDID's first detailed timing (same size, interlace
  doubling height, refresh within 500 mHz, closest wins). udev's
  `mode_candidates` marks it `preferred` for `pick_default_mode` (KWin's
  EDID native-size guess) and `startup_modes`; `advertised_preferred_mode`
  adds the automatic mode as the last fallback, so heads and `wl_output`
  always flag one preferred mode (a connector without a flagged mode
  used to list none). `DrmScanEvent::Changed` re-reads the EDID timing
  but not the identity: Smithay has no public way to change an `Output`'s
  `PhysicalProperties` after `Output::new`, so a monitor swapped behind a
  KVM or dock without a disconnect keeps the old make, model and serial
  until it is unplugged or disabled and enabled (disabled heads re-read
  the EDID every time). Rebuilding the output when the identity changes
  was left out: it means a modeset and a `wl_output` global teardown
  inside the hotplug handler, which other output work also touches.
  Before EDID 1.4 the first detailed timing only counts as preferred when
  feature bit 0x02 of byte 24 is set, the same rule the kernel uses for
  `DRM_MODE_TYPE_PREFERRED` (1.4 always treats it as preferred).
- Automatic output mode and scale (`src/tide_core/output_defaults.rs`),
  pure functions shared by the DRM backend, output transactions and
  config reload. `pick_default_mode` follows KWin's
  `OutputConfigurationStore::chooseMode` (`src/outputconfigurationstore.cpp`):
  drop generated modes (TideWM makes up none, so DRM passes `false`), the
  native size is the biggest preferred mode, keep modes matching its
  interlacing, a 32:9 native (or no preferred mode) takes the biggest,
  fastest 32:9 mode, else the fastest mode at native size if at least
  50 Hz (skipped on VGA), else the biggest, fastest mode of at least
  50 Hz, else the biggest, fastest mode. Ties keep the first mode, like
  `std::max_element`. KWin's EDID native-size guess is left out because
  TideWM does not parse the EDID. `auto_scale` follows niri's
  `guess_monitor_scale` (`src/utils/scale.rs`, from Mutter's
  `calculate_scale` in `src/backends/meta-monitor.c`): 135 dpi under
  20 inches, 110 dpi from 20, quarter steps from 1 to 4 leaving at least
  800x480 logical pixels. Before snapping, KWin's `chooseScale` clean-ups
  apply to the ideal scale (below 1.20 is 1, within 0.06 of an integer
  snaps to it); the result goes through niri's
  `closest_representable_scale` (N/120). Unknown sizes, sizes under 3 mm
  (KWin) and Mutter's `meta_monitor_has_aspect_as_size` list give 1.
  niri's scale test table is ported as Rust tests, plus mode tests for a
  60 Hz preferred mode beside 144/165/180 Hz, interlacing, sub-50 Hz
  native modes, 32:9, VGA, generated modes and no preferred mode.
- `OutputConfig::scale` is now `Option<f64>` so an unset scale means
  automatic. The udev backend's `create_surface` uses `pick_mode` (config
  `mode`, else `pick_default_mode`) and `auto_scale` from the connector's
  physical size, logs the result (`Output scale`, `automatic`), and now
  tries the connector's preferred mode once more when the automatic mode
  fails to bring up scanout (`create_surface_in_mode`, nothing is
  published before every step succeeds). `wl_output` keeps the
  connector's preferred flag (`connector_preferred_mode`, also refreshed
  on `DrmScanEvent::Changed`) instead of marking the driven mode, and a
  DRM mode switch through an output transaction no longer moves it.
- Output transactions enable a disabled head in `default_head_mode`, now
  the same rule over the advertised list (VGA by connector name), and a
  head enabled without a scale takes its block's scale or `auto_scale`
  for its physical size. Config reload sends a block without `scale` back
  to the automatic scale for the head's target mode instead of 1.0.
  Virtual outputs have no physical size and stay at 1.
- Fixed a `clippy::manual_is_multiple_of` lint in
  `handlers::output_management_test` that failed the clippy gate.
- Window borders are drawn on whole physical pixels. `BorderElement::new`
  (`visual/decoration.rs`) scaled `border.width` by the output scale and
  kept the fraction, so 2 logical px at 1.25 was 2.5 px and the outer
  edge sat exactly on a pixel centre. The border shader's straight edges
  are hard (`rounded_coverage` only antialiases the corners), so that row
  was decided by float error in the interpolated `v_coords` of whichever
  damage quad drew it: one full quad left it out, the ring bands
  `border_damage` hands out on partial redraws (and the shapes the damage
  tracker builds when kitty's commit damage joins them) put it in. A
  terminal updating its text changed the quads every few frames, so the
  edge row blinked and one side read a pixel thicker. The width is now
  rounded with a minimum of one physical pixel, like niri's
  `Tile::update_config` (`src/layout/tile.rs`) applying
  `round_logical_in_physical_max1` (`src/utils/mod.rs`) to the border
  width so `FocusRing::update_render_elements` (`src/layout/focus_ring.rs`)
  only ever sees pixel-aligned edges. `center` placement splits the rounded
  width into whole pixels too. At scale 1 nothing changes.
  `fractional_scale_border_pixels_do_not_depend_on_the_damage_split` draws
  one border at 1.25 with a full quad and with row bands on the software
  renderer and requires the same pixels (282 differing before the fix).
- Dialogs float without rules. TideWM now advertises
  `zxdg_exporter_v2`/`zxdg_importer_v2` and `xdg_wm_dialog_v1` through
  Smithay's `XdgForeignState` and `XdgDialogState`; the glue is the two
  handler impls in `handlers/xdg_shell.rs`. Smithay's
  `zxdg_imported_v2.set_parent_of` writes the imported parent into the
  same `XdgToplevelSurfaceData::parent` that `xdg_toplevel.set_parent`
  uses (after its `is_valid_parent` cycle check, which posts
  `invalid_surface`), so the existing first-map auto-float in
  `map_toplevel` covers portal file choosers. That check now goes through
  `Smallvil::dialog_parent`, which ignores a parent whose surface is no
  longer alive: Smithay keeps a client export alive after its toplevel is
  destroyed, so such an import would otherwise parent to a dead surface.
  Unknown handles get an immediate `destroyed` and revoked exports clear
  the relationship in Smithay. Handle strings are compared, never parsed,
  and the wire format bounds them at one message. An `xdg_dialog_v1`
  modal (`ToplevelDialogHint::Modal`) floats even without a parent.
  `dialog_hint_changed` keeps the trait default: like a late
  `parent_changed`, a hint arriving after map does not re-place a window
  (niri also leaves `parent_changed` to stacking only,
  `src/handlers/xdg_shell.rs`).
- A parented dialog centers over its parent, the KWin rule:
  `Placement::placeOnMainWindow` (`src/placement.cpp`) moves the dialog's
  center onto the main window's frame center and then `keepInArea`, and
  falls back to `placeCentered` when the main window is not on the
  current desktop. `place_initial_floating` (`state/spatial.rs`) passes
  the parent rect as the new `anchor` of `initial_floating_rect`, which
  centers on it (signed, so a dialog larger than its parent still
  centers) and then fits the work area as before. The parent rect is
  `OceanSpace::world_rect` (canvas coordinates) in Ocean and the parent's
  Space geometry in Classic and Scroll (the projected strip position);
  a parent that does not overlap the placement area (another output,
  scrolled off the strip, outside the Ocean camera) keeps output
  centering. niri opens dialogs on the parent's monitor
  (`State::send_initial_configure`, `src/handlers/xdg_shell.rs`) and
  stacks them above the parent (`FloatingSpace::add_tile_at`,
  `src/layout/floating.rs`) but centers them in the working area; sway
  floats them (`wants_floating`, `sway/desktop/xdg_shell.c`) and centers
  on the workspace (`container_floating_resize_and_center`,
  `sway/tree/container.c`). TideWM already followed the parent's output.
- Browser Picture-in-Picture floats by default (`is_picture_in_picture`
  in `handlers/xdg_shell.rs`), mirroring niri's default-config window
  rule (`resources/default-config.kdl`: `app-id=r#"firefox$"#`,
  `title="^Picture-in-Picture$"`, `open-floating true`, no pin) and
  adding Chromium's Linux title "Picture in picture"
  (`IDS_PICTURE_IN_PICTURE_TITLE_TEXT`, `chrome/app/generated_resources.grd`)
  for app ids containing `chromium` or `chrome`. `rule { tile = true }`
  still wins over all of these.
- Test: `handlers::xdg_shell::dialog_float_test` drives the protocols
  over a raw socket in Classic, Scroll and Ocean: an exported parent and
  an importer parenting a second toplevel that maps floating and centered
  over it on its output, Firefox and Chromium Picture-in-Picture, an
  `xdg_dialog_v1` modal, a tile rule winning, a destroyed export, unknown
  and oversized handles, an export of a destroyed toplevel, and a parent
  cycle rejected. The fixture's `window_with` runs client requests before
  the initial commit and allocates the viewport and buffer ids after them.
  `floating_placement_test` now expects the parented dialog centered over
  its tiled parent.

- Welcome card redesign ("D2 Tide chart", owner-approved mockup).
  `visual/welcome.rs` now splits into a pure content model
  (`WelcomeContent`: terminal and launcher rows with `Tool::Found`,
  `OnlyXterm` or `Missing` and a "your key" flag, grouped Windows and
  Workspaces keys such as `Super+H J K L` and `Super+1…0`, installed
  screenshot/volume/brightness tools, an optional `Super+/` line only when
  such a bind exists, the config path and the first installed editor of
  nano, vim, vi), a scale-free layout (`Layout`, a list of rect and text
  ops in logical pixels, built for a full and a compact variant on
  load/reload) and a CPU rasterizer that reuses the existing approach
  (fontdue text, rounded-rect coverage, premultiplied ARGB). Tools come
  from the same detection as the binds: `Config::terminal` and the
  program of the bind that spawns one of `tools::LAUNCHERS`, checked with
  `tools::is_installed`.
- `WelcomeHint::render_element` takes the output scale and rasterizes at
  `scale * fit`, so text is drawn at physical size on fractional scales.
  The whole card shrinks uniformly to fit the output (never clipped);
  below 80% the compact variant without key lists is used instead. Words
  wider than a line (long config paths) break across lines. Buffers are cached per (draw scale, variant), at most four,
  and rebuilt only when the config reloads. Call sites in
  `backend/udev.rs`, `backend/winit.rs` and `capture.rs` pass
  `output.current_scale().fractional_scale()`. The element gets an
  explicit `src` (the whole buffer) and logical `size` (buffer size over
  the output scale); before, a scale-1 buffer was enlarged by the output
  scale, so the old card was blurry and oversized on scaled outputs.
- Simplified from the mockup to keep the code small: no logo watermark
  (it would mean decoding the 1024 px PNG), solid amber outline instead
  of a dashed one, no keycap or code-chip backgrounds, a two-pass fake
  bold because only the regular Adwaita Sans face is bundled, and one
  font for key text instead of a monospace face.
- Short generated config (survey section 5, items 1 and 2).
  `DEFAULT_CONFIG_WAVE` keeps only `include`s, `@mod`, `drag_modifier`,
  `welcome_hint` (its Rust default is `false`) and an `input { touchpad }`
  block; everything else is a commented example under a one or two line
  note per section, with the DOCUMENTATION.md URL at the top, in the spirit
  of Hyprland's generated `example/hyprland.lua` (written by
  `src/config/lua/DefaultConfig.hpp`) and niri's
  `resources/default-config.kdl`, but much shorter. Removed lines that
  restated defaults: `terminal`, `engine`, `reload_toast`, `water_effects`,
  `viscosity`, `depth { enabled = false }`, `gaps`, `layout`, the whole
  `snap { }` block, `repeat_*`, `focus_follows_mouse`, `xwayland { enabled
  path }` and `gpu { render exclude }`. The false claim that scale is
  automatic now reads "Mode, scale and position are set automatically"
  (auto scale and highest refresh land on a sibling branch), and the
  `terminal` note matches `spawn-terminal`. New test
  `generated_config_is_short_and_only_sets_what_differs`. Existing files
  are still written only when missing (`load_with_error`).
- Toolkit environment fallbacks (survey item A9).
  `session_defaults::TOOLKIT_FALLBACKS` adds
  `_JAVA_AWT_WM_NONREPARENTING=1` (labwc `docs/environment`, mango
  `src/main.c` `setup()`, Plasma `startkde/startplasma.cpp`
  `setupWorkarounds()`) and `QT_QPA_PLATFORM=wayland;xcb` (driftwm
  `src/config/mod.rs` `TOOLKIT_DEFAULTS`, Hyprland wiki `environment-variables.md`)
  to the startup defaults. They ride the same `session_env` defaults
  layer as the cursor values: never written to the process environment,
  used only when neither the login environment nor `env { }` has the key,
  and published to systemd/D-Bus by value on standalone sessions. An
  empty `env { }` value removes the key for children. `GDK_BACKEND` is
  deliberately not set (niri `docs/wiki/Important-Software.md`: it breaks
  the screencast portal); `MOZ_ENABLE_WAYLAND` and
  `ELECTRON_OZONE_PLATFORM_HINT` are left out too.
- Touchpad defaults (survey item A5). `TouchpadConfig::tap_to_click()`,
  `tap_and_drag()` and `disable_while_typing()` resolve an unset key to
  `true`, and `input::apply_touchpad_config` always applies them (dwt only
  when `config_dwt_is_available`), so removing an explicit `false` on
  reload also returns to on. libinput's own tap default is off
  (`evdev-mt-touchpad-tap.c`, `tp_tap_default`); the new default matches
  KWin (`src/backends/libinput/device.cpp`, `Device::Device` sets
  `m_tapToClickEnabledByDefault(true)`), GNOME (`org.gnome.desktop.peripherals`
  `tap-to-click`), niri (`resources/default-config.kdl` touchpad `tap`) and
  Hyprland (`src/config/values/ConfigValues.cpp`, `input:touchpad:tap-to-click`
  and `disable_while_typing`). Natural scroll and the other keys stay opt-in.
- Cursor theme and size discovery (survey item A4). New
  `src/session_defaults.rs` reads `$XDG_CONFIG_HOME/gtk-3.0/settings.ini`
  (`[Settings]` `gtk-cursor-theme-name`/`gtk-cursor-theme-size`, 0 ignored)
  and then `kcminputrc` (`[Mouse]` `cursorTheme`/`cursorSize`, `[$e]` key
  suffixes stripped) field by field with a plain INI reader, no new
  dependency. Theme names are bounded to 255 bytes without `/` or control
  characters, sizes to 1..=512. Order follows KWin's
  `Cursor::loadThemeSettings` then `loadThemeFromKConfig`
  (`src/cursor.cpp`: environment first, then `kcminputrc`) with GTK in
  front, as Hyprland's `cursor:sync_gsettings_theme` (`ConfigValues.cpp`)
  follows the GTK theme. Export follows sway's `seat_configure_xcursor`
  (`sway/input/seat.c`): `XCURSOR_SIZE` always (24 when nothing names
  one), `XCURSOR_THEME` only when found.
- The values never enter the process environment. `session_env::ChildEnv`
  gained a `defaults` layer below the process environment, the config and
  runtime values: `lookup` (and so `session_env::get`, which
  `cursor::Theme::load` uses) and `apply_to` fall back to it only when
  nothing else has the key. Removing a key from `env { }` on reload now
  reports the default as a set instead of an unset, so systemd/D-Bus and
  the cursor reload follow it. `apply_startup` takes the defaults as an
  argument; `session_env::active_defaults()` lists the ones children
  actually receive, and the startup export worker publishes them by value
  with one extra `dbus-update-activation-environment --systemd KEY=VALUE`
  call (only when the list is non-empty). An empty `env { }` value for a
  key that has a default removes it for children.
- Shipped keybinds work without editing (survey item A3). The generated
  `keybinds.wave` (`config/defaults.rs`) binds `$mod+D`, the
  `XF86Audio{Raise,Lower}Volume`/`XF86AudioMute`,
  `XF86MonBrightness{Up,Down}`, `Print` and `Shift+Print` keys uncommented,
  each through `wave()`: launcher fuzzel, wofi, rofi, tofi-drun, bemenu-run,
  wmenu-run; volume wpctl then pactl; brightness brightnessctl; `Print`
  runs `grim` and `Shift+Print` runs `grim -g "$(slurp)" - | wl-copy` through
  `sh -c`. Tool choice and key set follow sway's `config.in` (`$term`,
  `$menu`, the "Utilities" section's XF86 and `Print` binds) and niri's
  `resources/default-config.kdl` (terminal, launcher and media binds).
  The launcher bind uses the quoted expression form because a bare `--`
  starts a Wave comment.
- `wave()` (`wave.rs`, now backed by the new `tide_core/tools.rs`) accepts
  candidates with arguments: the whole candidate is checked first, as
  before, then its first word. When no candidate is installed it still
  returns the last one and records its program in a process-wide set;
  `Smallvil::run_action` treats a `NotFound` spawn of a recorded program as
  "tool missing", logs it once at debug level and returns without the
  error toast. Hand-typed programs that fail keep the warning and toast.
- New `spawn-terminal` action (`Action::SpawnTerminal`) runs
  `Config::terminal`, which is the `terminal` key or, when unset or blank,
  `tools::detect_terminal()` (kitty, alacritty, foot, wezterm, ghostty,
  konsole, gnome-terminal, xterm). `RawConfig::default()` and therefore the
  `Ctrl+Alt+Escape` rescue table bind `Super+Return` to it instead of
  `spawn:kitty`; the welcome card finds that bind first. Existing configs
  with `spawn:kitty` binds are unchanged.
- Depth became a background-window screensaver with one sleep stage
  (`WindowDepth` keeps `last_attention` and an `asleep` flag; `tier()` is
  `0`/`1` for `depth-changed`). The old tiers, the cool-wash pixel shader
  (`DepthOverlayElement`), the title-card `DepthSchematic` and its
  `render.gpu.depth_schematics` cache are gone.
  - Rest: `send_window_frames` (`state/session.rs`) skips sleeping windows,
    and `send_depth_sleep_frames` (`state/depth_sleep.rs`) runs from the
    Depth tick (both backends drive it at least once a second) with
    `Window::send_frame(output, time, Some(999ms), |_, _| None)`. This is
    niri's `Niri::send_throttle_frame_callbacks` (`src/niri.rs`, 1 s timer,
    throttle minus 1 ms against aliasing); Smithay's
    `send_frames_surface_tree` (`desktop/wayland/utils.rs`) keeps the shared
    per-surface `SurfaceFrameThrottlingState`, so a client blocked in Mesa's
    `dri2_wl_swap_buffers` throttle or Vulkan WSI FIFO still gets one
    callback a second. `sync_depth_rest` sets or clears
    `xdg_toplevel::State::Suspended` through `with_pending_state` +
    `send_pending_configure` for the deep looks; Smithay 840be4e advertises
    `xdg_wm_base` v7 and filters the state for clients below v6
    (`wayland/shell/xdg/mod.rs`). It runs on every sleep change, from
    `note_depth_attention` and after every settings change. Covering looks
    also call Ebb's `RenderGpuState::trim_surface_cache(surface, false)`
    (`state/ebb_trim.rs`, now `pub(super)`) instead of waiting for Ebb's
    hidden delay.
  - Busy windows (`depth_busy_windows`) count as attention like focus: any
    idle inhibitor of the same client (`idle_inhibitors`), a capture in the
    last 2 s (`queue_capture` stamps `render.windows.depth_captured` for
    every per-window capture, screencast frames included), `fullscreen`, or
    a pid in `MediaActivity::busy_pids`. Each stream chain (pid, then its
    `/proc/<pid>/stat` parents) marks the nearest process that owns a
    window, so a Chromium audio utility process marks the browser.
  - `tide_core/media_activity.rs`: with the `screencast` feature a
    `depth-media-watch` thread opens its own PipeWire core and registry
    (the `pipewire` 0.10 API already used by `screencast/pipewire_thread.rs`),
    tracks `pipewire.sec.pid` on `ObjectType::Client` globals alongside
    binding nodes whose global `media.class` is `Stream/Output/Audio`,
    `Stream/Input/Audio` or `Stream/Input/Video`, and records
    `NodeInfoRef::state() == Running` with both `application.process.id` and
    its client's `pipewire.sec.pid` (handling both `pipewire-pulse` and
    sandboxed Flatpak clients). It sends pid chains over a calloop channel
    only when the running set changes; nothing from `Tide` enters the thread.
    It starts and stops with `depth.enabled` (`sync_media_watch` from the
    tick), never runs in tests, and on a failed connect or a lost daemon logs
    one warning and retries after 30 s. The portal backend's D-Bus caller is
    xdg-desktop-portal, not the sharing app, so the sharing app is found
    as a `Stream/Input/Video` consumer instead of by portal owner. Chromium
    and Android use the same hold-offs: audible pages, WebRTC and capture
    in `WebContentsImpl::CalculatePageVisibilityState` and Chrome's timer
    throttling rules; Android's `mediaPlayback`, `microphone`, `camera`,
    `phoneCall` and `mediaProjection` foreground services.
  - Wake: `depth_wake_on_click` in the `PointerButton` press branch of
    `input.rs` inserts the button into `suppressed_pointer_buttons` (the
    pick flow's pattern), focuses the window, refreshes pointer focus and
    returns, so neither press nor release reaches the client.
    `depth_blocks_pointer` in `refresh_pointer_focus` and
    `send_pointer_motion` (`state/focus.rs`) withholds pointer enter, motion
    and scroll from sleeping windows under `wake = click` (sending
    `wl_pointer.leave` when a hovered window falls asleep).
    `focus_follows_mouse` asks `depth_pointer_over`: under `wake = click` it
    leaves sleeping windows unfocused, under `wake = hover` it wakes them
    even with focus-follows-mouse off. Keyboard focus still goes through
    `reconcile_keyboard_focus` -> `note_depth_attention`.
  - Looks: `depth::cover_fill` draws the window's own rounded shape with
    the existing border program (an `Inside` border wide enough to leave no
    hole, so path, `radius_offset` and antialiasing match the border).
    `dim` and `last-frame` use a 0.45 black wash; `color` uses `color` or,
    unset, the inactive border gradient. `desaturate` adds a `u_saturation`
    uniform to the rounded-surface texture shader
    (`RoundedSurfaceElement::with_saturation`). `image` reuses
    `DepthBackground` and clips its `DepthImageElement` with the same
    rounded-surface program (`clipped`). `append_windows` now draws a
    sleeping window's look between its border and surface, and a covered
    window keeps its border and shadow.
  - Config: `enabled`, `after` (`sink_after_ms`, `delay_ms`), `wake`,
    `look`, `color` (`schematic_color`), `image` (`background`), plus
    `fit` (`background_fit`). Unset `look` with an image is `image`, so old
    `background` blocks keep their artwork. `show_title`, the tier keys and
    the wash/border/urgent colors are ignored with one warning. `set-depth`
    takes `look`, `wake`, `color`, `image`/`background`, `fit`,
    `sink_after_ms`/`after_ms`; `tidectl depth set` gained `--look`,
    `--wake`, `--color`, `--image`, `--after-ms`. The `depth` query adds
    `wake`, `look`, `look_set`, `color`, `asleep` and `media_streams`.
  - Tests: `handlers/depth_sleep_test.rs` drives a raw xdg_wm_base v6
    client (`Fixture::with_window_xdg`): sleeping sets `suspended`,
    rendering sends no callback, the tick trickles exactly one per second,
    hovering a sleeping window delivers no `wl_pointer.enter`/`motion` and
    does not focus it, the waking click delivers no `wl_pointer.button` and
    clears `suspended`, keyboard focus wakes and clears `suspended`,
    `wake = hover` wakes on motion, `rule { depth = false }` keeps a window
    awake, light (`dim`) vs deep (`last-frame`) looks gate `suspended`, and
    an idle inhibitor, a capture, fullscreen and an injected audio stream
    each keep the window awake. Config tests parse the new keys and an old
    tiered block.
- `wlr-output-management` now enumerates modes and switches modes and
  enabled state transactionally. Heads come from
  `Smallvil::output_head_states` (`state/output_heads.rs`): mapped outputs
  plus connected connectors without a scanout surface, which the udev
  backend publishes with `set_disabled_heads` (config `enabled = false`
  connectors are now listed instead of skipped). Each DRM output stores
  its connector's modes in user data (`set_output_modes`, built by
  `head_modes`: kernel order, duplicates by size and millihertz
  collapsed, one preferred, at most 256); `DrmScanEvent::Changed`
  refreshes it. Outputs without a list (winit, virtual) advertise their
  current mode. The handler diffs snapshots per manager the way niri's
  `OutputManagementManagerState::notify_changes`
  (`src/protocols/output_management.rs`) does: new modes are introduced,
  dropped ones get `zwlr_output_mode_v1.finished`, and `done` only
  follows a real change. Head objects carry a `HeadId` that is fresh for
  every appearance and configurations are keyed by it, so a kept
  configuration never pins an `Output`, and one that names a vanished
  head replies `cancelled`.
- The transaction lives in `state/output_config.rs` and follows sway's
  `apply_resolved_output_configs` (`sway/config/output.c`, called from
  `output_manager_apply` in `sway/desktop/output.c`): resolve the full
  desired state of every head, validate it (mode offered, virtual mode
  caps through `virtual_mode`, `logical_output_size`,
  `validate_desktop_layout`, `checked_output_delta`, a visible monitor
  stays on, which niri's `Request::Apply` also enforces), stop there for
  `test`, then commit backend steps (modes, enables, disables) before
  the logical layout (`apply_output_changes`, sway's
  `finalize_output_config` pass). sway gets atomicity from one
  `wlr_backend_commit`; Smithay has one `DrmCompositor` per CRTC, so each
  completed backend step records an undo entry that is replayed in
  reverse when a later step fails, and the client gets `failed`. Head
  events are batched so a client sees `succeeded` first and then one
  `done`, and never a half-applied state.
- `OutputBackend` (udev: `backend/udev_output_control.rs`) does the DRM
  side. Mode switches use `DrmCompositor::use_mode`, which runs an
  atomic `TEST_ONLY` modeset and leaves the real one to the next frame,
  as niri's `Tty::on_output_config_changed` (`src/backend/tty.rs`) does.
  Enabling goes through `create_surface` plus the new
  `Smallvil::connect_output` (shared with hotplug), and disabling through
  `disconnect_output` and dropping the surface, which clears the CRTC,
  like niri's `connector_connected`/`connector_disconnected` reuse. `test`
  on DRM checks the mode against the connector's list and the session
  state without touching the CRTC.
- Config reload builds the same transaction from `output { }` blocks, so
  `mode` and `enabled` now apply live instead of producing a
  restart notice. A current mode that already satisfies `mode` is kept.
- Test: `handlers::output_management_test` drives the protocol over a
  raw socket against a fake DRM backend and a config virtual output:
  mode enumeration with current and preferred, `test` changing nothing,
  stale serial and unplugged head cancelling, a kernel-rejected mode
  rolling an earlier modeset back, a combined mode switch, virtual
  resize, enable and disable, and the virtual edge cap and last-monitor
  checks. Mode list building and matching have unit tests in
  `state/output_heads.rs`.
- Pinned one X11 UI scale, the largest output scale, by default
  (`src/xwayland_settings.rs`, `src/xwayland_settings/{helper,values}.rs`;
  `xwayland { pin_x11_scale = true }`). xwayland-satellite 0.8.3 publishes the
  smallest output scale (`src/server/mod.rs` global scale, then
  `src/xstate/settings.rs` `XState::update_global_scale`), so DPI-aware X11
  apps drew at 1x on a 1.0 plus 1.25 desk. The maximum follows KWin
  (`src/workspace.cpp` `Workspace::updateXwaylandScale`) and Plasma's
  `Xft.dpi = 96 * scale` (`startkde/kded-x11/configurator/configurator.cpp`
  `Configurator::sync`, plasma-workspace). Hyprland's
  `xwayland:force_zero_scaling` (`src/desktop/view/window/X11Backend.cpp`
  `CX11Backend::surfaceScale`) gives the same native-pixel windows satellite
  does and publishes no DPI, which is the gap this closes.
  - `Smallvil::sync_x11_settings` runs after every loop dispatch: it takes
    the max `fractional_scale()` of the mapped outputs (none keeps the last
    value), starts a helper child on satellite's display when satellite runs
    and the option is on, and writes a new scale line to its stdin only when
    the resulting DPI values change. It stops the helper (closes stdin) when
    the option goes off or satellite's pid or display changes, and SIGCHLD
    restarts a helper that lost its connection (3 times per satellite). An X
    error (exit 3) disables it for that satellite with one warning. DISPLAY
    comes from `Smallvil::xwayland_display` through `child_command`, never
    the process environment.
  - The helper is TideWM re-executed with `--x11-settings-helper`, like the
    overlay observer, and reuses its `connect_with_retry`, its 500 ms wait for
    an Xwayland reset, and the PDEATHSIG hook (now
    `x11_overlay::die_with_parent`, no new `unsafe`). Selection takeover
    follows xsettingsd: a 1x1 override-redirect window, a `_NET_WM_NAME`
    change for a server timestamp (`settings_manager.cc`
    `SettingsManager::CreateWindow`), then `GrabServer`, `SetSelectionOwner`
    on `_XSETTINGS_S<screen>`, `UngrabServer`, an owner check and a `MANAGER`
    client message on the root (`SettingsManager::ManageScreen`). It skips
    xsettingsd's wait for the old owner's `DestroyNotify` because satellite
    never destroys its settings window; satellite reacquires the selection
    only on `SelectionClientClose` or `SelectionWindowDestroy` (its
    `src/xstate/selection.rs` XFixes `SelectionNotify` arm), so closing the
    helper's connection hands XSETTINGS back. A later `SelectionClear` means
    another manager took over and the helper leaves XSETTINGS alone.
  - Values match satellite's `Settings::set_scale`: `Xft/DPI` =
    round(scale * 96 * 1024), `Gdk/WindowScalingFactor` = integer part (at
    least 1 for scales below 1), `Gdk/UnscaledDPI` = `Xft/DPI` divided by it,
    and `Xft.dpi` = round(`Xft/DPI` / 1024). The property is encoded LSBFirst
    in the XSETTINGS 0.5 layout (satellite `Settings::as_data`, xsettingsd
    `Setting::Write`), sorted by name, and a setting keeps its last-change
    serial when its value did not change (xsettingsd
    `Setting::UpdateSerial`).
  - `Xft.dpi` lives in the root `RESOURCE_MANAGER`. The rewrite is
    satellite's `update_xft_dpi_resource` (`src/xstate/xresources.rs`) as a
    pure function, keeping other lines; satellite sets no `Xcursor.size`, so
    neither does TideWM. The helper selects `PropertyChange` on the root and
    writes its value back whenever the database holds another `Xft.dpi`,
    remembering that value and restoring it on a clean stop. A `stopping`
    flag keeps the root `PropertyNotify` of the restore from being answered
    with one more reassert.
  - Tests: XSETTINGS byte layout and serials, scale values against
    satellite's, `RESOURCE_MANAGER` replace, add, collapse and remove, max
    resolution, helper scale-line parsing, config toggle. Nested (release
    build, copied config, satellite on its own display): `Xft.dpi` 120 and
    the TideWM-owned `_XSETTINGS_S0` holding `Xft/DPI` 122880,
    `Gdk/WindowScalingFactor` 1, `Gdk/UnscaledDPI` 122880 at output scale
    1.25; an outside rewrite to 96 was reasserted to 120 with the other
    resource line kept; `pin_x11_scale = false` on hot reload handed
    XSETTINGS back to satellite (its pre-surface value: 196608, the rounded
    up integer `wl_output.scale` 2).

- Added a native DRM atomic async page-flip fast path (`src/backend/async_flip.rs`)
  beside Smithay's `DrmCompositor`. After a synchronous fullscreen direct-scanout
  frame establishes the primary plane configuration, matching subsequent frames
  from the same client export their `wl_buffer` through a bounded cache backed
  by `GbmFramebufferExporter` (`use_opaque = true`, matched to the selected
  render node) and submit a minimal `FB_ID`-only `AtomicModeReq` with
  `NONBLOCK | PAGE_FLIP_EVENT | PAGE_FLIP_ASYNC`.
- Kept scanned-out client `Buffer` wrappers (and explicit-sync release points)
  alive across async VBlanks and across handoff back to `DrmCompositor` until
  the next synchronous VBlank completes; `DrmCompositor::reset_state()` runs on
  exit so reused client buffers are never skipped. Permanent DRM rejections
  latch per `(surface, geometry, vrr)` state and fall back cleanly to vsync
  without per-frame retry loops; VRR remains as configured.
- Added global `allow_tearing` (default `false`), per-output
  `output { allow_tearing = true|false }`, and per-app
  `rule { allow_tearing = true|false|force }` config options wired to
  `wp_tearing_control_v1`. Added `async_flip` and `async_flip_failed` counters
  to `tidectl perf`.
- Split the armed `ArmedCursor` comparison (`classify_cursor_change`) into
  position-only moves (same element id, commit and size) and image, commit,
  size or visibility changes. Exits from an armed async scanout are counted
  per output as `async_exit_cursor_moved`, `async_exit_cursor_image` and
  `async_exit_other` in `native_render` and printed by `tidectl perf`.
- Position-only cursor changes keep async flips: with no TideWM async flip
  pending, `try_async_flip` moves the cursor plane through drm-rs
  `ControlDevice::move_cursor` on the `DrmSurface` (legacy
  `DRM_IOCTL_MODE_CURSOR` with `DRM_MODE_CURSOR_MOVE`, scoped
  `#[allow(deprecated)]`), then submits the usual `FB_ID`-only async commit.
  The kernel rejects `CRTC_X`/`CRTC_Y` in async commits on every version, and
  the move ioctl reuses the plane's current FB and size. The location mirrors
  Smithay's `cursor_plane_location` and is only computed for
  `Transform::Normal` outputs. The fast path requires exactly one cursor plane
  on the CRTC (the ioctl acts on `crtc->cursor`), and once per armed session
  `GETPLANE` must show that plane lit on this CRTC. With no new client buffer
  the move still happens and the frame is skipped like an empty frame
  (`AsyncFlipOutcome::CursorOnly`). Every move attempt sets
  `needs_compositor_reset`, so the handoff runs `DrmCompositor::reset_state()`
  and the next synchronous frame fully recommits its own cursor position. Any
  failure falls back to the synchronous frame. New `native_render` counters:
  `cursor_move`, `cursor_move_failed` and `cursor_move_ioctl`
  (`samples`/`total_ns`/`max_ns`). New global `async_cursor_move` (default
  `true`) turns the fast path off. Not runnable in tests or nested; the
  NVIDIA ioctl blocks while a primary flip is pending, which the
  no-pending-flip rule avoids, and whether NVIDIA latches the move at vblank
  is unconfirmed.
- Fixed lost wheel steps in Chromium-based X11 clients (Steam, Electron) in
  every engine. `refresh_pointer_focus` re-sent the client's unchanged
  position as an absolute-only `wl_pointer.motion` frame before wheel and
  button events (Scroll after any real motion, Ocean on every event) and on
  retiles. Xwayland posts such a frame on its `xwayland-pointer` device but
  wheel steps and relative-motion frames on `xwayland-relative-pointer`, so
  each repeat cost an `XI_DeviceChanged` slave switch, and Chromium drops the
  next smooth-scroll delta after one. A native XI2 probe saw 99 of 264 steps
  (35% on DP-4, 43% on HDMI-A-2) arrive with a zero scroll delta, every one
  right after such a repeat. Pointer motion that carries a focus now goes
  through `send_pointer_motion`, which records the surface, surface-local
  position and camera scale the client heard (niri's `pointer_contents`);
  the refresh skips when Smithay's focus is still that surface and nothing
  changed. Grabs record nothing and tablet motion clears the record. This
  replaces the Scroll-only `scroll_refresh_sent` cache from `0.91.29`, which
  real motion reset instead of updating. Regression tests:
  `handlers::pointer_wheel_test` (Scroll, Classic, Ocean); the shared
  real-protocol fixture moved to `handlers/pointer_fixture.rs`.
- Enabled Smithay's `renderer_pixman` feature (as niri does) so the DRM
  cursor plane works on fractional-scale outputs. Without it,
  `DrmCompositor::try_assign_cursor_plane` only takes the
  `copy_element_to_cursor_bo` fast path, which refuses any element whose
  `src` size differs from its physical size; at scale 1.25 every cursor is
  scaled, so the cursor was composited into the primary plane on every
  frame. Native `aa2b5b4`: HDMI-A-2 (1.25x) `cursor_plane` 0 of 40,894
  frames vs DP-4 (1x) 25,362, and Dota's fullscreen frames reported
  `fullscreen_element_above: cursor` on 10,332 of 11,574, which blocked direct
  scanout and async flips. The pixman fallback resamples shm and memory
  cursors (xcursor themes, client cursor surfaces) into the cursor buffer.
  New build and runtime dependency: `pixman-1` (system library, already
  required by Xwayland); CI, `README.md`, `TECHNICAL_REPORT.md` and the Arch,
  Gentoo and Nix packages list it.
- Each output frame now builds its window scene (`render_placements`) once.
  `take_presentation_feedback`, `send_native_dmabuf_feedback` and
  `send_window_frames` take the backend's frame list instead of rebuilding
  it, so a native frame goes from 4 builds to 1 (sync and async-flip paths)
  and a nested frame from 3 to 1. Nothing between the build and those
  consumers moves a window, and frame callbacks now match the windows the
  frame actually drew. Nested frames that apply a queued workspace switch
  after drawing still rebuild for frame callbacks, as do virtual outputs.
  The presentation visited set reuses one allocation across frames, and the
  per-window `outputs_for_element` list is built only when Smithay has to
  choose between two outputs. A test counts the builds per frame in Classic,
  Scroll and Ocean. No visible change.
- Moved `smithay` and `smithay-drm-extras` from upstream `6b37edc0` to
  `840be4e6` (36 commits). `Cargo.lock` only changes the two Smithay source
  revisions. Upstream `62ec78db` raises Smithay's MSRV to Rust 1.88, which
  mlua 0.12 already required, so `rust-version` is now `1.88` (also
  `CONTRIBUTING.md`, `TECHNICAL_REPORT.md` and the Gentoo ebuild comment).
  The higher MSRV enables clippy's `manual_is_multiple_of` and
  `chunks_exact_to_as_chunks` lints; their sites now use `is_multiple_of` and
  `as_chunks`.
- Implemented the new mandatory `XdgDecorationHandler::decoration_destroyed`
  (upstream `d0c12bc2`, which also advertises xdg-decoration v2) as a no-op:
  Smithay resets the toplevel's mode to `None` once the destroy is committed,
  and a later decoration object reaches `new_decoration`, which advertises
  server-side again. A decoration object replaced before the destroy is
  committed keeps its state and no longer calls `new_decoration`.
- Upstream `f581531d` samples y-inverted GLES textures at `v -> 1 - v`
  instead of `-v`. `surface_input_to_geometry` now inverts with the same
  matrix, so the rounded-corner and window-animation masks stay aligned on
  y-inverted client buffers.
- Other upstream changes need no code change: the input grab mutex split
  (`4d80d1c5`, `PointerInnerHandle::current_pressed` now returns a `Vec`),
  `UnderlyingStorage::SolidColor` (`SolidColorRenderElement` now reports it,
  so a full-output opaque solid element can become the DRM primary plane
  clear color), `Output::create_global_with_filter`, and the XWM withdraw and
  unmap fixes (TideWM does not enable Smithay's `xwayland` feature).
- Added the `pick-color` IPC request and `tidectl pick-color`. It reuses the
  `pick-window` flow: `WindowPick` gained a `PickKind`, and the state API is
  now `begin_pick`/`pick_waiting`/`answer_pick`/`cancel_pick`/`finish_pick`
  (cancel answers `null` for a color pick, the error for a window pick). A
  left click resolves the output under the pointer and maps the logical
  position to an upright physical pixel with `color_pick::output_pixel`
  (floor of position times fractional scale, bounded by the transformed mode
  size), then queues an ordinary `PendingCapture` with a 1x1 `region`, no
  cursor and the new `CaptureCompletion::ColorPick`, which owns the IPC
  stream. Both backends drain it through `render_pending_captures`; the
  output still renders in full, but `color_pick::read_sample` reads back only
  that pixel with `copy_framebuffer`. `fail` answers an error and
  `output_unavailable` answers `null`, so every capture outcome replies. A
  `block_capture` window under the pointer (`window_under`) or a blocked
  layer covering it answers opaque black without rendering; the readback
  also honors the capture's layer exclusion rects. Tests:
  `color_pick::tests` (scale 1.25, quarter-turn transforms),
  `handlers::pick_color_test` (real-protocol click is consumed, queues the
  right pixel, cancel, orphaned output, block rule), tidectl parsing and
  output, and IPC parsing.
- Wave: `serialize_value` (reached through `_vardef`/`_leaf`, also from the
  session VM that `tidectl eval` uses) recursed without a limit, so a
  self-referencing table overflowed the compositor's stack. It now stops at
  64 levels (`MAX_VALUE_DEPTH`), which also ends cycles. Every config Lua
  state comes from `new_lua`, which wraps `load`/`loadfile`/`dofile` to text
  mode and removes `string.dump`: Lua 5.4 does not verify bytecode, so a
  crafted chunk could corrupt memory. Found by an external audit, verified
  against the code.
- `remove_layer_output` now also drops the departing layer's shader
  assignment, `custom_shader_instances` entry and bypass mark. A layer client
  that ignored `closed` kept one of the 128 global shader slots until it
  destroyed its surface. Covered at the end of the wallpaper layer test.
- Font paths from config are read like shader files: opened `O_NONBLOCK`,
  regular files only, at most `MAX_FONT_BYTES`. A FIFO used to block the main
  thread and `/dev/zero` read until memory ran out. Virtual outputs share one
  `virtual_mode` check on creation and on config reload; a reload used to skip
  the edge and refresh limits (refresh `as i32` could go negative) and now
  keeps the running mode with a warning.
- Window captures (screencopy, toplevel export, window screencasts) refuse
  windows whose capture would exceed 16384 pixels per edge
  (`window_capture_size`). A client can inflate its own bounding box, and
  `w * 4` / `w * h * 4` wrapped in release and panicked in debug. The PipeWire
  buffer sizes are computed in `u64` and saturate.
- `migrate_classic_to_ocean` ignored `swallowed`: the hidden parent was
  later restored into a Classic tree Ocean does not render, and the Ocean to
  Classic migration could overwrite that tree. Entering Ocean now calls
  `release_swallowed_windows`, which reattaches every parent beside its child
  (the bookkeeping half of `restore_swallowed`, split out without the retile
  and focus hand-back), like the depth deck recall right above it. Test:
  `swallowed_parent_survives_the_ocean_round_trip`.
- `wlr-output-management` head, mode and configuration-head objects and
  `wlr-output-power-management` controls hold a `WeakOutput` and upgrade it
  on use. A client that kept those objects after `finished`/`failed` pinned
  one disconnected `Output` per hotplug until it disconnected. No protocol
  test exists for these handlers yet; behavior for live outputs is unchanged.
- `tidectl` honors a trailing `--json`/`-j` on read-only queries (`QUERIES` in
  `src/bin/tidectl.rs`). Fixed-shape queries ignored extra arguments, so
  `tidectl outputs --json` silently printed the formatted view although
  `DOCUMENTATION.md` promised JSON on any query. Only the last argument is
  taken and only for queries, so actions, `spawn` and `batch` keep their own
  trailing words (`tidectl spawn make -j`). Added the `diagnostics` CLI query
  for the existing IPC request; extra arguments are rejected.
- xwayland-satellite (0.8.3 and upstream `main`) copies a surface's
  `wp_fractional_scale` preferred scale onto the pointer on `wl_pointer.enter`
  (`src/server/event.rs`, `cmd.insert(target, (*scale,))`) and multiplies every
  later motion by that copy; a later `preferred_scale` only updates the surface.
  TideWM first sent new windows the first physical output's scale and the real
  one after mapping, so an X11 window entered in between (a fullscreen game
  mapping under the pointer) got coordinates scaled by 1.0 on a 1.25 output.
  `PointerContents` is now a struct that also records the preferred scale and
  Smithay's enter serial; `send_pointer_motion` sends a leave first when the
  focused surface's preferred scale changed since it was entered, and
  `set_window_fractional_scale` queues a pointer refresh when it changes a
  scale. `new_fractional_scale` guesses `primary_output()` (where first-map
  places windows) before the first physical output. A record whose enter serial
  no longer matches (a grab restoring focus with its own enter) is not trusted.
  Test: `handlers::pointer_scale_test` (Classic, Scroll), red against the old
  code.
- The re-enter above did not fix Dota 2 natively, while a windowed and
  fullscreen toggle always did. TideWM now gives the pointer one fresh enter
  in the same moments. `PointerContents` records the window's size and
  committed fullscreen/maximized state (`pointer_toplevel`, only for a
  surface whose client bound `wp_fractional_scale`), and `send_pointer_motion`
  leaves first when either differs from the enter. The root commit hook
  (`queue_pointer_reenter_on_toplevel_change` in `handlers/compositor.rs`)
  queues one pointer refresh when the toplevel under the pointer commits such
  a change, and never while a grab or a pointer lock is active. Smithay keeps
  whether a client bound `wp_fractional_scale` private and placement pre-fills
  a preferred scale on every window, so `new_fractional_scale` now marks the
  surface (`FractionalScaleBound`) and `preferred_fractional_scale` reads
  `None` until then: the first scale counts as a change, and a pointer already
  on that root is refreshed. The shape follows niri's `refresh_pointer_contents`
  and `maybe_update_pointer_focus` (`src/niri.rs`): re-resolve after a layout
  change, skip when the recorded contents still match. Ordinary wheel,
  button and retile steps send nothing extra (`handlers::pointer_wheel_test`).
  Tests: `handlers::pointer_scale_test` `*_fullscreen_reenters_*` and
  `*_first_scale_reenters_*` (Classic, Scroll), red against the old code.
- `DISPLAY` (from `xwayland::setup`) and `TIDEWM_SOCKET` (from `ipc::init`)
  are no longer written with `set_var` after helper threads exist, and the
  SIGCHLD handler no longer calls `remove_var("DISPLAY")` when
  xwayland-satellite exits. Both now live in the `session_env` child overlay
  (`set_runtime`, `clear_runtime`) and reach every child through
  `child_command`'s `apply_to`; a cleared value is removed from the child so
  a nested session never falls back to the host's `DISPLAY`. Precedence
  follows niri's `spawn_sync` (src/utils/spawning.rs, `CHILD_DISPLAY` then
  `CHILD_ENV`): the current `env { }` config wins, then these runtime
  values, then restored baselines and the process environment. TideWM's own
  readers go through `session_env::get`. Tests:
  `runtime_values_reach_children_without_touching_the_process`,
  `runtime_values_sit_between_the_config_and_the_process`.
- `Layouts::insert_migrated_tree` removed and unindexed any tree already at
  the target `(output, workspace)` during Ocean to Classic migration, so
  those windows stayed alive with no engine tracking them. It now skips to
  the next workspace number on that output without windows and returns the
  number it used; `migrate_ocean_to_classic` continues its per-output
  counter from there, so reef slots, floater placement and the active
  workspace follow the real number. This mirrors niri's
  `Layout::remove_output`, which hands a removed output's workspaces to
  `Monitor::append_workspaces` after the existing ones instead of merging
  (src/layout/mod.rs). Test:
  `ocean_reefs_never_overwrite_an_occupied_classic_workspace`.
- Native idle outputs no longer render a second empty frame for every redraw
  request. After `FrameError::EmptyFrame`, `schedule_empty_frame_retry` arms
  an estimated-VBlank timer that paces the CRTC; when it fired it called
  `render_surface` even if nothing had been queued while it waited, so each
  idle request cost two empty frames per output it named. The timer now
  renders only when the surface is dirty (damage requested meanwhile, or an
  animation left running by the previous frame) and otherwise lets the
  output go idle (`estimated_vblank_renders`). This follows niri's
  `RedrawState` machine: `Niri::on_estimated_vblank_timer` (`src/niri.rs`)
  moves `WaitingForEstimatedVBlank` to `Idle` and redraws only from
  `WaitingForEstimatedVBlankAndQueued` or with unfinished animations.
  TideWM's VBlank path already rendered only when dirty, matching niri's
  `Tty::on_vblank` (`src/backend/tty.rs`). New `native_render` counter
  `estimated_vblank_idle` counts the timers that went idle. Nested idle
  measurement (release, no damage, effects off, clients `SIGSTOP`ped, Classic
  and a copy of the daily Scroll config, including a live reload from effects
  on) showed zero redraw requests from shared state, so the residual native
  wakeup source is udev-only and still needs a native trace. Regression tests:
  `idle_estimated_vblank_does_not_render_another_empty_frame` (udev) and
  `handlers::idle_redraw_test` (an idle mapped window in Classic, Scroll and
  Ocean gets no redraw request or active animation from four maintenance
  ticks).
- Ebb sample cost, measured nested (release, NVIDIA winit, three kitty with
  the blur shader plus dolphin, 26 samples): `/proc/self/smaps_rollup` took a
  median 1,373 µs (max 3,909) of a 1,498 µs sample (max 4,097); every other
  step was under 70 µs. Each light or deep pass read the rollup again (median
  1,416 µs, 19 passes), and both reads also read `/proc/self/status` for a
  thread count Ebb drops. Ebb now reads PSS through
  `ebb::probe::read_self_pss_bytes` (rollup only), and `ebb_maintain` reads it
  only when `ram_cap` is set, the one gate that uses it (`caps_allow_trim`
  ignores PSS without it; `caps_ignore_pss_without_a_ram_cap` checks that).
  htop does the same: `LinuxProcessTable_readSmapsFile` in
  `linux/LinuxProcessTable.c` opens `smaps_rollup` only when a PSS column is
  shown. Sample data is unchanged.
- The rollup walk is the sample's real cost, so it now runs off the main loop.
  `ebb::probe::Probe` owns one idle thread (`tidewm-ebb-probe`) that blocks on
  an `mpsc` request, reads PSS and the `/proc/self/fd` count (`probe::read`,
  the same calls the inline path makes; `/proc/self` names the whole process
  from any thread) and posts a plain `KernelReading` through a calloop
  channel, the pattern of niri's config watcher (`src/utils/watcher.rs`,
  `Watcher::new`). `ebb_tick` does the main-loop half (texture estimate,
  meminfo, PSI, leftovers, hidden clocks, activity) at tick time, parks the
  sample in `Ebb::pending` and returns; the channel callback fills the two
  fields and runs `ebb_record_sample` (caps, history, findings). No new sample
  starts while one is pending. `main.rs` starts the probe after backend init;
  test fixtures and a failed spawn keep the inline path, which a send failure
  also falls back to. `cost_us` and the `sample-cost` finding keep their
  2 ms threshold and now measure main-loop time only. Stats gain
  `kernel_reads { thread, last_cost_us }`. Nested, same setup, 22 samples:
  main-loop cost median 58 µs (max 110) against 1,498 µs (max 4,097); the
  worker's read took a median 1,124 µs (max 2,014). The thread adds one idle
  stack to PSS. Tests: `worker_answers_each_request_on_the_loop_thread`,
  `ebb_worker_reads_finish_the_sample_on_the_event_loop`.
- Renamed the compositor state type `Smallvil` (left from Smithay's smallvil
  example) to `Tide` across the code and docs. Mechanical rename, no behavior
  change.
- Review fixes: the pointer re-enter after a scale, size or fullscreen change
  now only applies to xwayland-satellite's surfaces (`is_xwayland_surface`);
  native Wayland apps got a needless leave/enter (cursor flash, closed
  tooltips). The X11 settings helper counts failed starts, failed writes and
  unexpected exits against its restart cap with a 3 s backoff instead of
  respawning every loop tick, and only remembers satellite's own Xft.dpi. The
  welcome card centers with the rotated output size. An empty `env { }` value
  unsets the variable for systemd/D-Bus instead of exporting it empty. Ebb
  falls back to inline reads when its probe thread's channel closes.
- Hex colour parsers (`decode_hex_rgb`, `decode_hex_rgba` and Wave
  `ColorValue::from_hex`) now require every byte to be an ASCII hex digit
  before slicing by byte offset. A multi-byte character used to land the
  slice off a char boundary and panic, and a leading `+` was accepted by
  `u8::from_str_radix`, so `+f+f+f` parsed as a colour. Parsers are total
  over any `&str`. Tests:
  `hex_color_parsers_reject_non_ascii_and_signs_without_panicking` and
  `color_value_from_hex_rejects_non_ascii_and_signs`.
- `exclusive_layer` scans only `Layer::Overlay` and `Layer::Top`.
  wlr-layer-shell reserves exclusive keyboard interactivity for those two
  layers; niri only gives Bottom and Background exclusive focus when no
  window exists, which TideWM does not need yet. Test:
  `background_exclusive_layer_never_blocks_window_focus` (a background
  exclusive layer leaves `exclusive_layer()` empty and a window keeps
  focus, an overlay one still takes it).
- An xdg-toplevel `set_fullscreen` before first map used to pre-empt the
  real fullscreen owner and insert a `FullscreenEntry` for the unmapped
  surface (which also drove VRR on-demand). `do_fullscreen_request` now
  records the chosen output in `Tide::pending_fullscreen` and sends the
  initial configure without touching other windows; `map_toplevel`
  consumes it and replays the request through the post-map path, so the
  eviction moves to map time, as in niri (`wants_fullscreen` on the
  unmapped entry). The pre-emption block moved unchanged into
  `preempt_fullscreen_owner`. The entry is dropped on destroy, unmap and
  unfullscreen. Test:
  `unmapped_fullscreen_request_defers_eviction_until_map` covers the
  pre-map request, a never-mapped client and the hand-over at map.
- `WlrForeignToplevelHandle::init_instance` replays `last_sent_state` (via
  `replay_state`) instead of an empty `state` array, because `send_state`
  skips a send when the flags equal `last_sent_state` and a late binder
  would never get the real state. A brand-new toplevel has no
  `last_sent_state` and still starts empty. Test:
  `replay_state_returns_last_broadcast_or_empty`.
- The media watcher's PipeWire core `error` callback ignored `id` and
  `res`, so a routine per-object error (for example `-ENOENT` from a
  registry bind racing a vanished node) tore the watcher down and cleared
  `media.chains` until the 30 s retry. Only a broken pipe on the core
  object (`is_fatal_core_error`: id `PW_ID_CORE`, `-EPIPE`, the test niri
  uses in `screencasting/pw_utils.rs`) marks the connection lost.
  `channel::Event::Closed` from a dead watcher thread now counts as
  `Message::Unavailable`. Test:
  `fatal_core_error_matches_only_core_epipe`.
- Depth's `Suspended` state is now cleared in the cases that kept it:
  `reload_config` runs `refresh_depth_after_settings` whenever
  `config.depth` changed (a reload with an unchanged disk diff after a
  live `depth set` override skipped it), `reattach_swallowed` and
  `map_toplevel` call `sync_depth_rest` after inserting the fresh
  `WindowDepth`, and `unmap_toplevel` also unsets `Suspended` in the
  pending state. Smithay already resets the pending state on unmap, so
  that last line is a guard and its remap test is a regression check only.
  Tests: `depth_reload_after_live_override_clears_suspended` (red without
  the reload refresh), `depth_unmap_remap_clears_suspended`.
- Lock and modal gating batch. `XdgShellHandler::grab` dismisses the popup
  while `session_lock` is not `Unlocked` (niri `handlers/xdg_shell.rs`
  does the same); the Ocean modifier-wheel zoom and the Scroll stack wheel
  require `Unlocked` like the swipe and pinch paths; `focus_follows_mouse`
  returns early when locked; `TouchDown`, `TouchMotion`, `TouchUp` and
  `TabletToolTip` return early while the screencast picker or minimap peek
  is open, mirroring `PointerButton`; `lock_session` calls `cancel_pick`
  and ends a live `CompositorGesture::Scroll` (`finish_scroll_gesture`
  cancelled) or swim swipe (`run_swim_release(true)`). IPC and protocol
  actions under lock (S-I6) are left for the owner. Tests:
  `locked_session_dismisses_layer_popup_grab` (with an unlocked control),
  `ocean_modifier_wheel_zoom_is_gated_by_session_lock`,
  `focus_follows_mouse_and_hover_wake_are_gated_by_session_lock`,
  `touch_down_is_blocked_while_screencast_picker_is_open`, the lock step
  in `pick_window_answers_the_next_click_and_never_outlives_its_client`,
  `lock_session_cancels_active_scroll_gesture`. The test input backend
  gained key, touch-down and swipe events in `pointer_fixture.rs`.
- Welcome card: `draw_scale_for_output` clamps the output scale to 0.1..16
  (non-finite falls back to 1) and `rasterize` checks `w * h * 4` with
  `checked_mul` against a 64 MiB cap (`MAX_RASTER_BYTES`), returning a 1x1
  transparent buffer past it. A trusted `wlr-output-management` client
  could set scale 1000 and overflow the unchecked product. `SetScale`
  itself is unchanged. Test:
  `huge_scale_is_clamped_and_rasterize_rejects_oversized_buffers`.
- The DRM VBlank handler computed `Duration::from_secs_f64(1000 /
  mode.refresh)`, which panics for refresh 0 and for negative values. It
  now uses `live_output_refresh_period`, which already filters `refresh <=
  0`, and falls back to `Refresh::Unknown`. Test:
  `live_output_refresh_period` is asserted `None` for refresh 0 and -1
  (the VBlank call site itself needs a DRM device and is not
  unit-testable).
- `create_virtual_output` rejects a name held by a disabled physical head
  (`disabled_head`), and `next_virtual_output_name` skips such names, so a
  runtime or configured virtual output cannot shadow the head's connector
  name. Test: `virtual_outputs_join_and_leave_the_desktop` creates `DP-2`
  as a disabled head and expects the virtual create to fail.
- The screencast cross-thread window snapshot is refreshed with
  `refresh_screencast_windows` at the end of `toplevel_destroyed`,
  `move_window_to_output` and `migrate_output_windows`; before, only map
  and unmap commits refreshed it, so a destroyed window without a null
  commit stayed listed and moved windows kept the old output scale. Test:
  `destroy_mapped_toplevel_refreshes_screencast_windows` (new
  `ScreencastState::new_for_test` and `has_window`, test-only).
- `font_from_path` caches the bundled-font fallback under the path of a
  font that failed to load, for the process lifetime (per-draw callers
  need that to avoid warning every frame). `clear_font_cache()` now runs
  once per `reload_config`, so a later-installed file loads. Test:
  `clear_font_cache_evicts_failed_load_fallback`.
- `parse_duration_ms_including_zero` is used for `buoyancy.settle`,
  `swim.snap_duration_ms`/`snap_ms`, `animations.interactive.half_life`/
  `half-life` and `depth_deck.animation_duration_ms`. `parse_duration_ms`
  filtered `0`, so the documented zero silently kept the default; all four
  consumers already handle it (`buoyancy.rs`, `animation.rs`, `viscosity.rs`,
  `groups_depth.rs`). Test:
  `zero_is_accepted_for_durations_where_it_is_documented`.
  A reload with `depth_deck.animation_duration_ms = 0` also drops a depth
  sweep that was already running.
- Color-parse warnings for `snap.preview_color`/`snap.color`,
  `compass.urgent_color`, `compass.deep_color`, the three `minimap.*_color`
  keys and `workspace_transition.color`/`foam_color` claimed `rgb(...)`
  support. `parse_ripple_color` is hex-only (`decode_hex_rgb`), so the
  messages now name only `#RRGGBB` or `RRGGBB`.
- `apply_caustics_block` warned about space-separated integers for
  `idle_fps`/`idle_after` and called the second key `idle_after_ms`. Lists
  have been bracketed since the space-separated form was removed and the
  key is `idle_after`; the messages now show `[30, 15, 10]` and
  `[5m, 10m, 30m]`.

## 0.91.42: Direct scanout, group-tab effects, and Scroll fixes

- In Scroll, pointer hit-testing and coordinate delivery now match the per-axis
  resize scale used by `window_surface_elements` during animated or viscous
  resizes. `surface_under_placement` serves both regular and fullscreen Scroll
  windows, inverting `(scale_x, scale_y)` around the animated visual rect while
  keeping the compositor pointer location unchanged. Explicit confined-pointer
  regions in `input.rs` now evaluate against `surface_under(new_loc)` in Scroll,
  and `physics.rs` refreshes Scroll pointer focus while `window_viscosity` is
  active. A real-protocol regression test covers pointer entry and coordinates
  on an anisotropically resizing Scroll window at 1.25x output scale.
- The native backend samples legacy and atomic async flip capabilities on the
  selected DRM device at startup. `tidectl perf` reports the driver's
  advertised flags and the active modesetting API under `native_drm`.
- The fullscreen blocker report now uses the cursor element Smithay assigned
  to the cursor plane. Any remaining composited cursor is counted as a
  blocker.
- The native framebuffer exporter now matches the selected GPU's render
  node when opening or reconnecting an output. The old `None` filter rejected
  all client DMA-BUFs before Smithay could test the primary plane. Imports
  that name the selected GPU's KMS device now use its render-node identity.
- Native `0.91.41` diagnostics recorded 75,492 clear fullscreen frames on
  one output with zero primary-plane scanouts and zero plane test failures.
  An offscreen GBM probe confirmed the old and new filter behavior on both
  render devices. Native retest confirmed 2,094 of 2,094 clear fullscreen
  frames scanned out on the primary plane at 1.25x scale with zero plane
  test failures.
- `tabs { switch_animation = true }` crossfades the tab colors and titles
  over `switch_duration_ms` (150 ms by default). Tab activation and keyboard
  focus take effect immediately. Rapid switches start from the current
  highlight weights. The tab strip reuses its same-size buffer during the fade.
- `tabs { shadow = true }` draws a shadow behind the strip with the existing
  shadow shader and theme settings. Both effects default off.
- `tabs { frost = true }` captures and blurs the desktop below the strip.
  The existing frost shader uses a coverage mask from the tab geometry.
  Captures and masks are reused per output and released when the strip
  leaves the scene. Capture-blocking rules suppress tab frost in output
  captures. Workspace transition snapshots and glass backdrop passes
  render plain tabs.
- Scroll directional grouping uses `scroll_focus_target` to find its target
  in the strip. The old screen-space search could select a closer floating
  window and bail out before reaching the adjacent tile. Groups still
  require both tiles to have the same workspace and output.
- A real xdg-shell regression test covers two centered 94%-width pages with
  a closer floating window between the tile centers.

## 0.91.41 — Pointer above compositor overlays

- Native `.40` report (Fiw): with a full-screen minimap open, the mouse pointer was above the map on one monitor but behind the purple screen on another; the configured ring marker looked wrong. The two cursor representations are independent: a client cursor surface uses `Kind::Cursor` (and is eligible for the hardware cursor plane), while the themed/fallback glyph is a CPU-composited element with `Kind::Unspecified`.
- `render_surface` (udev) builds its front-to-back list with the glyph after the minimap/overview/toast/error chain, so on outputs taking the software cursor path the real pointer was painted under the overlays. Both cursor representations (client surfaces first, then the themed/fallback glyph) now precede `ripple_layers.above_all` and every compositor overlay. The lock path is unchanged in relative order (the lock elements stay behind the cursor).
- Fiw's live minimap config switched `cursor_shape` from `ring` to `none`; with the real cursor in front, a second marker would double it. The option remains for anyone who wants a map-only pointer.
- Not testable nested: winit draws the host cursor, so this code path is udev-only. Native acceptance follows the next install/relog.

## 0.91.40 — Reveal new Ocean windows

- Fiw (2026-11-26, native `.39` in Ocean): Mod+Q kitty windows were created but appeared nowhere; switching to Scroll showed them. Reproduced nested: after a camera pan (the compass/minimap scene sat off-camera), `Ocean::insert` put the new window beside the focused window, which is still an output member but outside the camera; `focus_window_on_map` changed keyboard focus without touching the camera. The virtual-output lead was a separate latent fallback, not present in the repro config.
- `Smallvil::reveal_ocean_window` (`state/ocean.rs`): after first-map focus, resolve the surface's Ocean output and world rect; if the rect is not fully inside that camera's viewport (`OceanSpace::rect_fully_visible_on_output`), glide with `ocean.camera_animation_ms`/`camera_sway`. No-op when already visible, screen-pinned, fullscreen/maximized, or while a session lock/exclusive layer owns the screen. Called from `map_toplevel` inside the focused-map branch, so a `no_focus` map leaves the camera alone and a visible map does not move it.
- `primary_output`'s last-resort fallback now prefers `physical_outputs()` before all Space outputs; `new_fractional_scale` and absolute input-device mapping use the same order. Space's output list is insertion-ordered, so a reconnected monitor can sit after a virtual output; without the filter, a first map with no focused or pointer output could pick a virtual output.
- Tests: `engine_transition_test::map_focus_reveals_a_new_ocean_window_after_camera_travel` (two simulated outputs, real xdg windows; red with the reveal disabled: focused window stays outside the camera; green brings it in; a following visible map leaves the camera unchanged). `virtual_output_test` remaps the real monitor after the virtual one, asserts it is first in Space and that `primary_output` still returns the real one (red with the old fallback).
- Nested winit (1.25): fresh Ocean, kitty mapped, camera panned three steps left, second kitty mapped — `grim -o winit-0` now shows both windows with the camera centred on the new one (before the fix: only the old window's edge was visible). Native acceptance follows Fiw's next install/relog.

## 0.91.39 — Compass and minimap glow fixes

- Fiw (2026-11-26) reported compass cues looking "squared" and cut. With `glow` above ~1.4 the smoothstep reach exceeded the element square, so the light ended in a hard box (nested captures). The shader now multiplies by a radial window `1 - smoothstep(0.45, 1.0, length(p))`; a first square window (`max(|x|,|y|)`) still read as boxed and was replaced.
- Minimap: panel corner fade scaled only alpha; the buffer composites premultiplied, so color stayed in the cut corners (square corners). All four channels now scale. Rim pass skipped the box's axis-aligned square while the fill is rounded, leaving unpainted notches at box corners; it now skips by rounded coverage and weights by `1 - inside`. Rim alpha falls off quadratically with `rounded_rect_distance` over `glow_spread`, so it reads as light instead of a 9 px solid band.
- `minimap::paint` split out of `MinimapPeek::build`; `dump_minimap_looks` (`#[ignore]`, `TIDEWM_MINIMAP_DUMP`) writes painted panels for presets and a custom config so the hold-only UI can be inspected. Checked by compositing the dumps over a nested Ocean capture.

## 0.91.38 — Configurable Ocean minimap and compass

- Fiw (2026-11-26) chose: minimap — every preset value, labels/font, size/placement, cursor marker; compass — cue every window, shape/glow details, urgent pulse, labels. `MinimapConfig`/`CompassConfig` lose `Copy` (font paths).
- Compass: `CueKind::Normal` splits ordinary windows from deep ones (world top at least one output height below Y=0; previously every non-urgent window was "deep"). `CompassParams` gains per-kind toggles, `normal_color` (default `deep_color`, so the old look is unchanged), `inset`, `glow` (shader `u_glow` replaces the fixed smoothstep width), `far_scale`, `max_cues` (`MAX_CUES_LIMIT` 64) and an urgent alpha multiplier; `CompassCue` carries `glow` and its `source` window. Pulse: `1 - pulse/2 * (1 - cos(2*pi*f*t))`; `Compass::pulsing` feeds `has_active_animation`/`output_has_active_animation`, cleared whenever the compass is not drawn. Labels: `CueLabels` off/app/title, cached physical-scale pill buffers per text, placed toward the screen middle. Fix: the capture scene lacked compass elements, so screenshots and casts of an Ocean screen never showed cues (found nested).
- Minimap: `MinimapStyle::resolve(&MinimapConfig)` applies coarse (`background/window/accent_color`) then specific overrides; `MinimapPosition` (9) with `size`/`margin`/`panel_radius`; `CursorShape` crosshair/ring/dot/none; labels via the shared `text::draw_line` with font/size/color and per-kind toggles. Rasterized at physical scale with the full buffer as `src` (the logical-size buffer was soft at 1.25). Pointer math is panel-relative; a click outside a smaller panel closes without travel.
- Shared: `text::font_from_path` (8-path cache, 32 MiB cap), `blend_premultiplied`, `draw_line`, `line_width`; tabs use them.
- Tests: compass kinds/colors/order/source, toggles, inset, far scaling, cap, pulse, label parsing; minimap panel placement, click beside the panel, override precedence, glow off, parsers; existing transform tests at scale 1.25. Nested Ocean (winit, 1.25): two kitty windows panned off camera show pink `normal_color` cues, distance-scaled, with title pills, in a grim capture. Minimap appearance not run nested (hold-only trigger; no key injection into the host).

## 0.91.37 — Configurable group tabs

- Fiw (2026-11-26): the hard-coded tab strip (22 px, teal/grey, square, size 13) looked outdated; asked for customization. Design choices were Fiw's: both a title bar and a slim indicator, colors/shape/placement/effects configurable, defaults following the theme. Effects (frost, shadow, switch animation) are the next stage and not in this release.
- `config::TabsConfig` (`tabs`/`tab_bar`/`groupbar` block): style, position, placement, size, side_width, gap, margin, padding, radius, font path, font_size, active/inactive/urgent colors and `_to` gradients, angle, text colors, opacity. Unset colors resolve from `border { }`; a single custom color is solid; radius follows the smallest `rounding { }` radius capped at 8 and at half the size.
- `tab_strip.rs` rewrite: `TabLook` resolves the frame's look; `StripKey` (titles, active, urgent, physical size, scale, style generation) decides reuse; strips rasterize premultiplied ARGB at physical pixels with SDF rounded tabs, angle gradients and baseline-centered titles. `render_element` passes the full buffer as `src`: without it Smithay crops the source to the destination's logical size, which cut and stretched strips at 1.25 (seen nested before the fix). Fonts load once per path (32 MiB cap), falling back to the bundled font.
- Stacking: `group_tab_elements` (replaces `tab_strip_elements`) returns tabs keyed by the active surface; `desktop_render_elements` inserts them right after that window's popups, above its border. Removed the separate front-of-scene chains in udev, winit and capture, so floaters, popups and screenshots stack correctly. Tabs are hidden while the active member is fullscreen. Config reload bumps `tab_style_generation`.
- Placement: `TabsConfig::reserve` shrinks a grouped tile by thickness + margin on the tab side; `Smallvil::group_tab_reserve` applies it in the Classic/Scroll retile, `tiled_rect_for_surface` and neighbor previews. Outside tabs fill that band. Ocean draws tabs inside (its reef tiling does not reserve).
- Tests: rect per position/style/margin, outside band containment (all four edges), gap tiling, theme fallback, active/inactive pixels and transparent gaps. Nested winit (1.25 host scale) with two grouped kitty windows: bar (outside, theme gradient, centered text), live reload to a bottom indicator, window y 12 → 42 with tabs above it. Not run natively.

## 0.91.36 — Runtime virtual outputs

- Requested by Fiw (2026-11-25) for streaming and extra desktop space; design choices were Fiw's: creation from config, tidectl/IPC and bindable actions; render only while watched.
- `state/output_lifecycle.rs`: `create_virtual_output` builds a compositor-only `Output` (make `TideWM`, model `Virtual`), applies scale/transform/position from a same-named `output { }` block, places it with `resolve_output_position`, creates the `wl_output` global, maps it and refreshes input-device mapping, screencast output list, wlr-output-management, ext-workspace and layout. A 995 ms calloop timer sends throttled frame callbacks to its windows/layers (lock frames while locked) when no capture drew it in that window, the niri policy for invisible surfaces. `render_virtual_outputs` drains pending captures for virtual outputs with the primary renderer: udev after the DRM surfaces in `render_requested_surfaces` (the redraw wakeup already pings for any mapped output), winit after its per-output loop on every tick (a nested test showed the first placement inside the host-window redraw branch left `grim -o TV` waiting while the host window was idle).
- The DRM disconnect teardown moved to `Smallvil::disconnect_output` + `retract_output_global`, shared by unplugged monitors and removed virtual outputs. Fallback output selection now prefers visible monitors (`physical_outputs`), so an unplugged monitor's windows never land on a virtual output.
- Virtual outputs are excluded from pointer clamping (unless nothing else exists), directional monitor search and pointer warps on monitor moves; lock confirmation does not wait for them; DPMS is bookkeeping only. Orphaned/pinned windows are not adopted on virtual creation.
- Config: `virtual_output <name> { mode }` (`VirtualOutputConfig`, names `[A-Za-z0-9._-]{1,64}`, edges 1..=16384, default 1920x1080@60), reconciled at startup after backend init and on reload (create, live mode change, remove). Actions `create-virtual-output:[<name>:]<mode>` (auto `VIRTUAL-N`) and `remove-virtual-output:<name>`; real outputs are never removed. IPC `outputs` entries gain `virtual`.
- Tests: `handlers::virtual_output_test` (real client): config creation, advertised/retracted `wl_output` global, IPC flag, auto placement without overlap, pointer clamp (mutation-checked: letting the clamp include virtual outputs fails it), directional search, action create/duplicate refusal/remove, `move-window-to-monitor:TV` keeps the cursor still, reload removal returns the window. Nested winit with real kitty: `grim -o TV` 1280x720 capture shows the moved window; runtime `SIDE` 800x600@24 via tidectl; duplicate and real-output removal refused with log warnings. Not run: udev/native, portal/OBS screencast of a virtual output.

## 0.91.35 — Name the element that keeps a fullscreen window off the primary plane

- Native `.33` (2026-11-25): DP-4 recorded 265 fullscreen frames, all `fullscreen_element_above`, and `primary_scanout = 0` on both outputs since login. The report could not say what was on top, and it counted `Kind::Cursor` elements even though Smithay puts them on the cursor plane when `ALLOW_CURSOR_PLANE_SCANOUT` is set (DP-4 used the cursor plane in 59,629 frames), so a fullscreen video with a visible pointer read as blocked.
- `perf::scanout_blocker` takes the frame's cursor-plane flag (`hardware_cursor`) and skips cursor-kind elements when set; `ElementAbove` carries the index of the first element above. The udev path labels that one element (`scanout_blocker_label`): the owning layer namespace or window app_id for a client surface (walks surface trees only on blocked fullscreen frames), otherwise the `OutputRenderElements` variant. `OutputRenderStats::fullscreen_above_by` counts labels, capped at 32 keys (`other` after that).
- Reference check (niri `6072f67`): same `ALLOW_PRIMARY_PLANE_SCANOUT_ANY | ALLOW_CURSOR_PLANE_SCANOUT` flags, no overlay planes by default, no border/rounding on fullscreen windows; Smithay wrappers (`Rescale`/`Relocate`/`Crop`) forward `underlying_storage`, TideWM's `RoundedSurfaceElement` does not (correct while rounding is drawn; fullscreen rounding is opt-in). Report-only: no render change. Native game run owed to name the blocker.

## 0.91.34 — No absolute pointer motion while a pointer lock is active

- Native report (Fiw, 0.91.33, Scroll): right-click in Minecraft and CS2 snaps the camera straight down. `refresh_pointer_focus` sends a synthetic `pointer.motion` at the stored location, and Smithay's `WlSurface::motion` emits `wl_pointer.motion` with no constraint check. The relative-motion path already skips `motion` while locked, so the stored location stays at the point where the lock began; any refresh re-sent that point as absolute motion. Clients that warp-emulate pointer lock (Xwayland behind satellite, SDL/GLFW cursor modes) treat it as a warp and turn its distance from the assumed center into a look delta.
- Scroll reaches the refresh before every button and axis event (`refresh_scroll_pointer_focus`; its 0.91.29 dedup resets on every real motion, including locked relative motion) and from `queue_scroll_pointer_refresh` after every retile. Ocean camera changes, output changes and session-lock transitions call the same helper. Classic button handling does not refresh, which is why only Scroll showed it.
- `refresh_pointer_focus` now returns early while `pointer_is_locked()` and the surface under the pointer has the same root as the locked focus. A different surface under the pointer (session-lock surface, removed output, window moved away) still refreshes, so the leave ends the lock as before. No change to the unlocked path or the 0.91.29 Scroll dedup.
- Regression: `handlers::pointer_lock_test` drives a real client with `zwp_pointer_constraints_v1` + `zwp_relative_pointer_manager_v1` through `process_input_event` using a minimal test `InputBackend`, with motion, left/right press/release and a retile. Scroll failed before the fix with three `wl_pointer.motion` events at the lock point (two clicks, one retile); Classic passed. Both pass now; relative motion and all four button events still arrive. 795 tests (761 + 25 + 9), four gates. Native retest with Minecraft/CS2 pending.
- Gentoo live ebuild (`TIDEWM_SRC` local builds): the tar copy now skips `.hermes`/`.idea`, whose owner-only files the unprivileged portage user cannot read, and `src_unpack` enters `${S}` before `cargo_live_src_unpack`, because the current `cargo.eclass` runs `cargo fetch` in the working directory and failed with "could not find `Cargo.toml` in work".

## 0.91.33 — Follow owner-authored X11 overlay positioning

- Native `.32` retest failed: the recorded toast maps near its initial position, requests the edge roughly 1 ms later, then animates there over subsequent ConfigureWindow requests. The `.32` snapshot was accurate at mapping but insufficient for this real sequence. A generic client reproduces it by moving 20 ms after map: `.32` stays at (300,200) instead of (1000,650).
- Optional X11 RECORD support observes ConfigureWindow requests only. The server's resource-ID mask and the request sender's XID base distinguish owner requests from satellite configuring a foreign window; the latter are ignored to avoid a feedback loop. No application/title/corner/output policy is added. RECORD absence preserves first-map behavior and reports the unavailable follow-up path.
- One additional connection and reader thread run inside the existing observer child, keeping all X11 waits outside the compositor. Its two producers write complete JSON lines atomically. The `record` feature is enabled on the existing x11rb dependency; no package or dependency version changes.
- Matched XIDs retain their Wayland association until detach/unmap. Coalesced partial X/Y updates use live output position/scale and the existing clamped floating placement path on the original output, without focusing the window. The pending position queue is capped at 64; Gone, detach and observer EOF discard obsolete work. The child filters requests to tracked OR windows.
- Tests add owner-versus-foreign requests, swapped byte order, signed/partial coordinates, resize-only/truncated requests, pre-map delivery and bounded queue cleanup. Native `.33` acceptance remains pending. Delayed initial association, Ocean coordinates/anchoring and cross-output moves remain follow-ups.

## 0.91.32 — X11 overlay observer lifecycle and matching

- Review of `bbeff64` / `2a3b05b`: the provisional CreateNotify size-only fallback could classify an ordinary same-sized X11 window as an overlay, move it and suppress focus. Create geometry now stays private to the observer until MapNotify. Known title/class conflicts reject a candidate; tied scores leave the records unconsumed. Identity matches still tolerate initial size differences: satellite initializes surfaces at the session's smallest scale before receiving their destination output enter.
- Track CreateNotify and ConfigureNotify geometry in X11 event order and snapshot it at MapNotify. The previous GetGeometry round trip could already see a later client/compositor move; a server-grab fixture reproduces this independently of scheduling. No client/app/monitor placement policy was added.
- UnmapNotify ends the map episode and discards its unmatched record; the same XID may emit a fresh record on remap. Remove the consumed-XID set and its wholesale-clear cap. BadWindow during a popup property query discards that popup instead of terminating the observer. Observer EOF clears unmatched records.
- Decode the newline-delimited observer protocol from buffered bytes, preserving UTF-8 across reads. Regression cases cover identity conflicts, unknown Create records, ambiguous candidates, initial scale differences, UTF-8 splits, unmap/remap records and observer EOF, alongside the existing geometry tests.
- Validation: 788 tests (754 + 25 + 9), fmt, strict all-feature/default Clippy and the locked all-feature release build pass. Four real-client nested red/green cases also pass on the release binary: ordinary-window collision, reused-XID remap, short-lived-popup churn and map-event geometry. Native `.32` is not run. Remaining late-record association and Ocean/Scroll integration findings stay in the private queue; this release does not claim exact XID-to-Wayland correlation or continuous post-map X11 positioning.

## 0.91.31 — X11 overlay position from MapNotify, not CreateNotify

Native update (2026-11-10): Fiw confirms the reported toast placement works.
The `.32` review above adds observer regression fixes; its native retest is separate.

- Real Steam toast capture (native, HDMI-A-2 at 1.25, X root 4480×1440): `CreateNotify` at (3058,685), then the client moved the OR window to (4197,1510) and only then mapped it; a post-map `ConfigureNotify` animation walked it up to (4197,1370). 0.91.30 recorded the Create rect, so the toast still opened at the centre of the Steam window.
- The observer now calls `GetGeometry` on `MapNotify` and puts that rect in the overlay record. `CreateNotify` remains only as the provisional pre-map record. No title, app or corner check was added; this is the general "position the client chose by the time it mapped" rule.
- Nested private KWin host: a synthetic OR window created at (300,200), moved to (1000,700) before `XMapWindow`, lands at (1000,700), proving the Map rect is used. Native real-toast confirmation after 0.91.31 install is still owed.
- 781 tests, four gates.

## 0.91.30 — Native placement for X11 override-redirect overlays

- Root cause (satellite #206/#411/#429): an X11 `override_redirect` window with no `WM_TRANSIENT_FOR` is mapped by xwayland-satellite as an ordinary `xdg_toplevel`. XDG toplevels cannot carry a position, and satellite's own `set_window_dims` then moves the X11 window to whatever rect TideWM chooses, so by map time the rect the client asked for is gone. Steam's `notificationtoasts_N_desktop` windows are this shape; TideWM centered them because that is the floating default.
- New internal observer (`src/x11_overlay.rs`, same binary with `--x11-overlay-observer`): read-only X11 client, selects `SubstructureNotify` on the root, records the `CreateNotify` rect for override-redirect windows and, on `MapNotify`, their `_NET_WM_NAME`/`WM_NAME` and `WM_CLASS`. It never manages or moves an X11 window, and runs as a child process so the compositor loop never blocks on an X11 round trip. The observer selects once immediately and again after 500 ms because Xwayland resets its root during startup; a first `CreateNotify`-only record lets an OR window that maps before `MapNotify` is processed still match by size.
- `Smallvil::take_x11_overlay` only considers surfaces whose client is satellite. It matches a record by title, `WM_CLASS` (against both `res_name`/`res_class`) and the logical size (`X11 width/height ÷ output scale`, ±2 px), consuming the record. The synthesized native placement sets `float`, clears `pin`/`tile`/`maximize`/`fullscreen`/`workspace`/`pin_output`/size bounds, sets `no_focus`, and uses the record's output and translated position (`output_position + (x11 - output_position) / scale`). The output is the one with the largest X11-rect intersection (nearest centre if entirely outside).
- Overlay surfaces are remembered in `X11OverlayState` (forgotten on detach) and bypass compositor border, shadow, rounding/clipping, frost/water glass and the automatic depth sink; they skip open animation, map ripple and the synthetic map physics kick. The window's own client alpha and buffers are untouched.
- Tests: 781 (747 + 25 + 9), four gates. Unit tests cover title+class+size matching, the score floor, case-insensitive class and the per-output scale translation. Nested private KWin host, eight synthetic override-redirect X11 windows at distinct positions: all eight floating, none focused, geometry exactly the requested rects; a 1× single window screenshot shows no border/shadow/rounding. Native Steam toast verification is still owed (the observer must see a real toast); `xwayland { enabled = false }` keeps the old behavior and starts no observer.

## 0.91.29 — Scroll pointer refresh only when the position changed

Native update (2026-11-10): Fiw confirmed "steam scrolls now". The Classic and
scale-1 comparison cases listed below were not independently exercised here.

- Issue #6 / satellite #538 (Steam ignores the wheel; XTest buttons and a warped pointer work). `refresh_scroll_pointer_focus` runs before every `PointerAxis` and `PointerButton` and called `refresh_pointer_focus` unconditionally, so in Scroll every wheel step was preceded by a synthetic `wl_pointer.motion` + `frame` at the unchanged position; Classic returns early and sends none. `InputState::scroll_refresh_sent` remembers the (weak surface, surface-local position) last sent by a refresh; an identical one is skipped, and any real pointer motion clears it. Ocean keeps the unconditional refresh (its client scale can change without the position changing).
- Live X query on the reporter's session (not a fix check): X screen 4480×1440, Steam's toplevel 2387×1372 at root (1920,0) on the 1.25 output, so satellite's scale and window size agree with TideWM's 1910×1098 logical geometry.
- 776 tests, four gates. Whether Steam scrolls is `not run`: needs the reporter's native session (also still open: the same test in Classic and on the scale-1 output).

## 0.91.28 — `pick-window`

- TODO "Picking": `Request::PickWindow { timeout_ms }` is converted like `subscribe` before the one-line reply path: the connection's lease and a cloned stream move into `IpcState::pick` (`WindowPick`), and the reply is written when the pick ends. One pick at a time; a newer request replaces the waiting one, which gets an error. Timeout 30 s by default, clamped to 1–120 s, on a calloop timer. Refused while the session is locked; not allowed inside a batch.
- Input: a pressed button while a pick waits is consumed in the `PointerButton` arm before any focus, raise or grab code (its release is suppressed through `suppressed_pointer_buttons`). `answer_window_pick`: left answers with `window_under` at the pointer as the usual `windows` entry, or `null`; any other button cancels. Escape cancels in the key filter, after the session-lock gate and the rescue chord. `window_pick_waiting` polls the socket for `POLLHUP/ERR` first, so a client that died never swallows a click or an Escape (tidectl half-closes its write side, so EOF alone is not a sign of death).
- udev draws a crosshair while a pick waits (`effective_cursor_status`); nested sessions keep the host cursor. `tidectl` waits the request's timeout plus its normal I/O timeout.
- Tests: 776 (742 + 25 + 9): protocol test (window, empty space, other button, replacement, vanished client) and CLI argument test. Nested over the real socket: timeout after 2.0 s, replacement error, session alive. Not run: a real click, Escape and the crosshair (no pointer or key injection in the nested rig) — native owed.

## 0.91.27 — Fullscreen scanout diagnostic in the native render stats

- Native finding (Fiw's session, RTX 3060, two outputs, a fullscreen game for hours): `native_render.primary_scanout` is 0 of 2.3 M and 3.2 M frames. TideWM passes `ALLOW_PRIMARY_PLANE_SCANOUT_ANY`, so the frame is being rejected before or at the plane test, and every game frame is composited. KWin (read at v6.5.0, `WorkspaceScene::scanoutCandidates`) scans a fullscreen opaque window out and, like TideWM, neither throttles nor stops what is below it.
- `backend::perf::scanout_blocker` mirrors the conditions Smithay's `DrmCompositor` applies before trying the primary plane (last visible element, covers the output, opaque) for the fullscreen window's surface element, only on frames whose output has a fullscreen window. `OutputRenderStats` gains `fullscreen_frames`, `fullscreen_clear`, `fullscreen_element_above`, `fullscreen_not_opaque`, `fullscreen_not_covering`, `fullscreen_missing`, plus `scanout_format_unsupported` and `scanout_test_failed` from Smithay's own `RenderingReason`s. An element above includes a cursor that is not on the cursor plane.
- 774 tests (unit test for each blocker), four gates. udev-only, so nested runs do not exercise it; native not run. The fix follows from what these counters show.

## 0.91.26 — `window-changed` for client-requested fullscreen and maximize

- Found while diagnosing a full-VRAM gaming session (two paused video wallpapers kept ~1 GB while a fullscreen game filled the card): a shell cannot stop its wallpaper under a fullscreen game because TideWM never told it. `IpcEvent::WindowChanged` was emitted by the `toggle-fullscreen`/`toggle-maximize` actions only. The four `XdgShellHandler` request methods (`fullscreen_request`, `unfullscreen_request`, `maximize_request`, `unmaximize_request`, also the route `wlr-foreign-toplevel-management` takes) now compare `(fullscreen, maximized)` before and after and emit once when it changed (`sizing_state`/`emit_sizing_change`). Denied or duplicate requests emit nothing; the action path is unchanged, so no double events.
- Nested (private KWin host, `queue-2026-11-09/fs_event.py`): a GTK client that fullscreens, unfullscreens and maximizes itself produces `window-changed` with `fullscreen: true`, `false`, then `maximized: true`; 0.91.25 produced none of the three. 773 tests, four gates. Native not run.

## 0.91.25 — Scroll restores the view a new window replaced

- Last open half of "Scroll camera forgets the last window" (Fiw, 2026-10-27; niri's `activate_prev_column_on_removal`). `focus_window_on_map` marks the window with `ScrollState::expect_open`; its first `scroll_reveal_with` records the strip key and the view before and after (`OpenedColumn`). `ScrollState::forget` (every removal from the tree: close, move to another workspace or monitor, float) puts the earlier view back when the strip's offset still equals the recorded one. Any pan, resize, centering or other reveal changes the offset or clears the record, so a view the user moved is never overridden; revealing a different window ends the episode. `forget_strip`/`move_strip` drop a record for a strip that goes away. One record at most, no per-frame work, no retained handle past the window's removal.
- Tests: 773 (740 + 24 + 9). Real-protocol test `scroll_leaving_a_new_window_restores_the_view_it_replaced`: restore after close, no restore after a pan, no restore after focusing elsewhere and back.
- Nested (private KWin host, six GTK clients, `queue-2026-11-09/scroll_cam.py`): workspace round trips keep window and view (already true), a new window opens right after the focused column (already true), closing it returns focus (already true) and now the view (8 → 648 → 8; stayed 648 before). Native not run.

## 0.91.24 — Ebb Phase 3: per-app report, pressure event, activity watchdog

- **Per-app report.** `Smallvil::ebb_apps` builds, on request only, one row per (client pid, app id / layer namespace): windows, layer surfaces, TideWM-held cache entries and their texture estimate (`backdrop_textures`, `layer_alpha_masks`, custom shader stage targets, depth schematics), and an attached-buffer estimate (every buffer in the surface tree at 4 bytes per pixel; pools and unmapped surfaces are outside it). Sorted by held + buffer bytes, capped at 32 rows with an `omitted` count and 96-character names. `ebb-stats` gains `apps` and reports `"phase": 3`. The app's own PSS is read by `tidectl` (`tidectl_ebb::add_client_memory`, `/proc/<pid>/smaps_rollup`) and added as `client_pss_bytes` in both text and `--json` output, so the compositor never walks another process's mappings on its main loop.
- **`ebb-pressure` event** (`IpcEvent::EbbPressure`, channel `ebb`, payload `source`, `system_available_bytes`, `pressure_some_avg10`). `Watch::pressure_event_due` allows one per 60 s; a repeat inside the cooldown is dropped, not queued. Emitted from `ebb_tick`, never from the PSI callback. The PSI watch is now opened in every mode (telling always runs); `pressure_pending` is still set only for `balanced`/`aggressive`. Without PSI, sampled `MemAvailable` below 10% of `MemTotal` signals the event; the reacting modes keep their 10%/15% pass thresholds.
- **Fix: PSI notifications never arrived.** `PressureWatch` translates `EPOLLPRI` through a private epoll fd. The kernel clears a trigger's pending event when its file is polled, and the outer loop's readiness scan polls it through the nested epoll, so the callback's own `epoll_wait` always found nothing and `notified()` returned false. The callback being invoked is now the notification; the wait only empties the ready list, and a direct `poll` of the pressure file drops the source on `POLLERR/HUP/NVAL` (removed cgroup) so a level-triggered loop cannot spin. Found with a real trigger on a `MemoryHigh=32M` user scope; a plain epoll probe with the same trigger string fired while 0.91.23's watcher stayed silent.
- **Report-only watchdog** (`ebb::watch`). Both backends count frames and frames the damage tracker had nothing for; `process_input_event` times pointer-motion dispatch from the already-stamped `last_activity` (one extra clock read). Each sample closes a period (`Sample::activity`, kept for the latest sample only, like `leftovers`). Findings: `idle-redraw` (period of 30 s or more, 20+ frames/s, 90%+ empty) and `pointer-cost` (600+ events averaging 300 µs or more). Ten fixed finding codes now.
- Cleanup carried in this release: `OceanSpace::smart_tiling_target`, `view_delta_to_world` and `rectangle_gap_distance` removed (no callers); `Layouts::ratio_at` and `OceanSpace::jump_to_bookmark` are `cfg(test)`; `SpatialState`/`WorkspaceState` fields narrowed to `pub(crate)`.
- Tests: 772 (739 + 24 + 9). New: watch period/finding/cooldown units, watchdog integration in `Ebb::record`, a real-protocol test for the app rows and the once-per-episode event, and the CLI memory helper (including leaving a phase-2 reply untouched).
- Nested, private KWin host, real GTK and kitty clients: app rows with held glass cache and client PSS; activity line; `low` mode with real cgroup pressure delivers exactly one `ebb-pressure` and queues no pass; `balanced` delivers one event and runs one cache pass plus a heap trim. Release build in the same scene: sample cost 1.4–2.4 ms on both 0.91.23 and this version (no change from this release; above the 2 ms report threshold in this nested NVIDIA scene, unlike the 0.6–0.9 ms native measurements). Native not run.

## 0.91.23 — Pages keep column width and centering; settle on a page

- Fiw after the native `0.91.22` test: keep `tile_proportion`/`center_focused` in page mode so neighbors peek. `scroll_slots` no longer forces a viewport extent for pages; a page is an ordinary column width (presets/set-column-width apply, `tile_proportion = 1.0` reproduces full-screen pages). New `Layouts::scroll_page_views` gives each page's whole-page view (`reveal` with the configured `scroll_centers`, leading edge otherwise); settling and `scroll_flip_page` pick from it, so pages land centered. Rows still split the page along the strip. Tests: full-width variant of the original fixture, plus a 0.94/centered fixture (peeking neighbors, split within the page width, in-page focus camera-neutral, centered settle and flips).
- Native `0.91.22` (Fiw, two monitors): enabling `pages` by live reload left DP-4's remembered offset between pages (Spotify at x=179 instead of 8); only a reveal aligned. `Layouts::prepare_scroll` takes `settle`; with pages it snaps the clamped offset to the nearest page start. `retile_filtered` passes `settle = false` only while a `CompositorGesture::Scroll` owns that output, so touchpad swipes still pan continuously and `finish_scroll_gesture`'s reveal settles them. Strip-floater reveal shifts are overridden by the snap in paged mode (pages keep whole pages on screen). Regression: unaligned offset kept while swiping, settles to the nearer page otherwise.

## 0.91.22 — Paged Scroll strip

- Added `ScrollConfig::pages` (`scroll { pages = true }`, default off, hot-reloadable). Designed with Fiw 2026-11-02: max 2 windows per page (`PAGE_WINDOWS`), split along the strip direction, nothing moves between pages automatically, a new window always opens a new page, the survivor of a closed pair fills the page, camera per page.
- A page is an ordinary Scroll column, so ownership, detach, groups, drag, monitor/workspace transfers and IPC keep working unchanged. `scroll_slots` gives every non-fullscreen column one viewport of extent, which makes `reveal`/bounds page-aligned (centering a full-viewport column is its start) and focus inside a page camera-neutral. `scroll::page_tile_rect` splits the column along the strip by the existing row weights; the stack camera is off for pages.
- Along-strip actions use the rows: `scroll_focus_target` steps rows then lands on the nearest row of the neighbor page; `swap_direction` calls `Layouts::scroll_page_move` (swap within page, leave at the edge, join a neighbor with room, else trade pages); keyboard resize and `ScrollResizeGrab` change the row weight along the strip (width untouched) and `scroll_clamp_page_split`/`scroll_set_height_share` keep each share within `PAGE_MIN_SHARE` (20%). Cross-strip focus/swap/resize are no-ops. `scroll-left/right` calls `scroll_flip_page` instead of a half-viewport pan; touchpad swipes still pan freely and settle through the existing most-visible activation, which reveals a whole page.
- Consume/consume-into refuse a third window; `scroll_drop` and the drop preview fall back from joining a full page to a new page beside it, and drop zones/hints use the swapped axis (`scroll_drop_orientation`). Joining resets the page split to equal shares.
- Tests: layout fixture in both orientations with Fiw's centering and 0.94 width (fill, gaps, page starts, camera per page, flip, 20% limit, swap/leave/join/trade, full-page drop fallback, close), config parse/default. Nested kitty smoke on debug: consume/expel, focus across pages, swap-join, keyboard resize to exactly 80/20, `set-window-height:5%` clamps to 20%, page flip. Native behavior and drag/drop preview look unverified.

## 0.91.21 — Directional focus with monitor fallback

- Added `Action::FocusDirectionOrMonitor(Direction)`, parsed from niri's names `focus-column-or-monitor-left/right` and `focus-window-or-monitor-up/down`. `focus_direction_or_monitor` runs the ordinary `focus_direction`; if keyboard focus did not change (Scroll strip end, no Classic/Ocean neighbor) or nothing was focused, it selects the monitor on that side from the focused window's own monitor (`window_monitor`), falling back to the pointer output, and calls `focus_monitor`. Fiw chose all engines.
- Classic/Scroll directional focus that itself lands on another monitor (Classic `Space` geometry spans outputs) also moves the pointer with `warp_pointer_to_monitor`, so focus-follows-mouse cannot undo the handoff. Ocean's directional focus already travels the action output's camera, so it never warps. Lock, exclusive layers, pointer grabs and compositor gestures block the action (`monitor_action_blocked`). No new state, caches or default binds.
- Real-protocol fixture with two logical outputs and three configure-acking toplevels: Scroll in-strip moves keep the pointer, strip ends hand off both ways and restore the most recent window, up/down no-ops, unfocused fallback via the pointer output, lock no-op; Classic cross-monitor directional focus moves focus and pointer both ways. Parse test covers the four names and rejects mismatched axes. Native behavior unverified.

## 0.91.20 — Move the active workspace between monitors

- Added directional/named `move-workspace-to-monitor` actions for Classic/Scroll, using the ordinary action output and live logical topology. Fiw chose: preserve the number if vacant, otherwise select the first free normal slot. Tiled, ordinary floating, grouped and deck-only residents reserve a slot; sticky floaters do not. Source retains its now-empty numbered slot; aliases/config remain tied to numbers. Empty workspaces can move. Ocean, scratchpads, same/missing destinations and monitor-action guards are no-ops.
- Transfer the whole BSP tree and owner index, explicit layout/master ratio/cascade metadata, Scroll column sizing and independent strip view without removing individual leaves. Compatible inherited defaults stay inherited, and empty transfers do not allocate trees/default layout caches. Sectioned strips retain output-local views and reveal the arriving section; strip-anchored floaters and override restore rectangles are rebased to its new start. Groups, parked tabs, depth deck, output pins, fullscreen/maximize ownership and normal restore records follow. Sticky floaters stay on their monitor unless fullscreen has suspended their stickiness; that window moves and restores its pin at the destination.
- Reconcile ownership/layout before focus and notifications. Preserve independent remembered Scroll pan when restoring focus. Incoming fullscreen preempts the destination fullscreen owner. Clear affected transient workspace animation/physics records, update fractional scale and move the pointer. Hidden deck-only workspaces are now advertised. Pointer-output hints require actual output overlap, avoiding stale source hints during override reconciliation; strip-floater saved normal rectangles use the same strip bounds as live floating geometry.
- Real-protocol fixture uses 13 configure-acking toplevels on one client connection and four logical outputs, including fractional scale and different viewports. Covers collision/free numbering, hidden float/deck/fullscreen slots, BSP/layout metadata, stacked/tabbed Scroll columns, independent/sectioned/vertical views, maximized strip restore position, sticky and suspended pins, fullscreen conflicts, parked recall, empty/scratchpad/Ocean/guard no-ops and all directions. Native appearance/input remains unverified.

## 0.91.19 — Move Scroll columns between monitors

- Added directional/named `move-column-to-monitor` actions, Scroll only. Use the focused window's monitor and live logical topology; insert after the destination active workspace's most recently used column, or append when none is known. The selected row stays focused and the pointer follows. A focused floater delegates to the existing window transfer, matching niri's column action behavior. Same/missing output, lock/exclusive layer/grabs/gestures and tiled scratchpad sources are no-ops; other engines do nothing.
- Snapshot column order, width proportion, row weights and stack offset before moving leaves. Rebuild the destination column order in one batch, restore sizing and reconcile layout before focus/pointer handoff and notifications. Destination layout may clamp the stack view and reveal the selected row. Tabbed groups, parked members and output pins use the shared tile-transfer core. Fullscreen/retained maximize overrides and saved normal rects follow output ownership; an incoming fullscreen column preempts the destination fullscreen owner.
- The tile-transfer core now returns moved members and leaves IPC/protocol publication to callers. Window moves publish all members after reconciliation; column moves publish only after rebuilding the entire column. Existing pointer-drop guards remain. `window_monitor` and the transfer core become `pub(super)` for the Scroll sibling module; no new state, dependencies, threads, caches or default binds.
- Regression fixture uses six real configure-acking Wayland clients, four outputs, fractional destination scale and differing workspace/mode. A real IPC subscriber verifies final row/column/weight snapshots and no intermediate focus change. Covers destination MRU insertion, unchanged neighboring columns, all directions and pointer policies, tabbed groups, fullscreen conflicts, stack overflow, vertical/sectioned strips, floater fallback, lock/click-grab/no-op cases and Classic/Ocean no-ops. Native column transfer appearance/input remains unverified.

## 0.91.18 — Move the focused window between monitors

- Added directional and named `move-window-to-monitor` actions. Directions reuse the live geometry selector from the focused window's own monitor, independently of an unrelated pointer output. A same/missing destination, lock, exclusive layer, pointer grab or compositor gesture leaves state unchanged. Focus and pointer follow; Classic/Scroll use the destination active workspace. No default binds, dependencies or topology cache.
- Reuse the tile-drop ownership transfer core while preserving its existing drag guards. Group tabs and output pins travel together. Moving one Scroll row leaves its former column intact and preserves its width proportion in a separate destination column. Floating logical size and output/camera-relative normal position survive, clamped for reachability; reset stale full-physics/viscosity/movement state. Ocean screen pins retain viewport size and scale across different camera zooms.
- Move fullscreen/maximize output and normal restore records together, then configure the destination's live logical size. A moved fullscreen window preempts the destination fullscreen owner. Normal arrivals also leave destination fullscreen in Classic/Ocean so the moved window is visible; Scroll retains the other fullscreen column and reveals the arrival. Ocean leaves a visible destination tile's camera unchanged and reveals an off-camera destination reef with the ordinary navigation animation.
- Share monitor action guards and pointer handoff with monitor focus. Refresh Space membership before override reconciliation and before pointer hit-testing. Pointer landing stays within committed client content as well as the destination slot while a resize configure is pending. Clarified the existing xdg fullscreen-hint comment: client hints still do not move already-mapped windows.
- Real-protocol fixture with configure-acking clients covers all three engines, different destination workspace/mode/scale, four directions, source/pointer disagreement, no-ops, groups/parked tabs, Scroll detachment, floating and output/screen pins, fullscreen conflicts, maximized and fullscreen-to-maximized return, lock/grabs, shared Ocean with unequal zoom and an off-camera reef. Native transfer appearance/input remains unverified.

## 0.91.17 — Directional and named monitor focus

- Added `Action::FocusMonitor(Direction)` and `FocusMonitorNamed(String)` through the shared keybind/IPC action parser. `monitor_in_direction` reads live logical output rectangles, requires overlapping perpendicular spans and chooses the nearest center on the requested side, following niri's `output_*_of` pattern. Doubled centers use i64; ties use connector names. No cached topology, vendor assumptions or default binds.
- `focus_monitor` restores the destination's most recently used mapped window, with a stacking-order fallback, raises floating windows and clears window focus on an empty destination. Moves the pointer to the restored window's visible center (output center when empty) with the existing client-scale conversion, without applying focus-follows-mouse to the window underneath. Pointer movement was explicitly chosen by Fiw. Ocean views stay put; shared-canvas selection uses the destination camera's visible placements even when a window's largest share is elsewhere. Ordinary Scroll navigation reveals the restored window. Lock, exclusive layers, pointer grabs and compositor gestures block the action.
- Regression fixture uses real Wayland toplevels and four logical outputs, including fractional scale and a diagonal output registered before the right neighbor. Covers all three engines, floating/tiled history, both focus-follows-mouse policies, empty monitors, edge no-op, named/missing/disconnected outputs, negative positions, live repositioning, camera preservation, shared Ocean views, differing keyboard/pointer outputs, lock and pointer grabs. Native multi-monitor appearance and pointer behavior remain unverified.

## 0.91.16 — Keep symlinks in `load-config-file` paths

- Native 0.91.15 test found it: `load_config_file` and `tidectl load-config` canonicalized the path, so `~/.config/tidewm/config.wave -> ~/fiw-gentoo/dots/tidewm/config.wave` became the override and its relative includes (`theme.wave`, `abyssal-*.wave`) were looked up in the dots directory and skipped. Startup never canonicalizes, so `-c` was unaffected.
- New `config::session_config_path`: expands `~/`, makes the path absolute with `std::path::absolute` (no symlink resolution) and requires a file. `tidectl` uses `std::path::absolute` too. Test: a symlink is kept, a directory and a missing file are rejected. Nested: a symlinked config whose include sits beside the link (not its target) now loads it.

## 0.91.15 — `load-config-file`

- `CONFIG_PATH_OVERRIDE` is now an `RwLock<Option<PathBuf>>` instead of a once-set `OnceLock`; `set_config_path_override` returns the previous value and `replace_config_path_override` can clear or restore it. Startup `-c` behaves as before.
- Added `Action::LoadConfigFile(String)` and `Smallvil::load_config_file`: expands a leading `~/`, canonicalizes, requires a regular file, swaps the override and runs the ordinary `reload_config`. If the target is not among the resulting `config.source_paths` (the reload failed and kept the old config, showing the usual overlay), the previous override is restored. The watcher needed no change: it already follows `source_paths` through `sync_config_watch_paths`. `tidectl load-config <file>` canonicalizes relative paths on the client.
- Nested (two private configs with distinct `@marker` values): loading B switched the marker; edits to B were picked up and edits to A ignored; a missing path and a syntax-broken file both kept B live, and B stayed the watched file afterwards. Parse test added. Native: not run. Session-only scope is my default pending Fiw's confirmation.

## 0.91.14 — Keep a panned Scroll view across reload and engine migration

- Cause (found with a temporary `set_offset` backtrace): `migrate_spatial_engine` and the end of every successful `reload_config` called `reveal_scroll_window(focus)`, which recomputed the offset from the focused column and discarded a deliberate pan. The offset itself survived Ocean untouched.
- Added `ScrollState::has_offset`, `Layouts::scroll_view_saved` and `Smallvil::reveal_scroll_window_unless_panned`; both call sites use it, so only a strip without a remembered view is moved to show the focus. `prepare_scroll` still clamps a remembered view into the strip. Focus-driven reveals are unchanged.
- Nested (Scroll, four kitty clients, `scroll-left` x2, engine flip to Ocean and back, then `tidectl reload`): `o1` stayed at x=-16 through both; `focus-column-first` still revealed it (x=8). Before the change the round trip snapped it to -1100. Native: not run. Design choice (keep the view) is mine, pending Fiw's confirmation.

## 0.91.13 — Shortcut-inhibit and touchpad toggles

- Added `Action::ToggleKeyboardShortcutsInhibit` (flips the focused surface's Smithay inhibitor with `activate`/`inactivate`) and `Action::ToggleTouchpad` (libinput `SendEventsMode::DISABLED`/`ENABLED` on touchpad-class devices, remembered in `InputState::touchpads_disabled` and reapplied by `register_input_device` and `reapply_input_device_config`). The keyboard filter now matches the active keybind table (new `Smallvil::keybind_table`, also used by the normal path) while an inhibitor is active and lets only the inhibit toggle through before forwarding.
- Parse test only; neither path is reachable nested (no inhibiting client, no libinput device). Native: not run. `toggle-window-urgent` is not added: `mark_urgent` deliberately ignores the focused window and focus clears urgency, so a toggle on the focused window would have no lasting effect.

## 0.91.12 — Floating/tiling focus actions

- Added `Action::{FocusFloating, FocusTiling, SwitchFocusFloatingTiling}` over `Smallvil::focus_window_kind`: the first visible window of the wanted kind rendered on the focused output, taken from `focus_history` and otherwise from stacking order, activated through `activate_toplevel` (so a floater is raised and a hidden one is not chosen). Parse test added.
- Nested (Scroll, three kitty clients, one floated): `focus-tiling` chose the most recently used tile, `focus-floating` the floater, and the switch action alternated. Native: not run.

## 0.91.11 — `move-column-to-workspace`

- Added `Action::MoveColumnToWorkspace(WorkspaceRef)` and `Smallvil::move_column_to_workspace`. It snapshots the column's windows, head width and per-window weights, moves each window with `move_to_workspace` (which forgets scroll state and re-inserts each window as its own column), then restores `stacked`, weights and head width. Skipped for the same workspace, scratchpads, grouped and fullscreen windows, and outside Scroll.
- Nested (real kitty clients over IPC, Scroll engine): a two-window column with a 30% height moved to a workspace that already had a column kept both windows stacked in one new column with the same weights; `set-window-height`, `reset-window-height` and `switch-preset-height` gave the expected shares. Native: not run.

## 0.91.10 — Window height actions and `scroll.preset_heights`

- Added `ColumnAction::{SetHeight, ResetHeight, SwitchPresetHeight, SwitchPresetHeightBack}`. A height is the window's weight over the column's total (`Layouts::scroll_height_share`); `scroll_set_height_share` solves `w = s·others/(1−s)` for a share clamped to 5–95 % and sets the weight (`None` resets to 1.0). Alone-in-column, grouped and fullscreen windows are ignored. Pixel values use the cross-axis length minus gaps. `scroll.preset_heights` shares `PresetWidths` (default ⅓, ½, ⅔) and the existing `next_preset`/`previous_preset`; the config arm now serves both keys. Tests: layout (share math, clamp, reset, alone) and parse/config. Nested/native: not run.

## 0.91.9 — `center-visible-columns`

- Added `ColumnAction::CenterVisible` and `Layouts::scroll_center_visible`: takes the row-0 slots fully inside the viewport, centers their span by setting the offset to `(start + end - viewport) / 2` clamped to `scroll_bounds`, and enables end margins exactly like an explicit `center-column` (cleared by the next reveal or pan). Returns false when nothing is fully visible or the offset does not change. Tests: layout (offset -246 for two 250px columns in a 1000px viewport, second call no-op) and parse. Nested/native: not run.

## 0.91.8 — `move-column-to-index`

- Added `ColumnAction::MoveToIndex(usize)` (`move-column-to-index:<n>`, 1-based, `0`/non-numeric rejected at parse) and `Layouts::scroll_move_column_to`, a clamped variant of `scroll_move_column` through `edit_scroll_columns`. Like `MoveToEnd` it is allowed on grouped/fullscreen windows. Tests: parse cases and exact/clamped/no-op moves in the existing column-edit test. Nested/native: not run.

## 0.91.7 — `reload-config` action

- Added `Action::ReloadConfig` (`reload-config`, no argument) dispatched to `Smallvil::reload_config`, the same path the watcher uses, so diffing, toasts and handlers are unchanged. `tidectl reload` is shorthand. Parse test added; DOCUMENTATION actions list updated.
- Nested: with a private compositor, appending `gaps = 33` was applied by the watcher, then `tidectl reload` logged a no-op reload. `load-config-file <path>` is deliberately not added (arbitrary-path config swap needs a design decision about includes and persistence).

## 0.91.6 — Close returns to the most recently used window

- `repair_keyboard_focus` (non-Ocean) now picks the first visible `focus_history` entry rendered on the removed window's output before the old topmost-`Space` fallback. `detach_mapped_toplevel` already prunes the closed surface from the history, so the choice is the previously focused window; the Scroll camera follows through normal focus reveal. Ocean path and the pointer-based focus-follows-mouse branch unchanged.
- Regression: extended the real-protocol `tiled_fullscreen_round_trip_does_not_relock_surface_state` child test with a third window; closing it after focusing tile-one must focus tile-one (fails against the old fallback, which picked tile-two). Native check owed.

## 0.91.5 — Scroll gesture direction option

- Added `ScrollConfig::gesture_invert` (default `false`), parsed as `scroll.gesture_invert` with the existing `set_bool`. `update_scroll_gesture` negates the per-update strip delta after the `gesture_distance` scaling, so the release snap (which reads the resulting offset) follows automatically. Swim, Ocean and action swipes are unaffected.
- Config test covers default and `true`. Docs: DOCUMENTATION scroll table/example, TECHNICAL_REPORT scroll guide.

## 0.91.4 — Ebb Phase 2: trim out-of-view caches

- Added `ebb/trim.rs` (pass timing, weak hidden clocks, bounded reports), `ebb/pressure.rs` (optional PSI), `state/ebb_trim.rs` (visibility, pass execution, PSI registration), `share/defaults/ebb.wave`, `tidectl ebb init/run`, and per-app `rule { ebb }`. No new dependency, thread or service.
- Eligibility: only `render.gpu` rebuildable caches (backdrop textures, layer alpha masks, depth schematics, custom-shader stage targets) and dead-output solid buffers. Protected: every current render placement on every output, all mapped layer surfaces, pinned and fullscreen windows; unknown placements protect everything. Caches are trimmed only after a per-mode hidden delay (low 30m, balanced 10m, aggressive 2m); deep passes skip the delay and additionally shrink maps at least 4× oversized. Close snapshots, client buffers and live frames are never evicted.
- Passes run from the existing backend maintenance tick under a 1–10 ms `pass_budget`, never during a frame, IPC reply, grab, structural animation, camera movement or capture consumer. Manual requests coalesce; a cooldown of `check_every` prevents hammering. Visibility is rechecked against fresh placements inside the pass (`refresh_space` first, covering Classic cached output membership for a just-mapped window), not trusted from the hidden clock.
- `ebb_after_texture_cleanup` now performs the heap trim only when a pass queued both cleanup and heap work; nested cleanup sweeps its renderer first. Caps gate cache and heap trimming together, with the existing 90 % hysteresis and blocked-retry finding.
- Pressure uses the kernel PSI interface only: `MEMORY_PRESSURE_WATCH`/`WRITE` when systemd provides it, else the unified cgroup’s `memory.pressure`, else `/proc/pressure/memory`; the fd is validated by `statfs`/path before a trigger is written, and a private epoll wrapper translates `POLLPRI` to calloop READ. Unavailable PSI falls back to sampled system availability (10 % balanced, 15 % aggressive).
- `ebb.wave` is generated with `include "ebb.wave"` on first run; `tidectl ebb init` backs up the main file, preserves symlinks/permissions, refuses to shadow inline `ebb { }`, and never overwrites an existing file. IPC gains `ebb-run` (`deep` flag).
- Verification: 738 tests (706 compositor + 23 tidectl + 9 wavefmt), fmt, both strict Clippy variants, debug build. Isolated fixtured tests cover visibility/protection, caps, per-app off, budget exhaustion, dead handles, init idempotence/symlinks/inline refusal, PSI payload bounds, and shader-stage trimming retaining clocks. **Not run in a real session**: live cache trimming, PSI firing, screens-off passes, `tidectl ebb init` against the maintainer’s config and long-run behavior remain for Fiw. Phase 3 (per-app reports, shell pressure event, 24 h/8 h-away soak) is not implemented. CHANGELOG/TODO/worklog updated; no native claim.

## 0.91.3 — Package the measured NVIDIA memory-reuse profile

- Added `share/nvidia/50-tidewm.json`, matching the native-tested profile (`GLVidHeapReuseRatio = 0`, process `TideWM` only). Arch/Gentoo install data plus the standard `/etc` profile, with normal configuration protection; the source installer preserves an existing profile. Nix packages include the data and the NixOS module wires `/etc` through a default-on `programs.tidewm.nvidiaProfile.enable` option. No driver dependency is added.
- Host-side doctor checks mapped proprietary NVIDIA OpenGL libraries in the selected compositor, rather than inferring use from globally loaded GPU modules. It reports the bundled profile’s presence, skips customized/unreadable files or explicit profile disabling, and warns that a missing profile is optional. It does not claim to evaluate NVIDIA’s complete precedence/parser or the live effective setting.
- Native A/B on one machine, driver 595.104.02, same output modes/scales and five screenshots per output: process GPU 71→109 MiB without vs 41→49 MiB with the profile; four repeated rounds stayed flat. PSS grew 24.035 MiB in both runs, with zero Ebb heap trims. This is one live-desktop comparison, not a universal hardware or long-run guarantee. No RAM/leak-fix claim.
- No compositor renderer or Ebb behavior changes. Documented package paths, standalone user setup, relog requirement, customization and rollback.

## 0.91.2 — Ebb Phase 1: watch and tell

- Added `config/ebb.rs`, a bounded telemetry coordinator, maintenance integration for native and nested backends, `ebb-stats` IPC / `tidectl ebb stats`, and the `ebb` subscription channel with `ebb-warning`. No new dependencies or threads.
- Samples reuse perf’s PSS reader and texture estimate; missing kernel signals remain null. Recent history has 1,440 slots, with 168 older hourly aggregates. Owner detail is kept for the latest sample only. No persistent telemetry files.
- Reports sustained PSS/texture/fd growth and continuous away-period growth; growth requires enough evidence and is described as observed, without claiming attribution or a leak fix. Retained-reference audits include hidden owners (workspace/Ocean trees, parked group members, swallowed windows and Depth Deck), GPU/per-window maps and disconnected-output caches. Audits do not delete owner state.
- `check_every` clamps to 10s–10m with diagnostics. Animation deferral is capped at one check interval so continuous borders cannot starve telemetry; grabs always postpone sampling. Warn when a sample exceeds 2 ms.
- After native Smithay cleanup, glibc `malloc_trim(0)` is gated by idle time, animation/grab checks, mode and optional caps. Caps use 90% hysteresis; an unsuccessful over-cap trim blocks retries until the gate clears or changes. No cache eviction in Phase 1; caps are soft gates, not enforced memory limits. musl skips heap trimming.
- Size lowering uses exact decimal parsing before Lua conversion; serialization falls back to bytes when preserving a larger unit would lose precision.
- Full hidden-cache trimming, pressure-triggered passes, per-app accounting and `ebb init/run` remain later phases. NVIDIA driver-profile packaging remains gated on native A/B evidence; no profile is installed by this release.

## 0.91.1 — Wave memory size literals

- Added typed whole-byte sizes to Wave: decimal `B`/`KB`/`MB`/`GB`, binary `KiB`/`MiB`/`GiB`. Arithmetic retains the left operand’s unit; results must be finite nonnegative whole bytes within Lua’s exact integer range. Variables, lists, lowering and eval preserve size values. Parser/evaluation regression coverage includes mixed units and invalid arithmetic.

## 0.91.0 — `config.rs` split (plan step 9)

- Layout approved by Fiw 2026-10-28: by domain (each file holds a domain's config types, their `Default`/`impl`s and the `apply_*`/`lower_*` functions that fill them), caller paths kept through explicit re-exports from `config/mod.rs`, tests moved verbatim.
- `491bd32` renames `config.rs` to `config/mod.rs` (no content change); `45b4fae` moves the 4,279-line `mod tests` body to `config/tests.rs` (rustfmt re-indent plus two dropped trailing commas).
- One commit per domain, each a verbatim move of whole top-level items plus their `impl` blocks: `defaults.rs` (`d5a0209`), `diff.rs` (`3292922`), `files.rs` (`eed2875`), `values.rs` (`841bec1`), `actions.rs` (`1e88c11`), `shaders.rs` (`480b58e`), `devices.rs` (`61f6c1a`), `rules.rs` (`e12ee0c`), `decoration.rs` (`08c1ae3`), `animation.rs` (`ad0878a`), `spatial.rs` (`b3d2617`). Where rustfmt rewrapped a line after a move, that is a separate `style:` commit.
- `config/mod.rs` keeps `Config`, `RawConfig`, `lower_entries` and the top-level assign/block dispatch: 1,598 lines (was 14,441). Largest domain file: `animation.rs`, 1,796 lines.
- Visibility: only `pub(super)`, and only where the compiler shows a use from `mod.rs`, a sibling domain or the tests (93 lines, each listed in its commit message and in `.hermes/worklogs/config-split-2026-10-28/whole-split-identity.json`). Test-only uses are imported under `#[cfg(test)]`. No accessors, no renames, no behavior or config-surface change; no file outside `config/` changes.
- Whole-split identity vs `491bd32`: all 273 item blocks present; 270 byte-identical apart from added `pub(super)`, 3 differ only by rustfmt rewrapping; tests identical ignoring whitespace.
- Each move commit: 712 tests, strict Clippy (all and default features); each `style:` commit adds fmt. All-feature release build; nested matrix with subscribers 61/0 vs `.211`. Not run natively yet.

## 0.90.211 — Substates `InputState` and `RenderState` (plan step 8d–8e)

- Field lists approved by Fiw 2026-10-28: nested render groups, focus fields in `InputState`, compositor UI (`toast`, `config_error_overlay`, `overview`, `minimap_peek`, `depth_deck_overlay`, `welcome_hint`, `builtin_wallpaper`, `screencast_picker`) left on `Smallvil` for a later `UiState`. `seat` and the protocol `*_state` globals stay on `Smallvil`.
- `cfb7193` (8e): `InputState` in `state/focus.rs`, reached as `self.input`, 28 fields: focus authority (`window_focus`, `on_demand_layer_focus`, `keyboard_focus`, `focus_history`, `cycling_focus`, `popup_grab`), key/bind state (`active_mode`, `rescue_keybinds_active`, `helper_keys_down`, `keyboard_layout_state`, `virtual_keyboard_keymap`, `configured_keymap`, `minimap_trigger_down`), pointer grabs and gestures (`compositor_gesture`, `suppressed_pointer_buttons`, `classic_tile_drag`, `floating_dragging`, `scroll_pointer_refresh_pending`, `last_pointer_motion`, `cursor_idle_timer_armed`, `last_activity`), cursor (`cursor_status`, `dnd_icon`, `cursor_theme`) and devices (`known_input_devices`, `input_device_outputs`, `is_lid_closed`, `is_tablet_mode`). 187 sites. `reconcile_keyboard_focus` remains the only writer of seat focus.
- `d94e90a` (8d 1/3): `RenderState` in `state/render.rs`, reached as `self.render`; `render.gpu: RenderGpuState`, 22 fields: the twelve built-in shader programs, the custom-shader cache, and `backdrop_textures`, `layer_alpha_masks`, `layer_dim_buffers`, `window_frame_snapshots`, `depth_schematics`. This is where Ebb's accounting attaches. 108 sites.
- `45636bd` (8d 2/3): `render.windows: RenderWindowsState`, 7 fields: `window_opacity`, `window_glass_modes`, `window_shader_assignments`, `layer_shader_assignments`, `glass_anim`, `window_depths`, `depth_last_tick`. 62 sites.
- `f400c55` (8d 3/3): `render.motion: RenderMotionState`, 21 fields: ripples, window open/cascade/move/closing animations, workspace transitions and glides, depth transitions, swim/workspace-scroll cameras, per-output Ocean canvases/caustics/compasses, the depth background with its timer/deadline, `snap_preview`, `redraw_requests`, `redraw_wakeup`, `native_render_stats`. 185 sites; `config.caustics` untouched by the receiver filter.
- Pure path moves: no accessors, no forwarding, no behavior change; each commit's non-structural files are identical to their parent after whitespace/rustfmt-brace normalization. Mover, wrapper (`nest_render.py`) and receipts: `.hermes/worklogs/substates-2026-10-28/`.
- Each commit: 712 tests, fmt, strict Clippy (all and default features). All-feature release build; nested matrix with subscribers 61/0 vs `.210` and `.209`. Not run natively yet.

## 0.90.210 — Substates (plan step 8a–8c)

- `7fec946` (8a): `IpcState` in `state/ipc.rs`, reached as `self.ipc`: `subscribers`, `seen`, `flush_token`, `next_subscriber_id` (the `ipc_` prefixes dropped inside the group).
- `8c04c3f` (8b): `FloatPhysicsState` in `state/physics.rs`, reached as `self.physics`: the 13 viscosity, sway, float-physics, currents and buoyancy fields, names unchanged. `floating_dragging` stays on `Smallvil` (grab state).
- `9282d85` (8c): `WorkspaceState` in `state/workspace.rs`, reached as `self.spatial.workspaces`: `layout`, `floating_workspace`, `pinned`, `pseudo_tiled`, `scratchpad_previous`, `scratchpad_named`, `workspace_previous`, `workspace_step_output`, `workspace_created_empty_fired`, `output_pins`, `classic_depth`. `ocean` moves to `self.spatial.ocean`. `SpatialState` drops its `Copy`/`Clone`/`Debug` derive and `hit_tests_through_space` takes `&self`. 594 + 194 use sites gain the path step only; rewrites were limited to `self`/`state`/`data` receivers, and the three XKB `state.layout` sites in `virtual_keyboard.rs` were restored by hand. A whitespace- and rustfmt-brace-normalized comparison shows no other change outside `mod.rs`, `init.rs` and `workspace.rs`. `SpatialState`, `WorkspaceState` and the moved fields stay `pub` like `layout`/`ocean` were: narrowing them exposes test-only `Layouts::ratio_at`, `OceanSpace::{jump_to_bookmark, smart_tiling_target, view_delta_to_world}` and `rectangle_gap_distance` to the dead-code lint (left for a separate cleanup).
- Pure path moves: no accessors, no forwarding, no behavior change. Mover and site receipts: `.hermes/worklogs/substates-2026-10-28/`. Kept out on purpose: Scroll/swim cameras (render), `fullscreen`/`maximized`/`groups` (engine-neutral overlays).
- 712 tests, fmt, strict Clippy (all and default features) after each step; all-feature release build; nested matrix with subscribers 61/0 vs `.209` (`state-7c`). Not run natively yet.

## 0.90.209 — `SpatialState` boundary (plan step 7)

- `0f96644`: `SpatialOwnership { Workspaces, Ocean }` and `WorkspaceProjection { Classic, Scroll }` with `SpatialEngine::ownership()`/`projection()`. Every runtime engine check now names the axis it tests; `uses_workspaces()` is gone. Equivalent case by case; site receipt in `.hermes/worklogs/spatial-state-2026-10-28/`.
- `c782b28`: `Smallvil::spatial: SpatialState { engine }` is the only running-engine value (132 reads); only `migrate_spatial_engine` changes it. `config.spatial_engine` is just the file's request: reload migrates whenever request and running engine differ, and a refused migration no longer patches the config. Observable behavior is unchanged (a refused switch retries on the next reload; after a live `engine:` action a reload returns to the file's engine). New real-protocol test for the refused path.
- `4b2bd74`: `SpatialState::hit_tests_through_space()` names the real hit-testing axis (Space for Classic, render placements for Scroll and Ocean). The planned per-operation dispatch was shrunk with Fiw's approval: focus targeting already dispatches once, `map_toplevel`'s Ocean checks are interleaved with shared logic, and output removal is engine-neutral.
- Each commit: 712 tests, fmt, strict Clippy (all and default features); nested matrix with subscribers 61/0 vs `.208`. Design: `.hermes/worklogs/spatial-state-design.md`. Not run natively.

## 0.90.208 — Scratchpads and floating order across engine changes

- `92b549f`: Classic→Ocean used to turn scratchpad workspace 0 into a reef exactly over workspace 1, and a named scratchpad into a reef at `x = i32::MAX`. Ocean→Classic then renumbered the overlapping reefs nondeterministically (a normal tile could come back on workspace 2), and scratchpad windows came back as visible ordinary workspaces. Scratchpad trees and unpinned scratchpad floaters now stay in `layout`/`floating_workspace` for the duration of Ocean (it renders neither) and return untouched. A shown scratchpad points the camera at its origin workspace; pinned floaters still migrate. `Layouts::drain_for_migration` takes a keep predicate.
- Every engine change also moved floating windows in `HashMap` order. `migrate_spatial_engine` now records the stacking order before unmapping (Space bottom-to-top, or Ocean's `floating_stack`); `drain_for_classic` returns floaters front-to-back, and Classic→Ocean and the final remap keep that order.
- `407645c`: real-protocol test on two outputs taking tiled windows on two workspaces and both outputs, a floater, a pin, a tab group and a fullscreen window through Classic→Ocean→Scroll→Classic→Scroll→Ocean→Classic. One owner per window at every step; focus, pin, fullscreen, group and floating state unchanged; exact membership on every return. The new scratchpad/stacking test fails on the old code and passes three runs in a row.
- 711 tests, fmt, strict Clippy (all and default features); nested matrix with subscribers 61/0. Invariants table: `.hermes/worklogs/spatial-invariants.md` (plan step 6). Not run natively yet.

## 0.90.207 — Explicit imports in the state child modules

- `d0ea005` replaces `use super::*` in all 13 `state/` child modules with explicit imports: the external paths each module uses plus `use super::{...}` for parent types and free helpers. Two accessibility-only imports in `session.rs` are feature-gated. `state/mod.rs` drops imports only its children used; its tests module keeps `use super::*` and imports `RenderElementStates`, which only tests use.
- Everything after each import block is byte-identical to `ba8b06a`. No visibility, ownership or behavior changes.
- fmt, 709 all-feature/all-target tests, strict Clippy (all and default features), all-feature release build pass; screencast-only and accessibility-only checks are clean. Nested matrix with subscribers: 61 observations, 0 differences vs `.206` and the fixed baseline. Native activation of `.203`–`.207` has not been run.

## 0.90.206 — Complete the mechanical state domain moves

- Five separate mechanical commits move the remaining 188 methods into `effects.rs` (40), `physics.rs` (34), `ocean.rs` (18), `groups_depth.rs` (36), and `spatial.rs` (60). Spatial explicitly includes `refresh_space` and `space_output_owner`, which were missing from the older split inventory. The parent retains fields, shared types, free helpers and tests; its now-empty `impl Smallvil` is removed. All 351 original state methods now live in 13 domain modules.
- Bodies, documentation and attributes remain unchanged. Required private helpers become only `pub(super)` for existing cross-module callers, enumerated in each move commit. Formatting of widened signatures/module boundaries is isolated in separate commits. No accessors, new forwarding methods, dependencies, ownership changes, spatial-model redesign or configuration changes. Version/changelog metadata is separate from relocations.
- Each move passes 709 all-feature/all-target tests and strict Clippy. Final fmt, full suite, all-feature/default-feature strict Clippy and all-feature release build pass. All 61 nested state/capture observations match the fixed baseline and `.205`, with subscriber checks passing. A whole-split check proves all 351 method bodies and the Smallvil fields byte-identical to the pre-split source. Native activation of the accumulated moves has not been run; explicit-import cleanup remains a separate next step.

## 0.90.205 — Extract focus, Scroll and session domains

- Three separate mechanical commits move 102 methods from `state/mod.rs` to `focus.rs` (57), `scroll.rs` (19) and `session.rs` (26). Fields, shared types, free helpers and tests remain in the parent, which shrinks from 13,456 to 10,350 lines. Method bodies/docs and accessibility feature guards are unchanged. A separate formatting commit wraps one widened helper signature; version/changelog metadata is separate from the moves.
- Required private-to-`pub(super)` changes preserve existing callers: focus — `release_popup_grab`, `refocus_after_hide`, `neighbor_in_direction`; Scroll — `queue_scroll_pointer_refresh`, `scroll_axis_step`, `scroll_focus_target`, `anchor_scroll_floaters`, `rescue_scroll_floaters`, `floating_bounds`, `scroll_columns_changed`; session — `lock_focus_target`, `handle_client_disconnect`, `schedule_accessibility_sync`. Existing public visibility stays unchanged; no private method becomes `pub(crate)`, and no accessors, forwarding methods, dependencies or behavior changes are added.
- The unchanged 709-test all-feature/all-target suite and strict Clippy pass after every move. Final fmt, full suite, all-feature/default-feature strict Clippy, and all-feature release build pass. All 61 nested state/capture observations match both the post-fullscreen-fix baseline and `.204`, with all-events/engine-only subscriber checks passing. Native activation of this batch has not been run.

## 0.90.204 — Extract config reload, workspace and render domains

- Three separate mechanical commits move 53 methods from `state/mod.rs` into `config_reload.rs` (9), `workspace.rs` (23) and `render.rs` (21). Method bodies, documentation and attributes remain unchanged; the struct, fields, shared types, free helpers and tests stay in the parent. `state/mod.rs` falls from 16,412 to 13,456 lines. One version/changelog commit records the batch separately from the relocations.
- Required private-to-`pub(super)` visibility changes preserve the existing call graph: `has_lua_handler`; `resolve_window_rules_on_workspace`, `workspace_of_surface`, `apply_workspace_switch`; `placement_visual_sample`, `rendered_rect_on_output`, `request_surface_redraws`, `placement_physical_rect`. Existing public visibility is retained; no private method becomes `pub(crate)`. No accessors, forwarding API, duplicated authority, dependencies or behavior changes.
- Each move passes the unchanged 709-test all-feature/all-target suite, fmt and strict Clippy. Final batch fmt, full suite, strict Clippy and all-feature release build pass. All 61 nested state/capture observations match both the post-fullscreen-fix baseline and `.203`; all-events and engine-only subscriber checks pass in Classic, Scroll and Ocean. Native activation of this batch has not been run.

## 0.90.203 — Extract state IPC event and subscriber coordination

- Move the six approved methods `emit_state_change_events`, `ipc_seen_state`, `emit_ipc_event`, `flush_ipc_subscribers`, `arm_ipc_flush_timer` and `remove_ipc_subscriber` verbatim into `state/ipc.rs`. IPC fields, shared types and tests remain in `state/mod.rs`; `has_lua_handler` stays with configuration coordination.
- No visibility changes: the existing `pub(crate)` entry points stay unchanged and the two internal helpers remain private. No behavior changes, forwarding methods, dependencies or method-body formatting. The pure relocation and version/changelog update are separate commits.
- Validation: 709 all-feature/all-target tests, fmt, strict Clippy, all-feature release build, and 61 nested state/capture observations identical to the post-fullscreen-fix baseline. Live all-events and engine-only subscribers verify event delivery and filtering in all three engines. Native activation of this move has not been run.

## 0.90.202 — Extract the compositor initialization domain

- Rename `src/tide_core/state.rs` to `state/mod.rs` and move only the approved `Smallvil::new` and `init_wayland_listener` methods verbatim to `state/init.rs`. The struct, fields, shared types, free helpers, remaining methods and tests stay in the parent module. The child uses `use super::*` plus initialization-only imports moved out of the parent.
- No method or field visibility changes, forwarding methods, dependencies or behavior changes. The relocation is a separate commit from this version/changelog update; method text is checked byte for byte against the preceding source.
- Validation: 709 locked all-feature/all-target tests, fmt, strict Clippy, all-feature release build, and all 61 nested runtime observations/capture hashes identical to the post-fullscreen-fix baseline. Native startup after a maintainer relog also verifies both outputs, a fresh Wayland connection, roleless surface create/commit/destroy and continued IPC response.

## 0.90.201 — Avoid a recursive surface lock on tiled unfullscreen

- `do_unfullscreen` resolves `tiled_rect_for_surface` before entering `ToplevelSurface::with_pending_state`. Smithay holds `PrivateSurfaceData` throughout that closure; BSP layout reads client size hints through `leaf_minimum`/`with_states`, which reacquired the same mutex and froze the event loop when another tile was present. Both the keybind/IPC toggle and client `unset_fullscreen` share this path. No layout or floating-restore behavior changes.
- Reproduced with two real GTK clients in a private virtual KWin host before changing code. All-thread GDB backtraces from the unstripped debug build identify the recursive lock. One tiled client alone passes.
- Regression: `tiled_fullscreen_round_trip_does_not_relock_surface_state` creates two real xdg-shell clients, exercises WM toggles and client requests on each, verifies restored configure size/focus/layout ownership and a subsequent Wayland round trip. A bounded child process makes a deadlock fail the test instead of hanging the suite; the test failed on the old code before applying the fix.

## 0.90.200 — Idle texture-cache sweep on every GPU node

- Smithay frees dropped GL textures, EGL images and buffers only in `GlesRenderer::cleanup`, which runs on `unbind` after each rendered frame and on no-damage/direct-scanout `render_frame` calls, and only for the renderer that drew. Two gaps followed. Anything released after an idle desktop's last frame (a hidden-workspace window closing, a backdrop or capture texture dropped outside a frame) stayed queued until the next frame. Render-only GPU nodes, which hold cross-GPU imports in `GpuManager`, were never swept, because `ImportBridge::cleanup_texture_cache` only reaches the primary renderer.
- The udev maintenance timer (≈1 s idle period, not tied to frames or outputs) now calls `GpuManager::cleanup_texture_cache` (upstream `347b2b30`) at most every 5 s (`TEXTURE_CACHE_CLEANUP_INTERVAL`), through `UdevGpu::cleanup_texture_caches`. It is skipped while the DRM device is paused (VT switched away) and uses `try_borrow_mut`, so it can never collide with a render. Upstream `79bbed5e` makes the context current only when its destruction queue is non-empty, so an idle node is not woken from runtime suspend (Smithay #2178/#2180). This is the call site plan §3 deferred to after the migration, and the basis of Ebb's `low` level.
- No dGPU/iGPU, vendor or output-specific logic; the winit backend is unchanged (single host-owned renderer). Native evidence owed: no unexpected GPU wake or frame stutter, and memory after closing windows on a hidden workspace.

## 0.90.199 — Monitor screencasts outlive a disconnected output

- Native report on `.198`: OBS capture of HDMI-A-2 broke after the monitor was powered off. Session log: `Output disconnected` at 01:59:29; OBS's stream went `streaming` → `paused` at the same second and stayed there, and its `tidewm-screencast-HDMI-A-2` node was gone. Cause (TideWM, not the migration): the compositor-side `FrameRequested` handler called `FrameTarget::close()` when the named output was missing, so the PipeWire worker stopped and removed its node, but the portal session was never told (no `impl.portal.Session` `Closed`), leaving the consumer on a dead stream that a returning monitor could not revive.
- Fiw chose keep-and-resume over a clean `Closed`: a missing output now calls `FrameTarget::skip()`, which clears the pending flag and keeps the last frame. The node stays, the SHM path keeps publishing the held frame, and each process cycle re-requests by connector name, so capture resumes on its own when an output with that name returns. A returning output at a different mode still hits the existing size check and ends the stream. The DMA-BUF path already returned an empty chunk for a missing output. Window casts are unchanged (their window migrates to a surviving output).
- Test: `skipped_frame_keeps_last_picture_and_allows_a_new_request`. Native power-off/on retest owed.

## 0.90.198 — Vanilla Smithay migration

- `smithay` and `smithay-drm-extras` move from `ff5fa7d` (2026-04-24) to upstream master `6b37edc` (229 commits). The range includes the layer-shell null-buffer reset `0565e70a` the pin comment requires, and Smithay #2080's leak fixes: per-surface multi-GPU texture cache cleanup on destroy, PBO free on `ExportMem` error paths, EGLImage destroy on failed import, the thread-safe Dmabuf/GBM export cache, and the SHM damage clamp. No fork: TideWM depends on vanilla upstream.
- Dispatch: every `delegate_*!` macro is replaced by one `smithay::delegate_dispatch2!(Smallvil)` (and `State` in the protocol test fixture). TideWM's hand-rolled protocols (screencopy, gamma, output management/power, ext-workspace, wlr foreign toplevel, tearing control, Hyprland toplevel export) keep their own `Dispatch`/`GlobalDispatch` impls; they coexist with the blanket impl and can move to `Dispatch2` later.
- Input timestamps are `InputTime`: backend events use `Event::time()`; synthesized events (stuck-key release, popup/grab teardown) use `InputTime::now()`, which shares libinput's `CLOCK_MONOTONIC` base instead of compositor uptime. The accessibility key monitor takes microseconds from it.
- Tablets: ported to `input::tablet` (`add_wp_tablet`/`add_wp_tool`, `TabletSeatHandler::ToolFocus = WlSurface`, event structs, one `AxisFrame` per event built by `tablet_axis_frame`, `frame()` after each event), following anvil.
- Virtual keyboards follow Smithay's new model: a `zwp_virtual_keyboard_v1` is an input device fed through `VirtualKeyboardHandler` into `process_input_event`, so its keys reach binds, grabs, idle and focus (Fiw chose this over keeping the literal passthrough). `handlers/virtual_keyboard.rs`, adapted from niri: the device's keymap is swapped onto the seat keyboard only when its `KeymapFile` id differs, the configured keymap is restored (with the layout and Caps/Num Lock from before the swap) on the next physical key, device removal or a successful xkb reload, keys an input method forwards while it holds the grab use `input_forward_bypassing_grab` to avoid a loop, and virtual keys use the device's `KeyboardSource` so they don't release a physically held key. `MappedInputDevice::virtual_keyboard()` identifies the device.
- Other API moves: `TextInputActivation` (default no-op hooks); dmabuf tranches take explicit flags (`TrancheFlags::empty()` for render-node tranches, `Scanout` unchanged) and the feedback version range `4..=6`; `DmabufBuilder::add_plane` drops the plane index; winit 0.31 (`WindowAttributes::with_surface_size`, refresh rate via `current_video_mode()`).
- Smithay moved its math from `cgmath` to `glam`; TideWM follows (`glam` 0.33 replaces `cgmath`). The rounded-clip `surface_input_to_geometry` builds the same matrix chain with `Mat3`, converting `Transform::matrix()`'s `Affine2`.
- The `.197` texture-fencing factory stays: upstream `GlesRenderer` still creates a `glFenceSync` per texture read/write behind `Capability::Fencing`.
- Verification: four gates pass (707 tests, unchanged count). Nested on the new build: Scroll/Classic/Ocean render with rounded clipping, borders, shadows and toasts; live engine hot-reload Scroll→Classic→Ocean→Scroll keeps both windows; workspace switching, grim capture, close and quit work. A throwaway `zwp_virtual_keyboard_v1` client confirmed virtual `Super+H` fires `focus-left`, an identical keymap is not swapped, and a different keymap is swapped in and the seat keymap restored byte-identical on destroy. A/B against installed `.197`: identical frames after a Scroll→Classic migration (an off-screen window shows blank until redrawn on both builds, so pre-existing). Not checked: native udev (both monitors, DRM scanout, VRR, cursor plane, DPMS, hotplug, PipeWire/portal capture, tablets, real IMEs) — that needs Fiw's install and relog.

## 0.90.197 — Unshared GPU renderers without per-texture fencing

- With `Capability::Fencing`, Smithay's `GlesRenderer` inserts a `glFenceSync` after every textured draw (`update_read`, `render_texture_from_to`) and after every memory/SHM upload (`update_write`), so a context sharing the texture can wait on it. niri #4729 / Smithay #2239 report that the NVIDIA driver retains ~18 B per fence even after `glDeleteSync`; read fences are created once per sampled element per frame. Without the capability Smithay emits no sync on an unshared context (`glFinish` only when shared), its own GLES2 path.
- udev now builds every GPU node's renderer through `GbmGlesBackend::with_factory(backend::multigpu::new_renderer)` instead of `with_context_priority(High)`: a high-priority `EGLContext::new_with_priority` (unchanged), then `GlesRenderer::with_capabilities` with every supported capability except `Fencing`. `renderer_capabilities` keeps the full set and warns if a context is ever shared (`EGLContext::is_shared`, which is only true for `new_shared` contexts; TideWM creates none). The factory also covers render-only GPUs added later, because `GbmGlesBackend::enumerate` runs it per new node.
- Kept: `ExportFence` (frame `SyncPoint`s for KMS in-fences, `needs_sync` waits and `MultiRenderer` cross-GPU copies), instancing, blit, 10-bit, renderbuffers, debug. No other thread uses GL: PipeWire and D-Bus threads only touch CPU memory.
- Not removed: `GlesFrame::finish` on a texture target calls `update_write` unconditionally (pinned `ff5fa7d` `gles/mod.rs:2496`), so offscreen passes (backdrop capture, glass, shader effects, caustics, transitions, captures) still create one write fence each. That needs a Smithay change and is only pursued if native measurements show remaining growth. The nested winit backend still builds its renderer inside Smithay and is unchanged.
- Tests: `backend::multigpu::tests` checks that only `Fencing` is dropped for an unshared context, that a shared context keeps everything, and builds a real renderer through the factory on Mesa's software EGL device (skips without one), asserting `Fencing` is absent; on llvmpipe the result keeps `ExportFence` and every other capability. Native before/after: a 60-minute idle sample on installed `.196` (`reaper-baseline-2026-10-27/idle196/`) is the "before", though the relog cut it to 7 minutes (162 → 170 MiB nvidia process memory). "After" on installed `.197`, desktop untouched: idle 60 min 140 → 141 MiB with flat PSS, against ~+40 MiB/h on the `.192` idle run; 3×OBS 60 min flat at 152 MiB, PSS slope −3.8 MiB/h (`.196`: 154–155 MiB flat, +1.9 MiB/h). This is a correlation across builds and sessions, not a controlled A/B, and NVIDIA exposes no per-fence counter, so no fence count is claimed. No CPU/GPU-busy change is claimed.

## 0.90.196 — KDE server-decoration requests stop looping

- `KdeDecorationHandler::request_mode` unconditionally answered every `request_mode(Client)` with `mode(Server)`. Firefox/GTK answers each `mode` event with another `request_mode(Client)`, producing ~16k 12-byte round trips/s, ~45k event-loop iterations/s and ~47% of one core in the 2026-10-27 audit. The xdg-decoration equivalent was silenced in `.151/.152`; the `.151` note assumed the KDE path could not form the same loop. The protocol's own `mode` description says the client may request again after any event and makes loop prevention the compositor's responsibility; Smithay's KDE decoration docs say the same.
- `new_decoration` now sends the protocol-required initial `mode(Server)` once per decoration object. `request_mode` records nothing and sends nothing; the manager's default mode is already Server, so a refused client-side request stays on the advertised server-side policy. No timers, throttling, global state or per-decoration state were added. A replacement decoration object gets its own initial event from `new_decoration`.
- New real-protocol test `handlers::kde_decoration_test::kde_decoration_announces_server_side_once` creates a decoration through a raw Wayland client, sends 16 `request_mode(Client)` and 16 `request_mode(Server)` requests, and asserts exactly one initial `mode(Server)` and no replies; it also releases and recreates the object and checks the new object advertises once. It fails on the old handler with 16 replies and passes after the fix.
- The xdg-decoration tests remain unchanged and passing. **Native verified 2026-10-27 after Fiw installed .196 and relogged:** `tidectl perf --window 10` measured 12.7% of one core (was ~47%) with the same four windows, two 60 fps mpvpaper wallpapers, YouTube and the animated focused border; a 3 s `perf trace -p $(pgrep -x TideWM) -s` sample dropped from 2,509,224 to 164,258 events (`epoll_pwait` 135,417 -> 5,923, `sendmsg` 135,286 -> 2,965, `recvmsg` 267,149 -> 3,162, `timerfd_settime` 136,582 -> 8,027), and the repeated 12-byte Firefox decoration pair is gone. The compositor spent 2.48 s of the 3 s sample blocked in `epoll_pwait`. Remaining CPU is normal composition; the separate framebuffer-churn/empty-frame-retry findings were not touched.

## 0.90.195 — Refocus the remembered window after hiding a workspace

- `refocus_after_hide` picked the topmost `Space` element on the output. Scroll re-maps columns in strip order, so that was always the last column. It now takes the most recent `focus_history` entry mapped on the output, falling back to stacking order. `map_toplevel` inserted next to `intended_window_surface()`; when that was not on the target strip (launcher layer, other output) `Layouts::insert` appended the column at the end. The anchor is now that focus if it is on the same (output, workspace), else the most recent `focus_history` entry there, matching niri's per-workspace `active_column_idx + 1` insert. Camera offsets were already per (output, workspace) in `ScrollState`. niri's close-restores-previous-view-offset is not replicated. 703 tests, strict Clippy pass; not yet verified natively.

## 0.90.194 — Owner-aware output membership for Scroll strips

- `Space::refresh` sends `wl_surface.enter`/`leave` from bounding-box overlap alone. Scroll keeps off-screen columns (and `float_anchor = strip` floaters) at strip coordinates in the shared global space, so a column scrolled past DP-4's right edge overlapped HDMI-A-2's rectangle and entered it without ever being drawn there. Native repro on `.192` (2026-10-27): a GTK probe on DP-4 at x=1863 received `enter(HDMI-A-2)` while still on DP-4's strip; GTK/Firefox then read HDMI geometry and its integer scale 2.
- New `tide_core::window_space::WindowSpace` wraps `Space` with a private `SpaceElement` newtype around `Window`. A window may carry an owner output (stored in its user data); `output_enter` for any other output is turned into a leave. `set_output_owner` applies a change immediately (leave forbidden outputs, enter newly allowed overlapping ones) because `Space::refresh` only re-announces an output when the overlap rect changes. The wrapper mirrors the `Space` subset TideWM uses with plain `Window`s, so call sites are unchanged; `outputs_for_element` applies the rule, while `elements_for_output` keeps Smithay's geometric cache for rendering.
- `Smallvil::refresh_space` assigns owners before every refresh: Scroll tiles own `layout.output_of`, strip floaters own their floating tag output, everything else (Classic, Ocean, ordinary floats) stays geometric. All direct `space.refresh()` calls and `backend::scene::prepare_render_scene` go through it.
- Regression: real protocol test with two bound `wl_output`s side by side and two Scroll columns; focusing the first puts the second at x=1000..2000 over the neighbour output, and neither surface may receive `enter` for it. Verified to fail without the owner rule (`surface 14 entered the neighbour output`).
- `0.90.193` (focused windows stay at depth tier 0) shipped without changelog entries; added to CHANGELOG.md above.

## 0.90.192 — Minimum-size-aware BSP wrapping

- `.191` stopped the min-size floating guard from ejecting windows, but a three-column row could still run past the output when the sum of XDG minimum widths exceeded it (DP-4: Spotify 800 + Discord/Firefox 940/638 > 1920).
- BSP's split choice now consults a recursive minimum footprint (`leaf_minimum`/`subtree_minimum`) and a real recursive fit check. It keeps the aspect-driven axis when both children fit, switches to the other axis when only that fits, and clamps the split ratio to the children's minimums. If neither direction fits, it falls back to the old overflow behavior.
- The same `split_node` path feeds layout, hit-testing, resize handles and connected resize paths, so input and rendering use the same axis/ratio. The ratio clamp prevents a manual resize from requesting a tile smaller than a client's minimum.
- Real protocol regression uses three 1920x1080 xdg toplevels with minimums 800x200, 940x200 and 638x200 and asserts all rectangles stay inside the output and do not overlap. Nested GTK window test with three size-request windows stays tiled; native DP-4 Spotify/Firefox/Discord test remains the post-install gate.
- 701 tests (676 + 16 + 9), strict Clippy/fmt and release build pass; no push.

## 0.90.191 — Respect client minimum sizes in Classic tiling

- The persistent tile-size refusal guard floated any window whose committed size differed from the promised slot for three commits over 500 ms. A normal client with an XDG minimum larger than its BSP slot (Spotify: minimum width 800 vs proposed 761; Firefox: 638 vs 244) therefore fell out of tiling after a resize. This was not the `.190` Ocean pointer work.
- `note_tiled_size_refusal` now reads `SurfaceCachedState.min_size` and recognizes an axis where the committed size sits at that minimum while the promised slot is smaller. It clears the refusal/flutter records, grows the nearest BSP split by the missing pixels (`Layouts::resize_target_by`), and retiles. If no BSP split can grow (master/cascade, lone window, or an output smaller than the minimum), the window stays tiled at its minimum instead of floating.
- The old fallback is preserved for genuinely tile-averse clients with no matching minimum, such as an mpv video locked to a different aspect. Pure coverage covers the min-vs-refusal classification; nested Classic validation used two real GTK toplevels, one with an 800×600 size request: after mapping and 2 s it remained tiled at 800×704, and 15 keyboard resize steps kept it tiled rather than floating.
- 700 tests (675 + 16 + 9), strict Clippy/fmt and release build pass. Native Spotify/Firefox resize on HDMI remains the user's post-install gate.

## 0.90.190 — Ocean camera-scaled pointer coordinates

- Ocean's camera zoom is a compositor-side render scale: `RescaleRenderElement` grows the client surface around its geometry origin, while `PointerHandle::motion` still delivered `event.location - surface_origin` in compositor logical units. At zoom 2 a click halfway across a window arrived at the far edge, and at any non-1 zoom hover/click targets drifted in every client. Scroll and zoom 1 were unaffected, which made it look like a Scroll/Firefox-specific regression.
- Use Smithay's existing per-client `client_scale` as a temporary inverse camera scale while delivering pointer enter/motion/relative/axis events. `surface_under` now uses the camera-scaled surface origin (including the CSD geometry inset), so hit testing and delivered client coordinates agree at every zoom. The scale is restored before the event loop can process a surface commit, so it cannot leak into rendering/damage. Ocean pointer focus is re-resolved after zoom/pan animations and after `OceanPanGrab` releases; `PointerButton`'s existing refresh now also covers Ocean. Constraint regions use the same inverse scale.
- Coverage: 699 tests (674 + 16 + 9), including pure checks for the scaled surface origin and inverse client scale. Native zoom click/hover on both outputs remains the user's post-install gate.

## 0.90.189 — Match toplevel capture rendering to source scale

- `render_one_capture` sized a toplevel framebuffer using the source output scale, but created its `OutputDamageTracker` at 1.0. Surface elements use the tracker scale for their destination geometry, so at 1.25 the client covered only about 64% of the advertised canvas area; the remainder stayed transparent or showed the window's own glass. Use the source scale in the toplevel tracker, matching output capture. No bbox crop, shell workaround or client-tree change.
- Regression coverage renders a real memory surface through the production tracker on software EGL and checks every framebuffer pixel at scales 1, 1.25, 1.5 and 2. It fails before the fix at 1.25 on a transparent pixel. Direct SHM protocol checks compare complete solid-colour Kitty captures in tiled/floating modes, rather than only a centre pixel. The old scale-1 screenshot evidence alone cannot distinguish capture padding from aspect-fit letterboxing in its square UI harness.

## 0.90.188 — First-map floating placement and focused output rules

- Extracted the retained window/keyboard output resolution into `focused_output`, shared with `primary_output`. Spawn-only `output` resolves `focused`/`camera`/`current` at map time before pointer-prioritizing fallback; `pin_output` remains a literal connector. Parented toplevels without a resolved explicit output use their parent's owner before primary placement.
- Separate first-map placement centers rule floats/pins, implicit dialogs, flutter floats and floating-layout windows in `output_tiling_area`, with workspace gaps for natural placement. Explicit geometry that fits is preserved; initial oversized sizes are capped before applying client/rule constraints, whose minima still win. A stronger visible-rect policy reuses `clamp_rect_visible` without changing its existing drag/hotplug semantics. Ocean work areas are transformed through the camera. Interactive untile only repairs off-screen coordinates, retaining visible size/location.
- Floating conversion replaces the transient tiled configure, avoiding inherited strip sizes. Coverage includes real xdg-shell buffer/configure/ack mapping on two simulated outputs (focus versus pointer, all dynamic aliases and no-focus fallback, literal pins, natural/explicit/oversized placement, parent/explicit output precedence, interactive untile, floating layout and hidden workspace), plus pure geometry and config tests. Native install/relog remains a user-controlled step.

## 0.90.187 — Shared attention-depth artwork and live controls

- `DepthBackground` owns one lazy source/current premultiplied BGRA frame. Bounded request/result channels keep one decode in flight on a worker. Static sources release encoded/decoder state after loading; GIF streams composited frames/disposal through image 0.25.9 and retains compressed data for looping. One shared deadline drives the timeline, with a 20ms minimum delay; inactive-workspace, locked and powered-off views pause without catching up. File/frame limits bound input and decoded dimensions; failures fall back and wait for reselection/reload.
- Smithay's `MemoryRenderBuffer` retains context-keyed imports instead of thrashing one texture across GPUs. Every window has a separate damage identity for the shared image. Title buffers are at most 36 logical pixels tall; normal cards remain the fallback. Opaque image regions permit occlusion of the backing fill. Depth layers now enter the desktop walk at their owning window's z-slot, across both backends and output/workspace capture, rather than sitting above all windows. The per-window real-client capture branch remains unchanged.
- `depth.background`, `background_fit`, `show_title`; config-relative/home expansion and file watching. Typed `depth`/`set-depth` IPC and `tidectl depth [set ...]` support atomic live overrides including enablement/timings. Live overrides never write files and yield to config reload. `depth-settings-changed`/`depth-background-changed` share the depth subscription channel; frame animation does not spam subscribers. Queries expose readiness/errors, shared frame payload, contexts and updates; perf includes estimated artwork texture payload.
- image is pinned to 0.25.9 (Rust 1.85) with only PNG/JPEG/GIF/WebP; inspected new dependencies declare no MSRV above the project's 1.86 floor. No app suspension, callback throttling or universal CPU/GPU/RAM savings are claimed. Native mixed-GPU/context replacement and performance measurements remain distinct from nested functional checks.
- Rapid reselection cancels queued jobs and serializes heavy decodes across asset resets without blocking the compositor. Identity callbacks invalidate title strips, avoiding per-GIF-frame title cloning. Verification: 691 all-feature/all-target tests, strict Clippy/fmt and optimized release gates; real two-context EGL sharing and private nested scales 1/1.25 cover artwork/CLI/events, focus, floating stacking, pause/reload/fallback, copied live config and real-client per-window SHM capture. Native performance, mixed-GPU hotplug and lock/DPMS/urgent visuals remain to check.

## 0.90.186 — Layout-agnostic keybinds

- Keybind matching used `handle.raw_syms().first()`, which is the active layout's keysym. With `xkb_layout = us,ru,es`, pressing the physical V key under `ru` produced `Cyrillic_em`, so every Latin letter bind (`Super+V`, helper chords, minimap trigger) silently stopped matching.
- `keybind_syms()` returns the active raw keysym plus `handle.raw_latin_sym_or_raw_current_sym()` when it differs. `matching_keybind()` tries the active keysym first, then the Latin fallback, so a bind explicitly written for a non-Latin keysym still wins in its layout.
- `all_layout_syms()` collects the key's raw keysyms across `Xkb::layouts()`. Helper-key presses are stored under every alias and releases remove all of them, including after a layout switch; minimap trigger release uses the same set. `release_stuck_keys()` now clears `helper_keys_down` too, since its synthesized releases bypass the filter closure.
- 679 tests (655 + 15 + 9), strict Clippy, fmt and the release build pass. Two new unit tests cover the Latin fallback and active-layout precedence; a live `us,ru` switch check is still needed after relog.

## 0.90.185 — Mouse height resize for a single Scroll window

- `scroll_resize_start` only set `ScrollResizeStart.row` when the column had two or more windows, so the grab's `across`/`delta.y` branch was skipped for a lone tile and only the column width moved. The new `scroll::row_resize_enabled(rows, stack)` is shared by the mouse grab and `keyboard_resize`: a shared column always resizes rows, a single-window column only with `stack = scroll`/`hybrid` (with `fit` it already fills the column).
- 677 tests (653 + 15 + 9), strict Clippy, fmt and the release build pass. The keyboard path was verified live on .184 (a lone 1031 px window shrank to 959 px with three `resize-up` steps); the mouse grab change is covered by the shared predicate and the existing grab math, and needs a native drag check after relog.

## 0.90.184 — Mouse wheel v120 gate

- The Scroll stack-wheel branch gated on `vertical_amount != 0.0`. A mouse wheel can report `amount(Vertical) == Some(0.0)` with only `amount_v120` set, so the branch was skipped and the event was forwarded to the client (which scrolled its own content). The gate now accepts a nonzero discrete v120 as well; `stack_wheel_delta` already preferred it. Touchpad continuous deltas are unchanged.
- 676 tests, strict Clippy, fmt, release build pass. Native .184 check: one Super+wheel notch moved the stack camera (T A y -242 -> 16 and back) without changing the workspace; touchpad continuous remains to test.

## 0.90.183 — Scroll stack camera

- `scroll::StackMode` (`fit`, `scroll`, `hybrid`) plus `scroll.stack_height` (0.5) and `scroll.stack_min_height` (0.33). `hybrid` computes `max(1/N, min)`, so two or three windows still divide exactly and a fourth starts overflow.
- `column_row_heights` and `column_tile_rect_stacked` give a horizontal column absolute row heights and a vertical camera offset instead of normalizing weights to the viewport. `ScrollSlot` carries the column head; `ScrollState.stack_offsets` remembers one offset per head and transfers it when the head leaves (detach, replace, swap).
- `scroll_reveal_with` now also calls `scroll_reveal_stack`, so every navigation focus (keyboard, Alt+Tab, IPC, notification activation) reveals the row vertically as well as the column horizontally. `scroll_stack_pan` backs the new `scroll-up`/`scroll-down` half-viewport pan and the wheel.
- `input.rs` consumes `Mod+wheel` vertical in Scroll when `stack != fit`: a mouse notch moves a quarter of the visible column (`stack_wheel_delta`), a touchpad delta is continuous. It never leaks to the client while the modifier is held; horizontal wheel is left alone for now.
- `keyboard_resize` across the strip now allows a single-window column when the stack can overflow, and reveals after the weight change. `scroll_view` Up/Down pans the stack instead of no-oping in horizontal Scroll.
- 676 tests (652 + 15 + 9), strict Clippy, fmt and the release build pass. Nested: four Kitty clients in one column (blue/red/green/purple). The fourth started partly below the viewport; `focus-window`/`focus-down` revealed it, `focus-up` returned to the top, `scroll-down` shifted the column, and `resize-up` shrank the focused height. Captures in `.hermes/worklogs/scroll-stack-camera/`. Native wheel/relog check owed.

## 0.90.182 — Keep vertical workspace steps on the stepped output

- `Smallvil::workspace_step` preferred `primary_output`, whose fallback chain reaches the pointer when no visible window holds focus. Stepping onto an empty workspace therefore cleared focus, and the next `workspace-up` used the pointer's monitor (the other screen) instead of returning. Added `workspace_step_output: Option<String>`: a step with a focused window still follows that window, while a step without one reuses the monitor of the previous step. Cleared when that output is removed.
- Reproduced live: `workspace-down` on DP-4 moved it to workspace 2 and dropped focus; `workspace-up` left it on 2 because the pointer was on HDMI-A-2. 672 tests, strict Clippy, fmt, release build pass; the multi-monitor round trip needs a native retest after relog.

## 0.90.181 — Vertical workspace scroll in Scroll

- `Action::WorkspaceStep(i32)` parses `workspace-up`/`workspace-down` and niri's `focus-workspace-up`/`focus-workspace-down`. `Smallvil::workspace_step` resolves the focused output, clamps at workspace 1 (workspace 0 is the scratchpad) and steps the number; Ocean is a no-op and Classic keeps the existing switch/transition path.
- In Scroll with `scroll.workspace_scroll` (also requires `workspaces = separate`), the logical switch happens immediately through `switch_workspace_immediate` (no water transition), then a per-output `swim::WorkspaceScrollCamera` starts at `-1` for a step down or `+1` for a step up and samples to zero with a cubic-out ease. `apply_workspace_switch` drops any in-flight camera, so the step action re-inserts its own after the switch.
- `classic_render_placements` applies `-offset * output_height` to the active workspace's authoritative placements and renders the previous workspace as preview placements at `(delta - offset) * output_height`, using the same live preview helper horizontal swim now shares (`append_workspace_previews`: floating, tiled, fullscreen, maximized, pseudo-tiled). Pinned windows keep their vertical position so they stay on screen. Columns keep their own horizontal strip offset; no new texture or framebuffer.
- The camera is pruned at rest by `has_active_animation`; a finished entry requests one final redraw before removal so the last frame is at exactly zero. Lock, output removal, a reload that disables the feature and any other workspace switch all clear the camera.
- `scroll.workspace_scroll` defaults true (the actions themselves are opt-in binds) and `scroll.workspace_scroll_duration` defaults 220ms. Docs, tidectl help and the Scroll action table updated.
- Nested validation: kwin_wayland virtual host, debug TideWM, two Kitty clients on workspaces 1 and 2 with distinct backgrounds. `workspace-down` produced a mid-slide frame split red/blue and ended on workspace 2; `workspace-up` produced the reverse split and returned to workspace 1; diagnostics reported zero config warnings. Frames in `.hermes/worklogs/vertical-workspace-scroll/` (also `~/.cache/tidewm-scroll-enable/vertical/`). 672 tests (648 + 15 + 9), strict Clippy, fmt, release build pass. Native activation still needs Fiw's relog into 0.90.181.

## 0.90.180 — Dropped strip floaters fit their owner output

- On `dropped` sync, a strip floater is clamped fully inside its new owner output's geometry (per axis, as far as its size allows) and remapped, since the .169 owner filter clips whatever overhangs onto a neighbor. Reported natively on .179: after dropping across the monitor edge only half the window was visible.
- 668 tests, strict Clippy, fmt pass. Single virtual output nested, so the cross-output drop is a native check.

## 0.90.179 — Draw dragged strip floaters on the target output

- `classic_render_placements` exempts surfaces in `floating_dragging` (set unconditionally by `MoveSurfaceGrab` motion, cleared on unset) from the strip-floater owner filter added in .169, so a floater dragged across outputs is drawn on both while the grab lasts. The drop retags it as in .176.
- 668 tests, strict Clippy, fmt pass. Not exercised nested (single virtual output); native two-monitor check owed.

## 0.90.178 — Reveal strip floaters on navigation focus

- `reveal_scroll_window` hands strip floaters to `reveal_strip_floater`, which pans the strip by the floater's overflow past the output's tiling area (leading edge first when it is larger than the screen), clamped to `scroll_reach`, clears explicit-center margins and retiles that output; `anchor_scroll_floaters` then moves the floater with the strip. Only `FocusOrigin::Navigation` reaches it, so pointer focus still never moves the strip. Hidden workspaces, fullscreen and maximized floaters are skipped.
- Nested run: floater at x 1530 on a 1280 px output with offset 0; `focus-window` on it moved the offset to 650 and the floater to x 880. 668 tests, strict Clippy, fmt pass.

## 0.90.177 — float_rescue

- Hot-reloadable `scroll.float_rescue` (default `true`). After `anchor_scroll_floaters`, `rescue_scroll_floaters` maps each visible strip floater (not fullscreen/maximized) into strip coordinates and compares it with `Layouts::scroll_reach` (the `[minimum, maximum + viewport]` range the strip can show, from the existing `scroll_bounds`). A floater wholly outside that range is translated onto the output along the strip axis, nearest edge first. Reachable off-screen floaters are left alone. Reported natively: a floater whose columns closed was unreachable by scrolling or Alt+Tab.
- Nested runs: three columns plus a floater; closing two columns strands it at x 1930 on a 1280 px output with `false`, and brings it to x 880 (right edge) with `true`. The float-anchor regression still leaves a reachable off-screen floater at x 1530. 668 tests, strict Clippy, fmt pass.

## 0.90.176 — Strip floaters keep their output on commit

- `sync_visible_floating_window(window, dropped)` runs on every floating commit (`handlers/compositor.rs`) and re-derived the owner from the largest output overlap. A strip-anchored floater scrolled toward a neighbor's coordinates (where it is not drawn) was retagged to that neighbor on its next commit, so it appeared there. Plain commits now keep a strip floater's tag output; only the end of an interactive move (`move_grab.rs`, `dropped = true`) may hand it to another output. Reported natively by the maintainer on .175.
- 668 tests, strict Clippy, fmt pass; nested float-anchor regression passes. Native two-monitor confirmation pending. Known limit: while a strip floater is dragged across outputs it is drawn only on its tag output until dropped.

## 0.90.175 — Per-event and per-tick work trimmed (external audit of .168)

- `run_lua_handlers` checks `_handlers[event]` before `sync_tide()`, so configs without a handler for an event no longer rebuild the `tide` table on every focus/workspace/window/scroll event.
- `focus_follows_mouse(pos, under)` takes the surface the motion event already hit-tested and checks layer membership directly, removing one full `surface_under` (and its placement builds) per pointer motion. `window_under` still runs once; caching `render_placements` per layout revision remains open on TODO.md.
- `update_float_physics_full` returns before `sync_float_physics_bodies` with no floating windows and no bodies; `update_currents` returns with no floating windows instead of building placements every tick.
- `emit_state_change_events` moves the snapshot into `ipc_seen` instead of cloning it each dispatch. A dirty revision that skips the fingerprint entirely remains open on TODO.md.
- 668 tests, strict Clippy, fmt, release build pass. No behavior change intended; not measured natively.

## 0.90.174 — focus-window-top/bottom

- `ColumnAction::FocusRowEnd { last }` (niri's `focus-window-top` / `focus-window-bottom`) activates the first/last window of the focused column; already there is a no-op.
- Nested run with a three-window stacked column built by `consume-into-column`: bottom → last row, top → first row, top again stays. 668 tests, strict Clippy, fmt pass.

## 0.90.173 — pointer-output IPC query

- `Request::PointerOutput` / `tidectl pointer-output` returns `output_json` for `Smallvil::pointer_output()` (seat pointer location through `output_for_point`), independent of keyboard focus and window ownership. `focused-output` keeps its focus-follows-mouse-aware `primary_output` semantics. `lock_focus_target` now uses the same helper.
- Nested run with no windows: raw IPC and `tidectl` both report the output. Single-output host only; multi-monitor not exercised. 668 tests, strict Clippy, fmt pass.

## 0.90.172 — Wrap-around column focus

- `ColumnAction::FocusWrap { forward }` (niri's `focus-column-right-or-first` / `focus-column-left-or-last`) shares the `FocusEnd` arm: the target column is `column ± 1` modulo the column count, landing on the window last focused there. A single column is a no-op.
- Nested run with three columns from the last: right-or-first twice → first, second; left-or-last twice → first, last. 668 tests, strict Clippy, fmt pass.

## 0.90.171 — switch-preset-width-back

- `ColumnAction::SwitchPresetWidthBack` and `scroll::previous_preset`, the mirror of `next_preset`: the last preset narrower than the current width by more than 1e-3, wrapping to the widest. Shares the `SwitchPresetWidth` arm.
- Nested run (1260 px viewport) from 50%: 420, 840, 630 (1/3, wrap to 2/3, 1/2). 668 tests (preset test extended), strict Clippy, fmt pass.

## 0.90.170 — set-column-width

- `set-column-width:<v>` (niri's `set-column-width`) as `ColumnAction::SetWidth(SizeChange)`. `scroll::SizeChange` parses `50%`, `33.3%`, `800`, `+10%`, `-10%`, `+100`, `-100`; percentages are stored in hundredths so `ColumnAction` stays `Copy + Eq`. `apply` converts pixels through `scroll_viewport` (the same viewport column extents use, so `800` yields an 800 px tile) and clamps to the existing 0.1–1.0 column range. Absolute zero/negative values and unit suffixes are rejected at parse time, so a bad bind is an unknown action rather than a silent no-op.
- Nested run (virtual KWin host, 1260 px viewport): `50%` 630, `+10%` 756, `-20%` 504, `800` 800, `+100` 900, `5000` clamped to 1260. 668 tests (1 new), strict Clippy, fmt pass.

## 0.90.169 — Strip-anchored Scroll floaters

- Hot-reloadable `scroll.float_anchor = screen | strip` (default `screen`, unchanged behavior) and the `toggle-float-anchor` action, which flips it until the next reload.
- `ScrollState::float_shift` records, per strip, the whole-pixel offset floaters were last placed against; `retile_filtered` calls `anchor_scroll_floaters` right after `prepare_scroll` and, in `strip` mode, translates every floater whose workspace maps to that strip key (all of a monitor's workspaces with `sections`) by the difference. Whole pixels keep repeated small pans from drifting. Visible floaters get the normal movement animation so they glide with the tiles; hidden ones move their remembered rect. Pinned windows and scratchpads are excluded.
- `translate_floating_window` is factored out of `translate_floating_windows_on_output` so both share the visible/hidden/fullscreen/maximized handling.
- The retile clamp that keeps floaters 32 px on screen is unbounded along the strip for strip-anchored floaters (`floating_bounds`) and still applies across it; switching back to `screen` clamps them on screen again.
- `classic_render_placements` drops a strip-anchored floater on any output other than its own, like tiles, which also keeps pointer hit-testing off the neighbor monitor.
- Nested run (virtual KWin host, three tiled GTK clients plus one floating by rule): the strip moved 650 px and the floater moved exactly 650 px with it and back; after `toggle-float-anchor` it stayed at the same x through four scrolls. 667 tests (1 new), strict Clippy, fmt pass. Not verified natively or on multiple monitors.

## 0.90.168 — Scroll workspace animation and quieter scroll events

- Scroll with `workspaces = separate` now switches workspaces through the normal captured transition, so `animations.workspace` (and the water transition) play like in Classic. The immediate switch remains only for `sections`, where the shared strip slides to the section instead. The .158 engine had routed every Scroll switch through `switch_workspace_immediate`.
- `scroll-changed` is held while a pointer grab or compositor gesture is active and emitted once with the final state afterwards. A native session showed hundreds of events per minute during Mod+right-drag resizing, one per pointer motion.
- A nested run with a 1 s fade caught the outgoing window half-faded 350 ms into a Scroll workspace switch.

## 0.90.167 — Tabbed Scroll columns and drag-to-insert

- `toggle-column-tabbed` turns a Scroll column into one tab group, anchored on the head so tabs follow column order and the focused window stays the visible tab; toggled again, the group's members become a stacked column in tab order in the group's place. It reuses the existing group machinery (tab strip, `cycle-tab-*`, parking).
- Tiled drags in Scroll drop by zone of the tile under the pointer (`scroll::drop_zone`): outer quarters along the strip insert a new column before/after, outer quarters across it insert into the column above/below, the middle swaps as before. A dragged window that was alone keeps its column width; one taken out of a shared column gets the default. The landing spot is previewed through the snap-preview element (`set_drag_preview`, snap preview color/opacity), cleared on release or cancellation.
- Fix: group tab strips were positioned at the window's global logical location, but render elements take output-local physical positions. They drifted left by the scale factor at fractional scales (≈ x/1.25 at 1.25) and would be misplaced on any output not at the origin. Classic and Scroll were both affected.
- Tests cover drop zones, hint rects and every drop kind. A nested run with real kitty clients checked tabbing a stacked column, cycling tabs, untabbing back to the same column order, and the tab strip aligned with its window at 1.25 scale. Pointer drags cannot be injected into nested winit, so drag-to-insert needs a native check. 666 tests, strict Clippy, fmt and the optimized release build pass.

## 0.90.166 — IPC: window geometry, layers and state-change events

- `windows` entries gain `pid`, `geometry` (global logical rect from the Space, `null` while unmapped) and, in Scroll, `scroll: {column, row, column_width, row_weight}`.
- New queries `focused-output` (the output keybinds land on, as one `outputs` entry) and `layers` (namespace, layer, output, geometry, pid per mapped layer surface). `tidectl focused-output` and `tidectl layers` print them.
- New subscribe channels and events: `output-changed` (`added`/`removed`/`changed` plus the output entry), `mode-changed`, `engine-changed` (`from`/`to`) and `scroll-changed` (offset plus columns as window ids and widths). They come from comparing a small per-output fingerprint once per event-loop dispatch instead of hooks at every mutation site, and the comparison is skipped while no subscriber or Wave handler listens. Wave `on "..."` handlers receive them too.
- Tests cover the wire names, subscribe parsing of every channel and the new events' channels. A nested run with real kitty clients streamed `mode-changed`, `scroll-changed` and `engine-changed`, and checked the new window fields and `focused-output`. `layers` and `output-changed` need a native session (nested has no layer clients or output changes). 664 tests, strict Clippy, fmt and the optimized release build pass.

## 0.90.165 — Scroll mouse resize and niri column actions

- Modifier+right-drag on a Scroll tile starts `ScrollResizeGrab`: motion along the strip changes the column width (head proportion over the usable viewport), motion across it scales the window's row weight when the column is shared. It runs before the BSP/cascade lookups, which find nothing in Scroll.
- `scroll.center_focused` takes `never`, `always` or `on-overflow` (`true`/`false` keep meaning always/never). `on-overflow` centers a column only when it is not fully visible at the current offset. `scroll.always_center_single` centers a lone column. `scroll.preset_widths` lists 1–16 widths from 0.1 to 1.0, stored inline so `ScrollConfig` stays `Copy`.
- New actions: `switch-preset-width` (next wider preset, wrapping), `maximize-column` (toggles full width and back; a manual resize in between starts over), `expand-column` (fills what other fully visible columns leave), `center-column` (one-shot center; the strip may keep end margins until the next ordinary reveal or pan), `focus-column-first/last` (MRU window of the end column), `move-column-first/last`. Column edits still skip grouped and fullscreen windows; focus, width and centering actions do not.
- Tests cover presets, maximize toggling, on-overflow and single-column centering, available width and the new config keys. A nested run with real kitty clients checked preset cycling, maximize/restore, expand, first/last and centering the last column. Pointer drags cannot be injected into nested winit, so the resize grab needs a native check. 663 tests, strict Clippy, fmt and the optimized release build pass.

## 0.90.164 — Scroll columns: stacking, consume and expel

- Scroll columns can hold several windows. Columns derive from the workspace window order: a window marked `stacked` continues the column before it, so every column is a contiguous run whose head carries the width. Rows split the cross axis by per-window weights with `gaps` between them. Classic ignores this metadata, so Classic↔Scroll round trips are lossless (a nested round trip is pixel-identical); migrating to Ocean clears it.
- Along the strip, `focus-*` steps one column (across workspace sections too) and lands on the column's most recently focused window; `swap-*` moves the whole column; `resize-*` changes the column width. Across the strip they move focus, reorder and resize (row weight) inside the column.
- New actions: `consume-or-expel-left/right`, `consume-into-column`, `expel-from-column`. Edits reorder tree leaves through swaps, so the tree and its owners stay authoritative.
- A new window opens after the whole focused column instead of splitting it. Closing a column head promotes the next row and keeps the column width. Swapping two windows (drag, cross-tree) trades their column slots.
- Unit tests cover consume/expel, column and row moves, insertion, head removal, slot swaps and the row geometry; a nested run with real kitty clients checked consume, MRU column focus, row resize and swap, insertion after a column, head close and the Classic round trip. 659 tests, strict Clippy, fmt and the optimized release build pass.

## 0.90.163 — Old config spellings removed

- The last pre-Wave spellings no longer parse. Each now warns as an unknown key and leaves the default in place:
  - `spatial_engine` and `wm_mode` (use `engine`);
  - `pointer_modifier` and `mouse_modifier` (use `drag_modifier`, which the generated config already writes);
  - the `submap:<name>` action (use `mode:<name>`);
  - `float_physics { enabled = true|false }` and `true`/`false` as a physics tier, globally or per rule (use `tier = off|light|full`);
  - `0xAARRGGBB` colors (use `RRGGBBAA`);
  - space-separated lists such as `triggers = "map urgent"` (use `[map, urgent]`; a lone value still works).
- The generated default config enters its `nav` mode with `mode:nav`.
- IPC and `tidectl` say mode instead of submap: `active-mode` (was `active-submap`), `tidectl mode <name>` (was `tidectl submap`), and `mode_count` in diagnostics (was `submap_count`).
- Internal names follow the config: `Action::EnterMode`/`ExitMode`, `Config::modes`, `active_mode`, `vessels`, `spawn`. Comments no longer describe TOML tables or the removed grammar.
- Tests now assert that the old spellings are ignored. 654 tests, strict Clippy, fmt and the optimized release build pass.

## 0.90.162 — Scroll input honors the client window-geometry offset

- Pointer input in Scroll (and Ocean, plus the Classic fullscreen fallback) now maps into the surface's coordinate space the same way rendering already does. A placement rect locates the window's `xdg_surface` geometry, which a client may inset from its surface: GTK reserves a CSD shadow margin there (Firefox reports one), while Qt/kitty report zero. Without the correction every hover and click in Firefox landed about 19x17 px up-left of the cursor.
- Classic ordinary windows were already correct because `Space::element_under` returns the render location (surface origin). `Space::element_location`, used by placements and the Classic fullscreen fallback, is the geometry origin and now gets the same correction.
- The real-window Scroll regression sets a 19x17 geometry offset on its clients and asserts the exact `wl_pointer.motion` coordinates the client receives (a point 300,200 into the window must arrive as 319,217). It fails without the fix.

## 0.90.161 — Scroll keeps its strip still for pointer focus

- Pointer-driven focus no longer moves a Scroll viewport. `focus_follows_mouse` hover, a press, a touch contact and a tablet tip focus the window already under the pointer and leave the strip where it is, so moving the pointer onto the other monitor does not scroll that monitor and clicking a neighbor's peek does not slide it out from under the click.
- Keyboard navigation, `focus-window`/`focus-app`, notification activation, map/close focus repairs, resize and depth recall still reveal the target column, centered when `scroll.center_focused = true`. `false` keeps the old minimal-scroll behavior and only moves when the column is not already visible.
- The real-window Scroll regression now asserts the viewport offset is unchanged by pointer focus and still changes for navigation focus.

## 0.90.160 — Scroll pointer routing and centered edge columns

- Scroll refreshes pointer enter/leave after layout changes, during movement animations and before wheel/button delivery. A stationary mouse receives input on the visible app without requiring a mouse nudge, while keyboard navigation retains its selected destination. Pointer grabs and lock/exclusive layers retain ownership.
- Scroll pointer hit tests follow the animated, output-owned placement, including fullscreen columns, instead of the final unanimated Space position.
- `scroll.center_focused = true` now centers the first, last and sole column as well as interior columns. Finite negative offsets represent the leading margin; pan/reload/section bounds share the same policy. Width, centering and gaps remain configurable; SCROLL.md includes nearly full-width neighbor-peek examples.
- Real buffered Wayland-client checks cover stationary-pointer navigation, wheel delivery and animation completion without stealing keyboard focus; geometry checks cover centered edge columns on both orientations and returning to edge alignment.

## 0.90.159 — Fullscreen follows its scrolling column

- A tiled fullscreen window reserves the owning output's full extent in Scroll and moves with its column. Focusing a neighboring column no longer leaves the fullscreen app covering it. Entering/exiting fullscreen reveals the focused tile, with per-retile fullscreen geometry derived from the existing authoritative entries and live output size.
- Scroll movement-animation damage follows the owning output, and movement deltas use floating-point subtraction before conversion to avoid overflowing distant logical positions.
- The actual nested-client regression reproduced the fullscreen overlap on .158 and passes after the correction, along with fullscreen restoration and shared frost captures. No native session or installation changed.

## 0.90.158 — Scroll spatial engine

- `engine = scroll` adds independent scrolling on each output. `scroll.workspaces = separate` gives each workspace a strip; `sections` lays out tiled workspace sections consecutively on that output. Horizontal/vertical orientation, proportional tile sizing, optional focused-tile centering, keyboard resize and viewport actions are configurable. Existing groups and workspace ownership are reused rather than duplicated.
- `tidectl engine classic|ocean|scroll` changes the live engine without relogging. Classic/Scroll preserve the existing workspace trees; Ocean uses the established reef migration. Locks, exclusive layers and active grabs block switching. The runtime choice lasts until a config reload selects another engine.
- Directional focus reveals the next tile. Configured workspace-swipe gestures follow the scrolling viewport when no explicit swipe action overrides them; cancellation restores the starting view. Viewport changes retile/redraw their own output. Outputs IPC includes scroll offset and policy.
- Static appearance reloads now request a frame even with reload toasts and animations disabled. The nested glass check exposed that appearance-only changes could otherwise wait indefinitely for unrelated client damage.
- Scope and remaining interaction work were listed in SCROLL.md (now part of TECHNICAL_REPORT.md): this is not full niri column/stack/drag parity.

## 0.90.157 — Window activation and notification-source resolution

- `tidectl focus-window <ID>` and `focus-app <app_id>` reveal live windows through shared activation, including hidden Classic workspaces and inactive group tabs. App selection uses focus history; Ocean activation travels the owning monitor's camera. Parked Depth Deck windows are recalled before activation. Lock/exclusive-layer restrictions remain.
- `tidectl --json resolve-window --pid <PID>` resolves a notification producer through its nearest ancestor with a live window. `--app-id` and `--window-id` can narrow the result. Multiple windows owned by one terminal process remain ambiguous and return candidate IDs rather than guessing one. Resolution never changes focus or retains notifications.
- No notification popup is generated by the compositor. A shell or application associates the returned window ID with its notification and invokes `focus-window` on a user click. Existing application notification actions remain supported.

## 0.90.156 — Live window previews for switchers and docks

- `hyprland-toplevel-export-v1` (version 2), generated from the protocol XML vendored under `protocols/` (BSD-3-Clause, see LICENSING.md) with `wayland-scanner`, already in the dependency tree at the same version. `capture_toplevel_with_wlr_toplevel_handle` captures the window behind a `zwlr_foreign_toplevel_handle_v1` -- what desktop shells use for live window previews (task switchers, overviews), which until now could only capture whole outputs on TideWM. The version-1 request names a Hyprland window address; nothing in TideWM is addressed that way, so it fails its frame cleanly.
- Frames offer ARGB8888 SHM at the window's size with popups at its output's scale -- the same numbers the ext toplevel source now shares through one helper -- and go through the existing capture queue: per-client/per-output limits, layer capture exclusions, and refusal while the session is locked. `ignore_damage` is honoured (full damage otherwise); readback is top-down, so `flags` is empty.
- Tests: buffer validation, and a real client connection (isolated config) that sees the global at version 2 and gets `failed`, not a protocol error, for a window address.
- TECHNICAL_REPORT.md's version line was still at 0.90.148.

## 0.90.155 — Portals stop with the session, so a quick relog no longer stalls

- On a clean exit (SIGTERM from the display manager, `quit`), standalone TideWM now stops `xdg-desktop-portal.service` and then `*xdg-desktop-portal-*.service` while it still holds the display. Measured on a real TideWM->TideWM relog with .154: the old frontend outlived the compositor, re-activated its GTK backend one second later, the backend exited with `cannot open display:`, and dbus-daemon kept that activation pending for its whole `service_start_timeout` (120 s) because the failure never reached it. Every later activation of that backend joined the pending one, so the new login's frontend had its Settings, AppChooser and Print proxies time out after 25 s each and never retried them -- the shell stalled ~40 s and `Settings.ReadAll` kept failing until the frontend was restarted by hand. .154's stale-frontend restart and `reset-failed` ran correctly but cannot cancel a pending D-Bus activation.
- Bounded at 3 s on a worker, warn-logged on expiry, so a wedged user bus cannot hold up logout. Without systemd --user (OpenRC, runit, s6, or none) `systemctl` is absent or has no manager and the step is a debug-logged no-op; there dbus-daemon starts backends itself and sees a failing one immediately, so the stall cannot form. A nested session leaves the host's portals alone.
- The .154 recovery remains as the fallback for an unclean exit (crash, SIGKILL); its comment no longer claims a `failed` backend replays its failure to new activations.
- Tests: frontend stopped before its backends, no systemctl still finishing, and a wedged bus not delaying shutdown.
- Verified live on NVIDIA/systemd: a `tidectl quit` relog 5 s apart stopped the frontend, then the GTK and KDE backends, within 10 ms at exit; no backend was re-activated into the dead display, the next login's frontend and GTK backend came up in ~55 ms, and `Settings.ReadAll` answered in 4 ms. The relog just before it, still exiting through .154, reproduced the stall.

## 0.90.154 — Portal readiness stays ordered, bounded and init-agnostic

- The bounded wait stays at 2 s, and now logs at `warn` when it expires: a miss means startup spawns ran ahead of the published environment and a portal backend may have failed to start, which belongs in a session log rather than at debug.
- If the export does finish after startup stopped waiting, the worker performs one targeted repair: it clears the failed state of `*xdg-desktop-portal*.service`, so a backend that died against the half-published environment can be activated again. Nothing is restarted merely because the export was late.
- Readiness is still signalled only after portal recovery has been queued, so a client that reads portal settings immediately after being spawned is never handed a frontend that is being restarted underneath it. `--no-block` is unchanged: recovery is queued, readiness does not wait for a unit to become healthy.
- The recovery pass now reports whether a per-user service manager was reachable at all. Without one (systemd --user absent: OpenRC, runit, s6, ...) there is no unit state to clear and nothing to restart; portals are D-Bus-activated, so the exported activation environment is the whole fix, and no systemd-only command runs.
- Tests: a stale same-desktop frontend, a late export (one backend reset, no restart), a failing/delayed restart not gating readiness, and a session with no service manager doing no unit recovery at all.

## 0.90.153 — Session environment reaches portals before they start

- Startup autostarts now wait for the session-environment export -- bounded at 2 s, debug-logged when it expires -- instead of racing it. That export is what puts `WAYLAND_DISPLAY` and the `XDG_*` identity into the systemd user manager and the D-Bus activation environment. A shell that starts first can D-Bus-activate a portal backend right away (Qt's `xdgdesktopportal` theme plugin asks for settings at startup), and a backend activated without `WAYLAND_DISPLAY` exits with `cannot open display:` and remains `failed` for the rest of the login. Measured on a real relog: two `Settings.ReadAll` calls blocked ~25 s each, so the shell appeared ~40 s late. A wedged user bus still cannot delay the session; the wait is bounded.
- `restart_stale_portal_frontend` now also recognises a relog from TideWM into TideWM. It previously restarted only a frontend carrying another desktop's `XDG_CURRENT_DESKTOP`, but a same-desktop relog leaves an identically tagged frontend from the previous login whose backends died with the previous compositor. It now compares the frontend's `/proc/<pid>/stat` start time with this compositor's, and clears the failed state of `*xdg-desktop-portal*.service` before the (still `--no-block`) restart, so a backend that failed once is not left returning its old error to every later activation. A frontend started after this compositor, or one that is not running, is left untouched -- no portal is restarted on a clean login.
- Tests: `portal_frontend_restart_needs_a_real_signal` and `start_time_parses_around_a_comm_with_spaces`, plus the existing task-order tests updated to the new call sequence.

## 0.90.152 — Decoration requests are never answered with a configure

- .151 tried to suppress the repeated `zxdg_toplevel_decoration_v1.configure` by comparing against the toplevel state. That state does not reliably keep `decoration_mode` across the configures other code paths send (a configure whose state leaves the field unset changes what the next comparison sees), so the client still received one configure per `set_mode` and the loop survived: measured again on .151, ~77k read syscalls/s and 41.8% of one core with Firefox open, dropping to 10.8% with every Firefox process stopped.
- `request_mode` and `unset_mode` now only record server-side in the pending state and never send a configure. `new_decoration` -- and the initial configure it rides along with -- is the only place that configures for decoration. The protocol allows a compositor to ignore a mode request, and a client only switches when a configure confirms it, so silence leaves it on the advertised server-side.
- `handlers::decoration_tests` still pin the "advertise only when the state does not already say server-side" rule, now used by `new_decoration`.

## 0.90.151 — Decoration negotiation answers once

- `xdg-decoration` no longer answers every `set_mode` with a configure. TideWM still only ever advertises server-side (it draws no decorations), but it now says so once -- in the initial configure, or from `new_decoration` for an object created afterwards -- and stays silent when a request asks for the mode the state already carries, which the protocol allows. Clients that re-request on each configure they receive (GTK, and so Firefox) turned the old unconditional re-advertise into a 1:1 loop: strace showed the 12-byte `set_mode(client_side)` / `configure(server_side)` pair at ~60k round trips per second on the maintainer's two-output NVIDIA desktop, and pausing Firefox dropped the compositor from 42.7% to 11.5% of one core while its render path was only ~8%. A client only switches mode when a configure confirms it, so staying silent keeps it on the advertised server-side instead of returning to client-side drawing.
- `unset_mode` no longer sends a configure either; the state keeps server-side for whatever configure comes next, but a client destroying its decoration object has nothing left to be told.
- `org_kde_kwin_server_decoration` still answers every request: its `mode` event is the reply to a request rather than a configure a client reacts to, so the same loop cannot form, and the manager is already created with server-side as its default. **Corrected in 0.90.196:** the same 1:1 loop can form; see the 0.90.196 entry.
- `handlers::decoration_tests` pins the rule: a request already satisfied by the state is not configured again, while a first request or a stale client-side state still is. All 608 tests, strict Clippy and `cargo fmt --check` pass.

## 0.90.150 — Keyboard layouts over IPC

- New `keyboard-layouts` query returns `{"current_idx": N, "names": [...], "codes": [...]}`: the zero-based active layout, every layout name in the keymap, and the configured `xkb_layout` codes positionally. The `current_idx`/`names` pair is exactly niri's `keyboard-layouts` shape, so a client written for one parses the other unchanged; `codes` is TideWM's addition for short `US`/`RU` labels.
- New `switch-layout:next` / `switch-layout:prev` / `switch-layout:<index>` / `switch-layout:<code|name>` action (bare `switch-layout` is `next`). Codes and names match case-insensitively; an unknown index or name logs a warning and does nothing. Implemented with Smithay's own `cycle_next_layout`, `cycle_prev_layout` and `set_layout`, which refresh the cached modifier state so clients see the new group on the next key event.
- New `layout` subscription channel with `layout-changed`, carrying the same object as the query. It fires for the action and for a `grp:` xkb option that changes the group (checked once per key event, after the keyboard lock is released), so bars and status widgets get event-driven updates instead of polling. A config reload that changes `xkb_layout` also emits it.
- `tidectl keyboard-layouts` (alias `layout`) prints `N/count code (name)`; `--json` returns the raw request/response as usual.
- Reference: niri's `SwitchLayout` action and `KeyboardLayouts`/`KeyboardLayoutSwitched` IPC events. `DOCUMENTATION.md` lists the action, query and channel.

## 0.90.149 — Output-addressed workspace switching

- New `workspace-on:<output>:<N>` action (and `tidectl workspace-on <output> <N>`) switches the named output's workspace instead of the focused window's output. Bars and other external tools need it: a click on one monitor's workspace strip must not switch the monitor that holds the focused window. Ocean maps a numbered ref to that output's app slot, like `workspace:N`. Unknown outputs warn and do nothing; a malformed action is rejected at parse time.

## 0.90.148 — Native explicit buffer synchronization

- Advertise `linux-drm-syncobj-v1` only when the selected DRM device supports syncobj eventfd. Pending acquire points block surface transactions before renderer import; clients without explicit points retain implicit DMA-BUF readiness.
- Smithay owns release points with its renderer/KMS buffer references. Failed explicit fence creation or watcher registration rejects the client instead of applying an unsafe commit. Implicit and explicit watchers share admission limits and surface/client cleanup.
- Unused transaction release points survive cancellation/destruction; reattaching the same buffer adopts its new explicit points while preserving damage progression. Native GBM/kernel-timeline regressions check these cases, deferred commits and release after the final held buffer reference. All 630 tests, strict Clippy, formatting and the clean optimized release pass. Installed .148 is maintainer-tested on native NVIDIA with animated wallpapers and fullscreen Sober; extended driver/KMS/VT/DPMS validation remains pending.

## 0.90.147 — Surface DMA-BUF render and scanout feedback

- Native surfaces receive output-specific feedback selected from the actual frame’s render state, including decorated windows. Scanout preferences contain only primary-plane formats that the selected renderer can import; rejection retains a render fallback.
- Output feedback is cached and refreshed after GPU format/offload changes; existing GPU selection and offload preference formats remain available. Windows, popups, layers, cursor/DND trees and lock surfaces use their output visibility policy. Native allocation/scanout validation remains pending.

## 0.90.146 — Native hardware cursors

- Named, fallback and client cursor elements can use a KMS cursor plane. Smithay keeps the software path when plane size, format, transform or assignment is unsuitable. Drag-and-drop icons remain ordinary composited content.
- `hardware_cursor = false` disables cursor-plane attempts for driver troubleshooting; the default is enabled. Cursor hiding, pointer lock and session lock use the existing visibility policy. Native mixed-scale/driver validation remains pending.

## 0.90.145 — Drag tiled windows between monitors

- Completed tiled drags insert into the destination monitor’s active layout in Classic and Ocean. The existing same-monitor drop behavior is retained.
- Live previews cross output boundaries without moving layout membership until release; cancellation restores the source layout. Ocean previews use the destination camera. Group ownership, parked tabs, preferred fractional scale and output pins move with the active tile.
- Real in-process Wayland regressions cover preview ownership, cancellation state and transfer without replaying app-open metadata. Classic native cross-monitor drag is maintainer-confirmed on .148; native Ocean and extended cancellation/group checks remain pending.

## 0.90.144 — Native render diagnostics per monitor

- `tidectl perf --json` now includes cumulative per-output native render counters: submitted/empty/failed frames, primary scanout and cursor-plane use, required synchronization, actual/exportable fences, backdrop renders/skips and custom shader chain updates.
- CPU-side scene, backdrop, render, queue and real fence-wait durations report sample counts, total nanoseconds and maximum nanoseconds. Differences between snapshots describe a measurement window; these are not GPU execution timestamps.
- Aggregates are bounded by live outputs and removed on disconnect. No frame scheduling, appearance, dependency or hardware policy changed. Native timing/overhead verification remains pending installation and user-controlled relog.

## 0.90.143 — Window updates redraw the monitors that show them

- Routine mapped-window and wallpaper content commits now redraw their current outputs rather than every monitor. Window geometry is sampled before and after commit handling to retain damage on both old and new extents. Mapping, layout, focus and unknown-role changes retain their existing global fallback.
- Full floating physics, Ocean currents and buoyancy transitions now request redraws only on outputs whose current render scene contains an affected window. Shared Ocean views, Classic floating overlap and swim previews can still redraw multiple outputs; independent views, screen pins and offscreen windows respect the existing placement policy.
- Reuses the shared placement records and output-identity damage queue. Already-pending global damage avoids an extra scene walk, and locked sessions do not queue cosmetic window redraws. No new persistent ownership cache, dependencies, hardware limits or animation-timing settings were added.
- Real Wayland/xdg placement regressions cover independent/shared Ocean policy, camera travel, screen pins, overlapping floating/preview scenes, hidden windows, old/new extent union, coalescing and capture/global-damage precedence. The real layer-shell regression also rejects a wallpaper frame dirtying the unrelated monitor and fails with the original global commit damage. All 627 locked all-feature/all-target tests, strict Clippy and formatting pass. Native mixed-output page-flip/performance measurement remains pending; this change does not claim a measured CPU/GPU gain.

- The clean optimized all-feature release passes isolated 1.25-scale GLES checks for wallpaper/client identity parity, animated app content behind an effect, full floating physics, Ocean currents and buoyancy. Effect updates stop after disabling motion and backdrop textures release after closing the clients. Installed as 42a2578 with verified checksums and a .142 backup; the native desktop remains on .142 until the maintainer relogs.

## 0.90.142 — Video wallpaper frames no longer reset tiled drags

- Every layer-shell root commit used to retile all outputs, even when only its pixels changed. A video wallpaper could repeatedly pull a dragged tile back to its layout slot and reorder it behind another tile; the next pointer motion moved it back again. The maintainer reproduced this on the native dual-monitor session and confirmed that pausing the wallpapers removed the stutter; disabling drag viscosity or Kitty blur did not.
- Layers still arrange and configure normally, but tiles now update only when the usable output area changes or a layer maps/unmaps. Panel reservation changes continue to resize tiles, and tiled drop-to-swap behavior is unchanged. No new dependencies, hardware-specific settings or persistent state were added.
- A real Wayland protocol regression exercises repeated wallpaper commits on another output while preserving a moved tile's position and stacking, mixed output scales, reservation changes without a layer-size change, and null-buffer unmap/remap. The regression fails with the original unconditional retile. All 622 tests, strict Clippy and formatting pass. Maintainer-confirmed fixed on native .142 with video wallpapers running.

## 0.90.141 — Ocean can keep each monitor's windows independent

- Added hot-reloadable `shared_canvas` in `ocean { }`, defaulting to `false`. Zoomed or panned views exclude other monitors' tiled and floating windows from drawing and effect capture. New windows use separate tiling trees per monitor; switching from shared to independent splits mixed trees by membership. `shared_canvas = true` retains deliberate travel through a shared world. Screen pins stay exclusive in either mode.
- Ocean window commits and preferred fractional scale now resolve through monitor membership or camera-projected placements, rather than intersecting world coordinates with physical desktop coordinates. The old comparison could assign a DP-4 window to HDMI-A-2 because its world position happened to overlap that output's desktop rectangle.
- Independent focus, numbered app navigation, smart tiling, depth navigation, compass and minimap follow monitor membership. Returning to Classic preserves the connected owner of tiles/floaters; a monitor with only floaters no longer loses them to another monitor's reef, and screen pins retain their output and viewport position after pan/zoom.
- Regression coverage uses real in-process Wayland/xdg toplevels for overlapping zoomed views, configured start regions on both monitors, separate trees and live policy switching, app slots, independent region growth/depth, group tabs, and pin migration. All 621 tests, strict Clippy, fmt and the optimized all-feature build pass. Native .141 is maintainer-confirmed working with independent dual-monitor views and animated wallpapers; a repeat showcase recording completed successfully. Quantified performance measurements and a native shared-canvas retest remain pending.

## 0.90.140 — Covered video wallpapers can pause

- Layer-shell frame callbacks now follow the output's actual render visibility in both backends. Wallpaper clients such as `mpvpaper -p` can pause behind fully occluding client-provided opaque regions; uncovering the surface resumes callbacks. Clients that advertise no opaque region keep their backdrop live even when they look opaque.
- Visible custom shaders, frost, water glass, and layer blur keep callbacks flowing to backdrop layers they may sample, so an animated wallpaper behind glass stays live. Protocol-unmapped layers remain excluded. Visibility is evaluated per frame and output without a new persistent cache.
- Verified with nine optimized nested playback checks: pause/resume with an opaque GTK surface, live playback through transparent fullscreen Kitty and frost/water/custom shaders, and pause/resume again after removing effects. Native .139 reproduced uninterrupted playback under visually opaque Kitty; its Wayland trace advertises no opaque region. The callback fix is active in native .141; native opaque GTK fullscreen coverage on QHD is now verified to pause playback with stable time-pos and resume after uncovering (.142). The other output's pause state stayed unchanged.

## 0.90.139 — New tiled windows no longer flash on the neighboring monitor

- Opening several windows quickly could flash one of them for a frame or two at the top of the other monitor. A Classic window's render rectangle is its Space location plus its last committed size, and each output renders every window overlapping it; a new window tiled near an output edge still carried its larger first buffer until it committed the tile size, so it overlapped the neighbor output and was drawn there. Classic tiled windows now render only on the output whose layout owns them; floating windows can still span outputs.
- The window-open ripple used the same overlap test and could spawn on the neighbor output (captured at HDMI-A-2's corner shared with DP-4); Classic tiled windows now ripple on their layout output. Maintainer-confirmed fixed on .139.

## 0.90.138 — Glass shows the wallpaper at the right size again

- Regression in .137: glass/frost behind windows on the 1.25 output showed the wallpaper enlarged 1.25× from the top-left corner. The capture-only wallpaper element pre-multiplied its size by the output scale to compensate for the old scale-1.0 captures; with captures now at the real scale it was scaled twice. Captures now use the same logical-sized wallpaper element as the visible frame, and the compensation helper is gone. Found by the maintainer comparing the glass against an empty workspace. Maintainer-confirmed fixed on .138, together with the .137 workspace-transition scale fix.

## 0.90.137 — Captures draw window contents at the output's real scale

- On a fractionally scaled output (the maintainer's 2560×1440 at 1.25), every workspace switch showed window contents shrunk to 80% inside their full-size borders for the length of the transition, then snapping back. Offscreen captures used a damage tracker created at scale 1.0, and Smithay sizes client surface elements from the tracker's scale at draw time, so contents rendered at 1/1.25 while TideWM's own fixed-size elements (borders) stayed correct. Captures now render at the output's fractional scale. This covers the workspace-transition snapshot, per-window glass/frost and custom-shader backdrops, and layer-surface backdrops/alpha masks, which had the same mismatch.
- Shown floating windows now take their fractional scale from the output they are actually displayed on during retile, instead of their ownership tag, which a pinned window can leave stale.
- Confirmed live from a 45 s frame recording and a phone photo of the transition; integer-scale outputs were unaffected.
- Also on .136: 5-minute soak with no leaks, suspend/resume recovery confirmed.

## 0.90.136 — Banner keeps its line clear of the text on short boxes

- With `height = 32` and `line_width = 8`, the banner's inset countdown line was drawn across the message. The gap under the line now scales with the box height, the line is capped at a sixth of the height, and the icon and text center in the space above it. A regression test checks the line's rows contain no text pixels.

## 0.90.135 — Underline + slide is the default popup; adjustable box size

- The default popup is now `style = underline` with `animation = slide` (previously `pill` with a fade). Unknown style/animation values fall back to these defaults. `style = pill` and `animation = fade` restore the old look. Colors still follow the theme: the panel gradient from the border colors, the line and icon from the accent gradient (urgent colors for errors), and `border_color` still pins the line color.
- New `popup { height }` (24–96, default 46) and `popup { min_width }` (default 320) size the banner, outline and underline boxes. Icon and text stay centered, above the line for `underline`, and the icon shrinks on short boxes.

## 0.90.134 — `underline` popup style and adjustable line width

- New `popup { style = underline }`: the banner layout with no border or accent strip, and a full-width countdown line flush with the box's bottom edge over a faint track (inset only past rounded corners).
- New `popup { line_width }` (1–16 px) sets the countdown line thickness for `banner` (default 3) and `underline` (default 4).
- Maintainer-confirmed on .133: the 600 ms slide in/out reads correctly.

## 0.90.133 — Slower, configurable popup slide

- The .132 slide was confirmed working by frame capture, but at 400 ms with a cubic ease-out most of the travel happened in the first 100 ms, so it read as a pop-in. The slide now takes 600 ms in and 600 ms out by default (Hyprland's notification animation length), and `popup { slide_ms }` (50–3000) sets it.

## 0.90.132 — Popups can slide in like Hyprland's

- New `popup { animation = slide }` (default `fade`): the popup slides in from the right screen edge over 400 ms (ease-out cubic), rests, then slides back out over 450 ms (ease-in cubic) instead of fading, following the motion of Hyprland's notification overlay. Expiry timing is unchanged, persistent error popups slide in and stay, and they keep requesting frames only while sliding. Each output clips the off-screen part, so a sliding popup never draws onto a neighboring monitor.
- Maintainer-confirmed on .131: the `outline` style traces its border over 1.5 s.

## 0.90.131 — `outline` popup style: the border is the countdown

- New `popup { style = outline }`: the banner layout with no static border, accent strip or bottom line. The accent outline traces clockwise from the top-left corner over `duration_ms` and closes when the popup is due to fade; error popups show it closed. Border pixels are precomputed once, sorted by clockwise position, and each frame paints only the newly reached run with a damage-scoped upload.
- Reviewed against Hyprland's notification overlay, which uses borderless square rectangles with a colored left edge and a bottom progress line; the plain square box here follows it.

## 0.90.130 — Configurable popup duration

- New `popup { duration_ms }` (300–60000, default 2400): how long a timed popup stays fully visible before fading. The banner style's countdown bar spans the same time. Error popups still stay until the next reload.
- Documented `popup { style = pill | banner }`, which existed but was missing from DOCUMENTATION.md, and that `radius = 0` gives square corners.
- `popup { radius = 0 }` now draws a solid square card. The shared coverage function returned 0.5 inside any shape with a radius under half a pixel, so a square popup came out half transparent, and the border's inner edge was forced to a 1 px radius. Results for radii of 0.5 px and up are unchanged.

## 0.90.129 — Don't crash clients when a monitor disconnects

- A monitor dropping off (here: a flaky HDMI link re-training after DPMS wake) made kitty segfault in `wl_proxy_get_user_data`. TideWM removed the `wl_output` global first and only sent `wl_surface.leave` on the next `Space::refresh`; glfw had already destroyed its proxy on `global_remove`, so the leave arrived naming a null object.
- Disconnect now unmaps the output and refreshes the space immediately (sending every leave), then disables the global and removes it 10 s later so clients that raced a bind still find it, the same order niri uses.
- Also on .128: DPMS off/on via `toggle-dpms` keeps both outputs rendering (native presentation and 60/60-frame capture probes after wake).

## 0.90.128 — `env { }` and the cursor theme reload live

- Saving `env { }` no longer needs a relogin. New `session_env` module: startup still writes the process environment (before any thread exists); reload-time changes are kept beside it and applied to every child TideWM spawns, because rewriting the process environment once helper threads exist would race their `getenv`. Removing a key restores its pre-TideWM value, or unsets it.
- Standalone sessions push reload changes to `dbus-update-activation-environment --systemd` as explicit `KEY=VALUE` pairs and `systemctl --user unset-environment` for removals, on the same detached best-effort worker contract as startup.
- Changing `XCURSOR_THEME`/`XCURSOR_SIZE` reloads TideWM's cursor theme on the spot (udev), so the compositor cursor and cursor-shape-protocol clients switch immediately; a theme without a default cursor falls back to the dot with a config warning.
- Unit tests cover change detection, restoring baselines and removal. Maintainer-confirmed live on .129: changing `XCURSOR_THEME` in `env { }` switched the cursor on save, no relogin.

## 0.90.127 — Clear stale CRTC bindings when returning from a TTY

- The 0.90.126 log showed the real freeze: after a round trip through another VT (with Plasma running there), the kernel had DP-4 on the CRTC TideWM used for HDMI-A-2 and vice versa. TideWM commits per CRTC, so every test commit left the other CRTC active without its connector and NVIDIA rejected it with EINVAL, thousands of times, while input kept working. Master recovery (0.90.125) and scanout activation both succeeded.
- Resume now activates the scanout device with Smithay's device-wide reset, disabling every connector and plane in one commit before the per-output frames re-enable them, as Smithay's own reset documents for this conflict. Returning costs a full modeset (a brief black flash).

## 0.90.126 — Log each VT resume step

- 0.90.125 still froze after a TTY round trip on the maintainer's NVIDIA machine, and the hard reset that followed lost both the session log and the journal tail. The resume path now logs at info level how DRM master was regained (acquired or restored by the session manager), that scanout and input are active, and each output's first frame (queued, or waiting on the empty-frame retry). Reset failures name their output.

## 0.90.125 — Fix black/frozen screen after switching back from a TTY

- Since 0.90.107, returning from another TTY left both outputs frozen or black on ordinary (non-root) logins. The resume path required this process to call DRM `SET_MASTER`, which the kernel refuses without `CAP_SYS_ADMIN` for an fd that logind/seatd opened. Those session managers restore master themselves before announcing the resume, so the check failed on every return and TideWM stayed paused.
- Recovery now accepts master that the session manager restored, verified with the same master-only ioctl probe libdrm's `drmIsMaster` uses, and still stays paused if the fd really isn't master. Root sessions keep the explicit acquisition. Reproduced live on NVIDIA through plasmalogin/logind; the probe was checked against the held scanout card (not master) and an idle card (master). The live VT round trip on this build is pending.

## 0.90.124 — Distro packages: Gentoo overlay, Arch PKGBUILD, NixOS flake

- `packaging/gentoo/`: an overlay with the live `gui-wm/tidewm` ebuild (Rust 1.88 floor for mlua, `screencast`/`accessibility` USE flags, installs `wavefmt` too) and `install.sh`, which copies the overlay to `/var/db/repos/tidewm`, registers and unmasks it, and emerges it. `--local` builds the working checkout through `TIDEWM_SRC`; an existing hand-written Portage env file is never overwritten. Portage dependency resolution checked on Gentoo.
- `packaging/arch/`: a `tidewm-git` PKGBUILD following Arch's Rust guidelines (locked fetch, frozen build, `check()` runs the suite) and `install.sh`, which builds it in a scratch directory with `makepkg -si`. `--local` builds the checkout's committed HEAD.
- `flake.nix` + `packaging/nix/`: package (screencast on, accessibility optional, store-only source set, EGL/wayland linked for the nested backend), overlay, dev shell and a NixOS module (`programs.tidewm.enable`) that registers the session and the portal configuration. No `flake.lock` is committed yet: it's generated on first use, and the Nix build hasn't been run on a Nix system yet.
- `build.rs` accepts `TIDEWM_GIT_COMMIT` from the environment so builds without `.git` (Nix, tarballs) still report their commit in `--version`.

## 0.90.123 — Welcome card shows the real binds and config path

- The empty-desktop welcome card now lists the binds actually configured to open the terminal (a `spawn:` bind whose program matches `terminal`), close a window and quit, then shows where the config file lives (home-relative) and that it reloads on save. Unbound actions show `(unbound)` instead of a guessed shortcut. The card is rebuilt on every config reload, so rebinding updates it live, and its height follows its content.
- Fixes the dismissal line, which named the removed `show_welcome_hint` key instead of `welcome_hint`.

## 0.90.122 — Report decorated surfaces under their Wayland identity

- The .121 live protocol probe showed that initializing primary-output state alone was insufficient: rounded/cascade elements deliberately namespace their render IDs, so the surface ID was absent from the actual frame report.
- Carry the original surface ID alongside rounded and animated-rounded elements, then alias only their reported visibility for presentation. Rendering/damage retain the original wrapper IDs, draw behavior and storage; no persistent identity cache or framebuffer allocation is added. Niri's offscreen presentation-ID remapping informed this bridge.
- Two regressions check real namespaced render reports, changing style between frames, skipped elements, and an already visible source. Final protocol checks are pending the .122 release.

## 0.90.121 — Wait for a complete captured image before publishing video

- A strict PipeWire consumer reproduced one entirely zero-filled startup buffer on both native NVIDIA outputs, followed by 59 valid frames out of 60. The producer requested an asynchronous capture, then fabricated a full-sized zero image when no capture had arrived.
- Keep the chunk empty until a complete matching capture is available. Validate dimensions, destination capacity and every source row before copying; preserve allocator row padding and accept legitimate black frames. Truncated images no longer publish partially initialized video.
- Two regression tests cover missing/mismatched/truncated captures, short destinations, padded rows and real black images. SHM/MemFd is the currently offered capture format; the existing DMA-BUF callback path is not an advertised or hardware-verified transport.

## 0.90.120 — Restore presentation feedback from actual render state

- A native Wayland protocol probe on 0.90.119 submitted a visible frame and received frame callbacks but neither `presented` nor `discarded` presentation feedback. Smithay primary-scanout state had never been initialized.
- Update that state from each output's render result before collecting feedback, covering mapped/placement-only windows, subsurfaces, popups, and layers. Include windows absent from the output to clear stale selection. Classic overlap retains Smithay's refresh/visible-area preference; an output already left cannot retain feedback using an older frame's area. Ocean follows its actual rendered placement.
- A stateful Smithay regression covers first visibility, overlapping outputs, the first move to a slower destination, and occlusion. Native protocol delivery still needs the new running release.

## 0.90.119 — Accumulate keyboard resize while client commits lag

- A real Classic client received just one resize step when twenty resize actions were batched before its next commit. Each action previously read the same committed bounding box.
- Base each floating keyboard resize on the latest requested xdg size, falling back to committed geometry when absent. This follows niri's expected-size pattern and preserves live bounds and the current global position. Ocean already accumulates in its durable floating rectangle.
- Native and nested validation receipts are kept in the private audit notes.

## 0.90.118 — Initialize natural floating geometry before mapping

- A native NVIDIA GTK probe reproduced a 640×360 floating window opening at its rule minimum (500×280): mapping consumed Smithay's still-empty window bounding box before the generic commit handler refreshed it.
- Initialize the unmapped window's geometry on its first buffer commit before evaluating placement. Existing mapped commits, null-buffer unmaps, explicit/remembered-size precedence, and synchronized-subsurface handling retain their paths.
- Live validation is kept in the private audit notes; build/test success alone does not establish native behavior.

## [0.90.1 – 0.90.117] - 2026-08-07 to 2026-10-06

These releases were not recorded one by one; this section covers all of them.

### Added
- **Custom shaders** (shader engine Phases 7A and 7B from `SHADER_DESIGN.md`). A `shaders { enabled }` master, off by default and separate from `water_effects`, gates named `shader "name" { }` definitions that a window selects with `rule { shader = name }`, or a workspace with `workspace_rule { shader = name }` (a window rule, including `shader = none`, wins). Bars and other layer surfaces take an effect only from an explicit `layer_rule { shader = name }`, masked by that rule's `ignore_alpha`. A definition runs up to four ordered `stage { file = "..." }` passes over the window's captured backdrop: every stage but the last renders offscreen before the visible bind, and the last draws in the slot the window's glass would use, with its rounding and opacity. Stages chain positionally, can `save = "name"` their output, read it back with `source = "get:name"` or bind it next to `tex` through `textures { name = "get:name" }`, and take up to eight typed `params { }` uniforms. A user file defines `vec4 tide_effect(vec2 uv)` against a fixed uniform contract (`tex`, `u_size`, `u_texture_size`, `u_content_rect`, `u_texel`, `u_time`, `u_delta`, `u_corner_radii`, `u_rounding_power`, `u_antialias`); TideWM owns the GLSL version, every declaration, `main`, premultiplied clamping, rounding and opacity, and a token-aware check rejects a file that tries to take any of that over. Files load at config time relative to the main config, at most 64 KiB each and 1 MiB per config, and the watcher reloads on a shader edit like an include. At most one program compiles per frame, a compile failure shows the driver's first error line on the warning panel with the line mapped back to the user's file, and the last good program keeps drawing until the file is fixed. At most 128 windows and 64 MiB of effect captures and stage textures are allowed, checked before anything allocates, and `render_scale` (default 2) sets each effect's own capture divisor. `tidectl perf` gains a `custom_shaders` summary. Lock clears every effect's state. `share/shaders/` ships `tint`, a two-pass Gaussian `blur-h`/`blur-v`, and `edge-mix`, and DOCUMENTATION.md has the full reference. A definition can build on another with `source = "shader:<name>"`: the source's stages are spliced in front at load time, `backdrop` in the definition then means the source's output, and unknown names, loops, save clashes and chains over four stages are rejected with a warning. Other scopes and `always`/`manual` invalidation are later slices and are rejected with a visible warning. The shader tests compile and draw through Mesa's software EGL device where one exists, which checks real GLSL ES compilation and pixels but is not a hardware pass; the native live pass is still owed.
- Classic floating windows now support configurable edge/corner snapping (manual spatial roadmap Phase 5). A `snap { }` block selects halves or halves-plus-quarters, can replace that preset with an exact zone list, controls pointer distance/gap and the bounded solid preview, and defaults on without affecting Ocean. Modifier/client move grabs reuse their existing visual follower and transactional release path: the pointer's logical output selects the target, exclusive-layer usable area and workspace gaps shape it, cross-output drops transfer durable output/workspace ownership and fractional scale, and cancelled grabs never commit. `snap:<zone>` actions use the same geometry for keyboard parity; `rule { snap }` and `workspace_rule { snap }` provide window/workspace opt-outs beneath the global master. Pure tests cover corners, explicit zones, non-zero/odd global geometry, and scaled/rotated logical-output behavior. Static gates are green. **Verified live by the maintainer on the real udev/DRM backend**: pointer drag-to-snap to an edge or corner confirmed working as expected, using a hand-written `snap { }` block (not yet the shipped default). Keyboard `snap:<zone>` parity and the rest of the roadmap's real-hardware matrix (cancellation, config reload, rule policy, multi-output) were not part of that report and remain open.
  Same session: a `fullscreen` zone rounds out the drag-to-snap gesture. Dropping dead-center on the top edge, clear of the corner targets, resizes the floater to fill the whole usable area -- the same rect-resize mechanism every other zone already uses, gapped the same way, not real xdg-shell fullscreen protocol state -- previewed as a full-output highlight; the center band is the middle third of the output's width so it doesn't compete with the ordinary top-edge half-snap on either side. `snap:fullscreen` gives it the same keyboard/IPC parity every other zone has, and `snap.fullscreen` (default `true`) is its standalone opt-out, independent of `preset`. Pure tests cover the band boundary, the disabled-config fallback to an ordinary top-half snap, and the target-rect geometry.
  **First implementation attempt froze the machine on real hardware, hard reboot required (fixed same session, never shipped past this CHANGELOG entry).** The first version routed the fullscreen zone through real `xdg_toplevel` fullscreen protocol state (`Smallvil::enter_fullscreen` calling the same `fullscreen_request`/`do_fullscreen_request` path `toggle-fullscreen` uses) so it could be dropped from inside `MoveSurfaceGrab::unset()`. `do_fullscreen_request`'s output resolution calls `preferred_output_for_toplevel` -> `pointer_output_for_surface` -> `self.seat.get_pointer()` -> `.current_focus()`/`.current_location()` -- querying the pointer handle's own locked state from inside a callback Smithay is already calling *while holding that same lock*. This is the exact 0.15.1 `TileMoveGrab` deadlock shape (CHANGELOG 0.15.1/0.16.0): a hard freeze of the whole machine, not a panic, since the single event-loop thread that would handle VT-switch recovery is the one stuck spinning on the lock. The maintainer confirmed the freeze live and asked for a plain resize instead ("not a fullscreen mode just a resize to fullscreen"), which sidesteps the hazard entirely: the fix reuses the ordinary rect-snap path unchanged, with `Fullscreen` as just another `target_rect` zone sized to the whole tiling area. No real-fullscreen code remains in this feature.
- `layout = floating` is a new Classic tiling algorithm (spatial roadmap Phase 4, "Classic floating-default foundation"): a workspace's BSP tree exists exactly as it does under `layout = bsp` (`Layouts::layout`'s new arm shares `Bsp`'s call unchanged), but a window mapping there is converted to floating immediately, reusing the exact conversion path a parented dialog's `implicit_float` heuristic already takes -- same hidden-workspace-aware `float_hidden_tiled_window` branch, same skipped double tile-then-float configure, same swallow-candidate exclusion. `rule { tile = true }` still force-tiles a specific window at spawn, and `toggle-floating`/drag-to-tile still move a window between floating and the tree by hand -- the decided escape hatch, unchanged from every other algorithm. Selectable the same way as the existing three (`layout = floating` default, `[[workspace_rule]] layout = floating`, or the runtime `layout:floating` action, which -- like switching to any other algorithm -- only takes effect once at least one window is already tiled in that workspace, an existing guard rather than a new gap). A companion `move-left`/`move-right`/`move-up`/`move-down` action steps the focused floating window 24 logical pixels in either engine, mirroring `resize-left/right/up/down`'s per-engine floating/Ocean split and no-op-on-tiled precedent, and keeping `floating_workspace`'s durable restore rect in sync with the live `Space` position the same way `translate_floating_windows_on_output` already does. Classic<->Ocean spatial-engine migration needed no changes: a `Floating` workspace's tree migrates like any other (usually-empty) tree, and its floated windows migrate through the ordinary `floating_workspace` drain, both already engine-agnostic. Live-verified nested (nested winit, nothing else available in this sandbox): a window spawned on a `layout = floating` workspace came up floating with no rule; `move-left/right/up/down` and `toggle-floating` both directions worked with no error or panic; a second and third window (the third spawned right after an in-session `layout:bsp` switch, itself a no-op here per the guard above since the tree was still empty) all landed correctly; `tidectl doctor` and the journal stayed clean throughout. Unit tests cover the parser, the `Action::MoveFloating`/`layout:floating` action strings, the algorithm override/fallback chain accepting the new variant, and the pure move-delta helper. Real-hardware and multi-output verification remain, same standing gap as the rest of this roadmap.
- Layer blur now supports `layer_rule { ignore_alpha = 0.0..1.0 }`. TideWM captures the composed alpha of the complete layer surface tree at the same scale as its backdrop and masks frost samples below the threshold, so a transparent full-output click-catcher no longer frosts the monitor behind its invisible pixels. The alpha texture is damage/version tracked, pruned with the layer, and included in `tidectl perf` texture accounting. Parser, resolution, and commit-invalidation tests pass; the discriminating real transparent-layer GLES case remains to be validated in a live session.
- Adaptive sync is now applied on the standalone DRM backend instead of stopping at capability discovery. Global and per-output `adaptive_sync = off|on|on-demand` resolve through the existing config path; `on-demand` enables VRR only for an unlocked output with an owning fullscreen window, and lock rendering disables it. A failed hardware transition is logged once per requested state rather than retried every frame. This compiles against Smithay's maintained `DrmCompositor::use_vrr` API, but real connector/GPU validation remains required because Smithay documents hardware-specific flicker caveats. The nested winit backend remains intentionally inert.
- `input { device "<libinput name>" { } }` adds exact-name per-device input configuration on the standalone udev backend. `map_to_output` maps absolute pointer, touch, and tablet coordinates into the selected output's live logical geometry and confines relative devices to it; a disconnected target falls back to the existing input path until that output returns. `calibration_matrix = [a, b, c, d, e, f]` applies libinput's six-element affine matrix and restores the hardware/udev default when removed on reload. Unmatched devices keep their previous behavior exactly. Device/output bindings are resolved only on hotplug, output topology, or config changes, leaving the motion path with one hash lookup and no per-event string allocation. Config lowering and coordinate math have direct unit coverage. Real touchscreen/tablet hardware has not been available for this pass, and TideWM still intentionally uses one implicit seat rather than adding a separate multi-seat abstraction with this feature.
- Multi-GPU client offload is now supported on the standalone udev backend. `gpu { render = auto|/dev/dri/...|vendor:amd|vendor:nvidia|vendor:intel; exclude = [...] }` selects the connected GPU that owns TideWM's scanout and concrete GLES visual pipeline, opens every other non-excluded GPU only as a Smithay `GpuManager` render/import node, advertises those nodes in DMA-BUF feedback, and performs an early cross-device import before exposing the primary-node `GlesTexture` to the unchanged glass/backdrop/decoration pipeline. Render-only GPUs can be added or removed at runtime and all opened DRM devices participate in VT pause/resume; output ownership remains deliberately confined to the selected GPU. Release builds and unit tests cover the code/config paths, but AMD+Nvidia PRIME offload remains explicitly pending the planned real hybrid-laptop handoff.
- The standalone backend remains init-system-neutral: its mandatory session/seat path is libseat (seatd, logind, or elogind), with no direct login1 dependency, while every systemd/D-Bus environment helper remains best-effort and non-fatal. The shipped lid-close example and manual now label `systemctl suspend` as systemd-specific and point non-systemd users to elogind's `loginctl suspend` or distro tools such as `zzz`/`s2ram`.
- `rule { }` gains two spawn-time-only match criteria from the 2026-08-06 config-customization audit's remaining window-rule gap: `initial_class` and `initial_title` (plus `initial_class_regex`/`initial_title_regex`), which check the identity a window reported at its very first map rather than its live one, captured once into `Smallvil::initial_toplevel_identity` and kept across a later `set_app_id`/title rename or a flutter-storm remap. `at_startup` (niri) matches a window that maps within roughly 5 seconds of compositor launch, letting a rule target `spawn`-autostarted apps differently from ones opened later by hand; the 5-second window is a judgment call, not read from niri's own source. These are additive Wave keys; every existing `rule { }` block keeps parsing and behaving exactly as before, and match inputs now travel bundled in a `WindowMatchFacts` struct so `resolve_window_rules` stays under clippy's argument-count lint as criteria keep arriving. Implemented and unit-tested: the new `WindowRule::matches_initial` and the `resolve_window_rules` fold both have direct test coverage.
- `rule { }` gains `persistent_size` (Hyprland `persistentsize`), remembering an app's last floating size in memory across launches and reappling it at the next map unless the same rule also sets an explicit `size`, plus `min_width`/`max_width`/`min_height`/`max_height` (niri) hard floating-size bounds enforced wherever a rule already drives a floating window's size (an explicit `size` or a `persistent_size` hit). A window opened at its own natural size isn't clamped yet, and interactive border-drag resize doesn't clamp against these either; both are acknowledged gaps, not silent ones. Additive Wave keys with direct parser/fold test coverage, including the negative-bound rejection path.
- `rule { }` gains `scroll_factor` (niri `scroll-factor`), multiplying libinput scroll-wheel/finger deltas for whichever window currently has pointer focus. Only the continuous axis amount is scaled; discrete wheel-click (`v120`) counts are left alone, since scaling a fixed-size click count has no obviously-correct meaning. With this the audit's remaining window-rule gap is closed, and the batch is green under the full `cargo test`/`clippy -D warnings`/`fmt --check`/release-build gate.
- Windows can now carry arbitrary string tags (Hyprland tags, niri/sway marks), closing the one config-customization audit gap that entry didn't actually reach. Every window starts untagged: an empty `Smallvil::window_tags` map costs nothing until something adds an entry. `rule { tag = [...] }` matches when the window carries any listed tag, checked against its *current* tag set on every resolve rather than a spawn-time snapshot — the same live character `urgent` already has, so a tag added mid-session takes effect immediately, not just on the next map. `rule { add_tag = [...] }` adds tags to a matching window the moment it first maps; every matching rule's list accumulates instead of last-wins, since tags are naturally additive, and there's no rule-level removal by design — `untag-window` is the only way. `map_toplevel` re-resolves once more after writing an `add_tag` hit's tags into `Smallvil::window_tags`, so a *different* rule keyed on `tag` sees them at this same first map instead of silently waiting for some later live re-resolve that might never come (mirroring Hyprland's own sequential rule chaining, per the task that asked for this feature) — one extra pass, not a fixed-point loop, so a tag-keyed rule that itself sets `add_tag` won't feed a third rule in the same map, an acknowledged ceiling rather than a silent one. Three new actions round this out: `tag-window:<name>`/`untag-window:<name>` add or remove a tag on the focused window, and `toggle-tag:<name>` focuses a window carrying a tag, cycling to the next one carrying it on repeated presses (reusing the same MRU-then-map-order walk and `cycling_focus` oscillation guard `cycle-focus` already established, scoped to the tagged subset). Both list-shaped keys accept a bracket list (`tag = ["work", "browser"]`) or a single bare string, the same dual form `spawn` already supports. Additive Wave keys and actions; every existing `rule { }` block keeps parsing and behaving exactly as before. Unit-tested: the parser's bracket-list/bare-string dual form, `WindowRule::matches_tags`'s live-set semantics, `resolve_window_rules`'s `add_tag` accumulation fold, and the three actions' string lowering all have direct test coverage. `tag_window`/`untag_window`/`toggle_tag` themselves are ordinary `Smallvil` methods with no pure seam to unit-test in isolation, the same shape `toggle_pin`/`mark_urgent`/`focus_urgent` already have.
- Five editable non-water motion presets are now available under `animations.preset`: `silk`, `snappy`, `gentle`, `cinematic`, and `minimal`. Each combines glide-only window lifecycle/layout motion with refresh-independent interactive move/resize damping and a workspace `slide`, `slide-fade`, or `fade`, all usable with `water_effects = false`. The new `animations.workspace { enabled, style, duration, curve, travel }` and `animations.interactive { enabled, half_life }` blocks remain fully overridable; `travel` is a fraction of each output's live width, timing follows elapsed wall time, and no monitor resolution, refresh rate, or hardware capacity is assumed. The workspace effect retains at most one outgoing live-sized texture per output over the incoming live desktop, reports that allocation through `tidectl perf`, and is superseded by TideWM's water transition when both are enabled. Existing presets and the default retain their prior behavior.
- `tidectl perf` now reports a live, hardware-independent estimate of TideWM-owned texture payload, broken down into glass/layer backdrops, the imported built-in wallpaper, caustics' double buffer, and active workspace-transition captures. The estimate follows actual allocated texture sizes and explicitly excludes client buffers and opaque driver overhead, making P-13 tuning measurable without assuming a monitor resolution or VRAM capacity.
- Weighted buoyancy adds an opt-in `buoyancy { enabled, default_weight, max_sink, settle, flow_reduction }` effect for floating windows in both Classic and Ocean, with per-app `rule { weight = 0..1 }`. Weight is render-only: heavier floaters sit lower while their authoritative geometry, focus, hit testing, and IPC rectangles remain unchanged; focus and direct drag ease the sink back to zero. Ocean additionally scales the cosmetic currents and floating-physics response down by weight, while Classic keeps its existing physics response. Tiled, fullscreen, pinned, and off-camera windows retain no state. Stable weight requests no frames and performs no idle placement walk; only the bounded focus/drag transition animates. `water_effects` remains the master bypass, with one small record per visible eligible floater and no texture or framebuffer. Release GLES was live-verified nested on AMD with currents and two Kitty floaters at weights `1.0` and `0.15`: the heavy unfocused window sat at the configured 42px sink, focus cycling returned it to its authoritative rectangle while the light window acquired its ~6px sink, and IPC remained responsive. Also live-verified on real udev/DRM hardware (2026-08-14, AMD Renoir, tty1, release 0.90.101, Classic engine), this time with a real disabled/enabled control frame rather than a single screenshot: two floating Kitty windows spawned identically (fully overlapping in the `grim` capture, `buoyancy.enabled = false`), then the same two untouched windows -- no move, no respawn, config-only toggle -- re-captured with `buoyancy.enabled = true` and an exaggerated `max_sink = 120`. The unfocused window visibly separated and sank roughly 64px below the still-stationary focused one; `tidectl doctor` and the journal stayed clean throughout.
- Ocean currents add an opt-in, render-only downstream drift for visible unfocused floating windows. `currents { enabled, direction, strength, period }` accepts cardinal names or degrees, stays bounded to the configured logical-pixel envelope, and uses a smooth eddy rather than unbounded geometry motion or a wrapping jump. Focus and direct floating-window drag pause the phase while easing the drawn window back onto its authoritative rectangle; release/unfocus fades back into the same flow without catch-up. Tiled, fullscreen, screen-pinned, off-camera, and Classic windows allocate no current state. The shared visual sample keeps surfaces, popups, borders, shadows, glass, depth, screenshots, and transition captures aligned while logical geometry, IPC, focus, and hit testing remain unchanged. `water_effects` is the master bypass, the feature defaults off because active visible currents intentionally keep frames flowing, and state is bounded to one small clock per visible eligible floater with no texture or framebuffer. Release GLES was live-verified nested on AMD with two floating Kitty clients and an exaggerated 40px/4s flow: the unfocused window moved clearly while the focused one stayed on its authoritative rect, an IPC focus cycle exchanged those roles without a jump, and the compositor exited cleanly with no process left behind.
- Cascade tiled workspaces now pour newly mapped windows into their cells and drain closing windows out through a whole-window liquid mask. `cascade { pour, drain }` selects `wave` (default), `trickle`, `splash`, or `none` independently; durations/easing are configurable, and `replace_motion = false` layers the liquid front over the existing lifecycle animation while `true` makes liquid the lifecycle motion without changing neighboring cells' ordinary reflow. The full-output transition and Cascade now consume one shared multi-harmonic crest/noise GLSL primitive instead of maintaining copied water math. Live surfaces and retained per-surface close snapshots both map texture coordinates into the complete window geometry, following niri's shader-coordinate model while keeping TideWM/DriftWM's cheaper already-imported texture handles: no flattening framebuffer, no copied window texture, and existing count/output-area close budgets still bound retention. The effect is Classic Cascade-only, obeys `water_effects`, and safely falls back to an ordinary fade if the custom shader is unavailable. Verified in release GLES on AMD with two real Kitty clients and deliberately slow `splash` timing: the opening tile revealed behind one coherent foamy/caustic crest, the retained close snapshot drained over the surviving tile's ordinary full-cell reflow, client text stayed sharp, and the 18px configured gap remained untouched.
- Frost glass now has optical depth instead of reading as a flat blur: the new `frost.liquid` / per-rule `frost { liquid }` control (`0`–`1`, default `0.6`) bends the captured backdrop inward near the pane edge and adds a stationary directional highlight/shade rim. Defaults also move to a stronger 16px blur with slightly softened contrast, gentle brightness/vibrancy, fine grain, and a 4% aqua tint, combining the legibility-oriented controls familiar from Hyprland blur with an Apple Liquid Glass-inspired edge treatment. It remains the same bounded 25-tap pass with no extra texture, animation clock, or idle redraw; `liquid = 0`, neutral color controls, and the existing knobs retain a flat/custom frost route. Verified in release GLES on AMD with one and two Ocean tiles: text stayed client-sharp, the embedded logo diffused behind the translucent client background, the optical rim remained bounded to the pane, and the 18px gap stayed raw.
- Water and frost glass now apply to tiled windows in both Classic and Ocean when the existing rule/opacity semantics select them. There is no second tiled-only switch: `rule { glass = frost|water }` and the compatibility `opacity < 1` path mean the same thing for every authoritative window placement. Captures remain demand- and damage-driven, so an ordinary opaque tile allocates nothing; each eligible tile reuses one window-sized texture at `backdrop_capture_scale`, samples through the shared `PlacedWindow` geometry (including Ocean camera transforms), and leaves the configured gaps as the raw desktop background. Sway and floating physics remain floating-only by design; a tiled window's layout-owned position does not inherit those free-position mechanics.
- `backdrop_capture_scale` config key (1-4, default 1) lets the per-window backdrop capture behind frost glass, water glass, and layer-shell blur allocate its texture at a fraction of native resolution instead of always capturing full-size. This is the VRAM half of the P-13/P-14 performance-audit follow-up (`report.md`, `ai/codex/report-fixes`): the report measured glass-window VRAM as a shared client-buffer cost TideWM can't reduce, but the backdrop-capture texture itself (~13 MiB/window at native res on a 1080p output) is TideWM's own, and this is now a real dial on it. Reading Hyprland's dual-kawase blur pipeline (`OpenGL.cpp::blurFramebufferWithDamage`) for comparison surfaced the bigger lever it uses that TideWM doesn't yet: one shared per-monitor blur framebuffer sampled by every blurred surface, instead of TideWM's one capture texture per glass window -- not implemented here (real occlusion complications between overlapping glass windows that Hyprland's approximation accepts and TideWM's per-window shader parameters would need to handle explicitly), but written up in `report.md` as the actual next step. Default `1` reproduces the exact prior full-resolution capture -- this ships the mechanism without picking a new default, since backdrop resolution is the visual clarity of two named identity features (frost/water glass) and changing that by default is a feel decision for the maintainer, not this pass. `RescaleRenderElement` (already used by interactive resize animation) wraps the captured element list to fit the downscaled texture; `frost_glass.rs`/`water_glass.rs` needed no changes since both already derive their sampling math from the texture's own real size rather than the window's display size. Verified live in a nested session: `backdrop_capture_scale = 2` hot-reloaded cleanly and visibly softened a frost-glass window's captured backdrop (compared via `grim` against the `= 1` baseline), with no crash or artifact; `= 1` reproduced the pre-change screenshot pixel-for-pixel in composition. `capture_once` (the workspace-transition snapshot) deliberately ignores this knob and always captures at native resolution -- it's a full-output texture displayed 1:1, not a per-window glass effect, so softening it would be an unrelated regression.
  **Real-hardware retest, same day (T14, AMD Renoir, real udev/DRM, whole-system `mem_info_vram_used`), refines the VRAM picture.** Nine BSP-tiled kitty windows (frost glass, small tiles on a 1920x1080 panel): `scale=1` and `scale=2` both read 469-471 MiB, no measurable difference -- noise-level. One large floating glass window (resized to near-fullscreen, overlapping a second window) told a cleaner story: `scale=1` settled at 303 MiB, `scale=2` at 293 MiB, a real and repeatable 10 MiB drop that returned to 303 MiB switching back. Conclusion: the CHANGELOG entry above's "~13 MiB/window" figure (from the original P-13 audit) held for large/near-fullscreen windows, not small tiled ones -- a BSP tile's own capture rect is already only a few hundred KB, so downscaling it saves a few hundred KB, lost in the noise of a ~300-470 MiB total dominated by client buffers. The knob is real and does what it says; its practical payoff is proportional to how large your glass windows actually are on screen, largest for floating/near-fullscreen glass, negligible for a fully tiled desktop of small windows. `tidectl doctor` stayed clean (no errors/panics) through every toggle.
- New Wave config key `builtin_wallpaper` (bool, default `true`) controls whether the embedded 4K aqua fallback wallpaper is decoded and drawn. A layer-shell wallpaper (swaybg/swww/hyprpaper) already renders above it, so setting it `false` skips the decode and its GPU texture entirely -- reclaiming the CPU and VRAM that backdrop would otherwise cost, useful on low-RAM machines or when an external wallpaper daemon is always present. Live-reloadable: a running session stops drawing it the moment it becomes `false`.
- `tidectl perf [--window <secs>] [--json]`: a built-in performance check that samples the compositor's RAM (PSS/RSS), CPU% over the window, thread count, and render/runtime self-statistics (per-output refresh/scale/transform, whether anything is animating, the water/wallpaper toggles that drive most of the cost). CPU% is derived from the compositor's own `getrusage` microsecond counters across two sampled snapshots, so it's always about the right process and needs no CLK_TCK constant. No GPU-busy%: that needs a vendor-specific source the compositor can't read portably, so the animation/output state is the proxy for render load.
- `rule { }` gains `on_workspace` (Hyprland `onworkspace`, recalled from memory rather than read from a local clone -- the reference repos are outside this sandbox's allowed paths), a live match on the window's *current* workspace number rather than the one-shot `workspace` placement effect it already had. Checked against `Smallvil::workspace_of_surface` on every resolve, the same live character `tag`/`urgent` already have, so moving a window on or off the matched workspace (`move-to-workspace`, `swap-workspaces-with-output`, or a Classic/Ocean spatial-engine migration) takes effect immediately rather than waiting for a remap. This is how a persistent, per-workspace window-rule override is built without duplicating fields into `workspace_rule { }`: a `rule { on_workspace = N }` block layers on top of `workspace_rule { }`'s own border/rounding/shadow/layout base the same way an `app_id` rule already does, closing the config-customization audit's "per-workspace persistent rules" gap. It can drive any live effect (opacity, glass, viscosity, tags, ...) but not a placement effect (`float`, `size`, `workspace`, `output`, ...) -- placement decides which workspace a window lands on, so it can't also be matched on the outcome of its own decision. `None` under Ocean, which has no workspace concept. `map_toplevel` now re-resolves opacity/glass once more after placement settles (mirroring the existing `add_tag` re-resolve pass), since the first resolve runs before the window has a workspace to match against -- without this, a window spawning straight onto its matched workspace would only pick up an `on_workspace`-keyed opacity/glass rule on some later unrelated live re-resolve. Additive Wave key; every existing `rule { }` block keeps parsing and behaving exactly as before. Unit-tested: the parser, `WindowRule::matches_on_workspace`, and the `resolve_window_rules` fold all have direct test coverage.
- `rule { pin_output = "<connector>" }` and the `toggle-output-pin` action persistently pin a window to a named output, closing the config-customization audit's last open `rule { }`-breadth item. Neither niri nor Hyprland actually expose this at the window level -- niri's `open-on-output` and Hyprland's `monitor:` windowrule are both spawn-time-only placement, exactly what TideWM's existing `output` field already does; niri's real persistent binding is a *named workspace's* `open-on-output`, which has nowhere to hang in TideWM's per-output-numbered-workspace model (a workspace number already exists independently on every output). This is TideWM's own adaptation, at the window instead of the workspace. `pin_output` takes priority over `output` for initial placement and is remembered in the new `Smallvil::output_pins` map (one entry per pinned window, empty and free until something pins) independent of whether the named output is connected yet. `toggle-output-pin` pins/unpins the focused window to whichever output it's currently on -- unlike the existing `toggle-pin` (workspace-sticky, floating-only by necessity), this has nothing to do with tiling state. A disconnected pinned output still falls its windows back like any other window there (physically nothing else to do), but reconnecting the same output now recalls them automatically via the new `Smallvil::recall_pinned_windows_to`/`move_window_to_output`, a single-surface counterpart to the existing bulk `migrate_output_windows` reusing the same tiled-remove/insert, floating retag-and-translate, and fullscreen/maximized `move_to_output` idioms -- called from the udev backend's output-added path alongside the existing `adopt_orphaned_output_windows` (winit's one simulated output never hotplugs, so there's nothing to wire there). `swap-workspaces-with-output` is deliberately left alone rather than given a per-window pin exemption: it's an explicit user action with no default keybind, and it already moves everything on the swapped workspace -- pins included is the honest, symmetric behavior, not a silent partial exception. Additive Wave key and action; every existing `rule { }` block keeps parsing and behaving exactly as before. Unit-tested: the parser, the `resolve_window_rules` fold, and the action string parse all have direct test coverage; `toggle_output_pin`/`move_window_to_output`/`recall_pinned_windows_to` are ordinary `Smallvil` methods with no pure seam to unit-test in isolation, the same shape `toggle_pin`/`mark_urgent` already have.

- `zwp-tablet-v2` drawing-tablet/pen support, closing the second of the config-audit's two protocol-level gaps (the first was `wp-tearing-control-v1`, below). Unlike tearing-control, the pinned Smithay revision carries a full convenience module (`tablet_manager`), so this is mostly real input-dispatch wiring rather than hand-rolled protocol code: `TabletManagerState` registers the global, `TabletSeatHandler::tablet_tool_image` (previously an empty stub that existed only to satisfy `wp_cursor_shape_manager_v1`'s trait bound) now routes a tool's custom-cursor request into the same `cursor_status` the mouse pointer uses, and `tide_core/input.rs` gains real `InputEvent::DeviceAdded`/`DeviceRemoved` handling for the first time in this codebase (previously both fell through to the catch-all no-op, since touch's `wl_seat` capability is advertised once unconditionally rather than hotplug-driven) plus `TabletToolAxis`/`Proximity`/`Tip`/`Button` forwarding, adapted from `anvil/src/input_handler.rs`'s reference implementation. A tablet tool drives the same on-screen pointer a mouse does (`pointer.motion()`, reusing the existing `touch_location` coordinate helper), with tablet-specific axis state (pressure/tilt/distance/rotation/slider/wheel) layered on for clients that understand the protocol; tip-down deliberately does not synthesize a `pointer.button()` press (a tablet client expects only the real tip event for a physical contact) but does route through the same centralized focus resolution `TouchDown` already uses. Verified live in a nested session with a throwaway `wayland-client` binary: bound `zwp_tablet_manager_v2`, called `get_tablet_seat`, confirmed no protocol error and the compositor stayed responsive. Real tablet hardware (`DeviceAdded` actually firing, pressure/tilt reaching a real drawing app) has not been available to test -- nested winit has no way to synthesize tablet input events, the same standing limitation every other grab/gesture-driven feature in this codebase already carries -- but the udev backend needs no separate implementation, since `process_input_event` is backend-agnostic and real libinput tablet events route through the identical code path winit does.
- `wp-tearing-control-v1` protocol support (`src/handlers/tearing_control.rs`), closing the first of the config-audit's two protocol-level gaps. Hand-rolled -- no Smithay convenience module exists for this protocol -- mirroring the shape of Smithay's own `wp_content_type_v1` module almost exactly: a manager global handing out a per-surface object backed by Smithay's `Cacheable` double-buffered state, so `set_presentation_hint` applies on the next `wl_surface.commit` per spec rather than immediately, with the one-object-per-surface guard raising `tearing_control_exists`. **Protocol only, no config surface and no DRM-level effect yet, both deliberate.** Actually honoring the hint means requesting an async/immediate KMS page flip, and the pinned Smithay revision's `AtomicDrmSurface`/`DrmCompositor` hardcode their own atomic-commit flags with no caller-provided override point (confirmed by reading `backend/drm/surface/atomic.rs`, not assumed) -- the underlying `drm-rs` crate does carry the raw `AtomicCommitFlags::PAGE_FLIP_ASYNC` capability one layer down, so this is specifically a Smithay abstraction gap, not a missing ioctl. A `general.allow_tearing`/`rule { immediate = true }` config pair (Hyprland's naming, kept on file for whenever the DRM half becomes buildable) would be dead config with nothing to gate today. Verified live in a nested session with a throwaway `wayland-client` binary: bound the global, created a surface, `get_tearing_control` + `set_presentation_hint(async)` succeeded with no error, and a second `get_tearing_control` on the same surface correctly killed the connection with the exact `tearing_control_exists` protocol error while TideWM's own process stayed alive and healthy.
- `layer_rule { }` gained `blur` (Hyprland's `layerrule = blur`), closing out the layer-rule breadth from the config customization gap audit. Frost-glasses the matched surface's own backdrop, reusing R2's per-window backdrop-capture pipeline generalized to an arbitrary layer surface: `Smallvil::capture_layer_backdrops` (the layer-shell analog of `capture_floating_backdrops`) and `layer_glass_elements` (the analog of `glass_layer_elements`) key into the same `backdrop_textures` map windows use, since `WlSurface` keys never collide between a window and a layer. `append_layers` picks up the same `skip` slice `desktop_render_elements` already threads through `append_windows`, so a bar's own backdrop capture omits the bar itself for free instead of needing a second skip-set. Gated on the global `frost.enabled`, not `water_effects` -- this is general decoration, matching the shadow/rounding/border precedent, not part of the water identity. `layer_shell.rs::layer_destroyed` now removes the surface's `backdrop_textures` entry, same as the existing window-unmap cleanup -- without it, a blur-enabled layer client that's opened and closed repeatedly (any launcher) leaked one full-rect GLES texture per destroy, since nothing else ever pruned that map for a layer surface. **No `ignore_alpha`, and it's a real gap, not a settled non-issue** (an earlier pass reasoned it away and that reasoning was wrong -- caught before it shipped as fact): the captured frost rect is sized to the surface's full negotiated `layer_geometry`, not a bounding box of its actually-opaque pixels, and renders behind the surface unconditionally, so a layer client whose logical size is much larger than what it visibly draws (Hyprland's own motivating case, an invisible full-output click-catcher) would still blur the whole area behind it. Doesn't affect an ordinary bar/launcher sized to its own content, which is why it shipped without the knob; see AGENT.md's layer-rule section for the full correction. Verified live in a nested session: real `rofi` with `layer_rule { namespace = rofi, blur = true }`, a `grim` capture through TideWM's own `wlr-screencopy` showed the wave wallpaper visibly softened behind the launcher panel compared to outside it; a 40-cycle open/close soak on a release build held `Pss` flat (`smaps_rollup`), confirming the leak fix. The udev/DRM backend wires the identical two call sites but hasn't had its own real-hardware pass this session.
- `layer_rule { }` gained four new effects, continuing the config customization gap audit: `z_order` (reorders a matched namespace within its own layer-shell stratum, Hyprland's `order`), `dim_around`/`dim_amount` (dims every non-fullscreen window, lower layer, and the wallpaper while a matching Overlay/Top surface is mapped, Hyprland's `dimaround`), and `above_lock_screen` (keeps the matched surface rendered on top of the session-lock surface, Hyprland's `abovelock`). `z_order` sorts `desktop_render_elements`' per-stratum layer list with a stable `Reverse` key, default 0, so an unconfigured namespace keeps its natural mapping-order stacking. `dim_around` inserts one full-output `SolidColorRenderElement` (a new `Dim` variant on `OutputRenderElements`, cached per-output the same way `lock_blank` already caches the lock screen's own blank fill) directly behind the Overlay/Top pass. `above_lock_screen` is deliberately render-only: the matched surface is pushed into the shared `lock_render_elements` (consumed by both backends and the screenshot/screencast capture path alike) ahead of the lock surface itself, but `surface_under` is untouched, so input still never reaches anything but the real lock surface while locked -- this cannot be used to route input past the lock. A real gap this surfaced and fixed in the same pass: `capture.rs`'s locked-branch `excluded_rects` used to be unconditionally empty (there was nothing to exclude, since no layer content rendered while locked at all); now that `above_lock_screen` surfaces do render there, a screenshot/screencast taken while locked still blacks one out if it also sets `block_capture`, closing the same "recording could see what a live view of the screen wouldn't" hole `block_capture` exists to prevent in the unlocked path. `window_role`/`window_type` remain a permanent gap, not addressed here -- see AGENT.md's audit section. Verified live in a nested session: two overlapping layer clients confirmed `z_order` reverses natural mapping-order stacking; a `grim` before/after pair confirmed `dim_around` visibly darkens the wallpaper; and a real `hyprlock` (`ext-session-lock-v1`) session confirmed an `above_lock_screen` layer surface stays visible over hyprlock's own lock UI in both the live frame and a `grim` capture of it, with the fail-closed session teardown still firing correctly when the lock client was killed.
- **The Wave config format rewrite (the "Make waves with Lua" engine).** The line-based grammar is removed; Wave is the only grammar, and it has a new spine: the file is data on the surface and Lua underneath. `@name = value` defines a variable (`@` never appears anywhere else), `$name` references it in bare strings (`$` never appears anywhere else), quoted strings are fully literal (`"$HOME"` in a spawn command is verbatim text, and an undefined `$name` is a compile error with the fix in the message). Binds are node form: `bind $mod+Q { close-window }`, one action per line or comma-separated on one line, and `bind()` is the same registration callable from `fn` macros, `for` loops, and `script { }` blocks -- one registry, two surfaces. Values are typed: colors (`#8EDDFF`) and durations (`600ms`, `1.5s`, `90m`) are real Lua values with math (`600ms * 2` is `1200ms`, `primary.darken(0.35)` and `primary.lighten(0.15)` derive a palette), lists are real lists (`spawn = [waybar, "swaybg -i ~/wallpaper.png -m fill"]`), and every duration key accepts units (`cursor_hide_after = 2s`) with the legacy `_ms` spellings as aliases. Blocks expose their bodies as Lua tables, so `theme.primary` reads as an expression and sibling fields resolve inside the block. Multi-file includes, the merge policies, hot reload, and the persistent file/line error panel all carry over unchanged, and the reload path now diffs the old and new entry lists per section so a no-op save does zero window-state churn (the reload log says exactly what changed: "2 keys changed (gaps, border), binds +1 -1 ~1"). `on "event" { }` blocks react to the session (window/workspace/focus/urgent/depth/config events) with the live `tide` table -- backend, GPU vendor, outputs, workspace -- refreshed first, and `spawn(cmd)`/`action(str)` inside a handler queue actions that run after the dispatch. `tidectl eval <expression>` evaluates on the running session's Lua (`tidectl eval "theme.primary"`), and the same `tide` table powers hardware conditionals at load time: `if tide.backend == "udev" and tide.gpu.vendor == "nvidia" then ... end` is a real conditional, tested end to end. `wavefmt` (built alongside `tidectl`) formats any `.wave` file canonically, `-w` rewrites in place, `-c/--check` fails CI on unformatted files. The full rationale, the desugaring contract, and the honest rough edges live in the new `WAVE.md`; `DOCUMENTATION.md`'s config reference is updated to the new syntax throughout. Old configs migrate mechanically (`$mod = SUPER` -> `@mod = SUPER`, `bind X = Y` -> `bind X { Y }`, `$wave(...)` -> `wave(...)`, `spawn_at_startup` lines -> one `spawn` list); legacy key names parse as deprecated aliases with a log notice. The shipped default config was migrated in the same pass.
- `rule { }` gained two new match criteria, `pid` and `xwayland`, the first step of a wider customization-gap audit against Hyprland/niri/sway/DriftWM (see AGENT.md's new "Config customization gap audit" section). `pid = <n>` matches a window's real client PID (sway's `[pid=...]` criterion) via the existing `Client::get_credentials` path `swallow` already relies on. `xwayland = true|false` is a tri-state match telling an X11 window apart from a native Wayland one (Hyprland's `xwayland:1`/`xwayland:0`) -- since every X11 app arrives at TideWM as one of `xwayland-satellite`'s own Wayland surfaces (see the XWayland section above), there's no protocol marker to check; instead `Smallvil::xwayland_satellite_pid` (captured once in `main.rs` right after `xwayland::setup` returns) is compared against a surface's own client PID. Either field alone is now a complete, standalone identifying criterion, same as `app_id`/`title` -- a rule with none of `app_id`/`title`/`app_id_regex`/`title_regex`/`pid`/`xwayland` set still matches nothing, extending the existing "blank rule is a config mistake" guard rather than replacing it. `resolve_window_rules`'s ~20 call sites across `state.rs`/`handlers/xdg_shell.rs`/`capture.rs` all thread the new `pid`/`is_xwayland` values through alongside the existing `app_id`/`title` pair -- mechanical but real, since a rule using either new field would otherwise silently apply at map time but not at the later per-frame effect-resolution sites (frost/shadow/viscosity/opacity/etc.) that call the same function. Verified live in a nested session: `rule { xwayland = true, float = true, opacity = 0.55 }` correctly left a spawned `kitty` (native Wayland) tiled while a spawned `glxgears` (X11, routed through satellite) floated, confirmed via `tidectl windows --json`.
- `rule { }` gained a third new match criterion, `urgent`, continuing the same customization-gap audit. Unlike `pid`/`xwayland`, this one is meant to flip after a window is already mapped, so it needed the audit's "not a one-shot" gap fixed for real, not just a match field: `Smallvil::mark_urgent` and the urgent-clear branch of `reconcile_keyboard_focus` both now re-resolve the affected window's opacity/glass immediately, instead of only at map time or the next config reload. Every other resolver (viscosity, sway, depth exemption, frost/shadow/rounding/border overrides, ripple config) already re-resolved fresh on every use, so those pick up urgent changes automatically with no extra plumbing. Landed alongside a cleanup: the ~16 call sites that each rebuilt `(app_id, title, pid, is_xwayland)` before calling `resolve_window_rules` now go through one shared `Smallvil::resolve_window_rules_for(surface)`, so a future match criterion only needs wiring in one place. `window_role`/`window_type` (sway/Hyprland's X11-only `WM_WINDOW_ROLE`/`_NET_WM_WINDOW_TYPE` criteria) were investigated and are a permanent gap under the current xwayland-satellite architecture, not a TODO -- see AGENT.md's audit section for why.
- `workspace_rule { }`, the audit's other mechanical gap: per-workspace-number overrides (Hyprland's `workspace_rule` block), matched the same way `workspace_gaps` already addresses a workspace -- raw number, any output. `layout` sets a per-workspace default tiling algorithm (`Layouts::algorithm`'s fallback chain now checks an explicit runtime `layout:<algo>` override first, then this, then the global `default_layout`); `border`/`rounding`/`shadow` layer in as the base a matching `[[window_rule]]`'s own override builds on for a window living on that workspace (`Smallvil::workspace_of_surface` resolves tiled-or-floating membership); `on_created_empty` runs a command the first time the workspace is switched into with zero windows -- fired once per (output, workspace) for the process lifetime, the closest honest analog to Hyprland's real create/destroy lifecycle given TideWM's workspaces always exist as addressable numbers rather than being created on first reference. `default_name` isn't a field here -- the existing top-level `workspace_name` key already covers naming a workspace unconditionally. Verified live in a nested session: `tidectl workspace:3` against a workspace_rule naming workspace 3 correctly created the `on_created_empty` command's marker file exactly once, and `tidectl workspaces` confirmed the switch landed with zero windows.
- `adaptive_sync = off|on|on-demand` config surface (global plus a per-`[[output]]` override), the audit's VRR item -- **config and capability query only, the actual toggle is deliberately not wired up yet.** The udev backend now queries and logs each connector's real `DrmSurface::vrr_supported()` result (a pure read, no atomic commit) alongside the resolved config value; confirmed compiling clean against the pinned Smithay revision, which exposes VRR as a maintained `vrr_supported`/`use_vrr` wrapper rather than raw property manipulation. `use_vrr` itself is held back deliberately: Smithay's own source notes a real-hardware HDMI flicker quirk next to that API, and this codebase's own history (the 0.15.1 `TileMoveGrab` freeze, the S4.5 Ocean freeze) says a wrapper compiling clean and a wrapper being safe on a specific real GPU are different claims -- the second needs the maintainer's own udev/DRM session, which this sandbox has no DRM master to provide. See AGENT.md's audit section for the full reasoning and what's left.
- `popup { }` block giving TideWM's own popup chrome (the config warning panel and toast) optional overrides on the auto-derived theme: `border_width` (defaults to `border.width`, clamped into the 1-4px band a small pill can carry), `border_color` (defaults to the same accent gradient window borders use), and `radius` (defaults to the average `[rounding]` radius). Every field is optional -- set the ones to pin and the rest keep following the theme. This is the escape hatch when the auto theme doesn't fit: previously the only way to change a popup was to change window decoration globally.
- `focus-app:<app_id>` and `close-app:<app_id>` actions, the dock/taskbar's "smart open" primitives. `focus-app` focuses the app's most recently relevant mapped window (preferring one on the active workspace) and gets the camera there itself: Classic switches the workspace first, Ocean travels the camera to the window -- the bar just calls it, no workspace bookkeeping. `close-app` sends a graceful `xdg_shell` close request to every mapped window of the app, the dock's "Quit". Both no-op when the app has no mapped window; the caller launches it when it has none (the dock's left-click on a closed pin does exactly that). Reachable through any existing action path: keybind, `tidectl`, IPC.
- `tidectl subscribe [event...]`, the streaming half of the IPC story. The subscribe mode was compositor-side only, so a reactive widget had to speak raw socket JSON to use it; now the CLI exposes it directly: `tidectl subscribe` opens a long-lived connection and prints one `{"event": "<kind>", "data": ...}` line per change (workspace, focus, window, urgent, depth, config -- no event names means all) until TideWM exits. A bar reads it as a persistent process and updates instantly instead of polling the one-shot queries every second.2s) with one event stream plus on-demand refetches -- workspace switches, focus moves, and title updates now land in the same frame they happen, at a fraction of the old query load.
- Floating-window ocean physics, `full` tier (spatial roadmap F1's second and final tier, completing F1). Adds real mass, inter-window collisions, and a continuous traveling-wave field on top of `light`'s closed-form bob-and-drift: each `full`-tier floating window becomes a small damped mass-spring-damper body (`crate::float_physics::FloatBody`) with real velocity state, stepped by a fixed-timestep (120Hz, clamped substeps) integrator driven from both backends' existing ~60Hz frame timer rather than a second event loop. `float_physics { tier = off|light|full }` replaces the old plain `enabled` boolean (still accepted as a legacy `true`/`false` alias for `light`/`off`, globally and per `rule { float_physics = ... }`). `full` reuses `light`'s `frequency`/`damping`/`max_offset`/`response` knobs as the spring's stiffness/drag/displacement-cap/kick-response rather than adding a parallel set for one more tier, and adds `restitution` (collision bounciness, default 0.3) and `bounce_off_edges` (default true, bounces a body off its home output's edge like a basin wall). The three existing kick sources (drag, window mapping, workspace-transition wave) feed the same bodies as velocity impulses. A new `float_physics.wave { }` sub-block (`enabled` default true, `amplitude`, `wavelength`, `speed`) is a continuous forcing every `full`-tier window is spring-pulled toward, keyed by each window's own world position so windows spread left to right visibly ripple in sequence rather than bobbing in lockstep -- deliberately not a manual per-window toggle like `light`'s `toggle-float-ambient`, since the wave is what makes the tier "full." Per the design conversation: displacement stays hard-clamped to `max_offset` exactly like `light` (this is render-offset-only, so unclamped drift would mean a click lands where the window visually isn't), and collision impulses exchange only on approaching relative velocity, never on positional overlap -- two windows a user has deliberately stacked at rest exchange nothing, avoiding the "naive AABB-separation solver explodes a resting stack apart" failure mode. Mass is derived from window area (a big window shoves a small one). With the wave field on, the simulation ticks forever by design (the roadmap's "first feature that opts into ticking every frame"); with it off, a `full`-tier body still decays to rest and gets pruned from the frame pump exactly like `light`. Bodies are created lazily for any floating window resolving `full` (not only on first kick, unlike `light`, since the wave needs something to push on immediately) and pruned on unmap, on losing floating status, or when a rule/hot-reload change moves a window off `full`. Pure unit tests cover the integrator's settle-to-rest and never-settle-while-forced behavior, the hard position clamp, collision impulse exchange (approaching exchanges, resting-overlap and separating both exchange nothing), and edge bouncing. Live-verified in a nested session: two real, deliberately-overlapping `kitty` clients visibly separated beyond their configured overlap under wave forcing across several `grim` captures a couple of seconds apart, continued drifting throughout under `full` with the wave on, and a hot reload that disabled the wave field left them intact and undisturbed with no crash; PSS stayed flat (~88MB) across the whole run. The standalone udev/DRM backend shares the same tick call site as winit but has not had its own real-hardware pass yet.
- Bioluminescent edge-glow compass for the Ocean engine (spatial roadmap S5's first slice). A window outside the output camera's viewport leaves a soft glow at the viewport edge in its direction: urgent windows glow bright cyan in any direction, physically deep (sunk or lower-reef) windows glow cool blue below. Nearer windows glow brighter; the cue fades to nothing at the configured `max_distance`. The cues are ambient and render-only -- camera travel stays on the existing pan/zoom/bookmark/depth actions, there is no click-to-travel, and no element is produced at all when nothing is off-screen, so an idle desktop ticks zero frames. One analytical GLES pixel shader, no texture or framebuffer, and a 16-cue cap so a crowded world cannot grow the element list. Configurable through the top-level `compass { }` block (`enabled` defaulting true under Ocean, `urgent_color`, `deep_color`, `max_distance`, `size`, `alpha`, `shape`); `water_effects` remains the master bypass. `shape` selects circle/arrow/chevron/ring/diamond for each cue, all drawn analytically in the same shader (no new textures); arrow and chevron point toward the window. Deep cues that are off to the side rather than below the viewport now glow too -- the earlier "deep only points down" restriction was an artifact of the first slice, not an intended limit -- and each cue's screen-space center clamps inside the output bounds so the full glow rect stays visible instead of half-clipped at the edge.
- Whole-world overview minimap for Ocean (spatial roadmap S5's other half, alongside the compass). Hold the configured `minimap.key` (default `Super+Space`) to peek: a schematic map of every window in the shared world, plus every connected output's current camera viewport, scaled to fit the triggering output. Click a window or region while still holding to travel that output's camera there and dismiss; release without clicking just dismisses. Reuses `overview.rs`'s dark-panel/labeled-box CPU-composited-texture style directly (same rasterization primitives, now `pub(crate)`) rather than inventing a second visual language, and reads window rects from the same `Ocean::world_layouts` source the compass uses, so the two stay consistent about exactly what's off-screen. Hold-to-peek is new input plumbing, not an ordinary fire-once keybind: `input.rs` tracks the configured chord's held state directly (checked from the closure's already-updated `ModifiersState` each key event, not a separate `pressed_keys()` read, and re-verified on every event rather than waiting on one specific release -- so a release eaten by host-focus-loss or a VT switch, the same class of gap `release_stuck_keys` already exists for, can't strand the peek open) and short-circuits pointer motion/button events into resolve-and-travel while a peek is open, consuming them fully rather than forwarding through `pointer.button()` -- the same call that runs grab dispatch, and the reason this stays clear of the `TileMoveGrab`/`sync_visible_floating_window` freeze class already in this project's history: the peek's own `last_location` is fed from ordinary motion events, never a `current_location()` read from inside a grab callback. Configurable through the top-level `minimap { }` block (`enabled`, `key`); deliberately **not** gated by `water_effects` unlike the compass -- it reads as navigation utility rather than a visual effect. Two real bugs caught in review before this shipped, not just implementation notes: the chord's press handler originally intercepted the key as soon as it matched, before checking whether a peek actually opened -- under the *Classic* engine (`minimap` is Ocean-only) that meant the same combo silently swallowed every press with zero effect and shadowed any ordinary user keybind on it, for nobody's benefit; fixed by only intercepting once `open_minimap_peek` has actually populated the peek. And `open_minimap_peek` didn't refuse to open while the pointer was already grabbed, so holding the chord mid-drag and releasing the mouse button would route the release through the peek's own consume-and-return path instead of `pointer.button()`, starving whichever grab was live (`MoveSurfaceGrab`/`TileMoveGrab`/etc.) of the release event its commit logic waits for -- fixed with the same "don't start while the pointer is already grabbed" guard `modifier_pan_fingers`'s own gesture-start already uses -- narrowed to exclude an ordinary popup grab (any open client dropdown), which doesn't carry the same release-starvation hazard, so a stray open menu doesn't needlessly block the peek from opening. Verified: full test suite (226 tests, 3 new covering the world/canvas transform round-trip including an empty-world degenerate-scale guard) plus a nested-session smoke test (clean startup under Ocean, config block parses with no warnings, window spawn/track unaffected, clean shutdown, no orphaned processes). **Live-verified the same session** (nested winit, real hold+click): held the trigger, clicked a drawn window box, the camera traveled there correctly. Three visual presets followed the same live pass, asked for directly ("decorate it much more, with presets that can be edited a bit like colors"): `plain` (the original flat schematic, unchanged), `bioluminescent` (new default -- deep-water gradient backdrop, rounded glassy window boxes, a cyan/teal glow rim reusing the compass's own palette, urgent windows highlighted in the same accent as the viewport beacon) and `glass` (frosted, neutral drop shadow instead of a colored glow). `minimap.preset` picks the baseline; `background_color`/`window_color`/`accent_color` still override individual fields on top of it, the same shape `compass`'s `shape` + `urgent_color`/`deep_color` already established. Rounded corners and the soft glow/shadow rim reuse `toast.rs`'s `rounded_rect_coverage_local` (now `pub(crate)`) and `ui_theme::mix`, the same rounded-box-with-soft-shadow technique the toast card already uses. **A real rendering bug caught and fixed during the live pass, not just in review:** the rim/glow initially only appeared at a box's rounded corners, invisible along its straight edges -- `rounded_rect_coverage_local` only computes true SDF falloff near a rounded corner; along a flat edge it reports "fully inside" for both the expanded glow rect and the original box, so subtracting one from the other canceled to zero everywhere except the corners. Fixed by painting the glow directly wherever a pixel falls outside the original box's own axis-aligned bounds, the same "paint the full expanded rect, let the opaque fill cover the inside" approach `toast.rs`'s own card shadow already uses -- confirmed live afterward: a continuous halo around every box, not corner brackets.
- Ocean now supports direct freeform canvas work rather than requiring every window to stay inside a reef layout. Starting the configured modifier+move or modifier+resize gesture on a reef tile detaches it at the exact same world rectangle and continues as a zoom-aware free drag; `toggle-floating` returns it to local tiling. Dragging genuinely empty canvas pans the camera directly at any zoom. The canvas button is configurable as `left`, `middle`, `right`, or `none`, and may optionally require `pointer_modifier`, so the interaction is a removable preset rather than a reserved hard-coded mouse action.
- `show_config_reload_toast = false` disables successful config-reload confirmations while deliberately retaining parse-error and warning diagnostics.
- `modifier_pan_fingers` touchpad option: a swipe with the configured finger count, held together with `pointer_modifier`, moves/pans exactly like `pointer_modifier`+left-drag, except the two-finger touch itself is the "grab" -- no button press at all. It starts the identical grab the mouse path would (`OceanTileMoveGrab`/`MoveSurfaceGrab`/`TileMoveGrab`/`OceanPanGrab` depending on what's under the touch: a tiled Ocean window with smart tiling swaps reef slots with the same lift-out-and-magnet-highlight behavior as the mouse drag, a tiled Classic window drag-swaps, a floating window moves, empty Ocean canvas pans), driven afterward by synthetic pointer motion built from the gesture's own delta and ended with a direct `unset_grab` rather than a real button release. This required moving `OceanTileMoveGrab`'s and `TileMoveGrab`'s drop/swap commit logic from `button()`'s release detection into `unset()`, so it fires exactly once no matter how the grab ends -- a real button release or this gesture's own `unset_grab` call -- rather than only the one path Smithay happened to reach it through before. The gesture only starts while the pointer isn't already grabbed, the same guard every mouse-driven grab-start already checks: `set_grab` unconditionally tears down and commits whatever grab it supersedes, so without this an unrelated concurrent mouse drag could get swapped/reattached from a stale position instead of a real release. Not yet live-verified: nested winit can't emit touchpad gesture events at all, the same standing limitation as swim and the other gesture-driven paths.
- The urgent ripple now repeats until the window is focused or its urgent hint clears, instead of firing once. A 10Hz-throttled tick on the same backend timer as `update_window_depths` re-fires the ripple every `urgent_repeat_interval_ms` (default 1500ms) while the surface stays urgent. Flat repeat (no decay), one active ripple per window at a time so pulsing can't starve the 16-ripple cap. `ripple { urgent_repeat = false }` opts back out, globally or per rule. The last-pulse map reconciles against the urgent set inside the tick itself, so the several clear paths (focus, unmap, `focus-urgent`) don't each have to keep it in sync.
- Animated water-glass refraction. The distortion was a fixed sine/cosine offset since R1; the shader now takes `u_phase`/`u_amp` uniforms with three motion modes behind a new `water_glass { }` block: `static` (the original fixed look), `reactive` (default: energized by disturbances -- the window moving, the backdrop recapturing, a ripple passing underneath -- settling back to still over `settle_ms`), and `ambient` (constant drift, ticking frames while glass is visible by design). Reactive preserves the idle-zero-frames rule: disturbances are derived from state deltas in the render walk itself (rect/backdrop-commit compare plus ripple intersection), not hooked at N call sites, and `has_active_animation` only keeps the pump alive while a settle envelope is actually above zero. A fresh glass window starts kicked, since mapping disturbs the water it lands on.
- Ambient caustics overlay (`src/visual/caustics.rs`). A new analytical full-output pixel element renders soft caustic light ridges between the wallpaper and windows -- the wallpaper breathes, matching the streak math the wave workspace transition already uses. Allocation-free: one shader, no texture, no framebuffer, no element at all when disabled or locked. `caustics { }` block (`enabled` default false, `intensity`, `color`, `scale`, `speed`, `fps`). `fps = 0` (the default) animates only on frames already rendering for some other reason, so an idle desktop shows static caustics that read as part of the wallpaper and ticks zero frames; a non-zero value opts into constant drift at roughly that rate, gated inside `has_active_animation` on the time since the last advance so it never becomes a per-refresh busy loop. `water_effects` remains the master bypass. Works under both spatial engines. Spliced identically into winit, udev, and the screenshot capture path.
- Live spatial-engine migration (spatial roadmap S6). `spatial_engine` was startup-only: a hot reload that changed it force-reverted the key and demanded a restart, which made testing Ocean genuinely tedious. Now a config reload that changes the engine translates every live window's ownership in place, no restart, clients stay connected. Classic→Ocean: each output's populated workspace trees move whole into reefs (both engines embed the same `BspLayout`, so it's a move not a rebuild) laid out on the lateral line at `X = (N-1) * (output width + 128px)`, the camera points at the previously-active workspace's reef, floating windows translate to world coordinates around their workspace's reef, depth-deck windows are recalled to their tiles first, and pinned windows become Ocean screen pins. Ocean→Classic: reefs sorted left-to-right become workspaces `1..N` on the output whose camera is nearest, the active workspace comes from each camera, floating windows land on the workspace of the nearest reef clamped into the visible area, and screen pins re-enter the `pinned` set. Tab groups and fullscreen/maximized entries carry across both directions (engine-neutral); Ocean bookmarks and camera history have no Classic counterpart and are dropped. The migration retiles and remaps `Space` under the new engine, and the Classic-side floating mapping mirrors the `pinned || workspace == active` visibility rule `migrate_output_windows` already uses. Unit tests cover the drain/insert primitives on both sides plus idempotent empty-state round trips; the full migration needs a live nested session (window handles can't be built in unit tests), which is the maintainer's own test loop.
- `tidectl doctor` and `tidectl report`, the two halves of fast bug triage. `doctor` runs a quick check battery and prints one `PASS`/`WARN`/`FAIL`/`SKIP` line per check with a meaningful exit code (0 ok, 1 warnings, 2 failures) and `--json` output for scripting. Checks: compositor reachability, build profile, config warnings, PipeWire socket, xdg-desktop-portal frontend (including the real catch -- a portal whose `XDG_CURRENT_DESKTOP` points at another compositor routes every screensharing request the wrong way, the exact bug this machine's OBS hit), GPU render nodes and driver modules, xwayland-satellite liveness, journal errors, core dumps, and compositor PSS. `report` writes a plain-text file (default `tidewm-report.txt`) meant to be attached to a GitHub issue: build provenance, OS/kernel, GPU, the embedded doctor quick check, live compositor state, services, and recent errors; compact (about 2-3 pages) when healthy, expanding the log-heavy sections only when problems were detected. Both run entirely host-side, so they diagnose a TideWM that won't even start. A new `build.rs` embeds git commit, dirty flag, and build date into both binaries so the report can say exactly which tree built it. The IPC socket gained a `diagnostics` request carrying the compositor-side facts (version, commit, profile, backend, uptime, engine, config path and warnings, counts). Issue templates now ask reporters to attach the report file instead of hand-copying logs, and the AGENT.md contact link (a file not in the repo) is replaced with SPATIAL_MODEL.md. CI runs a headless `tidectl doctor --json` smoke test.
- Floating-window ocean physics, light tier (spatial roadmap F1's first tier). Generalizes `sway.rs`'s 1D lateral kick into disturbance-driven 2D bob/drift: a closed-form decay-to-rest record kicked by a drag, a window mapping, or a workspace-transition wave crossing the output, render-only -- logical geometry, focus, and hit-testing stay exactly where they are, matching the roadmap's cosmetic-not-logical decision for this feature. Config-gated through `float_physics { }` (`enabled` default false, `response`, `max_offset`, `frequency`, `damping`, `bob_ratio`, `radius`, `falloff`) plus a last-match-wins `rule { float_physics }` override; `water_effects` remains the master bypass. Takes over from `sway.rs` per window once enabled. `toggle-float-ambient` layers a continuous per-window "sitting on water" sway on top of the kicked motion -- a small sum of incommensurate sine waves (`ambient_period_s`) rather than repeated impulses, since a real buoyancy sim tracks a smooth wave-height function rather than discrete kicks -- until toggled off again. Two real Smithay `Space`-cache-staleness bugs were found and fixed while wiring the three kick sources: `Space::elements_for_output` (read via `render_placements`) is only refreshed by each backend's render loop calling `space.refresh()` once a frame, so a kick fired synchronously right after a map or workspace switch always saw zero placements without an explicit refresh first (the same class of bug `refocus_after_hide` already works around); and a just-mapped window's own `PlacedWindow` still carried its pre-buffer-commit (often zero) size, collapsing its computed center to its top-left corner and placing it outside its own kick radius, fixed by reusing `window_center_for_kick`'s already-lag-aware rect resolution (the same one `spawn_ripple` uses) for every kick candidate instead of recomputing from `placement.rect`. Rigid-body collisions, mass, and a wave field remain the `full` tier, deferred as high-end-only per the roadmap.
- `ext-workspace-v1` protocol support plus a new `workspace_count` config key, prompted directly by a user asking how to show a persistent 12-workspace strip in waybar. Neither existed: TideWM had no protocol-native way for a bar to list workspaces (waybar has no compositor-specific TideWM module, and TideWM doesn't implement the older `wlr-workspace` protocol either), and the IPC `workspaces` query only ever reported a workspace once it was populated or active, so an empty workspace simply didn't exist as far as any external tool could tell -- the exact gap the user hit. `workspace_count = <1-64>` (0, the default, keeps the original behavior) declares a fixed advertised range; `Layouts` itself stays exactly as lazy as before; `Smallvil::advertised_workspaces` is the one shared definition both the IPC query and the new protocol read from, so they can't drift apart. Hand-rolled on `smithay::reexports::wayland_protocols`' generated bindings (the same crate already backing `wp-tearing-control-v1`) -- Smithay 0.7 ships no convenience module for this protocol, same situation as `wlr_foreign_toplevel.rs`/`wlr_output_management.rs`. One `ext_workspace_group_handle_v1` per output, one `ext_workspace_handle_v1` per advertised workspace number, diffed against live state (`ExtWorkspaceState::refresh`, mirroring `WlrOutputManagementState::refresh`'s per-output diff shape) from output add/remove, workspace switch, and config reload. First-pass scope, matching `wlr_foreign_toplevel.rs`'s own precedent of documenting what's deliberately skipped: no `output_enter`/`output_leave` (no direct `Output -> WlOutput` accessor for a specific client without real per-client bookkeeping -- harmless for one monitor, a multi-output client can't yet tell groups apart), no `coordinates` (optional per spec) or per-workspace `urgent` bit (would need aggregating every window's urgent flag per workspace), and only `activate` is a supported request/capability -- `deactivate`/`assign`/`remove`/`create_workspace` are all capability-gated off so a client hides those affordances instead of sending requests that would be silently ignored. Verified live in a nested session with a throwaway `wayland-client` binary (not just code-reviewed): bound the global, received one group and all 12 configured workspaces with correct `name`/`state`/`capabilities` and a closing `done`, and a real `activate()` request sent from the client actually switched the compositor's active workspace -- confirmed both by a follow-up `state` event on the wire and cross-checked against `tidectl workspaces`.
- Caustics idle-decay tiers. The always-on caustics overlay, when `caustics.fps` is set above zero for constant ambient drift, now steps its effective frame rate down through configurable tiers as the desktop sits idle -- default 30fps after 5 minutes, 15fps after 10, and 10fps after 30 -- driven by a new `last_activity` timestamp reset on every real keyboard/pointer/touch event reaching `process_input_event`. `caustics.idle_fps`/`caustics.idle_after_ms` are parallel, ascending space-separated lists; either being empty disables the decay and leaves the rate at `fps` for all idle time. Piggyback mode (`fps = 0`, the default) is untouched by design -- it only ever advances on frames already rendering for some other reason, so it already stops burning frames once nothing else on screen is animating.

### Changed
- **Automatic attention depth is now opt-in.** `depth { enabled }` defaults to `false` in code and in the generated first-run config, which gains an explicit `depth { enabled = false }` block. Unfocused windows no longer fade into the blue `cool_color` wash after 30 s or turn into title cards after 60 s unless a config sets `enabled = true`. `depth_defaults_match_generated_config` now asserts the disabled default for both.
- Backend and protocol source documentation now keeps the operational contracts for DRM surface state, output transaction ordering, lock-safe capture, XDG map sequencing, cursor scale caches, Xwayland startup, and PipeWire/zbus ownership without retaining incident narratives or comparison notes. Core-state comments likewise retain focus, workspace, migration, rendering, and physics invariants without their historical framing; the large misplaced desktop-stack comment now sits on the function it actually describes. Diagnostics also stop reading and discarding `TZ` before producing their explicitly UTC timestamp.
- Visual source documentation for caustics, backdrop capture, water glass, float physics, workspace transitions, swim, compass cues, tab strips, welcome hints, and the configuration-error overlay now states the active render, damage, shader, geometry, and simulation contracts directly. Roadmap phases, implementation chronology, compositor comparisons, metaphors, and bug-story narration were removed; the safety-critical EGL ordering, texture ownership, damage identity, opacity, coordinate-space, bounds, and settling invariants remain beside the code.
- High-priority source documentation now describes current ownership, coordinate, threading, merge, shader, and input contracts directly. Historical rollout stories and obsolete roadmap framing were removed from the minimap, overview, IPC, accessibility, portal, output-management, tearing-control, tiled-drag, floating-physics, output-selection, input-method, ripple-shader, and Wave-merge paths; verification history remains in this changelog and `report.md`.

- **The old-format legacy is fully removed from the code.** The substitution pass (`substitute_variables_in_raw`), the `raw.variables` bookkeeping, the deprecated key/block/action aliases (`spatial_engine`, `default_layout`, `pointer_modifier`, `show_welcome_hint`, `show_config_reload_toast`, `workspace_auto_back_and_forth`, `master_orientation`, `bsp_split_bias`, `cursor_hide_after_ms`, `spawn_at_startup`, `workspace_transition`, `connected_vessels`, `water_glass`, `float_physics`, `classic_depth`, `submap`, `exit-submap`, `duration_ms`, `opacity_duration_ms`, `idle_after_ms`), the `bind X = Y` line form, and the legacy value functions (`rgb()`, `rgba()`, `bezier()`) are gone. A legacy spelling is now an unknown-key warning, never applied. Color parsers accept hex only (`RRGGBB` / `RRGGBBAA` / `#RRGGBB` / `0xAARRGGBB` for shadows). Old configs need the migration documented in `DOCUMENTATION.md` (the mechanical changes listed there); the shipped default and the maintainer's live config are already migrated.

- The auto-float heuristic at map time now matches sway's `wants_floating` rule instead of a stricter both-dimensions check. A window with *either* dimension pinned by min/max size (both min dimensions nonzero, and `min_w == max_w` or `min_h == max_h`) floats on open: a splash screen, a fixed-size utility panel, a small bootstrapper (Discord's), an OBS-style source picker. Previously both width *and* height had to be exactly pinned, so a window fixed in one dimension only (or a launcher that opens small) fell through and got tiled into a slot it could never fill. niri's own rule is the height-only variant; the OR version is the defensible match for a BSP layout, which varies both dimensions. `rule { tile = true }` remains the escape hatch back to tiled per app.
- The shipped default config is reworked around a single `SUPER` modifier and split into two real files on first boot: `config.wave` now genuinely `include`s `keybinds.wave` (previously only a commented-out suggestion), and the first-boot generator writes both side by side -- an already-present `keybinds.wave` is never clobbered, and the just-written pair is loaded through the real disk-resolving path so the include works on the very first boot, not just the next reload. Every bind hangs off one `$mod = SUPER` variable, so rebinding the primary modifier is a one-line change. The generated `config.wave` is much shorter: the wall of commented-out effect/tuning blocks moved out (that catalog lives in DOCUMENTATION.md), leaving the core keys, the water master toggle, layout, input, xwayland, and commented examples for monitors/autostart/env/window rules, organized under `~~~`-style section headers. `show_welcome_hint` sits at the top of the file with a note that setting it false or deleting the line dismisses the first-boot card for good. The hardcoded `RawConfig::default()` fallback (used when no config exists at all or parsing fails outright) was already SUPER-based and stays bind-for-bind in agreement with the shipped text, asserted by tests; new tests write both constants to a temp dir and load them through the exact first-boot code path, including the footgun lint, so the shipped text is exercised the way a real install parses it.
- The default keybinds no longer actively bind the Ocean camera chords (Ctrl+arrows, Ctrl+I/O/0, plus the depth chords). The actions already no-op under the default `classic` engine, but an active bind still captures the key from clients -- so every editor's Ctrl+arrow word-jump, and terminals' Ctrl+I (which *is* Tab), was silently eaten for nothing. They're commented out in `keybinds.wave` with a note to uncomment when switching `spatial_engine = ocean`. The same file also ships commented launcher/file-manager binds alongside the existing commented media-key and screenshot extras, since both assume external tools the config can't verify.
- README's quickstart is no longer Arch-only: Fedora and Debian/Ubuntu package lists sit next to Arch's (openSUSE and the rest in TECHNICAL_REPORT, with an explicit note that only Arch's names are actually exercised), and the default-shortcut table matches the new SUPER-based defaults. Contributing is open now: issues, forks, and pull requests are all welcome, in both README and CONTRIBUTING.
- Completed the standalone udev/DRM hardware pass for the water and decoration stack on AMD: the wave workspace transition, map/focus ripples, animated gradient borders, rounded clipping, drop shadows, the open/close/move window animations, and frost glass all render correctly on the real backend, and interactive viscosity passed a first hands-on drag check at the default 1.0. The same session gave swim its first real-touchpad pass: a 3-finger horizontal swipe pans continuously across workspaces and settles cleanly. PSS stayed flat across the pass (135,414KiB against a 135,016KiB idle baseline, 0KiB swap). The water-glass shader variant itself (the `opacity`-rule path, as opposed to the frost path that shares its capture/glass pipeline) was not separately exercised and still owes its own hardware look.
- Verified the Classic Depth Deck on real AMD hardware (udev/tty session, Classic engine): `depth-down` parking, the `dive` overlay, and `depth-select` recall all work. The session also exercised the deliberate v1 exclusion live -- a focused floating window makes `depth-down`/`depth-up`/`sink-window` no-op by design, with recall through the deck overlay still available.
- TideWM-owned toast and configuration-warning UI is now modern rounded compositor chrome with a compact status mark, hierarchy, soft shadow, and themed border instead of a flat pill/full-width alert strip. Its panel, accent, urgent, and text colors derive automatically from the configured inactive/active/urgent border gradients; text switches light/dark from computed luminance, and corner radius follows configured window rounding. Theme reloads therefore recolor subsequent compositor UI without a separate fixed popup palette. A parse failure uses the persistent diagnostic alone rather than stacking a duplicate timed toast over its corner.

### Fixed
- Cross-output floating drags now refresh Smithay's output membership before gathering a frame's scene. Mapping updates the logical position immediately, but `elements_for_output` reads membership cached until `Space::refresh`; the event-driven DRM renderer previously rendered before the slow maintenance refresh, making the first crossing invisible on the destination output. Frame preparation now covers every DRM render entry (damage wakeup, VBlank, estimated-VBlank retry) and runs after host events in winit. Real Smithay Space tests reproduce the stale first-frame cache and verify both drag directions, mixed-scale/rotated output geometry, committed resize, and surface death without a maintenance tick. Native visual confirmation is pending.
- Animation continuation now follows each output's frame-owned placements and output-local transitions, ripples, camera motion, and closing snapshots in both backends. Border and water-glass eligibility use the same surface policy in global diagnostics and local continuation; Ocean floaters now count for `floating_only` animated borders. Due caustics wake only their output, and powered-off DRM outputs do not schedule caustics wakeups. Global cleanup still releases expired animations even without rendering, and the shared toast still animates on all outputs. Physics-driven scene updates remain global; M-51 is partially addressed, with real mixed-output traces still pending.
- Ocean `resize-to-monitor` now intersects the live logical output size with client hints and floating rules, preserves the world-space center with overflow-safe arithmetic, and leaves fullscreen/maximized geometry to its existing owner. The action retains its documented zoom-independent sizing and uses the shared placement/configure path.
- Output and window capture requests now wake only their target output in both backends, including deferred captures. Redraw requests coalesce by live output identity; global scene damage still supersedes them. A reconnected output cannot inherit a stale request just because its connector name matches. Unit tests cover coalescing, global precedence, and reconnection; live mixed-output capture traces remain pending.
- Floating size bounds now follow config reloads, live rule matches, and committed client-hint changes, including hidden windows. Tiled-to-floating conversion and fullscreen/maximize restoration apply the same bounds. An active resize defers enforcement to its next motion or settled commit so its edge anchor stays intact; already-valid pending sizes do not cause configure loops, and a stale pending request can be corrected even when the current buffer already fits. Removing a limit retains the current size. Policy tests pass; reload/restore/drag checks on hardware remain pending.
- Snap previews and committed pointer/keyboard snaps now use the same client/rule size constraints. Smaller targets stay attached to the selected edge/corner and centered along an unselected axis; a required minimum can extend beyond a zone. Destination `on_workspace` rules are evaluated before ownership changes, so the preview already shows the destination's limits and snap policy. Gap and usable-output geometry stay dynamic; pure geometry/context tests cover all zones and native snap checks remain pending.
- Pointer and keyboard floating resize now obey live rule limits together with committed client hints in Classic and Ocean. Dragging from the top/left keeps the opposite edge fixed with overflow-safe coordinate math, and raw negative drag deltas are clamped before constructing geometry. Keyboard resize also preserves the durable Classic floating size and leaves fullscreen/maximized sizing to their existing protocols. Shared bounds, all eight drag edges, and keyboard saturation have unit coverage; native feel checks remain pending.
- Floating windows now apply rule min/max bounds to their natural opening size as well as explicit and remembered sizes, including hidden Classic workspaces and Ocean floaters. Client hints and rule limits share one logical-size policy: feasible ranges intersect, zero maxima are unbounded, and impossible ranges favor the minimum without panicking. Explicit size still wins over persistent size. No output dimensions or new dependencies enter the policy; live opening checks remain pending.
- Moving a nested window between same-size/same-scale host monitors now refreshes its advertised rate, preferred mode, screencast metadata, presentation interval, and timer cadence without requiring a resize. Unknown/invalid monitor data preserves the last known rate, and valid rates are no longer clamped to 30–360 Hz. Replacing a nested mode also keeps its preferred mode current and removes obsolete modes from the internal list. Output-state tests pass; a live mixed-refresh host move remains pending.
- Nested rendering now schedules absolute deadlines on a rational millihertz frame grid, shared with the existing PipeWire producer. Rendering/capture work no longer adds to every frame period; missed frames skip ahead without a catch-up burst. Fractional and arbitrary reported rates retain their precision. Cadence tests cover work time, rounding, long suspensions, and rate changes; host-refresh idle maintenance remains a separate measurement item.
- VT recovery checks DRM-master acquisition before activating the selected scanout GPU or resuming input. A master, DRM activation, or libinput failure leaves scanout and input paused and stops surface reset/render work. The checked ownership call works around pinned Smithay's swallowed acquisition error without a dependency fork; render/import-only devices retain their existing activation path. Failure-order and retry tests pass; real VT-switch failure injection remains pending.
- **`output { }` blocks apply on config reload.** Moving, scaling or rotating a monitor in the config used to be accepted by the reload and then ignored until the next output setup. Reload now runs the same validated transaction as wlr-output-management (shared `apply_output_changes`): transform, scale and position change live, floating windows follow their output, layer shells re-arrange, and the desktop retiles. Outputs without a block keep their state. A different `mode` or `enabled = false` still needs a DRM modeset at output setup and now shows a notice instead of being ignored silently.
- **`spawn` takes quoted arguments.** Commands were split on whitespace only, so no keybind, startup `spawn` or `tidectl spawn` could pass an argument containing a space, and the documented `sh -c "..."` workaround could not work. `'...'`, `"..."` (with `\"`/`\\`) and backslash escapes are honored, still with no shell expansion; an unterminated quote falls back to the old whitespace split.
- **tidectl argument handling.** `--json`, `--socket` and `--help` are only read before the command, so `tidectl spawn mpv --help` passes `--help` to mpv; `spawn` re-quotes arguments that need it; and `tidectl help` prints help instead of being sent to the compositor as an unknown action.
- **`cursor_hide_after = 0`** (or `0ms`) is accepted as documented (never hide) instead of being ignored with a warning.
- **IPC requests ending at EOF** without a trailing newline are answered (or rejected with the usual `invalid request` error) instead of being dropped with no reply.
- **`tidectl doctor` gpu check** enumerates `/dev/dri` and reports render nodes and card nodes separately; it listed `card0` as a render node and missed card-only layouts it did not hard-code.
- **Glass and captures show the wallpaper at the right size on fractional scales.** Offscreen captures (frost/water glass and layer glass backdrops, custom shader sources, workspace-transition snapshots) render at scale 1.0 in physical pixels, but reused the on-screen wallpaper element, which is sized in logical pixels. At 1.25x the wallpaper inside every capture was drawn at 80% size anchored top-left, so glass showed a shrunken, shifted wallpaper that drifted further from the real one across the output. Captures now use `wallpaper_capture_element`, sized to the output's physical size with the same rounding as the visible frame.
- **Client drag'n'drop works.** `WaylandDndGrabHandler` was an empty impl, so Smithay's default `dnd_requested` cancelled every drag source the moment it started: nothing could be dragged between apps (files from Dolphin into Firefox, text, links) and Firefox treated every tab drag as a drop outside the window, detaching the tab into a new one. Drags now start a Smithay `DnDGrab` for pointer or touch; the client's drag icon is drawn at the pointer with the cursor elements on the udev backend (never over the lock screen) and receives frame callbacks; the icon is cleared on drop or cancel. Nested/winit runs get working drags but no compositor-drawn icon, since the host draws the cursor there, and screenshots do not include the icon yet.
- Screenshots and screencasts of a whole output now include layer frost (`layer_rule { blur = true }`) and layer shaders. Both visible backends added the layer glass layer to the frame, but the output capture path only built window glass, so a blurred bar showed up unblurred in every capture.
- A refused `spring(mass, stiffness, damping)` curve now says why in its journal warning: a coefficient outside its range, a spring that never settles within ten seconds, or not three numbers. Both refusals used to log the same generic easing warning.
- Focus cycling no longer lifts a tiled window above floating ones. `cycle_focus` raised whichever window it focused, and raising a tiled window puts it over every overlapping floater, so a floating window could end up behind its tiled neighbor until something happened to retile. It now raises only floating windows, like directional focus already did. This is the likely cause of the "freshly floated window behind a tiled sibling" report from the 2026-09-12 live session, but that report's exact steps weren't recorded, so it still needs a live check.
- `layer_rule { ignore_alpha }` now actually masks layer frost. The alpha mask is only ever sampled through a second texture unit, and Smithay sets sampling state only on the texture it binds to unit 0, so the mask kept GL's mipmapped default filter, read as an incomplete texture with alpha 1 everywhere, and transparent layer regions frosted as if the key were unset. Binding the mask now sets its sampling state; a software-GLES render test covers both a transparent and an opaque mask. Not retested on hardware yet.
- A window captured on its own (OBS's window source, a per-window screenshot) now keeps its frost or water glass. The toplevel capture path rendered the bare surface tree with only its opacity, so glass only ever appeared in output-level captures. It now takes the window's glass layer from the same `glass_layer_elements` the live frame uses and moves it onto the capture canvas behind the window's surfaces. `block_capture` still leaves both the surface and its glass out, and the glass is also left out when a `block_capture` window or layer overlaps the captured window, since the shared backdrop could otherwise show it. Not retested live yet.
- Phase 3 of the manual correctness audit closes M-48, M-50, M-61 through M-71, and M-73; the explicitly measurement-only M-51 through M-60 queue remains open. GPU fallback detection now selects the lowest numeric DRM `cardN` deterministically (including double-digit cards) and the udev backend records the GPU actually selected; diagnostics judge PSS against the active basic/decorated/Ocean tier while retaining the 2 GB ceiling; per-device absolute input mapping from `61398e0` is now reflected as closed; live output scale/transform changes reconcile hidden and visible floating scales, restore rectangles, Ocean pins, lock geometry, pointer focus, and Ocean-visible keyboard focus; workspace swaps refresh floating scale; Ocean effects and preferred scale use rendered placement rather than stale world-Space overlap; and unplug closes/prunes layer and output-control state before the output disappears. Real multi-output, hotplug, and VRR hardware passes remain recorded as validation debt rather than claimed here.
- The generated default config's commented binding examples now use executable Wave block syntax, so uncommenting an example no longer produces the removed `bind X = action` compile error.
- Wayland clients are now flushed after every calloop dispatch instead of only from backend-specific render/maintenance sources. On an otherwise idle all-tiled desktop the old udev timer could back off to one second, delaying key-release and frame messages long enough to look like input lag, a repeat storm, and near-frozen redraws; the compositor-wide post-dispatch flush removes that latency without backend-specific duplicate flushes.
- Session lock now suspends all invisible animation work. `has_active_animation()` returns false while locked (after pruning), so the udev fast timer, per-CRTC dirty re-arm, and winit redraw request all stand down instead of continuously repainting hidden borders, physics, glass, and camera motion behind the lock surface. `update_float_physics_full`'s redraw request is also lock-gated so wave-driven bodies that never self-prune can't keep the compositor ticking. Caustics and compass already checked lock state independently. Live-verified nested: CPU dropped from 4.44% to 0.57% while locked with animated borders active.
- Window rules targeting a hidden Classic workspace with `float`, `pin`, or `maximize` now convert correctly instead of silently staying tiled. A new Space-free `float_hidden_tiled_window` converts the window using `Layouts`'s own handle and tile rect, tagged with the rule-targeted workspace rather than the output's active one. Before, `toggle_floating` looked up the window in `space.elements()` (never populated for a hidden tree) and silently no-op'd; `pin` then marked a still-tiled window pinned (corrupt state); and `maximize` never ran because the tiled early-return in `do_maximize_request` fired first. A pinned hidden-workspace window now maps immediately, since pinning promises all-workspace visibility. `apply_floating_placement` falls back to the floating tag's rect when the window isn't in `Space`, and its map is visibility-gated so a rule position/size can't accidentally reveal a hidden float. Verified live in a nested session: `workspace=2 float/pin/maximize` all produced correct floating/pinned/maximized state across hide and show. Live cross-output verification remains pending real hardware.
- `swap-workspaces` now retags window-group ownership along with the trees it swaps. A group keys its Classic owner (`WindowGroup.output/workspace`) off the tree its tab leaf lives in, and that tree moves to the other output in the swap, but the group's fields were never updated: the tab strip vanished (filtered out on the new output, unplaceable on the old), `ungroup` reinserted parked tabs onto the pre-swap monitor/workspace, and xdg-activation and the accessibility snapshot resolved the stale owner. Groups on hidden workspaces, whose trees do not move, correctly keep their owner. The retag is Classic-only; under Ocean no tree moves and the fields are migration cache, not ownership. The matching logic is a pure helper (`swapped_group_owner`) with a unit test covering both swap directions, hidden-workspace exclusion, and same-workspace-number swaps. Live cross-output verification remains pending real hardware -- nested winit is structurally single-output, the same standing limitation the `swap-workspaces` feature itself carries.
- Wave now accepts the documented zero-duration transition lead (`workspace_motion_delay = 0ms`) without warning, and ripple `triggers = [map, focus, urgent]` now consumes Wave's serialized bracket-list form instead of silently retaining the defaults. The positive-only duration parser remains authoritative for lifetimes that must advance, while the one delay field uses an explicit non-negative parser.
- `tidectl --socket <path> doctor|report [--output <path>]` now consumes the already-filtered global arguments and carries the selected compositor through live queries and PID-derived PSS accounting, instead of rejecting or silently rediscovering away from the explicit socket.
- The Wave `tide.workspace` live fact is now cleared to its documented `0` sentinel whenever no output exists or the Ocean spatial engine is active. Classic retains the first live output's numbered workspace. Rebuilding the Lua table can therefore no longer leak a disconnected output's last workspace or expose dormant Classic bookkeeping while Ocean IPC correctly reports no active numbered workspace.
- Wave hot reload now follows the include graph produced by the authoritative evaluation pass instead of assuming every source lives below the main config directory. Absolute, `~`, parent-relative, and symlinked external includes register their lexical paths and canonical targets; missing targets retain an existing ancestor watch so later creation is detected. Create, modify, atomic rename, and removal events all reload, so deleting an include drops its old values and recreating it restores them. Successful transactional reloads replace the graph by adding new directory watches before retiring obsolete ones. Watches are non-recursive and path-filtered, avoiding unrelated config-tree churn and broad-directory permission failures.
- SIGINT, SIGTERM, and SIGHUP now stop TideWM through its calloop signal source, letting ordinary teardown unlink the PID-scoped IPC socket instead of leaving a stale path after service-manager or terminal termination. SIGCHLD reaping remains on the same source. Because calloop implements signal delivery with a blocked signal mask, every compositor-owned external command now uses one pre-exec builder that clears the inherited mask; startup apps, action spawns, session-environment helpers, and both xwayland-satellite launch paths therefore retain normal signal behavior. SIGKILL remains inherently uncatchable.
- `tidectl` IPC operations can no longer wait or allocate indefinitely on a wedged or impersonating same-user socket. Connect, request write, one-shot read, and subscription handshake each have a 10-second protocol deadline; ordinary replies are capped at 16 MiB and subscription records at the compositor's existing 256 KiB pending envelope. The read deadline is removed after a subscription is acknowledged so a healthy event stream may remain idle forever. Host-side `doctor`/`report` helper commands now share a 10-second deadline and retain at most 8 MiB of stdout, and their compositor queries reuse the bounded IPC path. These are wire/resource safety limits, independent of monitor geometry, refresh rate, or hardware class.
- IPC `windows` queries and window-carrying event snapshots now enumerate every protocol-mapped toplevel, including clients hidden on an inactive Classic workspace, parked behind another group tab, or held in the Depth Deck. They use the compositor's existing mapped-window authority rather than treating Smithay's visible `Space` as lifecycle state, and query output is deterministic by the existing numeric window id. No polling, duplicate window registry, output geometry, or hardware assumption was added.
- Backdrop textures now carry the set of outputs whose latest scene still presents their window or blurred layer. Hiding a glass window on another Classic workspace, moving it outside every Ocean camera, powering its output off, disconnecting that output, or locking the session releases textures that no live view needs; a window legitimately visible through two Ocean cameras keeps one capture until both views drop it. This closes TideWM's remaining inactive-texture side of P-13 without a guessed VRAM cap, monitor size, connector count, or timeout. Active glass remains observable through `tidectl perf` and controllable with `backdrop_capture_scale`; client buffers remain outside compositor control. Release-GLES nested verification used the test output's live 945×1018 geometry: one visible frost window reported one 3,570,552-byte capture, moving it to a hidden workspace dropped the count and bytes to zero, and visiting that workspace recreated exactly one capture of the same size.
- Each visible output or desktop capture now builds one immutable window-placement snapshot and shares it across backdrop capture, layer blur, tab strips, glass/depth assembly, and final composition. A glass-enabled Ocean frame previously rebuilt the same world as many as four times. Ocean also rejects reefs outside the live camera before walking their BSP trees, while retaining the reef that owns an actively dragged tile. Complete-world consumers such as the minimap keep their existing semantics, and the frame-owned snapshot adds no persistent cache or invalidation state. This closes P-01 without assuming an output size, refresh rate, connector count, or hardware tier.
- Ocean directional focus now navigates the camera instead of assigning keyboard focus to invisible content. Candidates are compared after projecting their world rectangles through the current output's live camera; a neighbor already in that view focuses without moving it, while an off-camera neighbor uses the configured `ocean.camera_animation_ms` and `camera_sway` glide to bring itself on screen. Screen-pinned windows participate through their real viewport rectangle and never through their dormant world position, and fullscreen content owned by another output is excluded. Classic retains its screen-geometry behavior. The shared focus path also stops raising tiled targets above the floating band. This closes U-04 after reading niri's animated column activation and Hyprland's scrolling-layout follow-focus path directly.
- Output placement now has one coordinate-domain invariant derived from each output's live mode, transform, and fractional scale. Startup/hotplug preserves every user-supplied position that produces representable `i32` logical edges and a representable whole-desktop span; an invalid configured position warns and falls back to geometry-driven automatic placement. Runtime `wlr-output-management` tests/applies reject an invalid complete transaction with `failed` before mutating any output. The bound is Rust/Smithay's real logical-coordinate range, not a guessed resolution, refresh rate, monitor count, or desktop-size policy. The same audit moved floating restore-rectangle edge clamping to `i64` intermediates. This closes U-15 after reading niri's output re-layout and Hyprland's overlap warning paths directly.
- Stale source documentation no longer describes the completed Wave engine, workspace transition, screencast portal, connector migration, or shared animation stack as missing/future work. The technical roadmap and audit handoff now distinguish completed P/U fixes from the real-DRM, policy, and profiling work that genuinely remains.
- Hardware-facing numeric config now rejects invalid values before they reach backend APIs: output modes require positive dimensions and finite positive refresh, output scale must be finite and positive, libinput acceleration must stay within its defined `-1..1` range, and workspace swipe distance must be finite and positive. Valid values remain entirely user/output supplied; TideWM does not substitute a hard-coded resolution, refresh rate, connector, or scale.
- If xwayland-satellite exits after startup, SIGCHLD handling now clears its PID identity and removes `DISPLAY` only when it still equals the value TideWM installed. Later native Wayland clients can no longer be misclassified against a stale satellite PID, and newly spawned X11 clients fail explicitly instead of targeting a dead socket; automatic satellite restart remains separate work.
- Reused PipeWire buffers now have their chunk size cleared immediately after dequeue. Every early-return path therefore publishes an empty buffer instead of potentially retaining stale frame metadata; only a completed DMA-BUF render or SHM copy restores a non-zero size derived from the negotiated buffer.
- Interactive floating resize now applies XDG maximum hints before minimum hints, matching niri's defensive ordering so a malformed client advertising `max < min` cannot make TideWM configure a size below its minimum. Grab teardown also tolerates a missing toplevel role instead of unwrapping it.
- Ocean now derives the floating-prefix boundary from the placements actually collected (with a debug map/stack invariant), excludes screen-pinned windows from dredge candidates, prunes completed camera interpolation records during normal animation maintenance, and ignores pan-grab motion after its output disappears instead of recreating an orphan camera.
- Classic tiling now maintains a direct surface-to-(output, workspace) ownership index, making membership and ownership queries constant-time at the workspace-registry level instead of scanning every BSP tree. Window removal, tab replacement, active-workspace swaps, and Classic/Ocean engine migration update the index at their existing topology boundaries; BSP trees remain the geometry authority.
- Ocean retiling now reuses the tiled world geometry it just computed for client configures when updating Smithay's protocol/input cache, instead of recomputing every reef's BSP layout a second time in the same pass.
- Wave include/config merging now indexes replaceable scalar entries and keyed blocks while preserving last-write ordering, rather than rescanning and compacting the entire accumulated config for every override. Recursive keyed-block merges also consume their incoming body directly instead of cloning it.
- Classic depth's 10 Hz inactivity update now uses constant-time exemption membership instead of comparing every tracked window against a linear list. Depth-deck listing and rotation no longer allocate temporary index/reference vectors, and hot-disabling the deck relies on config reload's single final retile instead of laying out the desktop twice.
- Removing a tiled window now stops after the one Classic workspace or Ocean reef that owns it instead of walking every BSP tree, and empty-workspace cleanup touches only that tree's state. BSP trees also maintain their leaf count directly, so workspace listings, migration checks, and count queries no longer allocate and clone every `Window` merely to test occupancy.
- `tidectl eval` no longer silently discards fields from Lua tables that mix numeric and string keys. Eval results now accept only dense 1-based lists or string-keyed objects; mixed and sparse tables return an explicit error instead.
- Backdrop textures are now evicted as soon as a live window stops consuming them because its resolved rule changes to plain/no glass. They remain alive across floating-to-tiled transitions because tiled windows now consume the same glass path. A near-fullscreen native capture measured about 10 MiB on the real Renoir test system; returning to glass uses the existing first-capture redraw path, so VRAM is recovered without changing rendering quality or introducing a guessed global budget.
- The nested winit backend now submits only the damage rectangles produced by Smithay's persistent output damage tracker and skips the host-window submit entirely when no pixels changed. It previously declared the complete nested window damaged for every dirty tick, making a cursor-sized, border-only, or other small update ask the host compositor to repaint the full surface. This follows Smithay anvil's winit path and keeps lock confirmation/presentation feedback tied to a frame that was actually submitted.
- IPC subscriptions no longer install a permanent 16 ms flush timer at compositor startup. Healthy subscribers still receive events immediately through the existing inline non-blocking write; a one-shot retry timer is now armed only when the kernel socket buffer leaves bytes pending, and removes itself as soon as every queue drains. With no subscriber or a normal reader, IPC contributes no recurring event-loop wakeups to idle CPU use.
- Session locking now re-evaluates its locked-frame requirement when a monitor disconnects. Removing the final output during the `Locking` phase confirms the lock immediately instead of waiting forever for a frame that can no longer be rendered, and disconnected outputs are removed from the lock-frame set instead of retaining their Smithay output state until unlock. This follows niri's output-removal state transition: confirmation is checked again after the live output set shrinks, with the zero-output case intentionally satisfied.
- Output positions from `zwlr_output_manager` clients (and stored layout state derived from them) can no longer overflow translation and layout arithmetic. The wire carries full-range i32 positions and the protocol has no error for rejecting extremes, so the values are stored as requested but every arithmetic site that consumes them is now saturating: the floating-window translate delta in the apply path, every `loc += delta` inside `translate_floating_windows_on_output` (including fullscreen/maximized restore rects), and the udev auto-layout right-edge fold. An i32-extreme position previously panicked in debug builds and wrapped to a nonsensical layout in release.
- Removing the GPU TideWM is driving (udev `Removed` for the managed DRM device) now ends the compositor session through the normal teardown path instead of leaving a permanently black live session that can never render again. TideWM deliberately drives a single GPU, so there is no fallback device to switch to; staying alive only kept clients connected to an invisible compositor. Stopping the event loop returns control to the login/session manager, the same fail-closed mechanism the session-lock client-crash path already uses.
- xwayland-satellite startup no longer exports `DISPLAY` before the X11 socket actually exists, and no longer hangs compositor startup if the satellite binary wedges. The version probe now waits with a two-second deadline (killing the probe child on timeout) instead of blocking forever, and each display-number attempt waits up to five seconds for `/tmp/.X11-unix/X<N>` to appear while the child stays alive. A satellite that loses the display-number race to another X server, crashes during startup, or never creates its socket is now detected and the next display number is tried, where previously `DISPLAY` was exported unconditionally the instant `spawn()` returned -- leaving startup X clients racing a socket that might never appear, and a dead satellite leaving poisoned environment state behind.
- Output disconnect during udev hotplug now clears the disconnected output from `locked_outputs`, the session-lock-confirmation tracking set, alongside the lock surface/blank-buffer/layer-dim state it was already cleaned up next to. It was previously left behind, retaining a stale `Output` handle across the hotplug until the session unlocked.
- `tidectl doctor`'s memory check warned above a hard-coded 1.5GB PSS, a flat estimate from before the render/water feature work landed and since replaced by AGENT.md's feature-scaled reference points (basic tiling ~50MB, full water/decoration ~60-70MB idle) and a 2GB absolute-ceiling tripwire. Raised the threshold to match; it still can't judge whether a given reading is normal for the maintainer's actual enabled features, only whether it's blown well past what any configuration should reach.
- `tidectl doctor`/`report`'s journal and core-dump sections now actually show the most recent entries instead of the oldest ones in the lookback window. Both `journalctl` and `coredumpctl` default to oldest-first output; neither call passed `--reverse`, so the existing 20/10/40/3-line caps were silently keeping the earliest matches and discarding anything more recent, the opposite of what "recent compositor errors" and "core dumps, last 7 days" claimed to show.
- Ocean's swim-drag workspace advance no longer loops once per requested step. A saturated/garbled gesture delta could previously produce an i32-extreme step count and loop billions of times on the compositor's single event-loop thread before hitting the workspace boundary; the landing workspace and applied-step count are now computed directly with bounded arithmetic, with identical results for every normal-range input.
- A PipeWire screencast stream that times out during startup (five seconds, the library call stuck rather than returning) no longer silently detaches its worker thread and cloned event-channel sender forever. The join is now handed off to a throwaway reaper thread that blocks on it and logs the outcome instead, so a stuck startup becomes an observable, bounded leak (one idle thread) rather than an invisible one.
- Direct DMA-BUF screen captures (wlr-screencopy and PipeWire zero-copy targets) no longer block the compositor thread on the GPU render fence before handing the buffer back. The fence is exported as a pollable FD and watched from the event loop instead, so a slow or wedged GPU delays only that one capture's completion rather than freezing input and every other client's protocol dispatch; a driver that can't export a native fence FD falls back to the previous bounded blocking wait.

- Backdrop capture is now damage-driven instead of re-rendering the whole behind-scene once per glass window on every frame. Each glass or frosted surface keeps its own `OutputDamageTracker` and reuses one texture, so an unchanged scene costs zero offscreen GL work where it used to pay a full-scene render per glass window per frame; an interactive drag, a window moving behind, or a real client commit still recaptures because the tracker sees the geometry or commit change itself. The glass layer's commit is now a rendered-value fingerprint of the capture version plus its own wave phase and corner/frost uniforms, so ambient and reactive tails keep animating while static frost bars and settled glass stop forcing visible redraws. The floating-window and layer-shell passes also build their behind-element list once per output instead of once per glass window, so nine glass windows no longer rebuild the desktop nine times a frame.

- Point-to-output ownership is now deterministic when configured output rectangles overlap. Every pointer, focus, layer, lock, Ocean hit-test, drag, and placement path goes through one selector that orders the matching live outputs by their advertised name, instead of taking the first entry from Smithay's hash-backed `Space`. Overlap remains a valid user-supplied coordinate layout rather than being silently rewritten, and no connector name, position, resolution, scale, or priority is hardcoded.
- Capture admission now reserves the shared 64-request renderer queue across Wayland clients and live outputs. One client can retain at most eight pending frames, and on multi-output desktops each output's share is derived from the current output count with a four-frame floor; single-output sessions retain the full global capacity. Disconnected clients release their queued work immediately. PipeWire's existing one-pending-frame-per-stream behavior remains unchanged, and every limit is a protocol/work bound rather than a monitor, resolution, refresh-rate, or GPU assumption.
- Existing layer-shell clients now receive a refreshed `wp_fractional_scale_v1` preferred scale when output management changes their output's live scale. Bars, launchers, and wallpaper surfaces previously kept the value sent at map time even though arrangement and window scale already followed the new output state. The value comes directly from `Output::current_scale`; no scale or display property is assumed.
- DMA-BUF readiness watchers are now owned and bounded per Wayland client instead of being anonymous one-shot event-loop sources. Signalled fences remove their own registration, client disconnect removes every remaining source, and clients are disconnected before exceeding 64 pending fences or the compositor-wide 1024-source ceiling. A hostile client can no longer grow never-signalled implicit-fence sources and Smithay transaction blockers without bound; normal ready buffers still take the same one-shot path and no GPU, display, or refresh-rate value is assumed.
- XDG title and app-id changes now flow through Smithay's authoritative callbacks instead of re-resolving every window rule and rewriting opacity/glass caches on every root-surface commit. Identity-only requests update ext/wlr foreign-toplevel clients, IPC, live visual-rule caches, and redraw scheduling immediately even without a following surface commit; title changes alone invalidate tab/depth title rasters, while map-only placement policy is not replayed.
- Foreign-toplevel retirement is now entirely event-driven: every mapped-lifecycle teardown sends `closed` and removes its wlr handle synchronously, so the winit and udev maintenance ticks no longer scan and lock every live handle even when no taskbar client is connected.
- Standalone startup no longer waits synchronously for session-environment and portal-management helper processes before entering the compositor event loop. One named best-effort worker preserves export, foreign-environment cleanup, portal inspection, and conditional restart ordering; a missing or wedged helper can now delay only that integration work, not display/input readiness, autostarts, or shutdown.
- Compositor-owned cursors now prepare and retain stable Smithay buffers instead of reallocating and reuploading their pixels on every rendered frame. The live output's advertised integer scale selects and tags the theme asset while its exact fractional scale controls geometry and hotspot placement, keeping cursor size and click alignment correct and sharp at fractional scale; cached scale variants are pruned when live output scales change or disappear.
- Accessibility keyboard-monitor clients now release their bounded client slot as soon as their grab, watch, modifier, and keystroke state is empty. Unsubscribing or disconnecting also removes only that client from pending release recipients while retaining physical-key suppression until the matching release, so inactive DBus connections cannot exhaust active assistive-technology capacity or leak unmatched key events.
- Wave environment entries are validated before process mutation: empty names, `=` in names, and embedded NUL bytes are dropped with a visible config warning instead of reaching `std::env::set_var` and panicking during startup. Diagnostics identify the key/reason but never echo the value, which may contain a secret; the mutation boundary repeats the guard for programmatically constructed configs.
- Serial-less XDG activation tokens remain available for XWayland and notification compatibility, but now request urgency instead of granting focus. Only a fresh serial from TideWM's own seat can focus a target; stale valid-seat requests keep the existing urgency downgrade and expired tokens remain ignored. Requests for the already active logical window no longer leave it spuriously urgent. This matches the safe default policy in current niri, Sway, and Hyprland.
- Swallowed Classic windows now retain their authoritative output/workspace owner while hidden. If the child closes after leaving its tile and the last output is gone, the parent is restored into that dormant tree instead of being dropped; the existing orphan-output adoption path then migrates it to the first connector that returns. Live child ownership and live fallback workspaces keep their existing precedence.
- Gamma-control resources now keep only Smithay weak output identities and are explicitly invalidated when an output disconnects, control transfers, or applying a ramp fails. A client that ignores the protocol's `failed` event can no longer retain a removed output; later requests and destruction are no-ops, while a valid current owner alone restores the identity ramp on normal destruction.
- XDG flutter detection now ends at the authoritative toplevel-role destruction callback, clearing both timing records and the permanent float exemption before a client can create a fresh role on the same surface. Temporary null-buffer unmap/remap keeps its history, while time-expired counters are pruned without using `Space` visibility as a false liveness test for hidden workspaces, parked groups, or Classic Depth windows.
- Move-grab teardown is now transactional. Classic and Ocean tiled drops mutate layout only after the initiating mouse button is actually released, or after a non-cancelled modifier-swipe ends while unlocked; grab replacement, locking, surface loss, and cancelled gestures perform cleanup and snap-back only. Floating Ocean moves likewise reserve smart reattachment for confirmed completion while always clearing their drag hint and synchronizing the live floating position.
- Closing the Ocean minimap now re-resolves pointer focus at the cursor's unchanged location, so the first click after a keyboard dismissal reaches the surface already under the pointer without requiring a physical motion first. Click-to-travel also suppresses only the compositor-consumed press's paired release, preventing an unmatched release from leaking to the newly focused client; fresh presses clear stale suppression after device or session transitions.
- Caustics texture updates are now transactional: a full-target Smithay render writes into a reusable scratch texture, clears it before blending, and swaps it on screen only after draw and finish succeed. Failed updates preserve the last good texture and visual commit, discard the suspect target, and back off shader/render retries exponentially from the configured effective cadence or the output's live mode cadence. Renderer-context replacement invalidates the shader and both texture slots safely, and the offscreen pass no longer creates a disposable damage tracker and element identity every frame.
- The embedded wallpaper now decodes lazily into a static GLES texture and releases its native pixel buffer immediately after a successful upload, removing a permanent 31.6 MiB CPU copy without reducing source detail. Renderer-context replacement reimports safely, failures are retained and logged once instead of retried every frame, and destination geometry comes from the live transformed and fractionally scaled output rather than treating raw mode axes as logical dimensions.
- Compositor-owned one-line text now stops rasterizing at its live logical clip and uses an ellipsis for the hidden tail. Huge client titles and failed-command messages can no longer drive work or toast allocation from their full input length; toast geometry follows the narrowest transformed/scaled output, rebuilds after output changes, uses checked buffer arithmetic, and retains at most the existing IPC request bound for visual and AT-SPI text. Title commits now invalidate grouped-tab and deep-window caches, while deep schematics avoid cloning titles on cache hits.
- Animated gradient borders now damage only their visible ring instead of invalidating the full window-sized rectangle on every color step. Rounded corners and antialiasing stay conservatively covered, and the border commit follows the rendered angle and opacity directly rather than assuming a fixed compositor frame rate.
- Constant-motion caustics now wake the DRM backend from their configured per-output deadline instead of depending on unrelated client or border damage, and their phase advances no faster than the configured active/idle FPS even while another animation is rendering. A fullscreen window, empty workspace, or startup without an animated border can no longer starve the caustics clock. CRTCs waiting for an estimated VBlank also retain new damage without rendering immediately, keeping no-damage client callbacks bounded by the live output cadence.
- `wavefmt` now treats escaped quotes and Lua block comments with the same lexical rules as Wave itself. Stripping a block comment preserves source offsets and real newlines without inflating line counts, braces and assignments inside comments cannot alter formatter indentation, and `-w` replaces a synced sibling temporary file atomically while preserving the target's permissions and symlink.
- Ripple cleanup no longer depends on rendering an enabled output, exponential easing lands exactly on its endpoint, and arbitrary configured radii cannot overflow rectangle arithmetic. Ocean admission and Ocean-to-Classic migration now use the live zoomed camera in both world axes; migration samples in-flight camera motion, and fullscreen hit testing keeps compositor-scaled content authoritative. Pointer confinement uses the union of live half-open output rectangles, including layout gaps. Tiling gaps clamp safely from the live slot size, and layout-algorithm or migrated-tree changes invalidate stale resize topology.
- Offscreen capture geometry now comes from the live output mode after applying its configured transform, while capture regions stay in the upright coordinate space clients were offered. Rotated and flipped outputs therefore advertise, validate, and render matching SHM and DMA-BUF dimensions. Toplevel captures now size and offset their target from the popup-inclusive bounding box, preventing menus and other popups from being clipped outside the buffer. The regression coverage uses arbitrary mode dimensions rather than assuming any monitor resolution.
- Native DRM redraw propagation is now event-driven instead of waiting for a hardcoded 16 ms global poll. Damage coalesces through a calloop eventfd, each CRTC retains dirty work while a flip is pending, and successful animation frames continue from that output's own VBlank; empty frames retry from the output's advertised refresh period. Mixed-refresh outputs therefore pace independently, high-refresh clients are no longer capped near 62.5 fps, and idle maintenance drops to a slow pass rather than waking at panel rate.
- Binding another `zwlr_output_manager_v1` now receives the current head serial without advancing global configuration state, so an unrelated client cannot invalidate already-created transactions. Stopping or destroying a manager also removes its per-head resources immediately instead of retaining them for future refresh broadcasts.
- Moving an output through output-management no longer overwrites a floating window's restore state with its temporary fullscreen/maximized rectangle. Normal visible floaters still follow the logical output delta, while overridden windows translate their durable floating tag and fullscreen/maximize restore records and let retile derive the live override from the output's new configured geometry.
- Output hotplug now migrates protocol ownership independently of Classic tree traversal. A fullscreen window preempts an existing destination fullscreen before moving, Ocean fullscreen/maximize state follows the fallback connector and receives its live geometry, and parked Classic Depth Deck entries are retagged with the rest of their workspace. When the last output disappears, the first later connector adopts ownership keyed to no-longer-live connector names, so reconnecting through a differently named port cannot strand the Classic session. All geometry comes from the mapped outputs and their configured logical layout; no mode size is assumed.
- Ocean output-sensitive actions now resolve the camera which is actually presenting or interacting with a window, keeping the original `entry_output` only as an admission fallback. Fullscreen/maximize, primary-output selection, XDG move/resize scaling, and window screencasts therefore follow live camera placements with stable largest-visible-area ties. Tiled drags start from the pointer's camera and convert both ends through their real camera origins/zoom, so crossing differently configured outputs keeps the dragged world position and drop target coherent; floating smart-attach likewise uses the release output instead of historical affinity.
- Window frame callbacks and presentation feedback now follow the compositor's actual rendered placements on each output. Hidden Classic windows no longer receive callbacks from every backend render, while Ocean windows use the camera/reef placement they are really drawn through instead of stale `Space` overlap, fixing mixed-refresh pacing and feedback attribution without assuming any monitor size or refresh rate.
- Accessibility keyboard monitoring now records the DBus recipients of each delivered key press and reuses that set for its release. Releasing a grabbed modifier before the modified key therefore cannot make the release disappear, while DBus backpressure still fails open and clears both suppression and recipient state.
- PipeWire daemon loss and incompatible capture-size changes now terminate the affected worker instead of silently creating a replacement node whose ID was never published to the consumer. Mutter-style screencast starts already replace dead handles and emit the new node signal; portal sessions now do the same on their next `Start`, dropping/joining the stale worker outside the session mutex before publishing the replacement node in the normal response.
- Ocean full-tier floating physics now resolves edge collisions in world coordinates. Each entry's live output camera converts the real logical viewport size through its current origin and zoom, so panning, zooming, nested output sizes, and non-origin host placement no longer make bounce edges drift away from the visible viewport.
- BSP trees no longer recurse on the compositor call stack. Insertion, removal/collapse, lookup, swaps, group leaf replacement, layout collection, split hit-testing, resize-path collection, ratio access, and tree destruction now use explicit heap-backed walks/zippers, so a client-created skewed tree cannot move the stack-overflow abort to a different tree operation.
- Detached close-animation snapshots now have configurable count and memory-proxy budgets. `animations.max_closing_snapshots` bounds tiny-window floods, while `close_snapshot_output_budget` derives retained physical pixels from the aggregate area of the live output modes, so nested, HiDPI, and multi-monitor sessions scale from their actual hardware instead of a hardcoded resolution. Oldest snapshots are evicted first and an individually oversized snapshot is not retained.
- When both `XDG_CONFIG_HOME` and `HOME` are absent, Wave config fallback storage is now namespaced by the effective user and verified as an owned `0700` directory before any config is read. Symlinks, cross-user pre-created paths, and unverifiable fallback directories fail closed to empty defaults instead of loading executable config from a shared `/tmp/tidewm-config` path.
- Window groups now operate on the active spatial engine's real BSP owner. Ocean can create, cycle, close, and ungroup tabs inside their reef without consulting empty Classic layouts; parked tabs retain Ocean lifecycle metadata, tab strips follow whichever live output camera renders the group, and Ocean-to-Classic migration refreshes each group's new tree owner. Classic-to-Ocean migration now also records per-window output affinity from the real source output rather than leaving migrated entries ownerless.
- Ocean screen pins now have one authoritative owner instead of a conflicting Classic `pinned` marker. Migrated and newly pinned windows report the same IPC state, fullscreen suspends/restores the Ocean anchor correctly, rule placement and interactive moves rebuild the anchor from the new world rectangle, and dragging no longer snaps a pinned window back to its pre-drag position.
- Wave hot reload is now transactional: the candidate config, globals, and event handlers evaluate in a fresh sandbox, and the live Lua runtime is swapped only after the whole reload succeeds. Removed `script` globals disappear with the old sandbox, while a failed reload leaves every active handler/global untouched. `spawn()`/`action()` are accepted only during an actual event-handler call, preventing the two-pass loader or `tidectl eval` from accumulating delayed side effects. Include resolution now bounds nesting, file count, aggregate source bytes, and generated entries per pass, and failed file evaluation always pops its entry sink.
- Udev output setup now publishes/maps a `wl_output` only after plane discovery and `DrmCompositor` construction succeed, so a transient connector/DRM failure cannot leave a client-visible ghost output. Non-empty DRM render or queue failures also restore the surface's dirty bit, causing the next backend tick to retry instead of leaving that CRTC frozen until unrelated damage arrives.
- Reactive water glass no longer treats its own backdrop recapture as a fresh disturbance. The settle tail still damages the reused capture texture while it decays, but only window movement or an intersecting ripple restarts the envelope, so an idle glass window cannot manufacture an endless capture/redraw loop.
- Ocean keyboard resize now updates the authoritative world-space owner: floating windows write their Ocean rect and tiled windows adjust the nearest split in their owning reef, so the next retile no longer discards the result. Floating resize in both engines now derives minimum and maximum dimensions from the client's current XDG constraints rather than fixed fallback window sizes.
- `tidectl subscribe` now treats a refused auto-discovered socket like the one-shot command: it removes only that stale discovery result, searches again, and connects to the newly discovered live path. An explicit `--socket` is never deleted, and subscribe no longer retries the same path immediately after removing it.
- Runtime layout and master-ratio actions now no-op on an empty active workspace instead of retaining overrides for arbitrary workspace IDs, while declarative `workspace_rule` defaults remain available for intentionally preconfigured workspaces. Cascade state is removed rather than inserted when a workspace has no tiled windows, closing the remaining empty-workspace growth path.
- XDG close events now emit only when a mapped window was actually detached, so a never-mapped role and the later destruction of an already-unmapped role cannot produce missing-open or duplicate-close IPC lifecycles. Screencast window snapshots are now keyed by numeric window ID: map/unmap rebuild membership, while ordinary commits update only the affected window instead of walking and allocating for every mapped window.
- Full-tier floating physics now creates its complete collision body set only while continuous wave forcing or real body motion is active, and removes the set atomically after every body settles; an idle full-tier floater no longer recreates an at-rest body and requests another frame on every backend tick. Ambient float animation is cleared when either spatial engine tiles the window, with animation-state pruning as a defensive backstop, so stale invisible sway cannot keep rendering alive.
- Shared Wave numeric lowering now rejects NaN and infinity before values can reach output scale or other geometry/input settings, and output-management scale validation enforces the same finite-positive invariant. Cascade layout now consumes the actual runtime usable pixels safely when there are fewer pixels than rows or cells, assigning zero-sized exhausted slots instead of panicking or assuming a minimum output size.
- Compositor-owned overlays now consistently use live logical output geometry. The source picker and Ocean minimap translate global pointer input through the selected output's real origin, minimap travel inverts output-local coordinates, and the minimap/overview/depth-deck/source-picker buffers size from logical geometry rather than the physical mode. The source picker scrolls keyboard selection within the rows that actually fit, clipped rows cannot overlap Cancel, and oversized compass cues shrink to the live viewport instead of panicking on inverted clamp bounds.
- Live Classic↔Ocean migration now clears every old-engine `Space` placement before rebuilding visibility, so inactive Classic workspaces cannot retain visible/input-active Ocean mappings. Multi-output Classic workspaces receive disjoint Ocean islands derived from each live logical output geometry and the configured gap, and floating rectangles round-trip through output and reef origins instead of mixing global, local, and world coordinates. Ocean→Classic chooses the nearest reef in both axes and never invents a fallback resolution; an engine change with no live output geometry is deferred with a warning.
- Screencast portal sessions are now bound to their creator's unique D-Bus name and use an atomic `Idle`/`Starting`/`Active`/`Closed` lifecycle. Duplicate object paths are rejected without replacing or cleaning up an existing session, unauthorized `Session.Close` calls return access denied, concurrent `Start` calls cannot launch two workers, and a close/disconnect racing PipeWire startup prevents the late worker from being published.
- Wave execution is now bounded at every untrusted entry point. Config chunks, event handlers, and IPC evals run under scoped instruction/deadline hooks; handlers can queue at most 256 actions; and eval-to-JSON conversion detects table cycles and enforces depth, node, string-byte, and final response-size limits. Infinite loops and recursive/oversized eval results now return errors instead of freezing, stack-overflowing, or exhausting the compositor.
- Long-lived IPC subscribers now retain the connection-limit lease from their initial request until disconnect. Previously the request lease was released during subscription conversion, so opening subscribers sequentially bypassed the 64-connection cap even though ordinary requests and responses were bounded.
- Gamma-control clients can no longer freeze the single-threaded compositor by passing a pipe or socket and withholding ramp bytes. TideWM now enforces the protocol's exact-sized, memory-mappable-file contract before reading, uses positional file reads, and rejects non-regular or concurrently resized inputs as `invalid_gamma`.
- Session-lock composition now fails closed across every capture and udev render path. Per-window screenshots and PipeWire streams are refused as soon as locking starts instead of rendering the target before the shared lock check. The standalone renderer suppresses desktop toasts, close snapshots, transitions, compass/canvas effects, and any pre-lock client cursor surface; only the lock composition and a compositor-owned default cursor can be drawn. Entering the lock also releases in-flight close snapshots so retained client pixels cannot cross the boundary.

- The rounded-rect SDF behind the toast and config-warning panel no longer reports a point as fully covered when it sits far outside the shape. The `dx <= 0.0 || dy <= 0.0 => return 1.0` shortcut treated "flat along one axis" as "fully inside" regardless of the other axis, so a point directly above or below the flat middle of an edge read as full coverage at any distance -- the panel's fill, shadow, and border silently ignored their own vertical bounds across nearly the whole card width, leaving almost no margin or rounding except right at the corners. Each axis now floors at zero before the corner distance is computed, so flat regions stay at 1.0 while a genuinely outside point falls off correctly. The same fix landed in both renderers, each with a regression test.
- A tiled window that stays mapped but refuses the tiled size now floats instead of hanging broken in its slot. The flutter-storm guard catches clients that null their buffer and remap; a second class never unmaps at all -- it just keeps committing buffers at its own size (mpv with a locked video aspect renders at 944x531 inside a 944x1016 tile, half-empty, forever). `retile_with_viscosity` now records the tiled size it promises each window, and the commit path (`note_tiled_size_refusal`) counts consecutive commits that miss that size: a couple of stale frames after a resize are normal grace, but a streak that survives 3 mismatches over 500ms is a refusal, and the window is floated immediately and marked `flutter_floated` so it is never tiled again. The map commit is never counted (it's the client's natural size, sent before it saw the tiled configure), active pointer grabs are exempt (mid-drag commits legitimately lag the latest configure), and the tracking resets on a matching commit or a changed expected size. Logs `tiled size refused persistently, floating surface instead of tiling` with app_id/title and both sizes when it fires. Live-verified on real hardware: mpv opened via thunar, tiled to 944x1016, committed 944x531, floated by the guard within the session log (`app_id=mpv expected=944x1016 actual=944x531`).
- The map/unmap "flutter storm" no longer loops or crashes the compositor. A client that nulls its buffer and immediately maps again, over and over -- a video player refusing a tiled size re-realizes its surface on every refusal -- used to cycle `Map -> retile + tiled configure -> null -> Unmap -> retile -> Map -> ...` with no bound: every cycle re-sent the tiled configure the client kept refusing, and the storm could trip the retile-path state invariants. The commit path now tracks per-surface map/unmap timing (`lifecycle_flutter`/`flutter_floated` in state.rs); after three quick flips inside a second, the surface is marked flutter-floated and `map_toplevel` floats it on every subsequent map (skipping the tiled configure entirely), which is the one outcome the client has nothing to refuse. A single real minimize is one flip and never trips this. Also hardened the two latent crash sites the storm exposed: `sync_visible_floating_window`'s unconditional `unwrap` on the floating tag is now a graceful skip, and the flutter tracking prunes itself to windows the compositor still tracks.
- Window rules' `app_id` matching is case-insensitive. App ids are conventionally lowercase but real clients vary, and xwayland-satellite synthesizes them from free-form `WM_CLASS` -- a rule written as `mpv` silently missing a client reporting `MPV` is exactly the "app that must float, opens tiled" report. Titles were already case-insensitive substring matches; app ids now match case-insensitively too.
- The screencast source picker is now a proper KDE-style dialog instead of flat rows. Rounded ink panel with a cyan border, a header with a live hint, per-source rows with drawn monitor/window/virtual glyphs, a cyan accent bar + tint on the selected row, a hover highlight, and an explicit Cancel button. Full mouse support: hover highlights rows and the Cancel button, clicking a row shares it, clicking Cancel or anywhere outside the panel cancels -- while the picker is open, motion and presses are consumed compositor-side (the same modal rule as the minimap peek) and never reach a client. Keyboard navigation (arrows/Tab/Enter/Escape) is unchanged.
- `install.sh` and the README build now enable `--features screencast`. The screencast portal backend is behind the feature (it pulls in the zbus async runtime and PipeWire threads) and was never built by the installer, so a reinstall silently removed the entire portal interface: OBS logged `[pipewire] No capture sources available` because `org.freedesktop.impl.portal.desktop.tidewm` wasn't on the bus at all and the frontend's `AvailableSourceTypes` read zero. The feature is documented as required for screen sharing in both files.
- The screencast portal backend claims both `org.freedesktop.impl.portal.desktop.tidewm` and `...desktop.TideWM`. xdg-desktop-portal derives the backend bus name from `XDG_CURRENT_DESKTOP`, which display managers hand out in the session's exact spelling (`TideWM`); depending on the xdp version the desktop name is lowercased before the lookup or used verbatim, so claiming both keeps the backend reachable either way.
- The screencast PipeWire worker now survives a `pipewire` daemon restart instead of dying silently. The worker listens for the core error event and treats a failing loop fd the same way (the two ways a dead daemon surfaces), then reconnects with a fresh core, stream, and format negotiation after a one-second backoff, up to ten attempts -- xdg-desktop-portal-wlr's exit-and-restart semantics without the process death, so a `systemctl --user restart pipewire` no longer leaves an OBS capture stream hanging in a dead state. Only after the retries are exhausted does the worker stop, which the portal already heals on the app's next `Start`.
- The portal screencast backend replies to `CreateSession` with `session_handle_token`, which modern `xdg-desktop-portal` (1.17+, this machine runs 1.22) requires to build its session: it reads the token from the backend's response and hard-asserts it exists, so OBS asking for a screen capture crashed the entire portal (`xdp_session_initable_init: assertion failed: session->token != NULL`, "Bail out!"). The old `session_id` key alone was the pre-1.17 wire format. Both keys are now sent; the portal survives a real `CreateSession` call and OBS's portal capture can proceed to source selection.
- Ocean ripples anchored to a window now land on the window itself at any camera zoom or pan. `spawn_ripple` resolved the window's world rect but rendered the impulse in output-local view space, so the two agreed only at the identity camera (origin 0, zoom 1): zoomed in or out (or after the camera crossed empty space), a ripple could appear far off its window or entirely off-screen. The anchor and peak-radius rect now go through the same `world_to_view_rect` the placement builder uses, so the ripple matches where the window is actually drawn, sized to its on-screen extent.
- The caustics overlay renders at 1/4 resolution into a cached offscreen texture and upscale-blits it to the output instead of running its procedural shader over the full output every frame. The pattern is low-frequency and resolution-independent (the shader works in output-relative coordinates), so the blit reads identically at roughly 1/16th of the fragment cost -- `caustics.fps > 0` is now affordable on integrated graphics instead of being a frame-rate tax, which is the difference between "caustics animating over a still desktop" and "caustics frozen at 1fps or nuking the compositor." The texture is reused across frames (one ~1/4MB per output, reallocated only on a size change) and re-rendered only when the sample actually changed, so a static sample skips both the pass and the blit. Also: `caustics.intensity = 0` skips the element entirely (an invisible pass was still composited), `caustics.fps > 0` with `speed = 0` no longer keeps the frame pump alive for a pattern that never changes (it only produced an EmptyFrame retry churn), and an idle-decay tier of 0 now means "stop pumping, freeze" instead of being floored to a 1Hz zombie that advanced the phase one full second per frame -- the visible "caustics freeze and tick at 1fps" report. A disconnected output also drops its stale `caustics` entry along with its other transient render state instead of leaking it under the connector name.
- `tidectl doctor`'s GPU check no longer FAILs on a machine with no GPU hardware at all, only when a GPU driver is actually loaded but exposes no render node (a real permissions/config problem). This unconditionally failed CI's own headless smoke test (no `/dev/dri` on a GitHub Actions runner), which is exactly the scenario the check should skip cleanly rather than flag.
- The backdrop effects (Ocean canvas grid, caustics, and BelowWindows ripples) now render above any wallpaper engine, not just the built-in wallpaper. They were spliced after the main desktop walk, but awww/swww/swaybg/hyprpaper (and video wallpapers) attach as layer-shell Background surfaces *inside* that walk -- so the grid and caustics rendered behind the wallpaper, invisible with a custom wallpaper while the built-in one happened to work because it was spliced even later. They now ride inside `desktop_render_elements`, spliced between the windows and the Bottom/Background layer surfaces, so they appear above whatever wallpaper engine is attached; the built-in wallpaper stays backmost as the fallback.
- Glass windows (water/frost) render at their real z-slot instead of being hoisted above everything. The glass layer + window surface were prepended ahead of the whole desktop walk, which put the aqua wave over layer-shell bars and other windows. Each window's glass layer is now inserted directly behind its own surface in the normal walk (surface -> glass -> shadow), so a glass window sits among windows and under chrome like any other. This also fixed the glass backdrop capture, which pushed the wallpaper *first* (topmost) into the captured texture -- the glass sampled a texture that was nothing but wallpaper, reading as "the aqua wave only shows the background and ignores everything else."
- The wheel/trackpad Ocean zoom no longer drifts toward the top-left edge on long scroll gestures. `zoom_at` computed endpoints that both preserved the world point under the viewport anchor, but the in-flight motion interpolated origin linearly while zoom interpolated geometrically -- the sampled world point under the anchor drifted toward smaller world coordinates mid-flight (AM >= GM on the inverse zooms), and a rapid wheel event that retargeted an in-flight motion baked that transient bias into the next motion's endpoints, accumulating drift per step. The motion now carries the anchor invariant and derives origin from the interpolated zoom, so the anchor holds at every instant, not just at the endpoints. Unit test samples five mid-animation instants and asserts the world point under the anchor never moves.
- The minimap now draws a crosshair at the pointer position, so aiming a click doesn't mean guessing where the map position is. It also renders *over* the map, not beneath it -- the first version pushed the glyph after the map, and with the front-to-back (index 0 topmost) convention it ended up behind the translucent panel, visible only as a faint ghost.
- `tidectl doctor`'s portal check no longer false-positives on a machine legitimately running another desktop: it compares the portal frontend's `XDG_CURRENT_DESKTOP` against the active session's instead of hardcoding "must be tidewm", and it reads the frontend's environment via `systemctl --user show MainPID` rather than a bare `pgrep` that can match a leftover per-desktop backend (whose stale env is meaningless). The check caught this machine's real staleness -- a Hyprland-era portal frontend still carrying the old desktop's env after a session switch -- correctly.

- `resize-to-monitor` sized the focused Ocean floating window to the output's raw resolution, pushing its border stroke past the visible screen edge -- the border draws outside the window's configured rect, not inside it. Now insets the target rect by `gaps`, the same margin `toggle-border-fullscreen` already applies to its own target.
- A dragged tiled Ocean window was rendering fixed at its original slot for the whole gesture, only ever appearing to move at the moment of the drop. Smart tiling keeps modifier-left drags of reef windows inside the tiling tree for tile-to-tile swaps (added this same span), and the tree stays frozen for the gesture's duration so the drop math has a stable slot to compare against -- but Ocean's renderer reads placement from that tree, never from `Space`'s live position, the same "`Space` is an input/protocol cache in Ocean, not spatial ownership" rule the S3 foundation established. The drag wrote its live position into `Space` (fine for hit-testing) but nothing carried it into the render path. `OceanSpace::set_tile_drag` now overrides the dragged window's placement rectangle directly for the gesture's duration (the same mechanism a genuinely floating window's own rect already gets), lifting it to the front as `PlacementKind::Floating` for the drag so it renders like it's picked up out of the grid -- note for anyone with `floating_only = true` on border/shadow/rounding: those now apply to the dragged window only while the drag is in progress, which is the intended "lifted out" read but is a side effect of the kind flip worth knowing about. The current swap target gets the existing active-border gradient as a magnet-style highlight -- no new shader or texture, the same per-window border element reused for a different reason. `smart_tiling`, `smart_tiling_snap_distance`, and `smart_tiling_preserve_size` remain the configuration surface. Floating windows released near a reef tile can still reattach automatically, with an optional per-window size preserved around the new slot -- this reattachment also had its own bug: the pointer-proximity check compared `distance_to_rect`'s squared result against `smart_tiling_snap_distance`, a linear screen-pixel threshold, so in practice a floating window would only reattach with the pointer within roughly the threshold's square root of the target instead of the configured distance. Fixed by taking the real distance at that one call site; `distance_to_rect`'s other callers only ever rank candidates against each other and are unaffected. Compile, clippy, fmt, and the 211-test suite pass; the drag itself is not live-verified -- nested winit provides no pointer-drag injection, the same documented limitation viscosity, connected-vessel resize, sway, and cascade resize all carry. Real-hardware verification remains.
- A successful config reload with lint warnings (a dropped keybind, a footgun) no longer stacks a timed "Configuration reloaded" toast on top of the persistent warning panel in the same corner. A hard parse failure already suppressed the toast for exactly this reason; the equivalent success-with-warnings path never had the same guard until now.
- Ocean now anchors an empty implicit starting reef to the current camera
  before its first window is inserted. Interactive Ocean move/resize viscosity
  also converts its world-space sample through the camera zoom before
  rendering, so floating windows keep their size while the canvas is zoomed.
- Ocean now materializes an implicit starting reef when the configured `home`
  bookmark sits outside every explicit reef. New windows therefore land in the
  visible starting area instead of being placed in a distant reef while the
  camera is still at an empty bookmark location.
- Ocean floating-window stacking is now an explicit deterministic front-to-back list. This makes freely overlapping windows raise on click/drag reliably instead of exposing `HashMap` iteration order as accidental z-order.
- Fixed a real-hardware freeze on releasing a drag over an Ocean floating window: `sync_visible_floating_window`'s Ocean branch called `primary_output()`, which unconditionally reads `pointer.current_location()`, from `MoveSurfaceGrab::unset()` -- fired synchronously from inside `PointerHandle::button()`'s own dispatch, which already holds the pointer's internal borrow. Self-reentrant deadlock, the same shape as the 0.15.1 `TileMoveGrab` incident, just a different call path into it: freezing the whole machine, no coredump, no VT-switch response, confirmed live via a nested repro and a symbol-resolved `gdb` backtrace of the hung process (`MoveSurfaceGrab::button` -> `unset` -> `sync_visible_floating_window` -> `primary_output` -> `current_location`). The Classic branch beside it only hit this same `primary_output()` fallback in a rare off-screen-drag edge case, which is why ordinary floating-window dragging never surfaced it -- Ocean's branch called it unconditionally on every drag release, and nothing exercised that live until `freeform_windows` made Ocean dragging common. Fixed by resolving the owning output from the window's own just-computed `rect` via `output_for_window` instead, which needs no pointer access at all and is arguably more correct regardless (a floating window's entry output should follow the window, not wherever the pointer happens to sit at release). Re-verified with repeated real drag/release cycles against the fix, no hang.

## [0.90.0] - 2026-08-01

Second major pre-release. `0.60.0` marked the feature-complete WM foundation
before visual work began. This milestone closes the accumulated R0-R3
render/identity/mechanical/API roadmap, Cascade and continuous Swim, the shared
placement architecture, and both Classic Depth and the Ocean engine through
S4's zoomable canvas navigation. The unreleased span contains 44 changelog
entries (29 additions, 14 fixes, and the source-tree reorganization). `1.0.0`
remains reserved for the Ocean compass/whole-world overview and broader
real-hardware stabilization rather than being inferred from commit count.

### Added
- Completed spatial-roadmap S4 as a genuinely zoomable Ocean canvas rather than vertically translated workspaces. Every output camera now has a continuous two-axis origin and scale; pointer-modifier scrolling zooms around the cursor, keyboard zoom uses the viewport center, and pan/bookmark/focus travel glides with a configurable small perpendicular current. The shared placement boundary now carries camera scale through rendering, capture, rounded decorations/effects, hit testing, floating move/resize grabs, fullscreen/maximize overrides, and screen pins. An optional analytical world grid behind windows moves and changes density with the camera, keeping scale and travel readable across empty wallpaper without a texture, framebuffer, or idle animation; `canvas_guides`, zoom, camera animation/sway, and structural depth all have independent bypasses. A small center marker appears only after camera movement and fades across a configurable 4.2 seconds of inactivity. `depth-down`/`depth-up` navigate meaningful physical Y coordinates only: reef origins and explicitly floating/sunk windows. A first nested pass caught local BSP tile-row Y values being treated as stops—the exact disguised-vertical-workspace failure the design forbids—and they are now excluded. `sink-window` puts the focused window just below the current output-derived viewport, `ocean-dredge-window` pulls the nearest lower floater into view, and `ocean-surface-window` returns one to world Y=0; focusing never auto-surfaces. IPC outputs now include `camera_zoom`. Every Ocean action is exposed for explicit Waves binding; enabling Ocean never inserts a hidden chord. The final 945×1018 release nested pass verified pan/zoom, marker appearance and expiry, topmost floating hover focus, empty-canvas unfocus, bare-key binding, sink/depth/dredge/surface, and clean shutdown with three real Kitty clients. The complete suite passed 201 non-socket tests (three unchanged IPC socket tests are denied by the restricted sandbox), clippy is warning-free, and the running session measured 96,647KiB PSS with 0KiB swap.
- Completed spatial-roadmap S3's Ocean foundation as a real second WM engine. `spatial_engine = classic|ocean` selects spatial ownership at startup; reload keeps the live engine and configured world shape, warning that a restart is required rather than moving windows between models. New `OceanSpace` owns continuous two-axis world geometry, named local BSP reefs, floating world rectangles, independent per-output cameras, and configured/runtime bookmarks. Omitted reef dimensions derive from real logical output sizes and expand for larger outputs instead of assuming 1920x1080. Ocean XDG map/unmap/remap state feeds the S2 `PlacedWindow` boundary directly, so both backends, captures, glass/depth, decorations, and animations see camera-translated content without any vertical-workspace emulation; pointer hit testing uses the same camera placement. `ocean-pan-*`, `ocean-bookmark:<name>`, and session-only `ocean-save-bookmark:<name>` actions provide the first keyboard control. Existing `workspace:N` binds become numeric reef/bookmark compatibility jumps in Ocean, not pages. Per-output camera/entry hints are cleaned or retargeted on hot-unplug. Reefs default to actual output geometry and remain locally tiled for fast work rather than copying DriftWM's native-size snap-cluster model.
- Completed spatial-roadmap S2's shared placement boundary. `src/tide_core/placement.rs` now defines the model-neutral `PlacedWindow` scene record shared rendering consumes: a window handle, global logical rectangle, fractional per-output view transform, authoritative-versus-preview role, committed-versus-fit content sizing, tiled/floating geometry class, and normal/fullscreen stack band. Classic is the first producer, translating its active Smithay `Space` plus bounded swim-neighbor previews into one front-to-back placement list. Both visible backends, screenshots/screencasts, water/frost backdrop capture and replacement, automatic visual depth, shadows/borders/rounding/window animations, and grouped tab strips now consume that same list instead of rediscovering workspace ownership and camera offsets independently. This keeps Classic workspaces and swim details outside the renderer and gives Ocean a concrete producer boundary for S3 without duplicating the visual pipeline. The scene is rebuilt from existing bounded state per frame; it adds no retained window registry, texture, framebuffer, or idle work. Two focused tests cover final view-transform rounding, alongside the existing swim/render suites.
- Added the opt-in Classic Depth Deck, the first implementation slice of TideWM's approved two-engine spatial design. `classic_depth { enabled = false }` is independent of automatic visual `depth { }` and all water effects. `depth-down`/`depth-up` are the workspace-like fast path: they rotate the focused tile through its workspace's deep windows in opposite directions, with the first Down parking the focused window when the deck is empty. Every action must be bound explicitly in Waves; while the feature is disabled, declared depth actions are removed from keyboard matching rather than swallowing keys as no-ops. `sink-window` remains the explicit park action, while `dive`, `depth-next`/`depth-prev`, `depth-select`, and `depth-cancel` provide a static title-card navigator. Direct moves use a new optional vertical pressure-wave transition (top-to-bottom for Down, bottom-to-top for Up): one analytical full-output shader element with undulating wake bands and bubble glints, no captured texture/framebuffer, configurable duration/color/alpha, and no idle frame cost. Recall swaps the selected deep window into the focused tile's exact layout leaf and parks the displaced window in the same deck slot, or inserts it normally when no compatible tile is focused. Grouped and geometry-override windows are deliberately unchanged in v1. Parked-window lifecycle is integrated with xdg unmap/destruction and preferred-output lookup, and hot-disabling the feature restores every parked window to its owning workspace tree. The separate future Ocean engine remains workspace-free; it does not replace Classic.
- Completed spatial-roadmap S0's continuous lateral workspace bridge. `SwimCamera` (`src/visual/swim.rs`) still keeps the existing per-output numbered workspace model authoritative, but `swim.neighbors` is now consumed: during a pan, only adjacent workspace strips intersecting the viewport are assembled from `Layouts` and `floating_workspace` and drawn alongside the active strip. Tiled, floating, fullscreen, maximized, pseudo-tiled, and grouped-window tab-strip content therefore slides into view before the half-spot crossing instead of exposing blank wallpaper. Neighbor windows remain absent from Smithay `Space`, preserving focus, hit testing, IPC visibility, protocol activation, and `apply_workspace_switch`'s established hide/show semantics; at rest no neighbor entries are selected or rendered. Hidden buffers are render-scaled to their current target geometry so an output/layout change cannot leave a stale-sized preview. The camera continues to advance the real workspace live at half a spot through `switch_workspace_immediate`, spring the residual offset to rest on release, respect scratchpad/overflow resistance, and yield to explicit gesture actions. The focused swim suite now covers 23 cases, including neighbor direction, configured bounds, idle-zero-work selection, and workspace edges. The real `GestureSwipeBegin/Update/End` path still requires a udev/libinput touchpad pass because nested winit cannot emit those events.
- Manual per-row/per-cell resize for cascade layout (`CascadeState`, `CascadeHit`, `src/grabs/cascade_resize_grab.rs`), completing the feature. A direct border drag (no modifier, `cascade_hit_test`) or a modifier+body drag on a tiled window (`cascade_resize_splits`, up to two boundaries for a two-axis corner-style drag) now adjusts a row's height or a cell's width, mirroring BSP's `hit_test_split`/`resize_splits`/`TileResizeGrab`/`TileWindowResizeGrab` shape but addressing a grid position instead of a tree path. Unlike BSP's connected-vessel propagation, a cascade drag only ever touches the two neighbors either side of the dragged boundary (`apply_paired_ratio`, the two-way version of `set_ratio`'s single split, redistributing the pair's own combined share with a 5%-of-combined floor on each side rather than 5% of the whole axis). Reflow behavior is row-scoped persistence: opening or closing a window re-resolves the row/cell partition, but any row whose window count didn't change keeps its manual ratios -- only the row that actually gained or lost a window resets to an equal share (`resolve_cascade_state`). `Layouts::layout()` stays read-only and resolves a state fresh each call without storing it (it has several read-only callers beyond the render path, e.g. ripple/animation anchoring and click-target lookups, discovered by trying to make the whole method `&mut self` and watching the compiler enumerate every caller); a new explicit `refresh_cascade_state`, called once per output from `retile_with_viscosity` right before its own `layout()` call, is the only place this bookkeeping actually advances. Unit tests cover row-scoped persistence across a reflow, the combined-share clamp, and manually asymmetric ratios still tiling exactly with no rounding gap. A nested smoke test confirmed cascade's ordinary rendering is unaffected by the refactor. Actual drag feel is not verified -- no pointer-drag injection is available in nested development, the same documented limitation as viscosity, connected-vessel resize, and sway.
- Cascade layout (`LayoutAlgorithm::Cascade`, `src/tide_core/layout.rs`), a third tiling algorithm alongside BSP and master, and the render roadmap's last unbuilt identity feature (renamed from its working name "basin-fill" in a design conversation with the maintainer). Windows wrap left to right, top to bottom into rows; the row count is chosen by scoring every candidate from one to the window count and picking whichever makes the resulting grid's column/row ratio land closest to the output's own aspect ratio, so an ultrawide monitor gets fewer, wider rows and a portrait one gets more, narrower ones. Row heights and each row's cell widths are computed from whatever space remains, the same rounding-gap-free pattern `layout_master`'s stack already uses on one axis, applied here on both. `default_layout = cascade` and the `layout:cascade` action select it; no default keybind is bound to it. Unit tests cover the zero/one-window cases, exact full-area tiling with no gap or overlap across a run of window counts on a non-round output size, row-count adaptation across wide/ultrawide/portrait aspect ratios, and the front-loaded remainder distribution. Verified live in a nested session: five real `kitty` clients on a near-square output landed in the predicted 3-row `[2, 2, 1]` arrangement.
- IPC event-stream/subscribe mode (`src/tide_core/ipc.rs`), Phase R3 of the render/visual-identity roadmap. The control socket was request-response only before this; it now also accepts `{"request": "subscribe", "events": [...]}` on a fresh connection, converting it into a long-lived push connection instead of a one-shot reply -- the intended path for a reactive widget (a waybar module, an eww `deflisten`, a QuickShell socket reader) that shouldn't have to poll `outputs`/`workspaces`/`windows`/`focused-window`. Omitting `events` (or sending an empty list) subscribes to all six channels; the ack echoes the resolved channel list so a typo'd filter is visible at handshake instead of silently matching nothing. Six emit chokepoints fire `window-opened`/`window-closed`/`window-changed`, `workspace-changed`, `focus-changed`, `urgent-changed`, `depth-changed`, and `config-reloaded` exactly where each becomes authoritative, not from the interactive keybind paths that happen to trigger them. A subscriber's unwritten-bytes queue is capped at 256KiB; exceeding it, or any write failure, retires the subscriber and its calloop sources rather than growing memory or leaking a source. Unit tests cover the filter rule, wire-format (de)serialization, and the kind/event-name mapping for every event variant. Verified live in a nested session with a throwaway socket client: accurate `workspace-changed` events from real `tidectl` actions, and correctly-ordered `focus-changed`/`window-opened`/`window-closed`/`focus-changed{null}` events from a real `kitty` client mapping and closing, with PSS completely flat across twenty connect/disconnect cycles and a forced ungraceful (RST) disconnect. Documented in `DOCUMENTATION.md`. Real-hardware (udev) verification remains, same as other IPC-adjacent work.
- Per-window depth/buoyancy override, the roadmap's other originally-scoped Phase R3 item. `rule { depth = false }` pins a matched window at tier zero forever -- it never dims or sinks under the automatic attention-depth model (Phase R1) regardless of inactivity, useful for a widget or player the user always wants live; `rule { depth = true }` affirms the normal automatic behavior (mainly useful to override an earlier matching rule's `false`). Last matching rule wins, same fold every other `Option<bool>` rule field uses; unset falls back to the global `depth { enabled }` value. Resolved live per window in `update_window_depths`'s existing 10Hz tick rather than cached at map time, so a hot-reloaded rule change takes effect on the next tick. Verified live in a nested session with a shortened `sink_after_ms`/`tier_interval_ms` and the IPC event-stream: an exempt window produced zero `depth-changed` events over 12 seconds of idle time while a matching non-exempt window sank through tier 1 and tier 2 as expected, with PSS unaffected. Documented in `DOCUMENTATION.md`.
- Optional floating-window sway (`src/visual/sway.rs`), the last mechanical Phase R2 slice. Dragging a floating window sideways now kicks a damped lateral oscillation, so the window swings side to side and settles back like it is sitting in water while the pointer keeps full authority over its real position. The offset is a closed-form function of the time since the last kick (`A·e^(-damping·t)·cos(2π·frequency·t)`), not a per-frame integrator: each drag step samples the current swing and adds the configured fraction of the pointer delta to it, so a continuous drag never accumulates unbounded displacement (`max_offset` caps it) and a settled window stops requesting frames entirely. Logical geometry, focus, and hit-testing stay immediate; only the shared render sample picks the offset up, which means surfaces, popups, borders, shadows, glass, depth overlays, screenshots, and transition captures all see it through the one existing element walk. The mechanic is explicitly opt-in: `sway { enabled = false }` by default, with `response`, `max_offset`, `frequency`, and `damping` knobs and a last-match-wins `rule { sway = true|false }` per-app override; `water_effects = false` remains the master bypass. State is one small record per swaying window, pruned by the shared animation clock at rest and evicted on unmap/destroy. Unit tests cover the oscillation shape, decay-to-rest, kick continuity and the displacement cap, plus config parsing/clamping/rule precedence and generated defaults. Smoke-tested in a nested session (clean startup and hot reload with the block enabled); nested drag-feel tuning and a real-hardware pointer pass remain, same as the other grab-touching slices.
- Connected-vessel BSP resize redistribution, the second mechanical Phase R2 slice. Direct split-border drags, modifier-right-drag tiled resize, and keyboard resize now drive a fixed chain containing the selected split plus parallel ancestors. The primary receives full pressure; each ancestor receives `falloff ^ tree-distance`, capped by `connected_vessels.max_splits` (four by default), while perpendicular splits stay fixed. Window-body and keyboard paths carry the target leaf's side at every ancestor so positive motion grows a right/bottom child instead of accidentally shrinking it; direct border drag keeps literal pointer direction. Ratios, spans, paths, and topology revision are captured at gesture start, preventing feedback math or stale paths after tree/bias changes. `connected_vessels { enabled, falloff, max_splits }` tunes the effect; `enabled = false`, `falloff = 0`, or `water_effects = false` restores one-split behavior, and master layout remains unchanged. The active grab owns only a bounded handle vector with no persistent history or render resources. Unit tests cover geometric damping, side-aware signs, pixel-to-ratio conversion, config parsing/clamping, and generated defaults. A release nested test forced four windows into one horizontal BSP chain, then grew the focused rightmost tile through keyboard resize: all three boundaries moved, with the root changing least and the nearest boundary most, and the session measured 116,635KiB PSS with 0KiB swap. Pointer-feel tuning and real-hardware verification remain.
- Interactive move/resize viscosity (`src/visual/viscosity.rs`), the first mechanical Phase R2 slice. The global `viscosity` value controls refresh-rate-independent exponential damping from `0.0` (immediate) through `4.0` (slowest), defaults to `1.0`, and can be overridden per app with `rule { viscosity = ... }` using the existing last-match-wins rule fold. All five pointer-grab paths use it: floating move, floating edge/modifier resize, tiled drag-to-swap, direct BSP split-border resize, and modifier-drag tiled resize. Logical geometry, layout ratios, drop hit-testing, and XDG resize targets still update immediately; only the shared render rectangle follows, so input never chases delayed state. Re-targeting samples the current on-screen rectangle first, including when an unrelated retile occurs mid-gesture. Each active mapped window keeps one small record with no motion history, texture, framebuffer, or per-frame allocation; the shared animation clock prunes it after settling and mapped-lifecycle cleanup evicts it on unmap/destroy. `water_effects = false`, global `viscosity = 0`, or a per-rule zero restores the immediate path, while tiled resize falls back to the ordinary layout-movement animation. Unit tests cover half-life behavior, interruption continuity, the zero path, global/rule parsing, clamping, and rule precedence. Nested visual tuning and real-hardware pointer-grab verification remain.
- Layout movement now interpolates window position and size as one interruption-safe rectangle. A retile begins from the current on-screen geometry even when another animation is still running, then non-uniformly scales the already-imported client surfaces directly toward the new layout slot. Popups, rounded clipping, borders, shadows, frost/water glass, depth overlays, close snapshots, visible winit/udev frames, and every capture path use the same sampled size. This adds no framebuffer or texture cache. `movement { animate_size = true|false }` controls it and defaults on for every animation preset; `resize`, `size`, and `animate-size` are accepted aliases. The maintainer manually verified rapid open/close retiles in the release nested backend: the surviving window, border, and shadow resized together without snapping or flicker. The two-Kitty session measured 118,408KiB PSS with 0KiB swap.
- Window lifecycle and layout-motion animation timing completes the next R2 foundation slice. The global `animations { }` block has independent `open`, `close`, and `movement` sub-blocks with enablement, duration, logical-pixel travel, start/end opacity, built-in easings, and CSS-compatible `cubic-bezier(x1,y1,x2,y2)` curves, plus a shared slowdown multiplier. Geometry and opacity can use separate durations and curves. Lifecycle origins can use a fixed offset, force an output edge, or choose the nearest edge with the same midpoint-distance and tie-order behavior as Hyprland's unforced `slide`. Named `tide`, `wave`, `riptide`, and `hypr-smooth` presets establish adjustable baselines; `hypr-smooth` mirrors the maintainer's real 300ms open/close geometry, 400ms fade and movement clocks, and exact custom Béziers. TideWM's trajectories can add one broad perpendicular swell or a configurable decaying wave over the ordinary eased path; amplitude, cycles, and decay remain independently tunable per transition. Logical focus/input/layout state changes immediately, and interruption-safe movement retargets from the real on-screen position. Closing now transfers the last already-imported surface textures from the normal frame walk into a bounded snapshot, covering both null-buffer unmap and direct xdg-role destruction while allowing Smithay to release live client state normally. The snapshot clones GPU handles rather than copying a window into a new framebuffer. Open/move transforms cover client surfaces, popups, rounded clipping, borders, shadows, water/frost glass, depth overlays, visible winit/udev output, screenshots/screencasts, and workspace-transition captures. Animation state is bounded to mapped windows plus in-flight closing windows and is pruned by the shared redraw clock even when an output is not presenting.
- Polished impulse presets replace the old debug-like circle/box look as the default: `water-drop` layers concentric wavefronts and an impact crater, `jelly` visibly jiggles an organic membrane, `bubble` adds a double rim and moving highlight, `splash` draws a lobed crown with spray peaks, and `tide` flows several wave bands through one impulse. `legacy` preserves the original stackable ring/square/droplet/cross renderer, and assigning `shapes` selects it automatically for compatibility. `map_preset`, `focus_preset`, and `urgent_preset` can choose a different appearance for each event. Automatic focus during initial map is coalesced into the map event by default, preventing the map and focus appearances from stacking; `focus_on_map = true` deliberately restores the layered look, while later real focus handoffs always animate normally. Two-color gradients plus `glow`, `wobble`, and `detail` controls remain globally and per-app adjustable. Adaptive sizing supports fixed pixels, window diagonal, width, height, shortest side, or longest side with scale and min/max clamps. New top/bottom/left/right/nearest-edge anchors have adjustable along-edge position and signed inward/outward distance. Reusable `ripple_preset <name> { }` blocks can contain every ripple field, inherit another named preset, and be selected globally, per trigger, or per app. Cycles and missing names degrade safely. Every polished preset is one bounded analytical shader element with no textures, buffers, or per-frame allocations.
- Configurable compositor mouse modifier via `pointer_modifier` (`mouse_modifier` and `drag_modifier` aliases). Left-drag moves floating windows or drag-swaps tiled windows; right-drag resizes either. It accepts Super/Alt/Ctrl/Shift combinations, checks physically-held keys to stay safe in nested sessions, hot-reloads, defaults to Super for existing configs, and the generated config points it at `$mod`.
- Rounded client geometry and analytical gradient borders (`src/visual/decoration.rs`), completing the familiar visual half of Phase R2. The global `rounding { }` block supports one radius or independent CSS-order corner radii, Hyprland-style superellipse `power`, physical-pixel antialias width, real client clipping, floating-only scope, and fullscreen opt-in. Sparse `rule { rounding { } }` overrides merge field by field; `corners`, `geometry_corner_radius`, `clip_to_geometry`, and shorthand radius/on/off forms are accepted. The texture override follows niri’s clipped-surface architecture: texture coordinates are mapped back into the toplevel geometry while each main surface/subsurface element draws, and real xdg-popups remain separate and unclipped. The same resolved geometry now shapes borders, water/frost glass, and zero-radius shadows, preventing square effect layers from leaking through transparent corners. The global and per-app `border { }` blocks expose width, outside/center/inside placement, independent active/inactive/urgent start/end RGBA colors and opacity, gradient angle, radius offset, antialiasing, scope, and opt-in rotation/pulse animation. Focused, inactive, and urgent animation gates are independent; inactive borders can remain moving, stay visible but static, or disappear for a focus-ring-only setup. Equal endpoints make a solid border. Borders are one analytical pixel element per window with no textures or growing cache; static borders remain damage-driven, while animated borders use the shared redraw clock and an advancing commit counter. Popups → border → clipped surface → glass → shadow ordering is shared by winit, udev, screenshots/screencasts, backdrop captures, and workspace-transition captures. Release nested AMD GLES screenshots verified asymmetric clipping on transparent frost and opaque tiled clients, active aqua and dark inactive gradients, shadow/glass radius alignment, and live gradient advancement. The two-window animated session measured 107,494KiB PSS and 0KiB swap. Standalone udev compiles through the same path but still needs real-hardware visual verification.
- Adjustable analytical drop shadows (`src/visual/shadow.rs`), the second Phase R2 decoration. TideWM combines niri’s CSS-like softness, signed spread, offset, draw-behind behavior, and active/inactive colors with Hyprland’s range aliases, render-power falloff, sharp mode, and scale. TideWM adds a configurable aqua urgent/bioluminescent state, independent active/inactive/urgent opacity multipliers, per-shadow corner radius, `floating_only`, and an opt-in fullscreen path. The global `shadow { }` block is inherited by sparse per-app `rule { shadow { } }` overrides; multiple matching sub-blocks merge field by field, and `shadow = on|off|none` is a shorthand. Colors retain alpha and accept CSS/Hyprland compact/legacy forms. Shadows are fixed-cost signed-distance fields with no shadow textures, blur framebuffers, or growing cache. `desktop_render_elements` now returns the renderer-concrete output element enum so each shadow can be placed immediately behind its own surface tree rather than in one incorrect all-shadows layer; glass-replaced floating windows get the same surface → glass → shadow ordering. Visible winit/udev frames, screenshots/screencasts, backdrop captures, and workspace-transition captures therefore share the effect. `draw_behind_window = false` is the color-safe default: the shader cuts out the actual window body, preventing the gray/cyan full-window filter previously seen through translucent apps. Shadows are ordinary decoration and remain enabled when `water_effects = false`. Unit tests cover the shader contract, every tuning field, RGBA parsing, sparse per-rule inheritance, and multi-rule merging. Verified in a release nested AMD GLES session with a centered client-native-alpha Kitty over an opaque control: the focused preset produced the configured soft aqua outside falloff with no shadow color across the client body/text; `cycle-focus` changed it in-place to the configured dark inactive shadow. The session measured 115,786KiB PSS and 0KiB swap. Standalone udev wiring compiles and shares the same element walk, but still needs a real-hardware visual pass.
- Frost and transparency tuning is now fully rule-aware. Every global `frost { }` field can be overridden per app with `rule { frost { } }`; matching blocks merge field by field over the global baseline. The bounded shader now exposes blur radius and strength, independent processed-layer opacity, saturation, contrast, brightness, banding-reduction noise and scale, vibrancy with a dark-pixel bias, optional tint color/alpha, and rounded-edge radius/softness. Neutral defaults (`tint_alpha = 0`, saturation/contrast/brightness `1`) add no color wash. The extra controls stay in the same fixed 25-tap pass and allocate no new textures. Window rules also gained `active_opacity`/`focused_opacity`, `inactive_opacity`/`unfocused_opacity`, and `fullscreen_opacity`; they multiply the existing base `opacity`, select at render time from real focus/fullscreen state, and therefore update without remapping the window. Fullscreen takes priority. This follows the useful parts of Hyprland's active/inactive/fullscreen opacity and contrast/noise/vibrancy model plus niri's per-window background-effect overrides, while preserving TideWM's existing last-rule-wins and bounded-render design. Release tests cover parsing, per-rule inheritance, and state-multiplier priority. The expanded neutral per-app frost was visually inspected in a nested AMD GLES session with Kitty client-native background alpha: glyphs remained opaque, no tint overlay appeared, and the backdrop stayed blurred. The active session measured 114,193KiB PSS with no swap.
- Selectable frosted glass (`src/visual/frost_glass.rs`), the first Phase R2 decoration. A floating-window rule can now choose `glass = frost`, keep the existing `water` refraction, or use `none` for ordinary transparency. Explicit glass modes work with client-provided surface alpha, the preferred path because a terminal such as Kitty can make only its background translucent while keeping glyphs fully opaque. TideWM’s compositor `opacity` still multiplies the complete client surface; for backward compatibility, setting it below one without an explicit mode continues to imply water glass. The global `frost { }` block controls enablement, physical-pixel radius, saturation, brightness, tint color, and tint alpha; tint alpha defaults to zero for neutral, color-free frost while remaining adjustable. Hot reload re-resolves mapped windows and releases stale captures. Frost reuses R0.5’s pre-frame, reusable window-sized backdrop texture and runs a bounded 25-tap Gaussian/color pass with no additional per-frame texture allocation. The initial sparse 13-tap candidate was rejected during screenshot inspection because it produced stepped duplicate images around the wallpaper logo; the dense 5×5 weighting replaces those ghosts with overlapping samples. Capture work is limited to floating windows whose selected mode will actually consume it, and the first successful capture requests exactly one follow-up frame so an otherwise-static desktop cannot stall before displaying glass. The visible DRM/udev path uses the same shared glass replacement and pre-frame backdrop capture as winit; screenshots and workspace-transition captures share mode selection. `water_effects = false`, `frost.enabled = false`, deep schematic windows, and `glass = none` bypass the work. Unit tests guard the shader/tap contract, all frost config fields, mode parsing, and last-rule-wins behavior. Verified in a release nested session by capturing and directly inspecting the frosted output: backdrop edges softened while client-native alpha kept terminal glyphs fully opaque. The active frost window measured 108,587KiB PSS with no swap, far below the 1.5GiB target. Standalone DRM wiring compiles but has not yet had a real-hardware visual pass.
- Automatic attention depth and buoyancy (`src/visual/depth.rs`), completing the first Phase R1 identity slice. Every mapped window starts at tier zero, sinks to tier one after configurable inactivity with reduced live-content opacity and an analytical cool-water wash, then switches to a cached box-and-title schematic at tier two and below. Focus, clicking, or keyboard input returns it to the surface immediately. Urgent windows keep a configurable cyan bioluminescent border through every tier. The global `depth { }` block exposes enable, timing, maximum tier, live opacity, wash, schematic, border, and urgent colors/alphas; `water_effects = false` remains the master bypass. State is bounded to one timestamp/tier/element identity per mapped toplevel, deep schematic buffers are evicted on resurfacing or unmap, and the backend timer’s inactivity scan is throttled to 10Hz. Visible winit/udev frames, screenshots, and workspace-transition captures all share the same depth replacement path. A release nested test used two-second tiers: the user observed the cool wash, schematic replacement, and immediate keyboard buoyancy working in sequence. The active schematic added about 4MiB PSS in that output size; two consecutive ten-cycle cache release/rebuild batches ended at exactly the same 131,671KiB PSS reading, with no per-cycle growth. Unit tests cover timing boundaries, cap/disable behavior, shader uniforms, config parsing, and generated defaults.
- Optional synchronized workspace motion for the water/glow transition. `workspace_motion = true` captures the incoming desktop as well as the outgoing one, then slides both edge-to-edge in the configured wave direction while the procedural effect stays above them. `workspace_motion_delay_ms` controls how long the water leads before desktop movement begins (`100`, `200`, and `300` are 0.1, 0.2, and 0.3 seconds); motion then eases across the remaining transition lifetime. It is disabled by default because the incoming capture raises the bounded transient allocation from one to two ARGB8888 full-output textures per actively transitioning output: about 15.8MiB total at 1080p or 63.2MiB at 4K. A failed second capture safely falls back to the original static incoming workspace rather than cancelling the switch.
- Captured wave workspace transitions (`src/visual/workspace_transition.rs`), the third visible piece of Phase R1. A user workspace action captures the outgoing desktop after its submitted frame and keeps the incoming workspace live underneath. The default `style = water` is a real two-stage full-screen transition: a procedurally shaded body with moving caustic streaks, a curling/scalloped foam crest, and spray floods across the outgoing workspace; once water covers the complete output, its trailing edge continues in the same direction to reveal the incoming workspace. The earlier slimmer colored sinusoidal boundary remains available as `style = glow`. Forward and backward switches use opposite directions by default (`direction = auto`), or either direction can be forced; compositor chrome remains live above both styles. The default water body opacity is `0.88`, leaving the workspace subtly visible beneath it. Protocol-driven toplevel activation retains an immediate internal switch path so focus can still move to a hidden surface in the same dispatch. Transient state is bounded to one pending target and one ARGB8888 full-output texture per output by default (about 7.9MiB at 1080p or 31.6MiB at 4K); optional synchronized workspace motion adds the second bounded texture documented above. Newer requests replace rather than queue, and completion, lock entry, output removal, or another switch releases the entire transition. Both procedural styles are analytical shaders and allocate no textures beyond those captures. `water_effects = false` bypasses capture and animation completely. Winit, udev, and the separate screenshot path all carry the transition element. The `workspace_transition { }` block exposes `enabled`, `style`, `duration_ms`, `speed`, five easing curves, automatic/forced `direction`, wave geometry, shared water/front color, glow core/halo appearance, and water body opacity/depth, foam color/size/opacity, spray, and turbulence. Hot reload applies tuning to the next switch; disabling the block clears active/pending state without suppressing water-glass or ripples. Verified live in a release nested session in both directions, with exaggerated pink/green glow fronts, and with the water body visibly filling the output; the user approved the water look and requested a faster 600ms personal preset. The isolated `water_effects = false` session switched immediately, and ten completed capture cycles settled within 0.5MiB PSS of the pre-cycle reading rather than growing per switch. Unit tests guard the shader contract, direction mapping, config parsing/defaults, and texture-cost arithmetic.
- Ripple customization (`config::RippleConfig`, parsed from a new global `ripple { }` block and per-app `rule { ripple { } }` sub-blocks, matching the same precedence shape other rules already use). The droplet ripple shipped in the previous entry was a single hardcoded look -- now every visual knob is tunable: shape (`shapes = ring square droplet cross`, multiple shapes layer concurrently), color (`color = #RRGGBB` hex), peak radius, outline thickness, lifetime (`duration_ms`), peak transparency (`peak_alpha`), easing curve (`ease = linear|cubic-out|cubic-in-out|quad-out|exp-out`), anchor point (`anchor = center|cursor|topleft|topright|bottomleft|bottomright` plus an `offset = <dx>x<dy>`), z-order (`layer = above-all|above-windows|below-windows|below-all` so a ripple can sit over everything, over windows, between windows and wallpaper, or behind the wallpaper), and which events fire one (`triggers = map focus urgent`, map-only by default since every-focus-change ripples can feel busy). Per-app `rule { ripple { } }` overrides merge over the global block field-by-field so a rule can set just one knob and inherit the rest, and `rule { ripple = none }` is a one-line shorthand for "no ripple on this app." The shader was restructured into a single branching fragment program with a `u_shape` uniform (0=ring, 1=square, 2=droplet, 3=cross) rather than four compiled programs -- a ripple with multiple shapes produces one render element per shape per frame sharing the same bounding square, alpha, and tint. Radius easing applies to the progress value (not the alpha fade, which stays quadratic regardless -- an eased radius on top of an eased alpha reads as impact+bounce rather than water). Alpha handling switched to pre-multiplied (`vec4(u_tint * a, a)`) to match the `water_glass` shader's blend convention. The focus-change trigger is wired up: a ripple fires at the newly-focused window's configured anchor only on a real window-to-window handoff (not on the very first focus, where it would be redundant with the map ripple, and not on focus-dropped-to-None, which is noisy). The urgent-hint trigger parses but has no producer wired yet -- landing that needs xdg-protocol urgent-hint detection, which is a separate piece of work. `water_effects` remains the master identity toggle; `ripple { enabled = false }` is the per-scope kill, and both are checked at spawn time so either can suppress a ripple. Hot-reload picks up ripple config changes automatically (the whole `Config` struct is swapped on `Config::reload`). All three render paths (winit, udev, and the separate screenshot capture in `capture.rs`) now splice ripple elements by their configured layer: AboveAll frontmost, AboveWindows between chrome and windows, BelowWindows between windows and wallpaper, BelowAll at the very back. Unit tests cover the shader-source guard, easing monotonicity/boundedness across all five curves, lifetime/geometry, and per-shape element multiplicity. Live visual verification of the new knobs is the user's next nested-session step.
- Impulse ripple (`src/visual/ripple.rs`), the second piece of Phase R1's identity slice: one shared primitive for a radial disturbance from a point, decaying over time. The first trigger wired up is a window mapping -- a droplet impact at the window's center, the most universally recognizable "water" cue and the easiest to verify (open a window, see the ripple). Focus-change and urgent-hint triggers are explicit later scope, see AGENT.md's Phase R1 entry. The primitive is purely analytical: closed-form radius/alpha given elapsed time, no per-frame simulation. Radius uses ease-out cubic (fast expansion that decelerates as it approaches peak, the shape a real droplet impact's wavefront makes on a still surface -- energy radiating outward against increasing circumference); alpha uses a quadratic fade so the ring stays visibly energetic for the first half and vanishes rather than trailing into noise. Visualized through a procedural GLES pixel shader (Smithay's `compile_custom_pixel_shader` / `render_pixel_shader_to`, confirmed in the pinned rev when this work started) that draws a soft expanding ring with a fixed 8-pixel half-width, so the ring's visual thickness stays constant as it grows rather than scaling with the element's bounding square. Default tint is pale cyan (TideWM's identity color); default peak radius 220 logical px; default lifetime 650ms. A new `Ripple` variant on `OutputRenderElements` carries the per-frame render element, which meant making the enum's renderer-concreteness decision (already taken for water-glass) carry through naturally. `Smallvil::ripples: Vec<Ripple>` is bounded by a 16-active-ripple cap (`MAX_ACTIVE_RIPPLES` in `spawn_window_map_ripple`) so rapid window mapping can't grow it unboundedly; finished ripples are `retain`-pruned as a side effect of every `ripple_frame_elements` call; `has_active_animation` now returns true while any ripple is still in flight, so both backends' idle redraw-arming loops keep the compositor ticking for the lifetime of each impulse (the same hook the toast fade already used). Render placement: above windows but below toast/overview/picker/tab-strip chrome in both backends' element chains, plus the separate screenshot capture path in `capture.rs::render_one_capture` -- without that, a screenshot mid-ripple would silently drop the ring from the captured frame, the same "separate render path forgot the new effect" bug class water-glass already addressed and session-lock's element ordering burned once before either. Gated on the existing `water_effects` config toggle, same as water-glass: both are R1 effects that aren't meaningful with the identity off. Build- and unit-test-clean (84 tests passing, including shader-source guards and lifetime/geometry tests for the new primitive); live visual verification in a nested session is the user's next step.
- Water-glass (`src/visual/water_glass.rs`), Phase R1 of the render/visual-identity roadmap -- the first thing this roadmap produces that's actually visible on screen, and the first thing to sample the backdrop captured in R0.5. A floating window with an `opacity` window rule below 1.0 now renders its captured backdrop through a custom GLES fragment shader that perturbs the sample coordinate with a small position-based sine/cosine offset, giving a wavy refracted look instead of the flat content that would otherwise show through a semi-transparent window. Triggered by reusing the existing `opacity` rule rather than adding a new config key, since "what shows through a semi-transparent window" is exactly what that already means. The water-glass layer draws fully opaque at the window's own rect behind the window's own (semi-transparent) surface element: without that, the real undistorted backdrop would still show through underneath the distorted copy and read as a ghost rather than glass. The shader is deliberately static (no time uniform) for this first cut -- animating the ripple is a later polish pass once something is driving it through the R0 `Animation` clock. To make this possible at all, `OutputRenderElements` (the per-backend element enum both visible-frame loops and the screenshot path thread through) had to drop its generic-renderer parameter and become concrete over `GlesRenderer`: a `WaterGlass` variant draws via a custom `GlesTexProgram`, which has no generic-renderer equivalent. The enum was already only ever instantiated with `GlesRenderer` (there is no second renderer backend in this codebase), so making both concrete costs nothing in practice. `desktop_render_elements`'s `skip: Option<&WlSurface>` simultaneously became `skip: &[WlSurface]` so the same walk can pull every water-glass-eligible window out of its normal z-slot at once, not just one -- more than one can be eligible on the same output. Eligible windows (water-glass layer + their own semi-transparent surface element on top) get prepended ahead of the rest of the space walk, putting them topmost among windows for this first cut -- real multi-window z-order among them is deliberate later scope, see `water_glass.rs`'s module doc. The separate screenshot render path (`capture.rs::render_one_capture`) received the same water-glass substitution, not just both visible-frame loops: without it a screenshot of a water-glass window would show its plain unrefracted content instead of what's actually on screen, the exact "separate render path forgot the new effect" bug class this codebase already hit once with session-lock. `BackdropCapture` (`backdrop.rs`) now carries a stable per-window `Id` and an incrementing `CommitCounter` alongside the texture, so a `WaterGlassElement` built from it reports the right identity to the damage tracker -- a fresh `Id` every frame would leak an orphaned entry in the tracker's per-element bookkeeping for every frame this window is water-glass-eligible, never pruned. Same gating as R0.5's capture: `water_effects` config toggle off suppresses the whole thing. Build- and unit-test-clean (80 tests passing including a new shader-source guard for the substitution point and required uniforms); live visual verification in a nested session is the user's next step (per the project's standard nested-first testing loop). Two further R1 pieces remain after this: the impulse-ripple primitive and the first-pass depth/buoyancy model.
- Backdrop capture (`src/visual/backdrop.rs`), Phase R0.5 of the render/visual-identity roadmap: `capture_backdrop` renders whatever sits behind a floating window's rect into an offscreen texture, the shared plumbing both the familiar frosted-glass blur and TideWM's own water-glass refraction will sample from once their shaders land (Phase R1/R2). `desktop_render_elements` gained a `skip` parameter so the "behind" list is built by walking the real element composition with the target window omitted, not by filtering an already-built list -- the same front-to-back z-order this project's session-lock element-order bug already burned once. Capture runs after the visible frame submits (same FBO-only timing `render_pending_captures`'s screenshot capture already established as safe -- interleaving offscreen work before `submit()` previously broke the winit backend's context lifecycle, confirmed live), so a captured backdrop is one frame behind, consumed building the *next* frame -- the same latency real blur-behind implementations elsewhere accept. Captured textures are stored per-window (`Smallvil::backdrop_textures`) and evicted on unmap/destroy alongside `window_opacity`. Nothing samples the stored texture yet -- capture and storage only, gated on the existing `water_effects` toggle (its first real reader). Verified live in a nested session: the captured region's content matched the real screen at the same position and orientation (a distinctly asymmetric wallpaper shape lined up exactly, ruling out the y-flip this codebase has hit once before in the screenshot capture path), the target window's own content was correctly absent from its own backdrop, and the visible frame was unaffected. Checked PSS/CPU across 10 floating-window open/toggle-floating/close cycles: flat, no growth, confirming the eviction path actually prevents the leak a `HashMap<WlSurface, GlesTexture>` would otherwise accumulate. Two open items, see AGENT.md's roadmap section for detail: a faint, unchased residual in the capture-vs-screenshot diff (concentrated on wallpaper detail, not spread uniformly), and fractional output scale is unverified since `scale` overrides are udev-only and this session's testing was nested-only.
- `Animation`, a small shared linear-interpolation primitive (`src/visual/animation.rs`) -- the first piece of the render/visual-identity roadmap (AGENT.md's "Render and visual identity roadmap", Phase R0). Before this, nothing in the codebase interpolated a value over time at all; `toast.rs`'s fade was hand-rolled elapsed-time arithmetic, now rebuilt on top of this instead. `Smallvil::has_active_animation()` (`state.rs`) also replaces the toast-specific redraw check both backends used to duplicate, giving future water/decoration effects one shared place to plug into instead of each growing its own copy in `winit.rs` and `udev.rs`. No user-visible behavior change -- verified live in a nested session via `grim` screenshots: the config-reload toast still shows at full opacity and still fully clears once its lifetime elapses; a shot taken partway through the fade window showed visible partial transparency (not a hard cutoff), though the exact alpha at that point wasn't pinned to a known instant given unmeasured watcher-debounce latency between the config touch and the toast actually starting. Also checked PSS/CPU across 10 rapid trigger cycles (release build, nested): PSS settled ~10MB above pre-first-toast baseline (the toast's own rasterized texture, expected, not this change) and stayed flat across all 10 further triggers rather than climbing per-cycle, CPU stayed ~1.1-1.7% the whole time including mid-fade, and dropped back to the same idle baseline after each toast cleared rather than staying elevated -- no leak, no stuck redraw loop.
- The urgent-hint ripple trigger, the last of the three documented in AGENT.md's Phase R1 entry. Wired into `mark_urgent`, the existing downgrade path for an `xdg-activation-v1` request with a present-but-stale serial (declines to steal focus, marks the window urgent instead). Single-shot for now, matching the map/focus triggers -- a repeating "pulse until acknowledged" is later scope. Verified live with a throwaway two-window `smithay-client-toolkit` test client: map window A (capture its keyboard-enter serial), map window B (steals focus, staling A's serial), activate A with the now-stale token -- confirmed `fresh=false` and a `trigger=Urgent` ripple spawn via TideWM's own debug trace.

### Changed
- Reorganized the Rust source tree by responsibility without changing public behavior. Configuration, state, input, layout, IPC, and the Waves parser now live under `src/tide_core/`; animation, water/decorative effects, and compositor-owned visual UI now live under `src/visual/`. Crate-root re-exports preserve the established internal module paths, keeping this a file-layout change rather than a broad semantic rewrite. Backends, protocol handlers, pointer grabs, capture, screencasting, accessibility, cursor handling, and XWayland remain in their existing locations.

### Fixed
- Ocean IPC state now reflects Ocean ownership instead of leaking Classic/Smithay presentation caches. `outputs` reports `active_workspace: null` plus the live `camera_origin`, `workspaces` is empty because Ocean has no real workspaces, and window entries consistently report `workspace: null`, `output: null`, their non-owning `entry_output` hint, and the real Ocean floating state. A nested two-reef test caught the old inconsistency: a home-reef window appeared output-owned only because its world rectangle happened to overlap the output's presentation coordinates, while an equally valid deep-reef window reported no output and a successful floating conversion still reported `floating: false`.
- Waves bindings are now fully authoritative. Parsed files begin with empty bind and submap tables, so built-in and feature-specific bindings never remain active underneath a user's declarations. Ordinary keys can be held as user-defined helper modifiers in multi-key chords (`P+H`, `P+Ctrl+H`), multiple helper layers can coexist, and bare actions such as `F = toggle-fullscreen` are valid. `Ctrl+Alt+Escape` remains outside the configurable table as the recovery invariant: it temporarily activates known-safe fallback bindings in memory until a successful reload or restart, without rewriting the user's file. The generated example uses Alt as its main modifier, Super for workspaces, Ctrl for Ocean movement, and P as an ordinary helper key; those are examples rather than compositor policy.
- Ocean pointer focus now follows the model-neutral placement order, fixing clicks and hover focus passing through a visually topmost floating window to a tiled window below it. `input.unfocus_on_empty = true` optionally clears keyboard focus when the pointer moves onto empty desktop or Ocean canvas; it defaults off.
- A newly-mapped window matching a placement window rule (`float`, `pin`, `maximize`, `fullscreen`, `pseudo_tile`, or the auto-float heuristic) could receive two protocol configures in quick succession -- the ordinary tiled-size one from `retile()`, then a different-sized one from the placement conversion -- visible on a terminal as a one-frame garble/re-flow of its text grid. `map_toplevel` now withholds the first configure, but only when a second one is guaranteed to follow (`rule.maximize`/`rule.fullscreen`/`rule.pseudo_tile`, or a float/pin/auto-float conversion carrying a rule-provided `position`/`size`); a plain float/pin/auto-float conversion with no rule-provided size still gets the tiled configure, since nothing else would configure it at all. Found on real AMD hardware.
- Locking the pointer (`wp-pointer-constraints-v1`, e.g. Minecraft's mouse look) left the system cursor visibly frozen at its last on-screen position instead of hidden, since neither the udev backend's frame render nor the screenshot/capture path checked for an active lock. Both now hide the cursor for the duration of a lock, the same as a client's own hide request. Found on real AMD hardware.
- The IPC event-stream's `depth` channel never reported a window resurfacing, only sinking. `note_depth_attention` (the immediate tier-zero reset on focus/keyboard input) reset the tier and requested a redraw but never emitted `DepthChanged` -- only the periodic `update_window_depths` tick did, and by the time that tick next ran, the tier was already back at zero with nothing to report as changed. Found by live-testing the just-added per-rule buoyancy override: a subscriber watched a window sink through tier 1 and tier 2 correctly, but switching focus back to it -- confirmed visually snapping back to live content in the same instant via a back-to-back action-plus-screenshot check -- produced no corresponding event. `note_depth_attention` now emits `DepthChanged { tier: 0 }` on an actual reset, matching the periodic path.
- Moving a floating frost/water-glass window no longer displays a backdrop captured for its previous position. Both backends now render the window-sized offscreen capture immediately before binding the visible output, so that same frame samples the current drag geometry while preserving the known winit rule that no FBO work may occur between visible bind and submit. Same-sized recaptures reuse the existing `GlesTexture` instead of allocating a new GPU buffer for every pointer-motion frame, removing the allocation churn that made frost drags hitch as well as the one-frame visual trail that looked like flicker.
- The generated ripple example said `color = #8EDDFF`, but Waves correctly treats a bare `#` as the start of a comment, so uncommenting that line passed an empty value to the color parser. The example now uses bare `8EDDFF`; quoted `"#8EDDFF"` remains valid when keeping the prefix matters. `DOCUMENTATION.md` now carries the complete ripple reference instead of leaving the generated comments as the only catalog.
- The map-ripple's "droplet at the window's center" premise was wrong for ordinary tiled windows since the trigger first landed: `retile()` only sends a configure proposing a tiled window's new size, it doesn't wait for the client to ack and commit a matching buffer, so reading `window.geometry()` synchronously right after (as the map trigger does) saw the window's pre-tile size at its already-updated post-tile location. Every map ripple on a plain tiled window anchored near the gap offset (observed live: `(8, 8)`) instead of the window's real center. Same class of bug as `TileMoveGrab::drop`'s documented "space reflects where this is being moved to, not its real slot" gap; fixed the same way, reading the window's rect from `Layouts::layout()` (the same authoritative target `retile()` itself just computed) instead of `window.geometry()` when the window is tiled and not fullscreen/pseudo-tiled. First-map floating conversions had the same lag through a different path; they now anchor from `FloatingTag::rect`, which already holds the configure target, including an exact rule-provided position and size.
- `ripple { color = #RRGGBB }` silently failed to parse unless quoted: `config.wave`'s grammar strips a bare `#` as a comment outside quotes, so the documented hex syntax only ever worked as `color = "#RRGGBB"`. `parse_ripple_color` now also accepts bare `RRGGBB` (no quotes needed) and Hyprland-style `rgb(RRGGBB)`/`rgba(RRGGBB, AA)`, and a `debug`-level trace now logs a ripple's resolved trigger/color/shapes/layer at spawn so a config value silently not taking effect is distinguishable from the ripple not spawning at all.
- Forming a window group left a dead hole where the absorbed window's tile had been: `group_with` removed that window's leaf from the tree but never retiled, so the group kept its old smaller rect and the freed space sat on screen empty until some unrelated retile happened to run. Every other group path (ungroup, tab promotion, close-cleanup) already ends in a retile; this one now does too. Found during a live IPC-driven test pass on real hardware, where the hole stayed up for seconds until a layout switch healed it.
- Scratchpad entries in `tidectl workspaces` and `tidectl windows` now read `scratchpad` / `scratchpad:<name>` instead of leaking the synthetic internal workspace number (a named scratchpad printed as `workspace=4294963200`). The `windows` query's JSON also gained the same `scratchpad` field `workspaces` already had, so bars and scripts don't need to know the numbering scheme either.
- A live display-manager session logged nothing at all from the compositor: SDDM wires the session's stdout to `/dev/null` and only stderr into `wayland-session.log`, and `tracing_subscriber`'s `fmt()` writes to stdout by default. All logging now goes to stderr, where a session log can actually catch it.
- A screencast-enabled build froze the entire machine (mouse, keyboard, VT switch all dead, power-cycle needed) seconds into a real SDDM login. The startup check that restarts a stale `xdg-desktop-portal.service` ran synchronously before the event loop started -- and the restarted portal's own backend is a Wayland client of this compositor, so the portal waited for a compositor whose only thread was waiting for the portal. The restart job is now enqueued with `systemctl --no-block` and the compositor proceeds straight into its event loop. Root-caused from the journal of the frozen session (the portal stop/start lines were the last thing logged before the hard reset); the fix itself still needs a fresh SDDM login on real hardware to be called verified.

## [0.60.0] - 2026-07-24

First pre-release. The milestone this number marks: the WM foundation is feature-complete and the core of it is now tested on real hardware — AMD end to end (including OBS/Discord screencasting on a standalone session), Nvidia through a full nested-backend pass on an RTX 3060. Next up is a code-optimization pass, then `render/` finally starts: the water effects TideWM exists for.

### Added
- Screencast portal now lists monitor, window, and virtual sources with a compositor-owned picker instead of grabbing the first monitor.
- Touchpad swipe/pinch gestures can trigger any compositor action. Verified live on real hardware (external USB Apple Magic Trackpad and a ThinkPad's built-in touchpad): all four swipe directions and `pinch_in` confirmed, `pinch_out` not yet confirmed. See AGENT.md's Phase M gesture section for the full account.
- Per-window `opacity` window rule.
- `xdg-toplevel-icon-v1` support.
- Named scratchpads: `toggle-scratchpad:<name>` / `move-to-scratchpad:<name>` action variants, any number of them, on top of the existing single scratchpad (which stays the bare `toggle-scratchpad`). Each name is just another reserved workspace under the hood -- same hide/show machinery, no new data structure. The IPC `workspaces` query tags scratchpad entries with a `scratchpad` name field so bars can label or hide them.
- Per-workspace and per-output gap overrides: repeatable `workspace_gaps = <N|name> <pixels>` lines (names resolve through `workspace_name` aliases) and a `gaps` key inside `output` blocks. Workspace beats output beats the global `gaps`.
- Window swallowing: a tiled window matching a `swallow = true` window rule is hidden when a window its process spawned maps, and that child takes over its exact tile; closing the child puts it back in the same slot. PID ancestry is read from `/proc`, so it works for any terminal without shell integration. Verified live in a nested session with grim screenshots: exact-slot replacement and restore, uninvolved tiles untouched.

### Fixed
- Fullscreen windows no longer render beneath layer-shell bars/launchers, in both live frames and screenshots.
- A crashed session-lock client now fails closed (the compositor exits) instead of leaving the session in an unclear state.
- PipeWire screencasting now actually produces frames. The producer stream never called `pw_stream_trigger_process()`, which a `StreamFlags::DRIVER` stream needs to start each graph cycle, so `process()` simply never fired. Verified under the nested winit backend against a real PipeWire daemon with a direct consumer: correct, live-updating frames over the MemFd/SHM path, PSS flat over a sustained stream. See AGENT.md's Screencasting section for the full root-cause writeup.
- Real OBS screencasting over the udev/DRM backend, on real hardware, fixed and verified live: OBS's log showed `pipewire: ... error: no more input formats` (a PipeWire negotiation error), but the actual bug was one level up, in `xdg-desktop-portal.service` itself. A systemd `--user` manager that outlives a session switch (SDDM "switch session", any relogin that doesn't tear the user manager down) keeps whatever `xdg-desktop-portal.service` instance was already running from the previous login, with the previous desktop's `XDG_CURRENT_DESKTOP` baked into its own already-running process environment -- `dbus-update-activation-environment`/`systemctl --user import-environment` (already correct, see the "Session environment" section of AGENT.md) only affect *future* activations, not a process already running. Confirmed live on this machine: the frontend had `XDG_CURRENT_DESKTOP=Hyprland` in `/proc/<pid>/environ` from an earlier Hyprland login on the same systemd user manager, silently routing every screencast request (OBS included) to `xdg-desktop-portal-hyprland` instead of this compositor's own backend -- with no error anywhere on TideWM's side to see, since the request never reached it. `main.rs` now detects this (checks the running frontend's actual `/proc` environment, not just the activation environment) and restarts only the frontend, once, at startup, when it's stale. Discord's own screen-share also confirmed working end to end on the same real hardware session.

- Keys no longer get stuck "held" in a nested session when the host compositor takes keyboard focus mid-chord (e.g. the host's own Super+L lock shortcut): the release the host swallowed left xkb's modifier state -- and the `wl_keyboard.modifiers` every client is told -- carrying a phantom Super, so plain drags acted as Super-drags and kitty decoded typing as CSI-u escape sequences. On host focus loss TideWM now synthesizes releases for everything still marked pressed, the same all-released semantics `wl_keyboard.leave` implies. Found by the Nvidia nested test pass, which also identified the root cause.
- Resizing the nested window (or applying a wlr-output-management transform/scale change) now actually retiles: the layer map's cached usable-area zone was only ever recomputed on layer-surface events, so `retile()` faithfully laid tiles out into the *old* output size while the wallpaper filled the new one. Reproduced live with a host-side resize, fixed by arranging the layer map at both mode-change sites.
- The nested backend now queries the host monitor's real refresh rate (was hardcoded 60Hz for both the advertised mode and the render-loop cadence -- the loop stays a bounded timer, just at the real rate), forwards the host's real scale factor including fractional (was always 1, which mis-sized anything DPI-aware on a scaled host monitor), and titles its window "TideWM" instead of the "Smithay" default.
- Screenshots taken inside a nested (winit) TideWM session are no longer vertically flipped. The output-capture render inherited the output's advertised transform, and the winit backend advertises `Flipped180` purely to cancel its EGL surface's y-orientation at present time -- baking that into the offscreen capture texture inverted the readback. Output captures now render with an explicit `Normal` transform, same as the window-capture path always did, and the capture privacy black-out rects follow the same transform so they stay aligned. Verified with grim in a nested session, full-output and region captures both. The udev backend (a normal, unrotated output) was never affected. Nested screencast frames shared the same pixels, so their orientation changes identically; real OBS/Discord screencasting was verified on udev and is untouched.

### Known issues
- DMA-BUF export is still disabled and still fails on real hardware, unrelated to the fixes above; MemFd/SHM is the supported transport.
- Portal virtual sources mirror the desktop instead of creating a real headless output.
- winit 0.30.13 (upstream, nested backend only) can panic with `failed to get pointer data` when the host changes seat capabilities under it (seen with a host session lock); crashes the nested dev process, not fixable from TideWM's side.
- A lone tiled window not filling the output, seen once in the Nvidia nested pass on a 125% host monitor, could not be reproduced at scale 1 and is plausibly the scale bug fixed above; needs a retest on a fractional-scale host.

## [0.58.0] - 2026-07-22

### Added
- A real `xdg-desktop-portal` ScreenCast backend (`org.freedesktop.impl.portal.ScreenCast`), self-contained, no `xdg-desktop-portal-gnome`/GTK4 chain needed. v1 is monitor-only, one stream, no source picker yet.
- Ships `share/xdg-desktop-portal/tidewm.portal` and `tidewm-portals.conf` for install.

## [0.57.0] - 2026-07-22

### Added
- Persistent on-screen panel for config parse errors, replacing the old timed toast for that case.
- Built-in 4K Tide wallpaper fallback, replaced by any layer-shell wallpaper tool once one is running.
- `wp-security-context-v1`: sandboxed clients can't see session-lock, IME, clipboard, capture, or output-management globals.
- Per-window capture/screencast source selection, and a full-output DMA-BUF screenshot fast path on DRM sessions.
- Daily-use additions: `resize-*` actions, IPC batch requests, regex window matching, initial fullscreen/maximize rules, per-window `block_capture`.

### Fixed
- Nested sessions no longer leak the host compositor's desktop identity into spawned children.
- Interactive move/resize now needs a real held Super key, not just a latched modifier.

## [0.56.0] - 2026-07-22

### Added
- Output screencasting over PipeWire (SHM-backed).
- AccessKit/AT-SPI tree for TideWM's own UI: workspaces, overview, toasts.
- Compositor workspace swipes on the touchpad.
- Primary-selection protocol support.

### Fixed
- Floating-window output-disconnect migration, popup null-buffer lifecycle, touch-tap focus, capture cursor parity.
- Process lifecycle hardening: children are reaped via SIGCHLD, IPC/capture/DBus connections get bounds and idle timeouts.

## [0.55.0] - 2026-07-22

### Added
- `org.freedesktop.a11y.KeyboardMonitor` (behind the `accessibility` feature): lets a screen reader like Orca grab or watch keys system-wide, ported from niri's implementation.

## [0.54.0] - 2026-07-21

### Added
- Window-rule and layout tier: `no_focus`, `position`, `size` rules; `master_orientation`; `workspace_auto_back_and_forth`; `toggle-dpms` action; `cursor_hide_after_ms`; `bsp_split_bias`; named workspaces; per-namespace layer-shell capture exclusion.
- `raise-window`/`lower-window`, most-recently-used `cycle-focus`, urgent-window tracking, auto-float for dialogs, no-modifier floating edge-resize, touchscreen input, disconnected-output window migration.

## [0.52.1] - 2026-07-21

### Fixed
- Touchpad config now hot-reloads for an already-connected device, not just a newly plugged one.

## [0.52.0] - 2026-07-21

### Added
- Replaced TOML config with Waves, TideWM's own line-based format (`config.wave`), closer to Hyprland's syntax.
- `$wave(a, b, c)`: resolves to the first installed candidate, used to make `terminal` portable across machines.
- `cursor_always_visible` config key.

## [0.51.3] - 2026-07-21

### Fixed
- `wl_output` global leak on monitor disconnect.
- A fence-wait error that could hang the compositor forever on a bad GPU fence.
- A startup panic when no outputs are mapped yet.

## [0.51.2] - 2026-07-21

### Tests
- First real multi-monitor hardware test: hotplug connect works; disconnect left a stale `wl_output` global (fixed in 0.51.3).
- `ext-session-lock-v1` verified live against `hyprlock`, including a real unlock.

## [0.51.1] - 2026-07-21

### Fixed
- The welcome hint's "delete to dismiss" setting doing nothing.

### Tests
- Real-hardware pass on AMD: DPMS, gamma/night-light, workspace switching, pseudo-tiling, and pin all confirmed working. Flat ~50MB PSS over 30 minutes.

## [0.51.0] - 2026-07-21

### Added
- First-run welcome hint, replacing the old auto-spawned terminal.
- Real CLI flags: `-c`/`--config`, `-v`/`--version`, `-h`/`--help`; `-s`/`--spawn` for a one-off launch command.
- Default terminal changed to `kitty`.

## [0.50.0] - 2026-07-21

### Added
- Keyboard layout config (`xkb_layout` and friends).
- Touchpad config: tap-to-click, natural scroll, accel, click/scroll method.

### Fixed
- A startup crash on an invalid keymap.

## [0.49.0] - 2026-07-20

### Added
- Workspace overview (`Super+O`): a schematic grid of every workspace, boxes rather than live thumbnails.

## [0.48.0] - 2026-07-20

### Added
- Second tiling algorithm, master/stack, alongside the existing adaptive BSP. `default_layout` config key, runtime switch, and ratio keybinds.

## [0.47.0] - 2026-07-20

### Added
- `[env]` block and `$variable` substitution in config, Hyprland's `$mainMod` idea.

## [0.46.0] - 2026-07-20

### Added
- Multi-file config via `include`.

## [0.45.0] - 2026-07-20

### Added
- Submaps: temporary keybind layers (sway/Hyprland's "mode"), plus a default vim-motion nav submap on `Super+N`.

## [0.44.0] - 2026-07-20

### Added
- `zwlr-gamma-control-manager-v1` for night-light tools (wlsunset, gammastep).

## [0.43.0] - 2026-07-20

### Added
- `wlr-output-power-management-unstable-v1` (DPMS), with a real DRM CRTC power hook on the udev backend.

## [0.42.0] - 2026-07-20

### Added
- Session environment export (`WAYLAND_DISPLAY`, `XDG_CURRENT_DESKTOP`) pushed to systemd/D-Bus at startup.

## [0.41.0] - 2026-07-20

### Added
- `tidectl`, a small CLI over the IPC socket.

## [0.40.0] - 2026-07-20

### Added
- `wlr-output-management-unstable-v1`: live position/transform/scale changes for kanshi, wlr-randr, wdisplays.

## [0.39.0] - 2026-07-20

### Added
- `wp-cursor-shape-v1`, plus a real per-shape xcursor lookup instead of always showing the default arrow.

## [0.38.0] - 2026-07-20

### Fixed
- A startup crash when both `XDG_CONFIG_HOME` and `HOME` are unset.

### Audited
- Distro-portability pass: no hardcoded paths, no unguarded GPU-vendor assumptions.

## [0.37.0] - 2026-07-20

### Added
- `wlr-foreign-toplevel-management-v1`, for waybar's `wlr/taskbar` and ags v1.

## [0.36.0] - 2026-07-20

### Added
- Screencast DBus interface scaffolding (`org.gnome.Mutter.ScreenCast`). PipeWire streaming itself wasn't implemented yet at this point.

## [0.35.0] - 2026-07-20

### Added
- IME support: `zwp-text-input-v3`, `zwp-input-method-v2`, `zwp-virtual-keyboard-v1`.

## [0.34.0] - 2026-07-20

### Changed
- README rewritten to match the structure of other well-known compositor READMEs.

## [0.33.0] - 2026-07-20

### Changed
- Repo hygiene: stopped tracking IDE files, expanded `.gitignore`.

## [0.32.0] - 2026-07-20

### Added
- `zwp-keyboard-shortcuts-inhibit-v1` (VM/remote-desktop key capture) and `zwp-pointer-gestures-v1`.

## [0.31.0] - 2026-07-20

### Added
- `ext-foreign-toplevel-list-v1`: read-only window list for taskbars and switchers.

## [0.30.0] - 2026-07-20

### Added
- Declared MSRV (1.86). Added a `.desktop` session entry for display managers.

### Fixed
- New windows opening on the wrong monitor when spawned via a keybind.

## [0.29.0] - 2026-07-20

### Added
- `ext-session-lock-v1`: real screen-lock support (swaylock, hyprlock).
- `zxdg-decoration-manager-v1` plus KDE's decoration protocol, both enforced server-side.
- Per-app window rules (`[[window_rule]]`): workspace/output/float/pseudo_tile/pin applied on map.
- `xdg-activation-v1`, `wp-single-pixel-buffer-v1`, `wp-presentation-time`, `wp-fractional-scale-v1`.
- `wp-pointer-constraints-v1` + `wp-relative-pointer-v1` for FPS-style mouse look, verified live against real Minecraft.

## [0.28.0] - 2026-07-19

### Removed
- The built-in hotkey-overlay cheat sheet. A first-party UI like that belongs outside a window manager, not inside one.

## [0.27.0] - 2026-07-19

### Added
- `wlr-data-control-unstable-v1` for clipboard managers (cliphist, wl-clip-persist).

## [0.26.0] - 2026-07-19

### Added
- Screenshots: `wlr-screencopy-unstable-v1` and `ext-image-copy-capture-v1`, output and region capture.
- Lid-switch and tablet-mode events can now trigger config actions.
- Window groups/tabs: merge windows into one tile, tab-strip UI, cycle/ungroup.
- Hotkey-overlay cheat sheet (removed again in 0.28.0).

## [0.25.0] - 2026-07-19

### Added
- Real xcursor-theme cursor on the udev backend, replacing the placeholder dot.

## [0.24.0] - 2026-07-19

### Fixed
- Explicit restoration state for fullscreen/maximize/floating/tiling/pinning across every transition: workspace swap, output change, interactive grabs.
- Unbounded memory growth from empty workspace trees on arbitrary workspace IDs.

## [0.23.0] - 2026-07-19

### Fixed
- Explicit XDG popup grab lifecycle: correct pointer/keyboard handoff, dismiss-on-outside-click, deadlock-safe teardown.

## [0.22.0] - 2026-07-19

### Fixed
- Centralized keyboard focus and XDG activation authority, replacing several places that used to set it independently.

## [0.21.0] - 2026-07-19

### Fixed
- Explicit XDG toplevel and layer-shell buffer lifecycle: nothing tiles, renders, or focuses before a real buffer maps.
- Pinned Smithay to niri's known-good revision for a required layer-shell lifecycle fix.

## [0.20.1] - 2026-07-19

### Measured
- First real-hardware idle footprint: ~60MB PSS, ~1% CPU, 0% GPU at idle on AMD. Same machine's Hyprland at idle: ~137MB PSS, ~2.8% CPU, ~16% GPU.

## [0.20.0] - 2026-07-19

### Added
- Closing the focused window now refocuses whatever the pointer is already over.

## [0.19.0] - 2026-07-19

### Added
- Tiled-window resize via `Super`+right-drag.
- Re-enabled tiled-window drag-to-swap after the deadlock fix in 0.15.1/0.16.0, pending a hardware retest.

## [0.18.0] - 2026-07-18

### Added
- Idle-inhibit and idle-notify (`zwp-idle-inhibit-manager-v1`, `ext-idle-notify-v1`), verified live against `hypridle`.

## [0.17.0] - 2026-07-18

### Fixed
- Render-timing hardening on the udev backend: GPU fence waits, empty-frame retry, DMA-BUF readiness blocking.
- Fullscreen state not surviving a floating/tiled transition or a cross-output workspace swap.

## [0.16.0] - 2026-07-18

### Fixed
- Root-caused and fixed the 0.15.1 hardware freeze: a self-deadlock in the tiled drag-to-swap grab. Kept disabled pending a real retest.
- Hardened all four interactive pointer grabs against a client being destroyed mid-drag.
- A crash reachable by a client with two mapped surfaces racing a grab.

## [0.15.1] - 2026-07-18

### Fixed
- Disabled tiled-window drag-to-swap after it froze the entire machine on its first real-hardware test. Pseudo-tiling, shipped the same version, was unaffected and stayed on.

## [0.15.0] - 2026-07-18

### Added
- Interactive tiled-window drag-to-swap (`Super`+left-drag) and pseudo-tiling (`Super+Shift+P`). See 0.15.1: the drag feature was disabled immediately after a hardware freeze.

## [0.14.0] - 2026-07-18

### Added
- Scratchpad, pin (`toggle-pin`), and cross-monitor workspace swap.

## [0.13.0] - 2026-07-18

### Added
- Minimal IPC/control socket, the first version of what `tidectl` now runs on.

## [0.12.0] - 2026-07-18

### Added
- `spawn_at_startup` config list and per-output config (`[[output]]`: resolution, position, scale, transform).

## [0.11.0] - 2026-07-18

### Added
- udev/DRM backend verified on real hardware for the first time (AMD): modeset, input, and VT switching all working.
- Focus-follows-mouse.

## [0.10.0] - 2026-07-17

### Added
- Fullscreen and maximize.
- Workspaces: one independent tiling tree per output, `Super+1..9,0` to switch.

## [0.9.0] - 2026-07-17

### Added
- XWayland support via `xwayland-satellite`.

## [0.8.0] - 2026-07-17

### Added
- Multi-monitor tiling: one tiling tree per output. Runtime output hotplug on the udev backend.

## [0.7.0] - 2026-07-17

### Added
- wlr-layer-shell support: bars, launchers, lock screens.

## [0.6.0] - 2026-07-17

### Added
- Directional focus/swap (`Super+hjkl`), split-ratio drag-resize.

## [0.5.0] - 2026-07-17

### Added
- udev/DRM backend: standalone TTY session, no host compositor required. The first real backend beyond the winit dev scaffold.

## [0.4.5] - 2026-07-17

### Added
- Release profile tuning cut the binary from 10.9MB to 6.6MB.

### Fixed
- A bad memory measurement (debug build plus raw RSS instead of release plus PSS) that made TideWM look far heavier than it actually is.

## [0.4.4] - 2026-07-17

### Fixed
- Floating windows falling behind the tiled layer on every retile.

## [0.4.3] - 2026-07-17

### Added
- Compositor-level `Super`+drag to move/resize floating windows.
- `Super+Tab` focus cycling.

## [0.4.2] - 2026-07-17

### Fixed
- Idle CPU pinned near 99% from an unthrottled redraw loop. Dropped to ~2%.

## [0.4.1] - 2026-07-17

### Added
- Floating-window toggle (`Super+V`). Windows now auto-focus on map.

## [0.4.0] - 2026-07-17

### Added
- Dynamic dwindle-style tiling layout engine.

## [0.3.1] - 2026-07-17

### Fixed
- The redraw loop compositing every frame unconditionally, even fully idle.

## [0.3.0] - 2026-07-17

### Added
- Config hot-reload and the first on-screen toast notification.

## [0.2.0] - 2026-07-17

### Added
- TOML config system and compositor-level keybinds.

## [0.1.0] - 2026-07-17

Initial scaffold. No water yet, this is the plumbing.

### Added
- Winit backend, xdg-shell support, basic move/resize grabs, adapted from Smithay's `smallvil` example.
