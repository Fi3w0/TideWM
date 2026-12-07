//! tidectl: a small CLI for TideWM's IPC socket (see `src/tide_core/ipc.rs` for the
//! wire protocol this speaks -- one JSON request line in, one JSON
//! response line out, then the connection closes).
//!
//! Two kinds of commands: read queries (`outputs`/`workspaces`/`windows`/
//! `focused-window`) and actions, which are exactly the same strings a
//! `bind` statement's action half uses in config.wave (`close-window`,
//! `workspace:3`, `spawn:kitty`, ...) -- this CLI does no validation of its
//! own beyond a
//! few space-separated shorthands (`workspace 3` instead of `workspace:3`);
//! an unrecognized action string is rejected by the compositor itself,
//! same as a bad keybind would be.
//!
//! Two host-side commands live outside the socket protocol entirely:
//! `tidectl doctor` (a battery of quick health checks) and `tidectl report`
//! (a plain-text diagnostic file for attaching to GitHub issues) -- see
//! `tidectl_diagnostics.rs`. `tidectl perf` is the third: it does use the
//! socket (two sampled `perf` snapshots across a window) but runs its own
//! request/response + output cycle rather than the generic single-request
//! path.
//!
//! `tidectl subscribe [event...]` is the one long-lived command: it opens
//! the subscribe mode (`ipc.rs`) and prints one JSON line per event,
//! `{"event": "<kind>", "data": ...}`, until the compositor disappears.
//! A bar widget runs it as a persistent process and parses stdout instead
//! of polling the one-shot queries -- instant updates, no busy loop.

mod tidectl_completions;
mod tidectl_diagnostics;
mod tidectl_ebb;
#[cfg(test)]
mod tidectl_parse_tests;
mod tidectl_perf_sources;

use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// Request/response IPC is local and normally completes in one event-loop
/// turn. Keep a stalled peer from holding a command or script forever while
/// still allowing ample time for a heavily loaded compositor to answer.
const IPC_IO_TIMEOUT: Duration = Duration::from_secs(10);
/// One-shot queries can legitimately list many mapped windows, but no TideWM
/// response needs unbounded storage. This is a protocol/resource bound, not a
/// display-mode or hardware assumption.
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
/// The compositor drops a subscriber after roughly this much queued event
/// data, so one individual newline-delimited record cannot legitimately be
/// larger. The client independently enforces the same wire-level envelope.
const MAX_SUBSCRIPTION_RECORD_BYTES: usize = 256 * 1024;

/// Flags parsed before the command word. `rest` is the command and every
/// argument after it, untouched.
struct GlobalFlags {
    json: bool,
    socket: Option<PathBuf>,
    version: bool,
    help: bool,
    rest: Vec<String>,
}

/// Global flags only before the command: everything after it belongs to the
/// command (`tidectl spawn mpv --help` must not print ours).
fn scan_global_flags(raw: Vec<String>) -> Result<GlobalFlags, String> {
    let mut flags = GlobalFlags {
        json: false,
        socket: None,
        version: false,
        help: false,
        rest: Vec::with_capacity(raw.len()),
    };
    let mut iter = raw.into_iter();
    while let Some(arg) = iter.next() {
        if !flags.rest.is_empty() {
            flags.rest.push(arg);
            continue;
        }
        match arg.as_str() {
            "--json" | "-j" => flags.json = true,
            "--socket" => match iter.next() {
                Some(path) => flags.socket = Some(PathBuf::from(path)),
                None => return Err("--socket requires a path argument".to_string()),
            },
            // Whichever of help and version comes first decides the
            // outcome; nothing after it is read, as before.
            "-V" | "--version" => {
                flags.version = true;
                break;
            }
            "-h" | "--help" => {
                flags.help = true;
                break;
            }
            _ => flags.rest.push(arg),
        }
    }
    Ok(flags)
}

