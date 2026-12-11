use super::values::set_f64_clamped;
use super::*;

/// Lowers a fully-merged Waves entry list into a `RawConfig`, starting
/// from its defaults and overwriting whatever was actually present.
/// Unknown keys/blocks warn and are ignored rather than failing the whole
/// config (a typo shouldn't take down a working session).
pub(super) fn lower_entries(entries: &[waves::Entry]) -> RawConfig {
    let mut raw = RawConfig {
        warning_sources: warnings::LateSources::from_entries(entries),
        ..RawConfig::default()
    };
    // A parsed Waves file is authoritative. Defaults belong in the
    // generated default file and the explicit rescue layer, never merged
    // invisibly underneath a user's bindings.
    raw.keybinds.clear();
    raw.modes.clear();
    for (entry, _source) in warnings::located(entries) {
        match entry {
            waves::Entry::Located(..) => unreachable!("location was unwrapped"),
            waves::Entry::VarDef(_, _) => {
                // Variables are resolved by the Wave engine at emit time;
                // the entry exists for the model and merge policy only.
            }
            waves::Entry::Bind(combo, action) => {
                raw.keybinds.insert(combo.clone(), action.clone());
            }
            // Already resolved away by `waves::resolve` before this ever runs.
            waves::Entry::Include(_) => {}
            // Handlers live as live Lua functions in the session state
            // (`_handlers`, registered by the `_on` environment
            // function); the entry exists for the model and diagnostics.
            waves::Entry::Handler(_, _) => {}
            waves::Entry::Assign(key, value) => apply_top_level_assign(&mut raw, key, value),
            waves::Entry::Block(keyword, header, body) => {
                apply_top_level_block(&mut raw, keyword, header, body)
            }
        }
    }
    raw
}

/// Every key `apply_top_level_assign` accepts, aliases included. One list
/// so `is_known_top_level_key` and the unknown-key diagnostic's
/// "did you mean" hint can never drift apart.
const TOP_LEVEL_KEYS: &[&str] = &[
    "terminal",
    "engine",
    "drag_modifier",
    "welcome_hint",
    "reload_toast",
    "water_effects",
    "background_effect",
    "builtin_wallpaper",
    "viscosity",
    "backdrop_capture_scale",
    "cursor_always_visible",
    "hardware_cursor",
    "cursor_hide_after",
    "auto_back_and_forth",
    "workspace_count",
    "lua_memory_limit",
    "workspace_name",
    "gaps",
    "workspace_gaps",
    "layout",
    "adaptive_sync",
    "vrr",
    "variable_refresh_rate",
    "allow_tearing",
    "async_cursor_move",
    "lid_close_disables_panel",
    "dpms_wake_on_input",
    "master_side",
    "split_bias",
    "pseudo_tile_scale",
    "spawn",
];

/// Every block keyword `apply_top_level_block` dispatches on, aliases
/// like `tab_bar`/`groupbar` included. Feeds the unknown-block
/// "did you mean" hint.
const TOP_LEVEL_BLOCKS: &[&str] = &[
    "ebb",
    "ebb_advanced",
    "input",
    "xwayland",
    "screencast",
    "region_picker",
    "transition",
    "snap",
    "shaders",
    "shader",
    "vessels",
    "sway",
    "physics",
    "currents",
    "buoyancy",
    "swim",
    "compass",
    "minimap",
    "overview",
    "ocean",
    "scroll",
    "animations",
    "cascade",
    "depth",
    "depth_deck",
    "frost",
    "glass",
    "caustics",
    "shadow",
    "rounding",
    "border",
    "tabs",
    "tab_bar",
    "groupbar",
    "popup",
    "ripple",
    "ripple_preset",
    "output",
    "virtual_output",
    "gpu",
    "rule",
    "layer_rule",
    "workspace_rule",
    "mode",
    "env",
    "cursor",
    "switch_events",
];

/// Blocks that moved to a new name: a stale config is told the
/// replacement instead of a generic unknown-block warning.
const RENAMED_BLOCKS: &[(&str, &str)] = &[("classic_depth", "depth_deck"), ("corners", "rounding")];

/// Is `key` a recognized top-level config key (see
/// `apply_top_level_assign`)? Used to tell a computation block like
/// `theme { }` (whose keys are unknown on purpose) apart from a typo'd
/// real block.
fn is_known_top_level_key(key: &str) -> bool {
    TOP_LEVEL_KEYS.contains(&key)
}

