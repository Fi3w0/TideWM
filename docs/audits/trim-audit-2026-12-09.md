# Trim audit, 2026-12-09

Read-only audit of `test/integration-2026-12-02` at `424bcdf` (0.92.37). Nothing in the tree was
edited, built or committed. Cargo warnings were not collected because the four gates already pass
with `-D warnings`, so true dead code is mostly blocked by the compiler. The findings below are the
things the lint cannot see: fields kept alive by derived `PartialEq`, duplicated helpers, boundary
leaks through re-exports, and half-finished migrations.

## Intended design (measuring stick)

- TideWM is a window manager that exposes primitives over IPC. Keybinds and `tidectl` share one
  action path. Shell policy stays out.
- Three engines (Classic, Scroll, Ocean) switch live. Engine-specific behaviour lives with its
  engine; everything else (window registry, protocols, rendering, effects, input, IPC) is shared.
  Each engine hands the renderer the same placed-window list (`placement.rs`).
- Effects decorate only. `visual/` never changes windows or engines, `tide_core/` works with
  effects disabled. Each effect has its own switch and default.
- One concern per module, small files, a 400-line ratchet (`archcheck.json`).
- Every config key, effect and look is Fi3w0's call; beta with no user base.

## Numbers

Commands (rerun from the repo root):

```
python3 scripts/archcheck.py
find src -name '*.rs' | xargs wc -l | sort -rn | head -40
python3 ~/.claude/skills/arch-audit/scripts/rework.py . --since 2026-11-09
```

- `archcheck`: ok, 331 files, 84 oversized files on the ratchet, 3 legacy rule exceptions.
- 183,095 lines of Rust. About 124,800 are production code (13 percent of that is comments).
- Rework since 2026-11-09: 97,983 lines added, 7.0 percent deleted again within 14 days. Hot
  spots: `pointer_lock_test.rs`, `ext_workspace.rs`, `udev.rs`, `source_picker/draw.rs`.
- Largest production bodies (file total, production part before the first `#[cfg(test)]`):
  `input.rs` 4,253 (3,933), `state/spatial.rs` 3,433 (3,433), `wave.rs` 3,418 (2,541),
  `ocean.rs` 3,308 (2,052), `layout.rs` 3,109 (2,265), `udev.rs` 3,084 (3,017),
  `xdg_shell.rs` 2,965 (2,638), `state/focus.rs` 2,501, `ipc.rs` 2,423.
- Largest single functions: `udev.rs` `init_udev` 973 lines and `render_surface` 810;
  `input.rs` `dispatch_input_event` 2,285 and `run_action` 736; `xdg_shell.rs` `map_toplevel` 409;
  `spatial.rs` `retile_filtered` 369.

## Ranked trim candidates

Ranked by value over risk. "Saved" is an estimate of lines removed (not moved). "Visible" means
the change alters user-visible behaviour or config and needs Fi3w0's OK.

### T1. Grab gesture forwarding boilerplate

- Files: `src/grabs/{move,resize,ocean_pan,ocean_tile_move,tile_move,tile_resize,tile_window_resize,cascade_resize,scroll_resize}_grab.rs`.
- What: every grab implements the eight `gesture_*` methods plus `axis`, `frame` and
  `relative_motion` as pure one-line forwards to `handle.*`.
- Evidence: an awk count gives exactly 84 lines of these methods per file, 9 files, 756 lines.
  A filter for any non-forwarding statement inside them finds none. The only variant is
  `ocean_pan_grab.rs:66`, which forwards `relative_motion` with `None` focus.
- Fix: one `macro_rules! forward_pointer_gestures!` in `grabs/mod.rs` (about 95 lines), invoked
  inside each `impl PointerGrab`. `relative_motion` stays hand-written in `ocean_pan_grab.rs`.
- Saved: about 650. Risk: low (compiler checks every signature; no logic). Visible: no.

### T2. Dead config knob `ocean.smart_tiling_snap_distance`

- Files: `src/tide_core/config/spatial.rs:654,695,1642-1650`; tests
  `config/world_block_tests.rs:875-970`, `config/tests.rs:2201-2220`; `DOCUMENTATION.md:880`.