fn main() {
    let flags =
        scan_global_flags(env::args().skip(1).collect()).unwrap_or_else(|message| fail(&message));
    let mut json_output = flags.json;
    let socket_override = flags.socket;
    let mut args = flags.rest;

    if flags.version {
        println!("tidectl {}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
    }
    if flags.help {
        print_help();
        std::process::exit(0);
    }

    if args.is_empty() {
        print_help();
        std::process::exit(1);
    }
    if args[0] == "help" {
        print_help();
        std::process::exit(0);
    }

    // Host-side commands: run before any socket work, so a compositor that
    // won't even start can still be diagnosed.
    match args[0].as_str() {
        "completions" => {
            match args
                .get(1)
                .and_then(|shell| tidectl_completions::script(shell))
            {
                Some(text) => {
                    print!("{text}");
                    return;
                }
                None => fail("usage: tidectl completions bash|zsh|fish"),
            }
        }
        "doctor" => {
            let json_output =
                parse_doctor_args(&args[1..], json_output).unwrap_or_else(|message| fail(&message));
            return cmd_doctor(json_output, socket_override.as_deref());
        }
        "report" => return cmd_report(&args[1..], socket_override.as_deref()),
        _ => {}
    }

    // Reject unknown subscribe channels before socket discovery or a
    // connection, so a typo fails the same way whether or not TideWM runs.
    if args[0] == "subscribe" {
        check_subscribe_events(&args[1..]).unwrap_or_else(|message| fail(&message));
    }

    if args.first().is_some_and(|arg| arg == "ebb") && args.get(1).is_some_and(|arg| arg == "init")
    {
        let mut path = None;
        let mut index = 2;
        while index < args.len() {
            match args[index].as_str() {
                "--json" | "-j" => json_output = true,
                "--config" => {
                    index += 1;
                    path = Some(PathBuf::from(
                        args.get(index)
                            .unwrap_or_else(|| fail("--config requires a path")),
                    ));
                }
                _ => fail("usage: tidectl ebb init [--config <path>] [--json]"),
            }
            index += 1;
        }
        let path = path.unwrap_or_else(|| {
            let selected = socket_override.clone().or_else(|| find_socket().ok());
            if let Some(socket) = selected {
                let response = send_request(&socket, &json!({"request":"diagnostics"}))
                    .unwrap_or_else(|error| fail(&error.to_string()));
                return PathBuf::from(response["data"]["config_path"].as_str().unwrap_or_else(
                    || fail("selected compositor did not supply its config path"),
                ));
            }
            tidectl_ebb::default_config_path().unwrap_or_else(|error| fail(&error.to_string()))
        });
        let data = tidectl_ebb::init(&path).unwrap_or_else(|error| fail(&error.to_string()));
        if json_output {
            println!("{}", json!({"ok":true,"data":data}));
        } else {
            println!("Ebb config: {}", data["file"].as_str().unwrap_or("?"));
            if let Some(backup) = data["backup"].as_str() {
                println!("Main config backup: {backup}");
            }
        }
        return;
    }

    let socket = socket_override
        .clone()
        .map(Ok)
        .unwrap_or_else(find_socket)
        .unwrap_or_else(|msg| fail(&msg));

    // `perf` needs the socket (two sampled snapshots across a window), so it
    // runs after socket discovery but still handles its own request/response
    // cycle and output formatting rather than the generic single-request path.
    if args[0] == "perf" {
        cmd_perf(&socket, &args[1..], json_output);
    }

    // Long-lived subscribe mode: takes over the process, never returns.
    if args[0] == "subscribe" {
        cmd_subscribe(&socket, socket_override.is_none(), &args[1..]);
    }

    if args[0] == "ebb" || args[0] == "pick-color" {
        json_output |= args[1..].iter().any(|arg| arg == "--json" || arg == "-j");
        args.retain(|arg| arg != "--json" && arg != "-j");
    }
    json_output |= take_trailing_json_flag(&mut args);
    let request = build_request(&args).unwrap_or_else(|msg| fail(&msg));
    let mut response = match send_request(&socket, &request) {
        Ok(r) => r,
        Err(e)
            if socket_override.is_none() && e.kind() == std::io::ErrorKind::ConnectionRefused =>
        {
            // A stale socket file: TideWM's cleanup only runs on a clean
            // `Drop` (see ipc.rs's `SocketGuard`), which a SIGKILL or a
            // crash skips entirely, leaving the file behind after the
            // compositor is long gone. Remove it and retry once against
            // whatever socket (if any) is left.
            let _ = std::fs::remove_file(&socket);
            let retry_socket = find_socket().unwrap_or_else(|msg| fail(&msg));
            send_request(&retry_socket, &request).unwrap_or_else(|e| {
                fail(&format!(
                    "failed to connect to {}: {e}",
                    retry_socket.display()
                ))
            })
        }
        Err(e) => fail(&format!("failed to connect to {}: {e}", socket.display())),
    };

    let ok = response.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if ok && args[0] == "ebb" {
        if let Some(data) = response.get_mut("data") {
            tidectl_ebb::add_client_memory(data);
        }
    }
    if json_output {
        println!("{response}");
    } else if !ok {
        let err = response
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        eprintln!("tidectl: {err}");
    } else {
        print_response(&args[0], response.get("data").unwrap_or(&Value::Null));
    }
    std::process::exit(if ok { 0 } else { 1 });
}

/// `tidectl doctor [--json]`: runs the health checks and prints one line
/// per check. Exit code: 0 = nothing wrong, 1 = warnings, 2 = failures
/// (skipped checks don't count either way). `--json` prints the checks as
/// machine-readable JSON for bars/scripts.
fn cmd_doctor(json_output: bool, socket_override: Option<&Path>) {
    let (checks, _diagnostics) = tidectl_diagnostics::run_checks(socket_override);
    if json_output {
        let payload: Vec<Value> = checks
            .iter()
            .map(|check| {
                json!({
                    "name": check.name,
                    "verdict": check.verdict.label().to_lowercase(),
                    "detail": check.detail,
                })
            })
            .collect();
        let verdict = if checks
            .iter()
            .any(|c| c.verdict == tidectl_diagnostics::Verdict::Fail)
        {
            "fail"
        } else if checks
            .iter()
            .any(|c| c.verdict == tidectl_diagnostics::Verdict::Warn)
        {
            "warn"
        } else {
            "ok"
        };
        println!(
            "{}",
            json!({ "ok": true, "verdict": verdict, "checks": payload })
        );
    } else {
        for check in &checks {
            println!(
                "[{:>4}] {}: {}",
                check.verdict.label(),
                check.name,
                check.detail
            );
        }
        let warns = checks
            .iter()
            .filter(|c| c.verdict == tidectl_diagnostics::Verdict::Warn)
            .count();
        let fails = checks
            .iter()
            .filter(|c| c.verdict == tidectl_diagnostics::Verdict::Fail)
            .count();
        println!();
        println!(
            "{} -- {} passed, {} warnings, {} failed, {} skipped",
            if fails > 0 {
                "PROBLEMS DETECTED"
            } else if warns > 0 {
                "WARNINGS"
            } else {
                "Everything looks OK"
            },
            checks
                .iter()
                .filter(|c| c.verdict == tidectl_diagnostics::Verdict::Pass)
                .count(),
            warns,
            fails,
            checks
                .iter()
                .filter(|c| c.verdict == tidectl_diagnostics::Verdict::Skip)
                .count(),
        );
        println!("For a full report to attach to an issue: tidectl report");
    }
    let fails = checks
        .iter()
        .filter(|c| c.verdict == tidectl_diagnostics::Verdict::Fail)
        .count();
    let warns = checks
        .iter()
        .filter(|c| c.verdict == tidectl_diagnostics::Verdict::Warn)
        .count();
    std::process::exit(if fails > 0 {
        2
    } else if warns > 0 {
        1
    } else {
        0
    });
}

/// Accepts the documented command-local spelling (`doctor --json`) while the
/// global parser deliberately leaves every argument after the command alone.
/// This keeps flags intended for actions such as `spawn` out of tidectl's
/// parser without breaking doctor scripts.
fn parse_doctor_args(args: &[String], mut json_output: bool) -> Result<bool, String> {
    for arg in args {
        match arg.as_str() {
            "--json" | "-j" => json_output = true,
            other => return Err(format!("unrecognized argument '{other}' for doctor")),
        }
    }
    Ok(json_output)
}

/// `tidectl report [--output <path>]`: writes the full diagnostic report
/// to a file (default `tidewm-report.txt` in the current directory) and
/// prints where it went. The quick check runs first and is embedded; the
/// report stays compact unless problems were detected, in which case the
/// log-heavy sections expand.
fn cmd_report(args: &[String], socket_override: Option<&Path>) {
    let output = parse_report_output(args).unwrap_or_else(|message| fail(&message));

    let (checks, diagnostics) = tidectl_diagnostics::run_checks(socket_override);
    let verbose = tidectl_diagnostics::needs_verbose(&checks);
    let report = tidectl_diagnostics::render_report(&checks, &diagnostics, verbose);
    if let Err(err) = std::fs::write(&output, &report) {
        fail(&format!("failed to write {}: {err}", output.display()));
    }
    println!("Report written to {}", output.display());
    let fails = checks
        .iter()
        .filter(|c| c.verdict == tidectl_diagnostics::Verdict::Fail)
        .count();
    let warns = checks
        .iter()
        .filter(|c| c.verdict == tidectl_diagnostics::Verdict::Warn)
        .count();
    if fails > 0 {
        println!("Problems detected -- the report includes expanded detail.");
    } else if warns > 0 {
        println!("A few warnings to review -- the report stays compact.");
    } else {
        println!("Everything looks healthy; the report is compact.");
    }
    println!("Attach the file to a GitHub issue at https://github.com/Fi3w0/TideWM/issues");
    std::process::exit(0);
}

/// Parses only the report-specific arguments left after `main` removes
/// global flags such as `--socket`. Re-reading `env::args` here would put the
/// socket path back into the positional stream and reject an otherwise valid
/// `tidectl --socket <path> report` invocation.
fn parse_report_output(args: &[String]) -> Result<PathBuf, String> {
    let mut output = PathBuf::from("tidewm-report.txt");
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-o" | "--output" => match args.next() {
                Some(path) => output = PathBuf::from(path),
                None => return Err("--output requires a path argument".to_string()),
            },
            other => return Err(format!("unrecognized argument '{other}' for report")),
        }
    }
    Ok(output)
}

/// `perf --window` sleep span in seconds. `Duration::from_secs_f64` panics
/// far outside any plausible measurement window, so a huge value is a typo
/// rather than a request.
fn parse_perf_window(value: &str) -> Result<f64, String> {
    match value.parse::<f64>() {
        Ok(n) if n.is_finite() && n > 0.0 && n <= 86_400.0 => Ok(n),
        _ => Err("--window needs a number of seconds from 0 up to 86400".into()),
    }
}

/// `tidectl perf [--window <secs>] [--json]`: samples the compositor's
/// resource use and render state over a window (default 3s) and prints a
/// compact performance summary. Takes two IPC `perf` snapshots spaced by
/// the window and derives CPU% from the delta of the compositor's own
/// `getrusage` microsecond counters (so it's always about the right
/// process and needs no CLK_TCK). PSS/RSS/threads and the render
/// self-stats come from the second snapshot. No GPU-busy%: that needs a
/// vendor-specific source the compositor can't read portably.
fn cmd_perf(socket: &Path, args: &[String], mut json_output: bool) -> ! {
    let mut window_secs: f64 = 3.0;
    let mut iter = args.iter().map(String::as_str);
    while let Some(arg) = iter.next() {
        match arg {
            "--window" | "-w" => match iter.next() {
                Some(v) => window_secs = parse_perf_window(v).unwrap_or_else(|e| fail(&e)),
                None => fail("--window requires a value"),
            },
            "-h" | "--help" => {
                println!("USAGE: tidectl perf [--window <secs>] [--json]");
                println!("       samples CPU/RAM and render state over <secs> (default 3)");
                std::process::exit(0);
            }
            "--json" | "-j" => {
                json_output = true;
            }
            other => fail(&format!("unrecognized argument '{other}' for perf")),
        }
    }

    let request = json!({ "request": "perf" });
    let sample = || -> Value {
        let response = match send_request(socket, &request) {
            Ok(r) => r,
            Err(e) => fail(&format!("failed to query compositor: {e}")),
        };
        if response.get("ok").and_then(Value::as_bool) != Some(true) {
            fail(&format!(
                "compositor rejected perf request: {}",
                response.get("error").and_then(Value::as_str).unwrap_or("?")
            ));
        }
        response.get("data").cloned().unwrap_or(Value::Null)
    };

    let t0 = Instant::now();
    let first = sample();
    std::thread::sleep(Duration::from_secs_f64(window_secs));
    let second = sample();
    let wall = t0.elapsed();

    let cpu_pct = cpu_percent(&first, &second, wall);

    if json_output {
        let mut out = second;
        tidectl_perf_sources::annotate_json(&first, &mut out);
        if let Some(obj) = out.as_object() {
            let mut obj = obj.clone();
            obj.insert("cpu_pct".into(), json!(cpu_pct));
            obj.insert("sample_window_secs".into(), json!(wall.as_secs_f64()));
            out = Value::Object(obj);
        }
        println!("{out}");
    } else {
        print_perf_summary(&first, &second, cpu_pct, wall);
    }
    std::process::exit(0);
}

/// CPU% over the window: (user_us_delta + system_us_delta) / wall_us * 100.
/// Reported as a fraction of one core, so a single-threaded compositor's
/// main loop stays under ~100; a value near 0 means it idled.
fn cpu_percent(first: &Value, second: &Value, wall: Duration) -> Option<f64> {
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

fn print_perf_summary(first: &Value, snap: &Value, cpu_pct: Option<f64>, wall: Duration) {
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
            for line in tidectl_perf_sources::text_lines(first, snap, name, wall.as_secs_f64()) {
                println!("{line}");
            }
        }
    }
    println!();
    println!(
        "(Texture figures exclude client buffers/driver overhead; GPU-busy% needs a vendor tool.)"
    );
}