pub(super) fn apply_top_level_assign(raw: &mut RawConfig, key: &str, value: &str) {
    match key {
        "terminal" => raw.terminal = value.to_string(),
        "engine" => raw.spatial_engine = value.to_string(),
        "drag_modifier" => raw.pointer_modifier = value.to_string(),
        "welcome_hint" => set_bool(&mut raw.show_welcome_hint, key, value),
        "reload_toast" => set_bool(&mut raw.show_config_reload_toast, key, value),
        "water_effects" => set_bool(&mut raw.water_effects, key, value),
        "background_effect" => set_bool(&mut raw.background_effect, key, value),
        "builtin_wallpaper" => set_bool(&mut raw.builtin_wallpaper, key, value),
        "viscosity" => match parse_viscosity(value) {
            Some(parsed) => {
                // `parse_viscosity` clamps; say so when it moved the number.
                let raw_value = value.parse::<f64>().unwrap_or(parsed);
                if raw_value != parsed {
                    tracing::warn!(
                        key,
                        value,
                        "Value is outside the supported range 0.0 to 4.0, using {parsed}"
                    );
                }
                raw.viscosity = parsed;
            }
            None => tracing::warn!(value, "Expected finite viscosity from 0.0 to 4.0, ignoring"),
        },
        "backdrop_capture_scale" => {
            set_i32_clamped(&mut raw.backdrop_capture_scale, key, value, 1, 4)
        }
        "hardware_cursor" => set_bool(&mut raw.hardware_cursor, key, value),
        "cursor_always_visible" => set_bool(&mut raw.cursor_always_visible, key, value),
        "cursor_hide_after" => {
            // `0` is documented as "never hide", so zero must parse.
            if let Some(ms) = parse_duration_ms_including_zero(value) {
                raw.cursor_hide_after_ms = ms as i32;
            } else {
                tracing::warn!(
                    value,
                    "Expected a duration like 2s or 2000ms for cursor_hide_after, ignoring"
                );
            }
        }
        "auto_back_and_forth" => set_bool(&mut raw.workspace_auto_back_and_forth, key, value),
        "workspace_count" => match value.parse::<u32>() {
            Ok(0) => raw.workspace_count = None,
            Ok(n @ 1..=64) => raw.workspace_count = Some(n),
            Ok(_) => tracing::warn!(
                value,
                "workspace_count must be 0 (off) or 1 to 64, ignoring"
            ),
            Err(err) => tracing::warn!(value, %err, "Expected an integer, ignoring"),
        },
        "lua_memory_limit" => match super::lua_limit::parse(value) {
            Some(bytes) => raw.lua_memory_limit = Some(bytes),
            None => tracing::warn!(
                value,
                "lua_memory_limit must be a size from 1MiB to just under 4GiB, keeping the default"
            ),
        },
        "gaps" => set_i32_clamped(&mut raw.gaps, key, value, GAP_RANGE.0, GAP_RANGE.1),
        "layout" => raw.default_layout = value.to_string(),
        "adaptive_sync" | "vrr" | "variable_refresh_rate" => raw.adaptive_sync = value.to_string(),
        "allow_tearing" => set_bool(&mut raw.allow_tearing, key, value),
        "async_cursor_move" => set_bool(&mut raw.async_cursor_move, key, value),
        "lid_close_disables_panel" => set_bool(&mut raw.lid_close_disables_panel, key, value),
        "dpms_wake_on_input" => set_bool(&mut raw.dpms_wake_on_input, key, value),
        "master_side" => raw.master_orientation = value.to_string(),
        "split_bias" => raw.bsp_split_bias = value.to_string(),
        "workspace_name" => raw.workspace_names.push(value.to_string()),
        "workspace_gaps" => raw.workspace_gaps.push(value.to_string()),
        "pseudo_tile_scale" => set_f64_clamped(&mut raw.pseudo_tile_scale, key, value, 0.05, 1.0),
        // List-shaped, not scalar -- accumulates because `waves::merge_into`
        // already let every occurrence of this one key through instead of
        // deduping to the last (see `waves::assign_is_multi`).
        "spawn" => match parse_list_value(value) {
            Some(items) => raw.spawn.extend(items),
            None => raw.spawn.push(value.to_string()),
        },
        other => {
            let hint = warnings::suggestion(other, TOP_LEVEL_KEYS);
            warnings::report(
                &mut raw.lowering_warnings,
                format!("Unknown config key \"{other}\"{hint}; ignored"),
            );
        }
    }
}