- What: parsed, validated, defaulted to 64 and documented, but nothing reads it.
- Evidence: a field scan of every `pub` field in `config/*.rs` against reads outside `config/`
  (script below) reports zero readers. `state/ocean.rs:42` explains why: "Require pointer
  containment; a radius scaled by the moving window would make large floaters attach on nearly
  every overlap." The radius was replaced, the key stayed. It escapes the dead-code lint because
  the struct derives `PartialEq`, which counts as a read.
- Saved: about 45 (code, tests, doc row). Risk: low. Visible: the key becomes an unknown-key
  warning; behaviour is already unchanged. Needs OK to drop a documented key.

### T3. Two parsed copies of the bundled font

- Files: `src/visual/toast.rs:23,62-67`, `src/visual/text.rs:147-151`.
- What: `toast::font()` parses Adwaita Sans into a `static Font`; `text::bundled_font()` then does
  `Arc::new(crate::toast::font().clone())`, a deep clone. Toast, the screencast picker
  (`source_picker/draw.rs` 4 calls) and tab strips use the first; the minimap
  (`minimap.rs:78`) and Ocean labels (`state/ocean.rs:447` via `font_from_path`) use the second.
  Once both paths run, two full fontdue glyph tables live in memory. Font ownership is also
  inverted: the shared text module depends on the toast module.
- Fix: `text.rs` owns the only `Arc<Font>`; `toast::font()` returns a reference to it.
- Saved: about 5 lines, plus RAM (not measured here; fontdue precomputes geometry for every glyph,
  so expect MiB scale; confirm with release PSS). Risk: low. Visible: no.

### T4. Duplicated CPU raster helpers in `visual/`

- Files: `raster.rs`, `text.rs`, `toast.rs`, `minimap.rs`, `error_overlay.rs`, `depth_deck.rs`,
  `wallpaper.rs`, `welcome.rs`, `source_picker/paint.rs`.
- Evidence (definitions with the same name):
  - `put_pixel` 6 copies: `raster.rs:119` plus `depth_deck.rs:228`, `error_overlay.rs:292`,
    `minimap.rs:946`, `toast.rs:993`, `wallpaper.rs:259` (identical BGRA write).
  - `blend_text_pixel` 3 (`raster.rs`, `depth_deck.rs:236`, `error_overlay.rs:300`), `blend_pixel`
    2 (`minimap.rs:955`, `wallpaper.rs:267`), `draw_text` 3 (`welcome.rs:875`, `depth_deck.rs:190`,
    `toast.rs:1044`).
  - rounded-rect coverage 4 ways: `toast.rs:965`, `error_overlay.rs:310`, `minimap.rs:937`,
    `source_picker/paint.rs:318`.
  - `minimap.rs:21` already imports `raster::{fill_rect, stroke_rect}` yet keeps its own
    `put_pixel`, so the shared module exists and the migration stopped halfway.
- Saved: about 200. Risk: low to medium (pixel parity; some signatures take `[u8; 3]` versus a
  tuple). Existing raster tests in `toast.rs` and `source_picker/picker_tests.rs` cover much of it.
  Visible: no, if pixels stay identical.

### T5. Crate-root re-exports make the effects boundary unenforced