fn fail(msg: &str) -> ! {
    eprintln!("tidectl: {msg}");
    std::process::exit(1);
}

/// Rejects subscribe channel names the server would refuse, before any
/// socket work.
fn check_subscribe_events(events: &[String]) -> Result<(), String> {
    for event in events {
        if !tidectl_completions::EVENTS.contains(&event.as_str()) {
            return Err(format!(
                "unknown event '{event}' (known: {})",
                tidectl_completions::EVENTS.join(", ")
            ));
        }
    }
    Ok(())
}

/// `tidectl subscribe [event...]`: opens the long-lived subscribe mode and
/// prints one JSON line per matching event until the compositor closes the
/// connection. Channel names are the IPC `events` array entries (`window`,
/// `workspace`, `focus`, `urgent`, `depth`, `config`, `layout`, `output`,
/// `mode`, `engine`, `scroll`, `ebb`, `bell`); with no arguments every kind is
/// subscribed. A stale socket file (TideWM gone without a
/// clean drop) is removed and auto-discovery runs again, same as the
/// one-shot path. An explicit `--socket` is never removed or replaced.
fn cmd_subscribe(socket_path: &Path, auto_discovered: bool, events: &[String]) -> ! {
    let request = if events.is_empty() {
        json!({ "request": "subscribe" })
    } else {
        json!({ "request": "subscribe", "events": events })
    };
    let (stream, connected_path) = match connect_with_timeout(socket_path) {
        Ok(stream) => (stream, socket_path.to_path_buf()),
        Err(e) if auto_discovered && e.kind() == std::io::ErrorKind::ConnectionRefused => {
            // Mirrors the one-shot path's stale-socket dance: remove only
            // an auto-discovered stale entry, then discover again because
            // another live TideWM instance may use a different path.
            let _ = std::fs::remove_file(socket_path);
            let retry_path = find_socket().unwrap_or_else(|msg| fail(&msg));
            let stream = connect_with_timeout(&retry_path).unwrap_or_else(|e| {
                fail(&format!(
                    "failed to connect to {}: {e}",
                    retry_path.display()
                ))
            });
            (stream, retry_path)
        }
        Err(e) => fail(&format!(
            "failed to connect to {}: {e}",
            socket_path.display()
        )),
    };
    stream
        .set_read_timeout(Some(IPC_IO_TIMEOUT))
        .unwrap_or_else(|e| fail(&format!("failed to set socket read timeout: {e}")));
    stream
        .set_write_timeout(Some(IPC_IO_TIMEOUT))
        .unwrap_or_else(|e| fail(&format!("failed to set socket write timeout: {e}")));
    let mut write_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(e) => fail(&format!("failed to clone socket: {e}")),
    };
    let mut payload = serde_json::to_vec(&request).unwrap_or_else(|e| fail(&format!("{e}")));
    payload.push(b'\n');
    write_stream
        .write_all(&payload)
        .unwrap_or_else(|e| fail(&format!("failed to write request: {e}")));

    let mut reader = BufReader::new(stream);
    let mut ack = Vec::new();
    match read_bounded_line(&mut reader, &mut ack, MAX_SUBSCRIPTION_RECORD_BYTES) {
        Ok(0) => fail("no response from TideWM (is it running?)"),
        Err(e) => fail(&format!("failed to read subscription response: {e}")),
        Ok(_) => {}
    }
    let ack: Value = serde_json::from_slice(&ack).unwrap_or_else(|_| {
        fail("unrecognized response from TideWM");
    });
    if !ack.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        let err = ack
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("subscribe refused");
        fail(err);
    }

    // The handshake is bounded, but a healthy subscription is expected to
    // sit idle indefinitely between events. Keep only the per-record size
    // bound for the streaming phase.
    reader
        .get_ref()
        .set_read_timeout(None)
        .unwrap_or_else(|e| fail(&format!("failed to clear socket read timeout: {e}")));

    // Streaming: one JSON line per event, echoed verbatim. Exit when the
    // compositor goes away (socket EOF), so a supervisor can restart us.
    let mut line = Vec::new();
    loop {
        let read = read_bounded_line(&mut reader, &mut line, MAX_SUBSCRIPTION_RECORD_BYTES)
            .unwrap_or_else(|e| fail(&format!("read error on {}: {e}", connected_path.display())));
        if read == 0 {
            break;
        }
        std::str::from_utf8(&line).unwrap_or_else(|_| fail("non-UTF-8 event from TideWM"));
        let mut stdout = std::io::stdout().lock();
        stdout
            .write_all(&line)
            .and_then(|()| stdout.flush())
            .unwrap_or_else(|e| fail(&format!("failed to write event: {e}")));
    }
    std::process::exit(0);
}

/// Reads one newline-delimited record without letting `BufRead::read_line`
/// grow its destination indefinitely. The cap includes the trailing newline.
fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    destination: &mut Vec<u8>,
    cap: usize,
) -> std::io::Result<usize> {
    destination.clear();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(destination.len());
        }
        let newline = available.iter().position(|&byte| byte == b'\n');
        let take = newline.map_or(available.len(), |index| index + 1);
        if destination.len().saturating_add(take) > cap {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("IPC record exceeds {cap}-byte limit"),
            ));
        }
        destination.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            return Ok(destination.len());
        }
    }
}

fn read_bounded_to_end<R: Read>(reader: R, cap: usize) -> std::io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    reader
        .take((cap as u64).saturating_add(1))
        .read_to_end(&mut buf)?;
    if buf.len() > cap {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("IPC response exceeds {cap}-byte limit"),
        ));
    }
    Ok(buf)
}

/// Builds the `{"request": ...}` JSON body. Read queries pass straight
/// through; everything else is an action, either one of the space-separated
/// shorthands below or forwarded verbatim (covers exact keybind syntax
/// typed directly, e.g. `tidectl workspace:3` or `tidectl toggle-floating`).
fn depth_request(args: &[String]) -> Result<Value, String> {
    if args.is_empty() {
        return Ok(json!({"request": "depth"}));
    }
    if args[0] != "set" || args.len() < 3 || args.len().is_multiple_of(2) {
        return Err("usage: tidectl depth [set --enabled on|off --after-ms N --look dim|desaturate|last-frame|color|image --wake click|hover --color HEX|none --image PATH|none --fit cover|contain]".into());
    }
    let mut request = json!({"request": "set-depth"});
    for pair in args[1..].as_chunks::<2>().0 {
        let value = &pair[1];
        let (key, parsed) = match pair[0].as_str() {
            "--enabled" => match value.as_str() {
                "on" | "true" => ("enabled", json!(true)),
                "off" | "false" => ("enabled", json!(false)),
                _ => return Err("--enabled expects on or off".into()),
            },
            "--fit" if value == "cover" || value == "contain" => ("background_fit", json!(value)),
            "--wake" if value == "click" || value == "hover" => ("wake", json!(value)),
            "--look"
                if ["dim", "desaturate", "last-frame", "color", "image"]
                    .contains(&value.as_str()) =>
            {
                ("look", json!(value))
            }
            "--color" => ("color", json!(value)),
            "--image" | "--background" => {
                let path = if value == "none"
                    || value.is_empty()
                    || value.starts_with("~/")
                    || Path::new(value).is_absolute()
                {
                    value.clone()
                } else {
                    env::current_dir()
                        .map_err(|e| e.to_string())?
                        .join(value)
                        .to_string_lossy()
                        .into_owned()
                };
                ("background", json!(path))
            }
            "--after-ms" | "--sink-after-ms" => {
                let number = value
                    .parse::<u32>()
                    .map_err(|_| format!("{} expects an integer", pair[0]))?;
                ("sink_after_ms", json!(number))
            }
            other => return Err(format!("invalid depth option/value: {other} {value}")),
        };
        if request.get(key).is_some() {
            return Err(format!("duplicate depth option: {}", pair[0]));
        }
        request[key] = parsed;
    }
    Ok(request)
}

/// Commands that only read state. They take `--json` after the command as
/// well as before it; actions, `spawn` and `batch` never do, because their
/// trailing arguments belong to the command (`tidectl spawn make -j`).
const QUERIES: &[&str] = &[
    "outputs",
    "workspaces",
    "windows",
    "focused-window",
    "focused",
    "focused-output",
    "window-rules",
    "pointer-output",
    "cursor-position",
    "layers",
    "active-mode",
    "keyboard-layouts",
    "layout",
    "diagnostics",
    "version",
    "binds",
    "depth",
    "eval",
    "pick-window",
    "resolve-window",
];

/// Removes a trailing `--json`/`-j` from a query and reports whether it was
/// there.
fn take_trailing_json_flag(args: &mut Vec<String>) -> bool {
    let is_query = args
        .first()
        .is_some_and(|cmd| QUERIES.contains(&cmd.as_str()));
    if is_query
        && args.len() > 1
        && matches!(args.last().map(String::as_str), Some("--json" | "-j"))
    {
        args.pop();
        return true;
    }
    false
}

