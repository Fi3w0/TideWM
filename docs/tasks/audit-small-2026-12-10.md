# audit-small (2026-12-10)

Three small findings from the 2026-12-10 hardware audit.

## Findings and fixes

### (c) Caustics textures never freed when disabled: confirmed, fixed

`render.motion.caustics` held per-output pattern textures (visible plus
scratch, about 1.37 MiB per output) and was only cleaned on output
disconnect. `caustics_frame_element` returned early when the effect was off
and never touched the map.

Fix: `Tide::release_caustics_textures` clears the map. The early-return path
of `caustics_frame_element` (`state/ocean.rs`) calls it when
`caustics_configured()` is false (`water_effects`, `caustics.enabled`,
`intensity > 0`). That runs inside a render pass, a frame boundary with the
renderer current, per the Ebb guardrails. A locked session returns before it,
so the lock screen never frees them. Re-enabling recreates the textures
lazily through the existing `Caustics::default()` entry path.

Other effects checked in `src/visual/` for the same shape:
- workspace transitions, window open/move/close animations, depth transitions:
  cleared in `config_reload.rs` when disabled.
- depth background: `reset()` on any config diff.
- backdrop / layer alpha masks / shader stages: audit measured them freed.
- ocean canvas and compass are pixel shaders with no per-output textures.
No other effect with the same leak found; not exhaustively profiled.

### (d) Double reload about 150 ms apart: confirmed, fixed

The audit's root cause holds. `note_config_event` arms a 150 ms trailing
timer; an explicit `tidectl reload` right after the write ran, then the timer
reloaded again ("nothing changed"). The watcher itself already coalesces
bursts (trailing debounce), so that part was fine.

Fix: `Tide::last_config_reload` is stamped at the start of every
`try_reload_config`. When the debounce timer fires and that stamp is not
older than the last file event, the reload already saw the final files and is
skipped. A later event still reloads. Moved `note_config_event` into
`state/config_debounce.rs` (one concern per file).

No config content hash exists in the tree, so none was added. A hash skip
would be wrong for Lua configs that read runtime state, and the timestamp
approach removes the observed duplicate without it.

### (e) Unclamped gaps: confirmed, fixed

`gaps`, `workspace_gaps` and `output { gaps }` took any i32. Now clamped to
`-64..=256` (same upper bound as `snap.gap` and Ocean gaps; a small negative
gap stays valid because `parse_workspace_gaps` has a test for it, large ones
invert tile rectangles) with a config warning:
`Value is outside the supported range, using N` carrying key and value.

Sibling keys: the shared `parse_f32_clamped` helper clamped silently, so
`border.width`, `rounding.*`, popup, overview and other users now warn when
they move a value. Also converted to warn: `backdrop_capture_scale` (1..=4),
`viscosity` (0..=4), `rounding.radius` shorthand (0..=512), `shadow.softness`,
`shadow.spread`, `shadow.corner_radius`, `frost.radius`,
`frost.corner_radius`, `snap.distance`, `snap.gap`, `overview.gap`,
`overview.spread_padding`. Ranges are the ones already in the code; only gaps
got a new bound. Many other float clamps in `animation.rs`, `spatial.rs`,
`rules.rs` and the rest of `decoration.rs` still clamp silently (same
`value.clamp(..)` shape, about 70 sites); converting them is mechanical with
`clamp_f32_warn` but touches many lines, so left for a follow-up if wanted.

Docs: WAVE.md (clamping note, `gaps` range), DOCUMENTATION.md (`gaps`,
`workspace_gaps`, `output gaps` ranges, one-reload-per-save note).

## Verified

- Unit tests: `config/range_warning_tests.rs` (gaps, workspace and output
  gaps, sibling keys, in-range quiet), `state/config_debounce.rs` (burst is
  one reload after the last event, explicit reload absorbs the pending timer,
  later event not swallowed; fails with the skip disabled),
  `state/caustics_release_tests.rs` (map emptied, each disable path).
- Not verified: actual GPU texture release (needs a real renderer; nested or
  native, `tidectl perf --json | jq .tide_texture_estimate.caustics_bytes`
  after toggling caustics off). Nested run not done for this card.

## Open questions for Fi3w0

- Is `-64..=256` the right gap range? Negative gaps are kept down to -64 because an existing test accepts them; say if they should be refused (0..=256).
- Convert the remaining silent float clamps to warnings in one sweep?

## Changelog draft

CHANGELOG.md: Config values outside their supported range (gaps, border width,
viscosity, backdrop capture scale and similar) are now clamped with a visible
warning instead of silently; gaps are limited to -64 to 256. Saving the config
and running `tidectl reload` no longer reloads twice, and turning caustics off
frees its textures.

DEV_CHANGELOG.md: `release_caustics_textures` drops `render.motion.caustics`
from the caustics render path when the effect is off. `last_config_reload` is
stamped at the start of `try_reload_config`; the watcher debounce
(`state/config_debounce.rs`) skips its trailing reload when that stamp is not
older than the last file event. `values.rs` gains `clamp_f32_warn`,
`clamp_i32_warn`, `parse_i32_clamped`, `set_i32_clamped` and `GAP_RANGE`;
`parse_f32_clamped` now warns when it clamps.