fn apply_top_level_block(raw: &mut RawConfig, keyword: &str, header: &str, body: &[waves::Entry]) {
    match keyword {
        "ebb" => apply_ebb_block(raw, body, false),
        "ebb_advanced" => apply_ebb_block(raw, body, true),
        "input" => apply_input_block(&mut raw.input, body),
        "xwayland" => apply_xwayland_block(&mut raw.xwayland, body),
        "screencast" => apply_screencast_block(&mut raw.screencast, body),
        "region_picker" => apply_region_picker_block(&mut raw.region_picker, body),
        "transition" => apply_workspace_transition_block(&mut raw.workspace_transition, body),
        "snap" => apply_snap_block(&mut raw.snap, body),
        "shaders" => apply_shaders_block(raw, body),
        "shader" => lower_shader_block(raw, header, body),
        "vessels" => apply_connected_vessels_block(&mut raw.vessels, body),
        "sway" => apply_sway_block(&mut raw.sway, body),
        "physics" => apply_float_physics_block(&mut raw.float_physics, body),
        "currents" => apply_currents_block(&mut raw.currents, body),
        "buoyancy" => apply_buoyancy_block(&mut raw.buoyancy, body),
        "swim" => apply_swim_block(&mut raw.swim, body),
        "compass" => apply_compass_block(&mut raw.compass, body),
        "minimap" => apply_minimap_block(&mut raw.minimap, body),
        "overview" => apply_overview_block(&mut raw.overview, body),
        "ocean" => apply_ocean_block(&mut raw.ocean, body),
        "scroll" => apply_scroll_block(&mut raw.scroll, body),
        "animations" => apply_animations_block(&mut raw.animations, body),
        "cascade" => apply_cascade_liquid_block(&mut raw.cascade, body),
        "depth" => apply_depth_block(&mut raw.depth, body),
        "depth_deck" => apply_classic_depth_block(&mut raw.classic_depth, body),
        "frost" => apply_frost_block(&mut raw.frost, body),
        "glass" => apply_water_glass_block(&mut raw.water_glass, body),
        "caustics" => apply_caustics_block(&mut raw.caustics, body),
        "shadow" => apply_shadow_block(&mut raw.shadow, body),
        "rounding" => apply_rounding_block(&mut raw.rounding, body),
        "border" => apply_border_block(&mut raw.border, body),
        "tabs" | "tab_bar" | "groupbar" => decoration::apply_tabs_block(&mut raw.tabs, body),
        "popup" => apply_popup_block(&mut raw.popup, body),
        "ripple" => apply_ripple_block(&mut raw.ripple, body),
        "ripple_preset" => {
            let name = header.trim().to_lowercase();
            if !valid_ripple_preset_name(&name) {
                tracing::warn!(
                    header,
                    "A `ripple_preset` block needs an alphanumeric, dash, or underscore name"
                );
                return;
            }
            let preset = raw.ripple_presets.entry(name).or_default();
            apply_ripple_block(preset, body);
        }
        "output" => raw.outputs.push(lower_output_block(header, body)),
        "virtual_output" => {
            if let Some(cfg) = lower_virtual_output_block(header, body) {
                // Last definition of a name wins, like other keyed blocks.
                raw.virtual_outputs
                    .retain(|existing| existing.name != cfg.name);
                raw.virtual_outputs.push(cfg);
            }
        }
        "gpu" => apply_gpu_block(&mut raw.gpu, body),
        "rule" => raw.window_rules.push(lower_window_rule_block_with(
            body,
            &mut raw.lowering_warnings,
        )),
        "layer_rule" => raw.layer_rules.push(lower_layer_rule_block_with(
            body,
            &mut raw.lowering_warnings,
        )),
        "workspace_rule" => raw.workspace_rules.push(lower_workspace_rule_block_with(
            body,
            &mut raw.lowering_warnings,
        )),
        "mode" => {
            let name = header.trim();
            if name.is_empty() {
                tracing::warn!("`mode` block needs a name, ignoring");
                return;
            }
            let binds = raw.modes.entry(name.to_string()).or_default();
            for (entry, _source) in warnings::located(body) {
                match entry {
                    waves::Entry::Bind(combo, action) => {
                        binds.insert(combo.clone(), action.clone());
                    }
                    _ => tracing::warn!(
                        name,
                        "A `mode` block may only contain `bind` statements, ignoring an entry"
                    ),
                }
            }
        }
        "env" => {
            for (entry, _source) in warnings::located(body) {
                match entry {
                    waves::Entry::Assign(key, value) => {
                        raw.env.insert(key.clone(), value.clone());
                    }
                    _ => tracing::warn!("An `env` block may only contain `key = value` assignments, ignoring an entry"),
                }
            }
        }
        "cursor" => apply_cursor_block(&mut raw.cursor, body),
        "switch_events" => apply_switch_events_block(&mut raw.switch_events, body),
        other => {
            // A computation block (the Wave palette's `theme { }`) has no
            // config meaning: its values feed expressions through section
            // globals, so it is silently ignored. A block that tries to
            // set known keys is a real typo and still warns. A name close
            // to a real block, or one that was renamed, warns even with a
            // computation-looking body: near misses are far more likely a
            // typo than a palette section.
            let computation_only = body.iter().all(|entry| {
                matches!(entry.kind(), waves::Entry::Assign(key, _) if !is_known_top_level_key(key))
                    || matches!(entry.kind(), waves::Entry::Block(k, _, _) if k == other)
            });
            if let Some((old, new)) = RENAMED_BLOCKS.iter().find(|(old, _)| *old == other) {
                warnings::report(
                    &mut raw.lowering_warnings,
                    format!(
                        "Config block \"{old}\" is not accepted at the top level; use \"{new}\""
                    ),
                );
            } else if let Some(guess) = closest_match(other, TOP_LEVEL_BLOCKS) {
                warnings::report(
                    &mut raw.lowering_warnings,
                    format!(
                        "Unknown config block \"{other}\" (did you mean \"{guess}\"?); ignored"
                    ),
                );
            } else if !computation_only {
                warnings::report(
                    &mut raw.lowering_warnings,
                    format!("Unknown config block \"{other}\"; ignored"),
                );
            }
        }
    }
}