fn build_request(args: &[String]) -> Result<Value, String> {
    let rest = &args[1..];
    match args[0].as_str() {
        "ebb" => {
            if rest == ["stats"] {
                Ok(json!({ "request": "ebb-stats" }))
            } else if rest == ["run"] {
                Ok(json!({"request":"ebb-run","deep":false}))
            } else if rest == ["run", "--deep"] {
                Ok(json!({"request":"ebb-run","deep":true}))
            } else {
                Err("usage: tidectl ebb stats | run [--deep] | init [--config <path>]".into())
            }
        }
        "focus-window" if rest.len() == 1 => {
            let id = rest[0]
                .parse::<u64>()
                .ok()
                .filter(|id| *id > 0)
                .ok_or("focus-window requires a positive window ID")?;
            Ok(json!({ "request": "focus-window", "window_id": id }))
        }
        "window-rules" => {
            let id = if rest.len() == 1 {
                rest[0].parse::<u64>().ok().filter(|id| *id > 0)
            } else {
                None
            }
            .ok_or("window-rules requires a positive window ID")?;
            Ok(json!({ "request": "window-rules", "window_id": id }))
        }
        "focus-app" if rest.len() == 1 && !rest[0].is_empty() => {
            Ok(json!({ "request": "focus-app", "app_id": rest[0] }))
        }
        "resolve-window" => {
            if rest.is_empty() || !rest.len().is_multiple_of(2) {
                return Err(
                    "resolve-window requires --pid PID, --app-id ID, or --window-id ID".into(),
                );
            }
            let mut request = json!({ "request": "resolve-window" });
            for pair in rest.as_chunks::<2>().0 {
                let (key, value) = match pair[0].as_str() {
                    "--pid" => (
                        "pid",
                        json!(pair[1]
                            .parse::<i32>()
                            .ok()
                            .filter(|pid| *pid > 0)
                            .ok_or("invalid PID")?),
                    ),
                    "--window-id" => (
                        "window_id",
                        json!(pair[1]
                            .parse::<u64>()
                            .ok()
                            .filter(|id| *id > 0)
                            .ok_or("invalid window ID")?),
                    ),
                    "--app-id" if !pair[1].is_empty() => ("app_id", json!(pair[1])),
                    _ => return Err(format!("invalid resolve-window selector: {}", pair[0])),
                };
                if request.get(key).is_some() {
                    return Err(format!("duplicate selector: {}", pair[0]));
                }
                request[key] = value;
            }
            Ok(request)
        }
        "depth" => depth_request(rest),
        "reload" if rest.is_empty() => Ok(action_request("reload-config")),
        "load-config" if rest.len() == 1 => {
            // Absolute but symlinks kept: a symlinked config.wave must keep
            // resolving its includes next to the link.
            let path = std::path::absolute(&rest[0])
                .map_err(|e| format!("cannot use {}: {e}", rest[0]))?;
            if !path.is_file() {
                return Err(format!("not a file: {}", path.display()));
            }
            Ok(action_request(&format!(
                "load-config-file:{}",
                path.display()
            )))
        }
        "outputs" => Ok(json!({ "request": "outputs" })),
        "workspaces" => Ok(json!({ "request": "workspaces" })),
        "windows" => Ok(json!({ "request": "windows" })),
        "focused-window" | "focused" => Ok(json!({ "request": "focused-window" })),
        "pick-window" | "pick-color" => {
            let command = args[0].as_str();
            match rest {
                [] => Ok(json!({ "request": command })),
                [flag, seconds] if flag == "--timeout" => seconds
                    .parse::<u64>()
                    .ok()
                    .filter(|seconds| (1..=120).contains(seconds))
                    .map(|seconds| json!({ "request": command, "timeout_ms": seconds * 1000 }))
                    .ok_or_else(|| format!("{command} --timeout takes 1 to 120 seconds")),
                _ => Err(format!("usage: tidectl {command} [--timeout <seconds>]")),
            }
        }
        "active-mode" => Ok(json!({ "request": "active-mode" })),
        "focused-output" => Ok(json!({ "request": "focused-output" })),
        "pointer-output" => Ok(json!({ "request": "pointer-output" })),
        "cursor-position" if rest.is_empty() => Ok(json!({ "request": "cursor-position" })),
        "cursor-position" => Err("usage: tidectl cursor-position [--json]".into()),
        "layers" => Ok(json!({ "request": "layers" })),
        "keyboard-layouts" | "layout" => Ok(json!({ "request": "keyboard-layouts" })),
        "diagnostics" if rest.is_empty() => Ok(json!({ "request": "diagnostics" })),
        "diagnostics" => Err("usage: tidectl diagnostics [--json]".into()),
        "version" if rest.is_empty() => Ok(json!({ "request": "version" })),
        "version" => Err("usage: tidectl version [--json]".into()),
        "binds" if rest.is_empty() => Ok(json!({ "request": "binds" })),
        "binds" => Err("usage: tidectl binds [--json]".into()),
        "eval" if !rest.is_empty() => Ok(json!({
            "request": "eval",
            "expression": rest.join(" ")
        })),
        "batch" if !rest.is_empty() => Ok(json!({ "request": "batch", "actions": rest })),
        "action" if !rest.is_empty() => Ok(action_request(&rest.join(" "))),
        "engine" if rest.len() == 1 => Ok(action_request(&format!("engine:{}", rest[0]))),
        "workspace" if !rest.is_empty() => {
            Ok(action_request(&format!("workspace:{}", rest.join(" "))))
        }
        "workspace-on" if rest.len() >= 2 => Ok(action_request(&format!(
            "workspace-on:{}:{}",
            rest[0],
            rest[1..].join(" ")
        ))),
        "move-to-workspace" if !rest.is_empty() => Ok(action_request(&format!(
            "move-to-workspace:{}",
            rest.join(" ")
        ))),
        "swap-workspaces" if !rest.is_empty() => Ok(action_request(&format!(
            "swap-workspaces:{}",
            rest.join(" ")
        ))),
        "spawn" if !rest.is_empty() => Ok(action_request(&format!("spawn:{}", join_quoted(rest)))),
        "mode" if !rest.is_empty() => Ok(action_request(&format!("mode:{}", rest.join(" ")))),
        _ => Ok(action_request(&args.join(" "))),
    }
}

/// Joins argv back into one spawn string the compositor's quote-aware
/// splitter reads back verbatim: arguments with whitespace, quotes or
/// backslashes are single-quoted (`'` itself as `'\''`).
fn join_quoted(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if !arg.is_empty()
                && !arg
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, '\'' | '"' | '\\'))
            {
                arg.clone()
            } else {
                format!("'{}'", arg.replace('\'', "'\\''"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn action_request(action: &str) -> Value {
    json!({ "request": "action", "action": action })
}

/// `$TIDEWM_SOCKET` (already set for anything TideWM itself spawns) if
/// present, else the newest `tidewm-*.sock` under `$XDG_RUNTIME_DIR` (or
/// `/tmp`, matching `ipc.rs`'s own fallback) -- covers running `tidectl`
/// by hand from an ordinary terminal, which never inherits that env var.
fn find_socket() -> Result<PathBuf, String> {
    if let Some(path) = env::var_os("TIDEWM_SOCKET") {
        return Ok(PathBuf::from(path));
    }

    let runtime_dir = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    let entries = std::fs::read_dir(&runtime_dir)
        .map_err(|e| format!("failed to read {}: {e}", runtime_dir.display()))?;

    let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("tidewm-") && name.ends_with(".sock") {
            if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                if newest.as_ref().is_none_or(|(t, _)| modified > *t) {
                    newest = Some((modified, entry.path()));
                }
            }
        }
    }
    newest.map(|(_, path)| path).ok_or_else(|| {
        format!(
            "no TideWM socket found in {} (is TideWM running?)",
            runtime_dir.display()
        )
    })
}

/// `UnixStream` has read/write timeouts but no connect timeout. A blocking
/// AF_UNIX connect can still wait behind a full listener backlog, so perform
/// just that syscall on a worker and bound how long the CLI waits for it.
/// Every caller exits the process on a timeout; a kernel-stuck worker cannot
/// outlive the timed-out `tidectl` command.
fn connect_with_timeout(socket_path: &Path) -> std::io::Result<UnixStream> {
    let path = socket_path.to_path_buf();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::Builder::new()
        .name("tidectl-connect".into())
        .spawn(move || {
            let _ = tx.send(UnixStream::connect(path));
        })?;

    match rx.recv_timeout(IPC_IO_TIMEOUT) {
        Ok(result) => {
            let _ = worker.join();
            result
        }
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!(
                "IPC connection did not complete within {} seconds",
                IPC_IO_TIMEOUT.as_secs()
            ),
        )),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            let _ = worker.join();
            Err(std::io::Error::other("IPC connection worker stopped"))
        }
    }
}

