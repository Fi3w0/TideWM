# Clamp warnings for numeric config values

Opened 2026-12-10 (Fi3w0's decision). Status: implemented on `wip/clamp-warn`, based on 541b61e (0.92.75). Nested check done; native check not needed beyond a normal relog.

## Goal

About 70 numeric config values were clamped into a range without a word. Every such clamp now
emits a config warning naming the key, the value given and the value used. No range changed
(negative gaps still go down to -64). A value inside its range produces no warning.

## What changed

- `config/values.rs`: one generic `clamp_warn(value, min, max, key)` (works for any
  `PartialOrd + Display` number) that logs through `tracing::warn!`. The existing
  `warnings::capture` collector already turns config-module WARN events into
  `config_warnings` (IPC, `tidectl diagnostics`, warning panel, reload toast), with the source
  file and line. `clamp_f32_warn` and `clamp_i32_warn` are now thin wrappers.
- New helpers on top: `set_f32_clamped`, `set_opt_f32_clamped`, `set_f64_clamped`. `parse_f32_clamped`
  now trims and says the range when it ignores a non-number.
- Rules (`config/rules/clamp.rs`): `rule_clamp` and `rule_unit` push the same wording into the
  rule lowering list (`rule_warn`), because rule diagnostics bypass the tracing collector.
- Converted every remaining hand-written `.clamp()` / `.min()` in the config parsers in
  `animation.rs`, `decoration.rs`, `decoration/shadow_offset.rs`, `spatial.rs`, `overview.rs`,
  `lower.rs` (`pseudo_tile_scale`) and `rules.rs` (opacity family, `weight`, `viscosity`,
  `dim_amount`, `ignore_alpha`).
- Behaviour kept: keys that ignore non-positive values (`animations.slowdown`,
  `compass.size`, `compass.max_distance`, `float_physics.wave.wavelength`, ripple radii and scale)
  still ignore them with the old warning; only above/below-range values clamp.
- `set_f64` is test-only now (nothing else used it).

## Covered keys

About 85 call sites newly warn; the config tree now has about 155 range-aware call sites in total
(the rest, such as gaps, border, rounding, shadow softness, viscosity, popup sizes, ebb and
screencast timeouts, already warned). Newly covered:

animations (slowdown, from/to_opacity, wave_amplitude/cycles/decay), buoyancy (default_weight,
flow_reduction, max_sink), caustics (fps, intensity, scale, speed), classic/depth_deck wave_alpha,
compass (alpha, max_cues, max_distance, size), currents.strength, float_physics (response,
max_offset, frequency, damping, bob_ratio, radius, ambient_period_s, restitution, wave.amplitude,
wave.speed, wave.wavelength), frost overrides (liquid, strength, opacity, saturation, contrast,
brightness, noise, noise_scale, vibrancy, vibrancy_darkness, tint_alpha, corner_softness),
overview (live_fps, max_live_cards), popup (slide_ms, duration_ms), pseudo_tile_scale, ripple
(urgent_repeat_interval_ms, size_scale, min/max_radius, peak_alpha, glow, wobble, detail,
edge_position, edge_offset), shadow overrides (offset_x/y, scale, render_power, opacity,
inactive_opacity, urgent_opacity), snap.preview_opacity, sway (response, max_offset, frequency,
damping), swim (neighbors, response, snap_duration_ms), vessels.falloff, water_glass (speed,
amplitude, settle_ms), and in rules: opacity, active/inactive/fullscreen_opacity, weight,
viscosity, layer_rule dim_amount and ignore_alpha.

Left alone on purpose: the second `clamp` calls in `Config::from_raw` (the values were already
clamped and warned at parse time), render-time radius clamps in `animation.rs`, `ebb.rs` and
`screencast.rs` (they already warn in their own wording), and colour math helpers in `wave.rs`
(Lua `lighten`/`mix` style helpers, not config values).

## Verification

- `python3 scripts/archcheck.py`: ok. `cargo fmt --all -- --check`: ok.
- `cargo clippy --locked --all-features --all-targets -- -D warnings`: clean.
- `cargo test --locked --all-features --all-targets -- --test-threads=1`: 2302 + 130 + 19 + 9 pass.
- New tests in `config/range_warning_tests.rs`: helper in range and out of range, a gap, an
  animation duration, a decoration value, negative values below range, rule numbers (panel list),
  counts and frame rates.
- Nested: `RUST_LOG=TideWM=trace target/debug/TideWM -c <scratch config>` with out-of-range values.
  Log and `tidectl diagnostics` (over the nested socket) each listed the warnings with file:line,
  key, value given and value used; the in-range `border.width = 3` stayed silent.

## Changelog draft

User-facing:

- Numbers outside a setting's allowed range are still moved to the nearest limit, and now every
  one of them shows a config warning with the key, the value you wrote and the value used.
- Applies to effect, animation, shadow, frost, ripple, physics, overview and window-rule numbers.

Technical:

- `config::values::clamp_warn` is the shared clamp-and-warn helper; `set_f32_clamped`,
  `set_opt_f32_clamped` and `set_f64_clamped` wrap it for field assignment.
- `config/rules/clamp.rs` adds `rule_clamp` and `rule_unit`, which put the warning in the rule
  lowering list.
- Ranges are unchanged. Keys that ignore non-positive values keep doing so.
