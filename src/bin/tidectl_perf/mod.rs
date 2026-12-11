//! `tidectl perf` output: the CPU% derivation and the text summary. The
//! redraw attribution lives in `sources`.

pub mod sources;

use std::time::Duration;

use serde_json::Value;

/// CPU% over the window: (user_us_delta + system_us_delta) / wall_us * 100.
/// Reported as a fraction of one core, so a single-threaded compositor's
/// main loop stays under ~100; a value near 0 means it idled.
pub fn cpu_percent(first: &Value, second: &Value, wall: Duration) -> Option<f64> {
    let u0 = first.get("cpu_user_us").and_then(Value::as_u64)?;
    let s0 = first.get("cpu_system_us").and_then(Value::as_u64)?;
    let u1 = second.get("cpu_user_us").and_then(Value::as_u64)?;
    let s1 = second.get("cpu_system_us").and_then(Value::as_u64)?;
    let delta_us = u1.saturating_sub(u0) + s1.saturating_sub(s0);
    let wall_us = wall.as_micros() as f64;
    if wall_us <= 0.0 {
        return Some(0.0);
    }
    Some(delta_us as f64 / wall_us * 100.0)
}

pub fn print_perf_summary(first: &Value, snap: &Value, cpu_pct: Option<f64>, wall: Duration) {
    let mib = |key: &str| {
        snap.get(key)
            .and_then(Value::as_u64)
            .map(|b| b as f64 / (1024.0 * 1024.0))
    };
    let bool_of = |key: &str| snap.get(key).and_then(Value::as_bool).unwrap_or(false);
    let pss = mib("pss_bytes");
    let rss = mib("rss_bytes");
    let threads = snap.get("threads").and_then(Value::as_u64);
    let visible = snap.get("visible_windows").and_then(Value::as_u64);
    let textures = snap.get("tide_texture_estimate");
    let outputs = snap.get("outputs").and_then(Value::as_array);

    println!("TideWM perf over {:.2}s", wall.as_secs_f64());
    if let Some(pss) = pss {
        println!("  PSS:        {:>7.1} MiB", pss);
    }
    if let Some(rss) = rss {
        println!("  RSS:        {:>7.1} MiB", rss);
    }
    if let Some(cpu) = cpu_pct {
        println!("  CPU:        {:>7.1}%  (of one core)", cpu);
    }
    if let Some(t) = threads {
        println!("  threads:    {:>7}", t);
    }
    if let Some(fds) = snap.get("fds").filter(|value| value.is_object()) {
        let number = |key| fds.get(key).and_then(Value::as_u64);
        match (number("open"), number("soft_limit")) {
            (Some(open), Some(soft)) => println!(
                "  open fds:   {:>7} of {} (hard {})",
                open,
                soft,
                number("hard_limit").map_or_else(|| "?".to_string(), |hard| hard.to_string()),
            ),
            (Some(open), None) => println!("  open fds:   {:>7}", open),
            _ => {}
        }
    }
    println!(
        "  backend:    {:>7}   engine: {}   profile: {}",
        snap.get("backend").and_then(Value::as_str).unwrap_or("?"),
        snap.get("spatial_engine")
            .and_then(Value::as_str)
            .unwrap_or("?"),
        snap.get("profile").and_then(Value::as_str).unwrap_or("?"),
    );
    println!(
        "  identity:   water_effects={} builtin_wallpaper={} animating={}",
        bool_of("water_effects"),
        bool_of("builtin_wallpaper"),
        bool_of("animation_active"),
    );
    if let Some(drm) = snap.get("native_drm").filter(|value| value.is_object()) {
        let support = |key| match drm.get(key).and_then(Value::as_bool) {
            Some(true) => "yes",
            Some(false) => "no",
            None => "unknown",
        };
        println!(
            "  DRM:        atomic modesetting {}, async flips advertised (legacy {}, atomic {})",
            support("atomic_modesetting"),
            support("legacy_async_page_flip"),
            support("atomic_async_page_flip"),
        );
    }
    if let Some(v) = visible {
        println!("  visible windows: {}", v);
    }
    if let Some(textures) = textures {
        let texture_mib = |key: &str| {
            textures
                .get(key)
                .and_then(Value::as_u64)
                .map(|bytes| bytes as f64 / (1024.0 * 1024.0))
                .unwrap_or(0.0)
        };
        println!(
            "  Tide textures: {:.1} MiB  (backdrops {:.1}, wallpaper {:.1}, caustics {:.1}, transition {:.1})",
            texture_mib("bytes"),
            texture_mib("backdrop_bytes"),
            texture_mib("wallpaper_bytes"),
            texture_mib("caustics_bytes"),
            texture_mib("workspace_transition_bytes"),
        );
    }
    if let Some(shaders) = snap
        .get("custom_shaders")
        .filter(|shaders| shaders.get("enabled").and_then(Value::as_bool) == Some(true))
    {
        let count = |key: &str| shaders.get(key).and_then(Value::as_u64).unwrap_or(0);
        println!(
            "  custom shaders: {} windows, {} programs, {:.1} MiB captures, {} bypassed, {} compile failures",
            count("instances"),
            count("programs"),
            (count("capture_bytes") + count("stage_bytes")) as f64 / (1024.0 * 1024.0),
            count("bypassed"),
            count("compile_failures"),
        );
    }
    if let Some(outputs) = outputs {
        for o in outputs {
            let hz = o.get("refresh_hz").and_then(Value::as_f64).unwrap_or(0.0);
            let scale = o.get("scale").and_then(Value::as_f64).unwrap_or(0.0);
            let w = o.get("logical_width").and_then(Value::as_i64).unwrap_or(0);
            let h = o.get("logical_height").and_then(Value::as_i64).unwrap_or(0);
            let native_count = |key: &str| {
                o.get("native_render")
                    .and_then(|r| r.get(key))
                    .and_then(Value::as_u64)
                    .unwrap_or(0)
            };
            let async_flips = native_count("async_flip");
            let async_failed = native_count("async_flip_failed");
            let async_note = if async_flips > 0 || async_failed > 0 {
                let cursor_move_max_ms = o
                    .get("native_render")
                    .and_then(|r| r.get("cursor_move_ioctl"))
                    .and_then(|t| t.get("max_ns"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0) as f64
                    / 1_000_000.0;
                format!(
                    "  async_flips={async_flips} (rejected={async_failed}, exits: cursor_moved={} cursor_image={} other={}; cursor_moves={} failed={} max={cursor_move_max_ms:.2}ms)",
                    native_count("async_exit_cursor_moved"),
                    native_count("async_exit_cursor_image"),
                    native_count("async_exit_other"),
                    native_count("cursor_move"),
                    native_count("cursor_move_failed"),
                )
            } else {
                String::new()
            };
            println!(
                "  output {}: {}x{} @ {:.1} Hz  scale {:.2}  {}{}",
                o.get("name").and_then(Value::as_str).unwrap_or("?"),
                w,
                h,
                hz,
                scale,
                o.get("transform").and_then(Value::as_str).unwrap_or("?"),
                async_note,
            );
            let name = o.get("name").and_then(Value::as_str).unwrap_or("?");
            for line in sources::text_lines(first, snap, name, wall.as_secs_f64()) {
                println!("{line}");
            }
        }
    }
    println!();
    println!(
        "(Texture figures exclude client buffers/driver overhead; GPU-busy% needs a vendor tool.)"
    );
}