fn send_request(socket_path: &Path, request: &Value) -> std::io::Result<Value> {
    let mut stream = connect_with_timeout(socket_path)?;
    // `pick-window` and `pick-color` answer when the user clicks, so wait as
    // long as the compositor will (its default is 30 s) plus a margin.
    let read_timeout = if request["request"] == "pick-window" || request["request"] == "pick-color"
    {
        Duration::from_millis(request["timeout_ms"].as_u64().unwrap_or(30_000)) + IPC_IO_TIMEOUT
    } else {
        IPC_IO_TIMEOUT
    };
    stream.set_read_timeout(Some(read_timeout))?;
    stream.set_write_timeout(Some(IPC_IO_TIMEOUT))?;

    let mut payload = serde_json::to_vec(request).map_err(std::io::Error::other)?;
    payload.push(b'\n');
    stream.write_all(&payload)?;
    stream.shutdown(std::net::Shutdown::Write).ok();

    let buf = read_bounded_to_end(stream, MAX_RESPONSE_BYTES)?;
    let line = buf.split(|&b| b == b'\n').next().unwrap_or(&[]);
    serde_json::from_slice(line).map_err(std::io::Error::other)
}

fn print_ebb_stats(data: &Value) {
    if data["queued"] == true {
        println!(
            "Ebb {} pass queued; use tidectl ebb stats for the result",
            if data["deep"] == true {
                "deep"
            } else {
                "light"
            }
        );
        return;
    }
    println!("Ebb resource use");
    println!("Samples: {}", data["sample_count"]);
    let latest = &data["latest"];
    if latest.is_null() {
        println!("Waiting for the first quiet sample.");
    } else {
        let memory = latest["pss_bytes"]
            .as_u64()
            .map(|v| format!("{:.1} MiB", v as f64 / 1_048_576.0))
            .unwrap_or_else(|| "unknown".into());
        println!("TideWM PSS: {memory}");
        println!(
            "TideWM texture estimate: {:.1} MiB",
            latest["texture_bytes"].as_u64().unwrap_or(0) as f64 / 1_048_576.0
        );
        println!(
            "Open files: {}; away: {}",
            latest["fd_count"], latest["away"]
        );
        println!("Sample cost: {} µs", latest["cost_us"]);
    }
    println!("VRAM: unknown (texture estimate excludes client buffers and driver pools)");
    println!(
        "Heap trims: {}; cache passes: {}; cache entries evicted: {}",
        data["heap_trim"]["calls"],
        data["cache_passes"]["passes"],
        data["cache_passes"]["entries_evicted"]
    );
    let mib = |value: &Value| {
        value
            .as_u64()
            .map(|bytes| format!("{:.1} MiB", bytes as f64 / 1_048_576.0))
            .unwrap_or_else(|| "unknown".into())
    };
    let activity = &latest["activity"];
    if let Some(frames) = activity["frames"].as_u64() {
        let empty = activity["empty_frames"].as_u64().unwrap_or(0);
        let pointer = match activity["pointer_mean_us"].as_u64() {
            Some(mean) => format!(
                "{} pointer events at {mean} µs each",
                activity["pointer_events"]
            ),
            None => "no pointer motion".into(),
        };
        println!(
            "Last {} s: {frames} frames, {}% with nothing to draw; {pointer}",
            activity["period_secs"],
            (empty * 100).checked_div(frames).unwrap_or(0),
        );
    }
    println!(
        "Memory pressure: {} events; source: {}",
        data["pressure"]["events"].as_u64().unwrap_or(0),
        data["pressure"]["source"]
            .as_str()
            .unwrap_or("sampled available memory")
    );
    if let Some(apps) = data["apps"]["entries"].as_array() {
        println!("Apps (TideWM caches held for it / its attached buffers / its own memory):");
        for app in apps {
            let name = app["app_id"].as_str().filter(|name| !name.is_empty());
            let pid = app["pid"]
                .as_i64()
                .map(|pid| format!(" (pid {pid})"))
                .unwrap_or_default();
            let surfaces = match (app["windows"].as_u64(), app["layers"].as_u64()) {
                (Some(0), Some(layers)) => format!("{layers} layer surfaces"),
                (Some(windows), Some(0)) => format!("{windows} windows"),
                (windows, layers) => format!(
                    "{} windows, {} layer surfaces",
                    windows.unwrap_or(0),
                    layers.unwrap_or(0)
                ),
            };
            println!(
                "  {}{pid}: {surfaces}; holds {} in {} caches; buffers ~{}; app PSS {}",
                name.unwrap_or("(no app id)"),
                mib(&app["held_texture_estimate_bytes"]),
                app["held_entries"],
                mib(&app["client_buffer_estimate_bytes"]),
                mib(&app["client_pss_bytes"]),
            );
        }
        if let Some(omitted) = data["apps"]["omitted"].as_u64().filter(|n| *n > 0) {
            println!("  ... and {omitted} smaller apps");
        }
    }
    if let Some(warnings) = data["warnings"].as_array() {
        for warning in warnings.iter().filter(|w| w["active"] == true) {
            println!(
                "Warning: {}",
                warning["message"].as_str().unwrap_or("unknown")
            );
        }
    }
}

fn print_response(command: &str, data: &Value) {
    match command {
        "outputs" => print_outputs(data),
        "workspaces" => print_workspaces(data),
        "windows" => print_windows(data),
        "focused-window" | "focused" => print_window(data),
        "window-rules" => {
            let total = data.get("total").and_then(Value::as_u64).unwrap_or(0);
            let matched: Vec<String> = data
                .get("matched")
                .and_then(Value::as_array)
                .map(|list| list.iter().map(|index| index.to_string()).collect())
                .unwrap_or_default();
            if matched.is_empty() {
                println!("matched rules: none (of {total})");
            } else {
                println!("matched rules: {} (of {total})", matched.join(", "));
            }
        }
        "pick-window" if data.is_null() => println!("(no window there)"),
        "pick-window" => print_window(data),
        "pick-color" => println!("{}", picked_color_line(data)),
        "active-mode" => match data.as_str() {
            Some(name) => println!("{name}"),
            None => println!("(none, base keybinds active)"),
        },
        "focused-output" | "pointer-output" => {
            if data.is_null() {
                println!("(no output)");
            } else {
                print_outputs(&Value::Array(vec![data.clone()]));
            }
        }
        "layers" => print_layers(data),
        "binds" => print_binds(data),
        "cursor-position" => println!("{}", format_cursor_position(data)),
        "keyboard-layouts" | "layout" => print_keyboard_layouts(data),
        "ebb" => print_ebb_stats(data),
        "version" => {
            let version = data["version"].as_str().unwrap_or("?");
            let commit = data["commit"].as_str().unwrap_or("unknown");
            let dirty = if data["dirty"] == true { "-dirty" } else { "" };
            println!(
                "TideWM {version} ({commit}{dirty}, ipc {})",
                data["ipc_version"]
            );
        }
        "eval" | "depth" | "diagnostics" => {
            println!("{}", serde_json::to_string_pretty(data).unwrap_or_default())
        }
        _ => println!("ok"),
    }
}

fn print_keyboard_layouts(data: &Value) {
    let current = data.get("current_idx").and_then(Value::as_u64).unwrap_or(0) as usize;
    let names = data.get("names").and_then(Value::as_array);
    let codes = data.get("codes").and_then(Value::as_array);
    let count = names.map(|n| n.len()).unwrap_or(0);
    let pick = |list: Option<&Vec<Value>>| {
        list.and_then(|values| values.get(current))
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_string()
    };
    let code = match codes {
        Some(_) => pick(codes),
        None => pick(names),
    };
    println!(
        "{}/{} {} ({})",
        current + 1,
        count.max(1),
        code,
        pick(names)
    );
}

fn print_layers(data: &Value) {
    for layer in data.as_array().into_iter().flatten() {
        let text = |key: &str| {
            layer
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_string()
        };
        println!(
            "{}  layer={}  output={}",
            text("namespace"),
            text("layer"),
            text("output")
        );
    }
}

fn print_binds(data: &Value) {
    for bind in data.as_array().into_iter().flatten() {
        let combo = bind["combo"].as_str().unwrap_or("?");
        let action = bind["action"].as_str().unwrap_or("?");
        match bind["mode"].as_str() {
            Some(mode) => println!("[{mode}] {combo} -> {action}"),
            None => println!("{combo} -> {action}"),
        }
    }
}

fn format_cursor_position(data: &Value) -> String {
    let x = data["x"].as_f64().unwrap_or(0.0);
    let y = data["y"].as_f64().unwrap_or(0.0);
    let output = data["output"].as_str().unwrap_or("none");
    format!("x={x:.1} y={y:.1} output={output}")
}

fn print_outputs(data: &Value) {
    let Some(outputs) = data.as_array() else {
        return;
    };
    for o in outputs {
        println!("{}", output_line(o));
    }
}