- Files: `src/main.rs:24-37`, `src/tide_core/mod.rs:1-5`, `archcheck.json` boundaries.
- What: `main.rs` re-exports every `tide_core` and `visual` module at the crate root ("so
  existing module paths stay stable"). The archcheck rule "core works without effects: tide_core/
  never calls into visual/" only matches `crate::visual`, so `crate::toast::`, `crate::ripple::`
  and the rest pass.
- Evidence: 1,037 flat `crate::<core module>` paths and 486 flat `crate::<visual module>` paths,
  against 49 full `crate::tide_core::`/`crate::visual::` paths. `tide_core/` reaches visual
  modules 254 times through flat names: `state/render.rs` 41, `state/physics.rs` 40,
  `state/effects.rs` 24, `state/ocean.rs` 20, `state/groups_depth.rs` 19, `config/spatial.rs` 18,
  `config/shaders/lowering.rs` 15. `config/` imports effect types such as
  `shader_effect::StageTexture`, `MAX_STAGES`, `MinimapPreset`, `CompassShape`.
- Fix, in two steps: (a) extend the boundary regex to the flat names and list today's offenders as
  `legacy`, so new leaks fail the check (cheap); (b) later, move effect parameter types that config
  needs into `config/` (or a small `effect_types` module) and drop the flat re-exports.
- Saved: about 15 lines; the value is that the rule starts working. Risk: (a) low; (b) high churn
  across 1,500 paths, collides with every open branch. Visible: no.

### T6. `SpatialState` boundary only half built

- Files: `src/tide_core/state/mod.rs:164-200`, plus every engine branch site.
- What: TODO marks "`SpatialState` boundary" done, with the goal "put the common API behind
  `SpatialState` (placements, hit-testing, map/unmap, focus target, migration, output removal)".
  The struct exists, but `impl SpatialState` has one method (`hit_tests_through_space`).
- Evidence: 171 engine branches (`ownership() ==`, `projection() ==`, `SpatialOwnership::*`,
  `WorkspaceProjection::*`) outside `config/` and tests: `state/spatial.rs` 41, `input.rs` 27,
  `state/workspace.rs` 12, `state/groups_depth.rs` 12, `state/scroll.rs` 11, `state/physics.rs` 11,
  `state/focus.rs` 11, `ipc.rs` 8, `state/render.rs` 7, `handlers/xdg_shell.rs` 6, others 25.
- Fix: phase 2 of the split below. Add dispatch methods one concern at a time (retile placement,
  monitor move, keyboard resize, toggle floating) and move each engine's body to its engine module.
- Saved: about 300 (collapsed duplicate arms). Risk: high (behaviour core; needs the nested matrix
  from the 0.91 split). Visible: no.

### T7. Ocean and depth action bodies inline in `input.rs`

- Files: `src/tide_core/input.rs:3184-3920` (`run_action`).
- What: of 102 action arms, 14 Ocean or depth arms carry 276 lines of engine logic inline:
  `OceanPan` 35, `OceanSurfaceWindow` 32, `SinkWindow` 29, `OceanZoomIn` 29,
  `OceanCenterFocused` 29, `DepthUp` 27, `DepthDown` 27, `OceanDredgeWindow` 23,
  `OceanBookmark` 18, `OceanSaveBookmark` 15, and smaller ones.
- Fix: one method each in `state/ocean.rs` (or `state/ocean_actions.rs`); `run_action` keeps a
  one-line call. `DepthUp`/`DepthDown` and zoom in/out share most of their bodies.
- Saved: about 40. Risk: low (moves plus one merge). Visible: no.

### T8. Modal UI routing smeared through input dispatch

- Files: `src/tide_core/input.rs` (keyboard arm, pointer button arm at 1616+, motion, axis),
  `docs/tasks/overview-plan.md:23,93`.
- What: the overview plan asked for "ONE intercept" for compositor-owned modal UI; the code still
  checks each modal at every event arm.
- Evidence: in `input.rs`, `screencast_picker` appears 14 times, `live_overview` 10,
  `minimap_peek` 12; the pointer button arm alone checks picker, overview, minimap and pick-window
  in sequence before normal handling.
- Fix: `input/modal.rs` with one `fn modal_intercept(&mut self, event) -> bool` that asks the open
  modal (picker, overview, minimap peek, pending pick) in a fixed order, called once per event.
- Saved: about 80. Risk: medium (precedence between lock, inhibitor, modal and binds must stay
  exactly as today; cover with the existing overview and picker tests). Visible: no.

### T9. Two shell paths for the screencast chooser

- Files: `src/screencast/chooser/runner.rs` (271) + `runner_tests.rs` (180), the worker path in
  `chooser/mod.rs:200-260`, `src/bin/tidectl_chooser/mod.rs` (chooser-test), `chooser_cmd` and
  `chooser_timeout` in `config/screencast.rs`, `share/tidewm/chooser/examples/dmenu-chooser.py`,
  `DOCUMENTATION.md:2047`.
- What: besides the built-in picker, a portal request can go to a spawned program
  (`chooser_cmd`) or to a subscribed shell over IPC (`chooser_ipc`). Both carry the same JSON,
  limits and validation. The IPC event is the primitive the project rules ask for.
- Trade-off: `chooser_cmd` lets a one-shot dmenu or wofi script answer without a long-running
  shell (xdg-desktop-portal-wlr does the same). Keep it if that matters; otherwise drop it.
- Saved: about 650. Risk: low to medium. Visible: yes (removes a key shipped in 0.92.x and the
  `tidectl chooser-test` command). Keep the built-in picker either way (design E was just approved).

### T10. Wave's own Lua pattern-matcher port

- Files: `src/tide_core/wave_strings/` (1,099 lines incl. `matcher.rs` 377, `gsub.rs` 173,
  `find.rs` 157, the Lua shim), `wave_strings_tests.rs` 170, `wave_strings_diff_tests.rs` 305.
- What: a bounded port of lstrlib's matcher so `string.find/match/gmatch/gsub` cannot hang the
  compositor thread.
- Evidence: `WAVE.md:230` states "Nothing in the shipped examples uses these functions." A grep
  of `share/` finds no use.
- Fix: remove the four functions from the sandbox (or keep only `string.find` with `plain = true`)
  and delete the port.
- Saved: about 1,570. Risk: low technically. Visible: yes (a Wave language feature goes away).
  Fi3w0's call.

### T11. Welcome card as compositor UI

- Files: `src/visual/welcome.rs` (1,243), `welcome_hint` key, the tool detection it shares with
  `tide_core/tools.rs`.
- What: a first-run onboarding card drawn by the compositor ("Tide chart" design) listing binds,
  detected tools, docs and a first config edit.
- Primitive alternative: everything it shows is already available over IPC (`binds`, `version`,
  config path). A shell or a tiny first-run client could draw it.
- Saved: about 1,250. Risk: low technically. Visible: yes, and it is a look-and-feel decision.
  Listed for completeness; the "good defaults out of the box" preference argues for keeping it.

### T12. `sway` effect overlapped by `float_physics`

- Files: `src/visual/sway.rs` (107), `SwayConfig` in `config/spatial.rs:100+`, glue in
  `state/physics.rs` (`window_sway`), docs.
- Evidence: `config/mod.rs:243-248` says `float_physics` "takes over from `sway` per window when
  enabled". Two effects with their own keys produce the same lateral drag motion.
- Saved: about 200. Risk: low. Visible: yes (effect and keys removed, or `sway` folded in as a
  `float_physics` tier). Fi3w0's call.

### T13. Config key aliases and the unfinished W8 rename

- Files: config parsers (`animation.rs` 85 alias arms, `decoration.rs` 78, `spatial.rs` 48,
  `rules.rs` 15, `actions.rs` 7, `chord.rs` 6, `workspace_rules.rs` 6), the keyword lists in
  `config/lower.rs:42,78` and `config/rules.rs:3` ("aliases included"), `WAVE.md` "Deferred".
- Evidence: 254 match arms accept two or more spellings for one key or value (for example
  `"strength" | "blur_strength" | "frost"`, `"opacity" | "glass_opacity" | "background_opacity"`).
  15 keys still end in `_ms`, several with a unit-free twin (`"settle_ms" | "settle"`), waiting
  on the W8 rename pass.
- Fix: one canonical name per key (no user base yet), finish W8, keep a short rename table that
  warns with the new name (the misspelling hint machinery already exists).
- Saved: about 130 plus doc rows. Risk: low. Visible: yes (old spellings warn). Needs OK.

### T14. Stale lint allowances and stale doc pointers

- `wave.rs:781` `compile` is only called from tests: make it `#[cfg(test)]`.
- `wave.rs:2353` `evaluate` has `#[allow(dead_code)]` "exercised by tests" but production calls
  it (`config/ebb.rs:161`): drop the allow.
- `overview/motion.rs:74,79,98,115`: four swipe methods kept for "swipe gestures" from the
  overview plan's phase 2; either schedule that phase or gate them `#[cfg(test)]`.
- 11 comments cite `AGENT.md` or `report.md`, both gitignored or gone: `capture.rs:168`,
  `ipc.rs:722,1957`, `screencast/mod.rs:2,370`, `layout.rs:2075`, `raster.rs:113`,
  `config/mod.rs:229,233`, `config/animation.rs:107`, `accessibility/tests.rs:9`.
- `state/mod.rs`: the doc comment for `pending_captures` sits above `tab_style_generation`.
- Saved: about 30. Risk: low. Visible: no.

### T15. Inline test modules inside large production files

- Evidence (test lines after the first `#[cfg(test)]`): `ocean.rs` 1,256, `scroll.rs` 935,
  `wave.rs` 877, `shader_effect.rs` 861, `layout.rs` 844, `main.rs` about 700,
  `layout_scroll.rs` 611.
- Fix: move each to a sibling `*_tests.rs` (already exempt in `archcheck.json`) and lower the
  ratchet entries. About 6,000 lines leave the ratchet with zero behaviour change.
- Saved: 0 (moved). Risk: low. Visible: no.

### T16. Session plumbing living in `main.rs`

- `main.rs` (1,271 production lines) holds `export_session_environment` (106),
  `restart_stale_portal_frontend` (100), `reset_failed_portal_backends` (35),
  `reap_spawned_children` (46), argument parsing and `--validate`. Move the session and portal
  parts beside `session_env.rs` (a `session/` folder). Moves only, about 600 lines out of
  `main.rs`. Risk: low. Visible: no.

### T17. Overview spread over four places

- `tide_core/overview/` (1,788), 16 flat `state/overview_*.rs` files, `visual/overview.rs`,
  `visual/overview_title.rs`, and nine `handlers/overview_*_test.rs`. Group the state files under
  `state/overview/`. Moves only. Risk: low.

### T18. Generated and embedded data

- `backend/pnp_ids.rs` (2,564, generated from hwdata) sits on the ratchet. Exempt generated files
  in `archcheck.json`, or read `/usr/share/hwdata/pnp.ids` at runtime with the 3-letter code as
  fallback (drops the file; visible only as vendor names on systems without hwdata).
- `config/defaults.rs` keeps the default `config.wave` and `keybinds.wave` as Rust raw strings
  while `ebb.wave` lives in `share/defaults/`. Moving the two into `share/defaults/` with
  `include_str!` lets `wavefmt` and doc checks see them. Low value.
- `assets/tide-aqua-4k.png` (4.7 MiB) is embedded in the binary for the fallback wallpaper.
  Binary size, not RAM (decoded lazily, then freed). Worth a line in the weight budget item.

### Considered and kept

- The `#[allow(dead_code)]` on protocol globals in `state/mod.rs` and `handlers/*` hold
  `GlobalId`s alive; they are correct.
- `x11_overlay`, `xwayland_settings`, `media_activity`, `accessibility`, `global_shortcuts`,
  `error_overlay`: compositor-level jobs a shell cannot do.
- Rescue keybinds in `RawConfig::default()` duplicate part of the shipped keybinds on purpose
  (Ctrl+Alt+Escape fallback).
- All `[dependencies]` are referenced from `src/`.

Field scan used for T2 (writes nothing; run from the repo root with `python3 -`):

```python
import re,os,sys,subprocess
root='src'
cfgdir='src/tide_core/config'
fields={}
for fn in sorted(os.listdir(cfgdir)):
    p=os.path.join(cfgdir,fn)
    if not fn.endswith('.rs') or 'test' in fn: continue
    txt=open(p).read()
    # cut test modules
    txt=txt.split('#[cfg(test)]')[0]
    for m in re.finditer(r'pub(?:\(crate\))? struct (\w+)\s*\{(.*?)\n\}',txt,re.S):
        sname=m.group(1)
        for f in re.finditer(r'^\s*pub(?:\(crate\))? (\w+)\s*:',m.group(2),re.M):
            fields.setdefault(f.group(1),[]).append((sname,fn))
# gather all non-config, non-test sources
srcs=[]
for d,_,fs in os.walk(root):
    for f in fs:
        if f.endswith('.rs'):
            p=os.path.join(d,f)
            srcs.append(p)
def body(p):
    t=open(p).read()
    if 'test' in os.path.basename(p): return ''
    return t.split('#[cfg(test)]\nmod tests')[0]
out={p:body(p) for p in srcs}
for name,owners in sorted(fields.items()):
    pat=re.compile(r'\.'+name+r'\b')
    ext=sum(len(pat.findall(t)) for p,t in out.items() if not p.startswith(cfgdir))
    inn=sum(len(pat.findall(t)) for p,t in out.items() if p.startswith(cfgdir))
    if ext==0:
        print(f"{name:35} ext=0 in_config={inn:3} {owners}")
```

Only `smart_tiling_snap_distance` survived manual checking; the other hits are window-rule
matchers and override structs read through methods inside `config/`.

## Split proposal: `input.rs` and `state/spatial.rs`

Rules from TODO still apply: moves only, one module per commit, four gates after each, and the
boundary rule (stop if a move needs piles of forwarding accessors). Sizes below are estimates from
the current line ranges, including imports.

### `src/tide_core/input.rs` (4,253) to `src/tide_core/input/`

| New file | Takes (current lines) | Est. lines |
| --- | --- | --- |
| `input/mod.rs` | imports, `MappedInputDevice` and impls (1-121), `process_input_event`, `end_input_sequences`, `dispatch_input_event` reduced to a match that calls one method per arm | 230 |
| `input/keyboard.rs` | `Keyboard` arm (917-1336): a11y, lock, inhibitor, VT switch, global shortcuts, binds | 480 |
| `input/keybind_match.rs` | `matching_keybind*`, `keybind_syms`, `keybind_sym_matches`, `all_layout_syms` (122-194), `held_modifiers`, `release_stuck_keys`, `a11y_process_key` | 220 |
| `input/modal.rs` | picker, overview, minimap peek and pick routing pulled out of the key, button, motion and axis arms (T8) | 150 |
| `input/pointer.rs` | `PointerMotion` (1337-1559), `PointerMotionAbsolute` (1560-1615), `absolute_location`, `clamp_input_device_position`, `absolute_position_on_output` | 360 |
| `input/button.rs` | `PointerButton` press and release, focus and raise, `suppress_consumed_pointer_release`, `floating_resize_edge` | 260 |
| `input/grab_start.rs` | which grab a modifier or edge press starts, per engine (Ocean tile move, freeform lift, Classic tile move, cascade and scroll resize), from the button arm | 420 |
| `input/axis.rs` | `PointerAxis` (2573-2737), `stack_wheel_delta` | 180 |
| `input/touch.rs` | touch arms (2256-2380), `touch_location`, `cancel_touch_sequences` | 170 |
| `input/tablet.rs` | tablet arms (2381-2552), `tablet_axis_frame` | 190 |
| `input/devices.rs` | `register_input_device`, `unregister_input_device`, `reapply_input_device_config`, `refresh_input_device_outputs`, `toggle_touchpad`, `DeviceAdded/Removed` and `SwitchToggle` arms | 180 |
| `input/device_config.rs`, `input/pointer_class.rs` | today's `input_device_config.rs` (342) and `input_pointer_class.rs` (113), moved in | 455 |
| `input/gestures.rs` | swipe, pinch and hold arms (2816-3183) | 370 |
| `input/swipe_nav.rs` | `run_workspace_swipe`, `run_swim_update`, `run_swim_release`, `start_gesture_modifier_move`, `workspace_swipe_target`, `swim_advance_target`, `completed_swipe_direction` | 300 |
| `input/tests.rs` | the test module (3933-4253) | 320 |

`run_action` (3184-3920) leaves input entirely, since keybinds and `tidectl` share it:

| New file | Takes | Est. lines |
| --- | --- | --- |
| `tide_core/actions/mod.rs` | `run_action` dispatch, spawn, window and layout actions | 330 |
| `tide_core/actions/workspace.rs` | `SwitchWorkspace`, `SwitchWorkspaceOn`, `MoveToWorkspace`, `SwapWorkspacesWithOutput`, `SwitchLayout`, `CreateVirtualOutput` | 160 |
| `state/ocean_actions.rs` | the 14 Ocean and depth arms (T7) | 280 |

Over 400 after the moves: `keyboard.rs` (about 480) and `grab_start.rs` (about 420). Give them
ratchet entries, then split the keyboard filter chain into named steps and the grab choice into
per-engine functions in phase 2. `input.rs`'s 4,456 ratchet entry disappears.

### `src/tide_core/state/spatial.rs` (3,433) to `src/tide_core/state/spatial/`

| New file | Takes | Est. lines |
| --- | --- | --- |
| `spatial/mod.rs` | `resolve_window_rules_for`, `spatial_is_tiled`, `spatial_tiled_window`, `spatial_tiles_share_owner`, `allocate_ui_node_id`, `window_surface_by_id`, `invalidate_window_title_ui` | 120 |
| `spatial/retile.rs` | `retile`, `retile_viscous`, `retile_skip_first_configure`, `retile_filtered` (369), `assert_state_invariants` | 470 |
| `spatial/floating.rs` | `is_floating`, `has_floating_windows`, `toggle_floating` (217), `float_hidden_tiled_window`, `toggle_pseudo_tile`, `sync_visible_floating_window`, `translate_floating_window(s_on_output)` | 485 |
| `spatial/floating_place.rs` | size constraints (`floating_size_constraints*`, `enforce_*`), `floating_placement_area`, `place_initial_floating`, `rescue_toggled_floating`, `apply_floating_placement`, `center_floating_window`, `keyboard_move_floating` | 385 |
| `spatial/snap.rs` | `snap_eligible_surface`, `snap_target_at`, `snap_target_for_zone`, `set_snap_preview`, `set_drag_preview`, `apply_snap_target`, `keyboard_snap` | 220 |
| `spatial/output_owner.rs` | `output_for_point`, `refresh_space`, `space_output_owner`, `output_for_window`, `initial_rule_output`, `primary_output`, `clamp_to_outputs`, `window_monitor`, `placement_input_rect`, `window_at_layout_position`, `tiled_rect_for_surface` | 305 |
| `spatial/output_move.rs` | `move_focused_window_to_monitor(_direction)` (223), `move_tiled_window_to_output`, `transfer_tiled_window_to_output`, `move_window_to_output` (138) | 480 |
| `spatial/output_migrate.rs` | `migrate_output_windows` (246), `adopt_orphaned_output_windows` | 295 |
| `spatial/engine_switch.rs` | `migrate_spatial_engine`, `reconcile_fullscreen_owners` | 190 |
| `spatial/resize.rs` | `connected_resize_handles`, `resize_to_monitor`, `set_layout_algorithm`, `adjust_master_ratio`, `keyboard_resize` (245) | 375 |

Elsewhere: `toggle_float_ambient`, `float_body_context`, `set_floating_dragging` (73 lines,
effect state) go to `state/physics.rs` or a new `state/float_body.rs`; `jump_to_app_slot` (58)
goes beside `handlers/ext_workspace/`.

Over 400 after the moves: `retile.rs`, `floating.rs` and `output_move.rs`. Their size comes from
engine branching inside single functions, which is phase 2.

### Phase 2 (behaviour-preserving, not moves)

Finish the `SpatialState` API (T6). Start with the four biggest branchers: `retile_filtered`,
`toggle_floating`, `move_focused_window_to_monitor`, `keyboard_resize`. For each, add one
`SpatialState` (or `Tide`) dispatch method that matches on the engine once and calls a body in
`state/ocean.rs`, `state/scroll.rs` or the Classic workspace module. Then `grab_start.rs` and the
27 branches in `input.rs`. Verify each step with the nested matrix used for the 0.91 split.

## Totals

- Code removed with no visible change (T1, T3, T4, T5, T6, T7, T8, T14): about 1,350 lines.
- Code removed that needs Fi3w0's OK (T2, T9, T10, T11, T12, T13): about 3,850 lines.
- All candidates: about 5,200 lines deleted, plus about 6,600 lines moved off the ratchet
  (T15, T16) and the two monoliths split.

## Rules worth adding to `archcheck.json`

- Extend "core works without effects" to the flat crate-root names (T5), with today's offenders
  listed as `legacy`.
- Forbid new `impl PointerGrab` methods that only forward (`handle\.gesture_` inside `src/grabs/`
  outside the macro) once T1 lands.
- Forbid `fn put_pixel|fn blend_pixel|fn draw_text` in `src/visual/` outside `raster.rs` and
  `text.rs` once T4 lands.
- Forbid `ownership\(\) ==|projection\(\) ==` in `src/tide_core/input/` and `src/handlers/` once
  phase 2 reaches them.