/// One `outputs` entry as a text line. The monitor's make, model and serial
/// (from its EDID, or placeholders) follow when the compositor reports them.
fn output_line(o: &Value) -> String {
    let name = o.get("name").and_then(Value::as_str).unwrap_or("?");
    let size = o.get("size").and_then(Value::as_array);
    let (w, h) = size
        .and_then(|s| Some((s.first()?.as_i64()?, s.get(1)?.as_i64()?)))
        .unwrap_or((0, 0));
    let refresh_mhz = o.get("refresh_mhz").and_then(Value::as_i64).unwrap_or(0);
    let scale = o.get("scale").and_then(Value::as_f64).unwrap_or(1.0);
    let transform = o.get("transform").and_then(Value::as_str).unwrap_or("?");
    let workspace = o
        .get("active_workspace")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let pos = o.get("position").and_then(Value::as_array);
    let (x, y) = pos
        .and_then(|p| Some((p.first()?.as_i64()?, p.get(1)?.as_i64()?)))
        .unwrap_or((0, 0));
    let mut line = format!(
        "{name}  {w}x{h}@{:.1}Hz  scale={scale}  pos=({x},{y})  transform={transform}  workspace={workspace}",
        refresh_mhz as f64 / 1000.0
    );
    // `serial` is null when the monitor reports none.
    for key in ["make", "model", "serial"] {
        if let Some(value) = o.get(key).and_then(Value::as_str) {
            line.push_str(&format!("  {key}={value:?}"));
        }
    }
    line
}

fn print_workspaces(data: &Value) {
    let Some(workspaces) = data.as_array() else {
        return;
    };
    for w in workspaces {
        let output = w.get("output").and_then(Value::as_str).unwrap_or("?");
        let workspace = w.get("workspace").and_then(Value::as_u64).unwrap_or(0);
        let active = w.get("active").and_then(Value::as_bool).unwrap_or(false);
        let count = w.get("window_count").and_then(Value::as_u64).unwrap_or(0);
        let marker = if active { "*" } else { " " };
        let place = scratchpad_label(w).unwrap_or_else(|| format!("workspace={workspace}"));
        println!("{marker} {output}  {place}  windows={count}");
    }
}

fn print_windows(data: &Value) {
    let Some(windows) = data.as_array() else {
        return;
    };
    if windows.is_empty() {
        println!("(no mapped windows)");
        return;
    }
    for w in windows {
        print_window(w);
    }
}

/// `#1e2030  rgba(30, 32, 48, 255)  HDMI-A-2 @ 1234,567`: hex, the channels,
/// and the output with the physical pixel that was read.
fn picked_color_line(data: &Value) -> String {
    if data.is_null() {
        return "(no color picked)".into();
    }
    let channel = |name: &str| data[name].as_u64().unwrap_or(0);
    format!(
        "{}  rgba({}, {}, {}, {})  {} @ {},{}",
        data["hex"].as_str().unwrap_or("?"),
        channel("r"),
        channel("g"),
        channel("b"),
        channel("a"),
        data["output"].as_str().unwrap_or("?"),
        data["physical_x"],
        data["physical_y"],
    )
}

fn print_window(w: &Value) {
    if w.is_null() {
        println!("(none)");
        return;
    }
    let title = w.get("title").and_then(Value::as_str).unwrap_or("");
    let app_id = w.get("app_id").and_then(Value::as_str).unwrap_or("");
    let output = w.get("output").and_then(Value::as_str).unwrap_or("?");
    let place = scratchpad_label(w).unwrap_or_else(|| {
        let workspace = w
            .get("workspace")
            .and_then(Value::as_u64)
            .map(|n| n.to_string())
            .unwrap_or_else(|| "-".to_string());
        format!("workspace={workspace}")
    });
    let mut flags = Vec::new();
    for (key, label) in [
        ("floating", "floating"),
        ("pinned", "pinned"),
        ("pseudo_tiled", "pseudo-tiled"),
        ("fullscreen", "fullscreen"),
        ("maximized", "maximized"),
        ("urgent", "urgent"),
        ("focused", "focused"),
    ] {
        if w.get(key).and_then(Value::as_bool).unwrap_or(false) {
            flags.push(label);
        }
    }
    let flags = if flags.is_empty() {
        String::new()
    } else {
        format!("  [{}]", flags.join(", "))
    };
    println!("{app_id}  \"{title}\"  output={output}  {place}{flags}");
}

/// A scratchpad's synthetic workspace number (0, or counting down from
/// `u32::MAX`) is meaningless to a reader; the server sends the name
/// alongside it, so show that instead when present.
fn scratchpad_label(w: &Value) -> Option<String> {
    let name = w.get("scratchpad")?.as_str()?;
    Some(if name.is_empty() {
        "scratchpad".to_string()
    } else {
        format!("scratchpad:{name}")
    })
}

fn print_help() {
    print!("{}", help_text());
}

fn help_text() -> String {
    r#"tidectl - control interface for a running TideWM

USAGE:
    tidectl <query>
    tidectl <action>
    tidectl subscribe [event...]

QUERIES:
    outputs             list outputs (name, mode, scale, position, transform, active workspace)
    workspaces          list known workspaces (output, number, active, window count)
    windows             list currently mapped windows
    window-rules <ID>   indexes of the `rule {{ }}` blocks that apply to a window
    focused-window       (alias: focused) the currently focused window, if any
    focused-output      the output keybinds land on (same fields as outputs)
    pointer-output      the output under the mouse, ignoring focus (same fields)
    cursor-position     pointer position in global logical pixels and its output
    layers              mapped layer-shell surfaces (namespace, layer, output)
    active-mode         the currently active `mode <name> { }` block, if any
    resolve-window --pid <PID> | --app-id <ID> | --window-id <ID>
                        resolve a notification source; ambiguous matches fail
    keyboard-layouts     current XKB layout (alias: layout; `--json`: current_idx, names, codes)
    eval <expression>   evaluate a Wave expression on the running session (tidectl eval "tide.workspace")
    version             TideWM version, commit and IPC revision
    binds               every active keybind (mode, combo and action)
    diagnostics         build, backend, engine and config state of the running compositor
    depth                Depth settings, sleeping windows and artwork state

DEPTH (live overrides; edit depth {} in config.wave to persist):
    tidectl depth set --enabled on --after-ms 300000 --wake click|hover
    tidectl depth set --look dim|desaturate|last-frame|color|image
    tidectl depth set --color 1A2B3C|none --image "/path/to/art.png" --fit cover|contain
    tidectl depth set --image none

STREAMING:
    subscribe [event...]   long-lived: print one JSON line per event
                        ({"event": "...", "data": ...}) until TideWM exits.
                        Channel names: window, workspace, focus, urgent,
                        depth, config, layout, output, mode, engine,
                        scroll, ebb, bell. No names subscribes to all. Use
                        --socket to point at a specific compositor.

DIAGNOSTICS:
    doctor              run quick health checks (PASS/WARN/FAIL/SKIP)
    doctor --json       same checks as machine-readable JSON
    pick-window [--timeout <s>]  click a window to print it; Escape cancels
    pick-color [--timeout <s>]   click to print the on-screen pixel color;
                        Escape cancels
    ebb stats [--json]     show Ebb resource history and warnings
    ebb run [--deep]       queue a safe cache pass
    ebb init [--config <path>] create ebb.wave and add its include
    perf [--window|-w <s>] sample the compositor's RAM/CPU and render state
                        over a window (default 3s); --json for raw output.
                        No GPU-busy% (not portable); use a vendor tool.
    report [--output|-o <path>]   write a full diagnostic report file (default
                        tidewm-report.txt) for attaching to a GitHub issue;
                        embeds the doctor quick check, stays compact unless
                        problems were detected

SHELL:
    completions bash|zsh|fish  print a shell completion script

ACTIONS:
    Any action a `bind` accepts in config.wave works here too, e.g.:
        spawn:<command>, spawn-terminal,
        close-window, toggle-floating, toggle-fullscreen, toggle-windowed-fullscreen, toggle-pin,
        toggle-scratchpad, move-to-scratchpad, toggle-pseudo-tile,
        toggle-float-ambient, toggle-float-anchor,
        raise-window, lower-window, focus-urgent, focus-floating, focus-tiling, switch-focus-between-floating-and-tiling, reload-config, load-config-file:<path> (or `tidectl load-config <file>`), toggle-keyboard-shortcuts-inhibit, toggle-touchpad, toggle-dpms, power-off-monitors, power-on-monitors,
        cycle-focus, focus-window-previous, focus-left/right/up/down, swap-left/right/up/down,
        group-left/right/up/down, ungroup, cycle-tab-next/prev, quit,
        mode:<name>, exit-mode, layout:bsp, layout:master,
        master-grow, master-shrink, resize-left/right/up/down,
        move-left/right/up/down, center-window, snap:left/right/top/bottom,
        consume-or-expel-left/right, consume-into-column, expel-from-column,
        switch-preset-width(-back), set-column-width:<+10%|50%|800>, maximize-column, expand-column, center-column, center-visible-columns, move-column-to-workspace:<n|name>, set-window-height:<+10%|50%|400>, reset-window-height, switch-preset-height(-back),
        focus-column-first/last, focus-column-right-or-first,
        focus-column-left-or-last, focus-window-top/bottom, move-column-first/last, move-column-to-index:<n>, toggle-column-tabbed,
        workspace-down/up (focus-workspace-down/up), focus-workspace-previous,
        snap:top-left/top-right/bottom-left/bottom-right, snap:fullscreen,
        toggle-overview

    A few space-separated shorthands, equivalent to the colon syntax above:
        tidectl engine classic|ocean|scroll  switch the live spatial engine
        tidectl focus-window <ID>          reveal and activate an exact window
        tidectl focus-app <app_id>         reveal the most recently used matching app
        tidectl workspace <N>              same as "workspace:N"
        tidectl workspace-on <output> <N>  same as "workspace-on:<output>:N"
        tidectl move-to-workspace <N>      same as "move-to-workspace:N"
        tidectl swap-workspaces <output>   same as "swap-workspaces:<output>"
        tidectl spawn <cmd...>             same as "spawn:<cmd...>"
        tidectl mode <name>                same as "mode:<name>"
        tidectl action <string>            explicit passthrough
        tidectl reload                     same as "reload-config"
        tidectl batch <action>...          validate then execute up to 128 actions

FLAGS:
    --json, -j        print the raw JSON response instead of a formatted view;
                      before any command, or after a query (tidectl outputs --json)
    --socket <path>   connect to this socket instead of auto-discovering one;
                      give it before the command: tidectl --socket <path> outputs
    -V, --version     print the tidectl version and exit
    -h, --help        global help, before the command; after a command the
                      flag belongs to that command

By default tidectl uses $TIDEWM_SOCKET if set, otherwise the newest
tidewm-*.sock under $XDG_RUNTIME_DIR.
"#
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_flag_is_global_but_passes_through_after_a_command() {
        for raw in [vec!["--version"], vec!["-V"]] {
            let flags = scan_global_flags(raw.into_iter().map(String::from).collect()).unwrap();
            assert!(flags.version);
            assert!(flags.rest.is_empty());
        }
        let flags = scan_global_flags(
            ["spawn", "mpv", "--version"]
                .into_iter()
                .map(String::from)
                .collect(),
        )
        .unwrap();
        assert!(!flags.version);
        assert_eq!(flags.rest, ["spawn", "mpv", "--version"]);
        // Help still exits for the client, and a socket flag stays global.
        let flags = scan_global_flags(vec!["--help".into()]).unwrap();
        assert!(flags.help);
        let flags = scan_global_flags(vec!["-j".into(), "outputs".into()]).unwrap();
        assert!(flags.json);
        assert_eq!(flags.rest, ["outputs"]);
    }

    #[test]
    fn subscribe_rejects_unknown_event_names_before_connecting() {
        assert_eq!(check_subscribe_events(&[]), Ok(()));
        let known = ["focus".to_string(), "ebb".to_string()];
        assert_eq!(check_subscribe_events(&known), Ok(()));
        let error = check_subscribe_events(&["windows".to_string()]).unwrap_err();
        assert!(error.contains("unknown event 'windows'"), "{error}");
    }

    #[test]
    fn help_lists_exactly_the_subscribe_events() {
        let help = help_text();
        let (_, after) = help
            .split_once("Channel names:")
            .expect("help names the subscribe events");
        let (names, _) = after
            .split_once(". No names")
            .expect("the event list ends before the default");
        // Compare whole names, so a channel that only appears inside a
        // longer word cannot pass.
        let listed: Vec<&str> = names.split(',').map(str::trim).collect();
        assert_eq!(listed, tidectl_completions::EVENTS);
    }

    #[test]
    fn output_lines_carry_the_monitor_identity() {
        let entry = json!({
            "name": "DP-9",
            "make": "Example Corp",
            "model": "PANEL 27",
            "serial": "0x0000BEEF",
            "size": [2560, 1440],
            "refresh_mhz": 59_951,
            "scale": 1.0,
            "transform": "Normal",
            "active_workspace": 1,
            "position": [0, 0],
        });
        assert_eq!(
            output_line(&entry),
            "DP-9  2560x1440@60.0Hz  scale=1  pos=(0,0)  transform=Normal  workspace=1  \
             make=\"Example Corp\"  model=\"PANEL 27\"  serial=\"0x0000BEEF\""
        );
        // A compositor without the identity keys keeps the old line.
        let mut older = entry.clone();
        for key in ["make", "model", "serial"] {
            older.as_object_mut().unwrap().remove(key);
        }
        assert!(output_line(&older).ends_with("workspace=1"));
        // A monitor without a serial reports null and the line skips it.
        let mut no_serial = entry.clone();
        no_serial["serial"] = Value::Null;
        assert!(output_line(&no_serial).ends_with("model=\"PANEL 27\""));
    }

    #[test]
    fn queries_take_a_trailing_json_flag_but_commands_keep_theirs() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut outputs = args(&["outputs", "--json"]);
        assert!(take_trailing_json_flag(&mut outputs));
        assert_eq!(outputs, args(&["outputs"]));
        let mut picked = args(&["pick-window", "--timeout", "5", "-j"]);
        assert!(take_trailing_json_flag(&mut picked));
        assert_eq!(picked, args(&["pick-window", "--timeout", "5"]));
        // An action's trailing words belong to it.
        let mut spawn = args(&["spawn", "make", "-j"]);
        assert!(!take_trailing_json_flag(&mut spawn));
        assert_eq!(spawn, args(&["spawn", "make", "-j"]));
        let mut plain = args(&["windows"]);
        assert!(!take_trailing_json_flag(&mut plain));
        assert_eq!(
            build_request(&args(&["diagnostics"])).unwrap(),
            json!({"request":"diagnostics"})
        );
        assert!(build_request(&args(&["diagnostics", "now"])).is_err());
    }

    #[test]
    fn version_command_round_trips_and_rejects_extra_words() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            build_request(&args(&["version"])).unwrap(),
            json!({"request":"version"})
        );
        assert!(build_request(&args(&["version", "now"])).is_err());
        let mut version = args(&["version", "--json"]);
        assert!(take_trailing_json_flag(&mut version));
        assert_eq!(version, args(&["version"]));
    }

    #[test]
    fn cursor_position_builds_a_query_and_prints_one_decimal() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            build_request(&args(&["cursor-position"])).unwrap(),
            json!({"request":"cursor-position"})
        );
        assert!(build_request(&args(&["cursor-position", "here"])).is_err());
        assert_eq!(
            format_cursor_position(&json!({"x":10.25,"y":3.0,"output":null})),
            format!("x={:.1} y={:.1} output=none", 10.25_f64, 3.0_f64)
        );
        assert_eq!(
            format_cursor_position(&json!({"x":-1.5,"y":720.0,"output":"DP-1"})),
            format!("x={:.1} y={:.1} output=DP-1", -1.5_f64, 720.0_f64)
        );
    }

    #[test]
    fn binds_query_has_no_arguments() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            build_request(&args(&["binds"])).unwrap(),
            json!({"request":"binds"})
        );
        assert!(build_request(&args(&["binds", "now"])).is_err());
    }

    #[test]
    fn pick_window_takes_an_optional_bounded_timeout() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            build_request(&args(&["pick-window"])).unwrap(),
            json!({"request":"pick-window"})
        );
        assert_eq!(
            build_request(&args(&["pick-window", "--timeout", "5"])).unwrap(),
            json!({"request":"pick-window","timeout_ms":5000})
        );
        assert!(build_request(&args(&["pick-window", "--timeout", "0"])).is_err());
        assert!(build_request(&args(&["pick-window", "--timeout", "999"])).is_err());
        assert!(build_request(&args(&["pick-window", "now"])).is_err());
    }

    #[test]
    fn pick_color_takes_an_optional_bounded_timeout_and_prints_one_line() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            build_request(&args(&["pick-color"])).unwrap(),
            json!({"request":"pick-color"})
        );
        assert_eq!(
            build_request(&args(&["pick-color", "--timeout", "120"])).unwrap(),
            json!({"request":"pick-color","timeout_ms":120000})
        );
        assert!(build_request(&args(&["pick-color", "--timeout", "0"])).is_err());
        assert!(build_request(&args(&["pick-color", "--timeout", "121"])).is_err());
        assert!(build_request(&args(&["pick-color", "--timeout", "-3"])).is_err());
        assert!(build_request(&args(&["pick-color", "--timeout"])).is_err());
        assert!(build_request(&args(&["pick-color", "red"])).is_err());

        let picked = json!({
            "output": "HDMI-A-2", "x": 987.2, "y": 453.6,
            "physical_x": 1234, "physical_y": 567,
            "r": 30, "g": 32, "b": 48, "a": 255, "hex": "#1e2030",
        });
        assert_eq!(
            picked_color_line(&picked),
            "#1e2030  rgba(30, 32, 48, 255)  HDMI-A-2 @ 1234,567"
        );
        assert_eq!(picked_color_line(&Value::Null), "(no color picked)");
    }

    #[test]
    fn ebb_stats_uses_a_query_and_rejects_unknown_commands() {
        assert_eq!(
            build_request(&["ebb".into(), "stats".into()]).unwrap(),
            json!({"request":"ebb-stats"})
        );
        assert_eq!(
            build_request(&["ebb".into(), "run".into()]).unwrap(),
            json!({"request":"ebb-run","deep":false})
        );
        assert_eq!(
            build_request(&["ebb".into(), "run".into(), "--deep".into()]).unwrap(),
            json!({"request":"ebb-run","deep":true})
        );
        assert!(build_request(&["ebb".into(), "run".into(), "--force".into()]).is_err());
        assert!(build_request(&["ebb".into()]).is_err());
    }

    #[test]
    fn depth_commands_preserve_paths_and_validate_whole_updates() {
        let request =
            |args: &[&str]| build_request(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(request(&["depth"]).unwrap(), json!({"request":"depth"}));
        let update = request(&[
            "depth",
            "set",
            "--background",
            "/tmp/art with spaces.gif",
            "--enabled",
            "on",
            "--fit",
            "contain",
            "--look",
            "image",
            "--wake",
            "hover",
        ])
        .unwrap();
        assert_eq!(
            update,
            json!({"request":"set-depth", "background":"/tmp/art with spaces.gif",
            "enabled":true, "background_fit":"contain", "look":"image", "wake":"hover"})
        );
        for args in [
            &["depth", "set"][..],
            &["depth", "set", "--enabled", "maybe"],
            &["depth", "set", "--fit", "stretch"],
            &["depth", "set", "--look", "dim", "--look", "color"],
            &["depth", "set", "--look", "blur"],
            &["depth", "set", "--wake", "never"],
            &["depth", "set", "--background"],
            &["depth", "typo"],
        ] {
            assert!(request(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn navigation_commands_validate_selectors_and_preserve_identity() {
        let request =
            |args: &[&str]| build_request(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            request(&["focus-window", "42"]).unwrap(),
            json!({"request":"focus-window", "window_id":42})
        );
        assert!(request(&["focus-window", "0"]).is_err());
        assert_eq!(
            request(&["focus-app", "org.example.App"]).unwrap()["app_id"],
            "org.example.App"
        );
        assert_eq!(
            request(&["resolve-window", "--pid", "123", "--app-id", "kitty"]).unwrap()["pid"],
            123
        );
        for args in [
            &["resolve-window"][..],
            &["resolve-window", "--pid", "-1"],
            &["resolve-window", "--pid", "1", "--pid", "2"],
        ] {
            assert!(request(args).is_err());
        }
    }

    #[test]
    fn window_rules_requires_exactly_one_positive_window_id() {
        let request =
            |args: &[&str]| build_request(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(
            request(&["window-rules", "7"]).unwrap(),
            json!({"request":"window-rules", "window_id":7})
        );
        for args in [
            &["window-rules"][..],
            &["window-rules", "0"],
            &["window-rules", "7", "8"],
        ] {
            assert!(request(args).is_err(), "{args:?}");
        }
    }

    fn spawn_action(args: &[&str]) -> String {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        build_request(&args).unwrap()["action"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn spawn_quotes_arguments_that_need_it() {
        assert_eq!(
            spawn_action(&["spawn", "kitty", "-e", "fish"]),
            "spawn:kitty -e fish"
        );
        assert_eq!(
            spawn_action(&["spawn", "kitty", "sh", "-c", "fastfetch; sleep 5"]),
            "spawn:kitty sh -c 'fastfetch; sleep 5'"
        );
        assert_eq!(
            spawn_action(&["spawn", "notify-send", "it's here"]),
            r"spawn:notify-send 'it'\''s here'"
        );
        assert_eq!(spawn_action(&["spawn", "foo", ""]), "spawn:foo ''");
    }

    #[test]
    fn perf_window_accepts_only_a_bounded_positive_span() {
        assert_eq!(parse_perf_window("3"), Ok(3.0));
        assert_eq!(parse_perf_window("0.5"), Ok(0.5));
        assert_eq!(parse_perf_window("86400"), Ok(86_400.0));
        for value in ["1e300", "1e20", "86401", "0", "-1", "nan", "inf", "abc"] {
            assert!(parse_perf_window(value).is_err(), "{value}");
        }
    }

    #[test]
    fn cpu_percent_is_delta_over_wall_as_one_core_fraction() {
        // 200_000 us of CPU over 1_000_000 us of wall == 20% of one core.
        let first = json!({ "cpu_user_us": 1_000_000u64, "cpu_system_us": 500_000u64 });
        let second = json!({ "cpu_user_us": 1_150_000u64, "cpu_system_us": 550_000u64 });
        let wall = Duration::from_secs(1);
        assert_eq!(cpu_percent(&first, &second, wall), Some(20.0));
    }

    #[test]
    fn cpu_percent_zero_when_idle() {
        let first = json!({ "cpu_user_us": 42u64, "cpu_system_us": 7u64 });
        let second = json!({ "cpu_user_us": 42u64, "cpu_system_us": 7u64 });
        assert_eq!(
            cpu_percent(&first, &second, Duration::from_secs(2)),
            Some(0.0)
        );
    }

    #[test]
    fn cpu_percent_none_when_fields_missing() {
        let first = json!({});
        let second = json!({ "cpu_user_us": 10u64, "cpu_system_us": 0u64 });
        assert_eq!(cpu_percent(&first, &second, Duration::from_secs(1)), None);
    }

    #[test]
    fn report_output_uses_only_filtered_subcommand_arguments() {
        assert_eq!(
            parse_report_output(&["--output".into(), "/tmp/tidewm-report.txt".into()]),
            Ok(PathBuf::from("/tmp/tidewm-report.txt"))
        );
        assert_eq!(
            parse_report_output(&[]),
            Ok(PathBuf::from("tidewm-report.txt"))
        );
        assert!(parse_report_output(&["/run/user/1000/tidewm.sock".into()]).is_err());
    }

    #[test]
    fn doctor_accepts_json_before_or_after_the_subcommand() {
        assert_eq!(parse_doctor_args(&[], true), Ok(true));
        assert_eq!(parse_doctor_args(&["--json".into()], false), Ok(true));
        assert_eq!(parse_doctor_args(&["-j".into()], false), Ok(true));
        assert!(parse_doctor_args(&["--bogus".into()], false).is_err());
    }

    #[test]
    fn bounded_line_stops_at_newline_and_preserves_the_next_record() {
        let mut reader = BufReader::new(std::io::Cursor::new(b"first\nsecond\n"));
        let mut line = Vec::new();

        assert_eq!(read_bounded_line(&mut reader, &mut line, 6).unwrap(), 6);
        assert_eq!(line, b"first\n");
        assert_eq!(read_bounded_line(&mut reader, &mut line, 7).unwrap(), 7);
        assert_eq!(line, b"second\n");
    }

    #[test]
    fn bounded_line_rejects_a_record_larger_than_its_cap() {
        let mut reader = BufReader::new(std::io::Cursor::new(b"oversized\n"));
        let mut line = Vec::new();
        let err = read_bounded_line(&mut reader, &mut line, 9).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn bounded_response_accepts_exact_cap_and_rejects_one_more_byte() {
        assert_eq!(
            read_bounded_to_end(std::io::Cursor::new(b"1234"), 4).unwrap(),
            b"1234"
        );
        let err = read_bounded_to_end(std::io::Cursor::new(b"12345"), 4).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn help_says_global_flags_go_before_the_command() {
        let help = help_text();
        assert!(help.contains("tidectl --socket <path> outputs"));
        assert!(!help.contains("(after it, it is ignored)"));
        assert!(help.contains("global help, before the command"));
        // The text is no longer a format string, so escaped braces must not leak.
        assert!(help.contains("mode <name> { }"));
        assert!(help.contains(r#"({"event": "...", "data": ...})"#));
    }

    #[test]
    fn help_lists_every_subscribe_channel() {
        let help = help_text();
        assert!(help.contains("Channel names: window, workspace, focus, urgent,"));
        assert!(help.contains("scroll, ebb, bell. No names subscribes to all."));
        assert!(!help.contains("Event names:"));
        let listed = help
            .split("Channel names:")
            .nth(1)
            .and_then(|rest| rest.split("No names").next())
            .expect("channel list");
        for name in [
            "window",
            "workspace",
            "focus",
            "urgent",
            "depth",
            "config",
            "layout",
            "output",
            "mode",
            "engine",
            "scroll",
            "ebb",
            "bell",
        ] {
            assert!(listed.contains(name), "{name}");
        }
    }

    #[test]
    fn help_lists_every_query_and_shorthand() {
        let help = help_text();
        assert!(help.contains("current XKB layout (alias: layout;"));
        assert!(help.contains("eval <expression>"));
        assert!(help.contains("tidectl eval \"tide.workspace\""));
        assert!(help.contains("tidectl reload"));
        assert!(help.contains("perf [--window|-w <s>]"));
        assert!(help.contains("report [--output|-o <path>]"));
    }
}
