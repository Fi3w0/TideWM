//! `tidectl chooser-schema` and `tidectl chooser-test`: tools for people who
//! write a screencast chooser (`screencast { chooser_cmd }`).
//!
//! The protocol types and the process runner are the compositor's own files,
//! included by path, so a chooser that passes `chooser-test` is held to the
//! same size limits, time limit and validation TideWM applies.

use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[allow(dead_code)]
#[path = "../../screencast/chooser/protocol.rs"]
mod protocol;
#[allow(dead_code)]
#[path = "../../screencast/chooser/runner.rs"]
mod runner;

use protocol::{Request, Selection, Verdict};

const DEFAULT_TIMEOUT_SECS: u64 = 120;
const USAGE: &str =
    "usage: tidectl chooser-test [--request FILE] [--timeout SECONDS] [--] PROGRAM [ARG...]";

/// The JSON Schema a chooser reads (`request`) or writes (`response`).
pub fn schema(args: &[String]) -> Result<&'static str, String> {
    match args {
        [which] if which == "request" => Ok(protocol::REQUEST_SCHEMA),
        [which] if which == "response" => Ok(protocol::RESPONSE_SCHEMA),
        _ => Err("usage: tidectl chooser-schema request|response".into()),
    }
}

struct TestArgs {
    request_file: Option<String>,
    timeout: Duration,
    argv: Vec<String>,
}

fn parse_test_args(args: &[String]) -> Result<TestArgs, String> {
    let mut parsed = TestArgs {
        request_file: None,
        timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
        argv: Vec::new(),
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--request" => {
                parsed.request_file = Some(args.next().ok_or("--request needs a file")?.clone());
            }
            "--timeout" => {
                let seconds: u64 = args
                    .next()
                    .and_then(|value| value.parse().ok())
                    .filter(|seconds| *seconds > 0)
                    .ok_or("--timeout needs a positive number of seconds")?;
                parsed.timeout = Duration::from_secs(seconds);
            }
            "--" => {
                parsed.argv.extend(args.by_ref().cloned());
            }
            _ => {
                parsed.argv.push(arg.clone());
                parsed.argv.extend(args.by_ref().cloned());
            }
        }
    }
    if parsed.argv.is_empty() {
        return Err(USAGE.into());
    }
    Ok(parsed)
}

/// Runs a chooser against a sample (or supplied) request and reports what
/// TideWM would do with its answer. `Err` means TideWM would fall back to
/// the built-in picker.
pub fn run_test(args: &[String]) -> Result<String, String> {
    let parsed = parse_test_args(args)?;
    let text = match &parsed.request_file {
        Some(path) => std::fs::read_to_string(path).map_err(|err| format!("{path}: {err}"))?,
        None => protocol::SAMPLE_REQUEST.to_string(),
    };
    let mut request: Request =
        serde_json::from_str(&text).map_err(|err| format!("request is not valid: {err}"))?;
    let bytes = request.encode();

    let mut command = Command::new(&parsed.argv[0]);
    command.args(&parsed.argv[1..]);
    let limits = runner::Limits {
        timeout: parsed.timeout,
        max_line: protocol::MAX_RESPONSE_BYTES,
    };
    let line = runner::run(command, bytes, &limits, &AtomicBool::new(false))
        .map_err(|err| format!("chooser failed ({err}); TideWM would show its built-in picker"))?;
    judge(&request, &line)
}

/// Checks one answer line the way the compositor does.
fn judge(request: &Request, line: &str) -> Result<String, String> {
    let verdict = protocol::parse_response(line)
        .and_then(|response| protocol::validate(request, response))
        .map_err(|err| format!("{err}; TideWM would show its built-in picker"))?;
    Ok(match verdict {
        Verdict::Cancelled => "ok: cancelled, TideWM ends the request".to_string(),
        Verdict::Selected { selections, .. } => {
            let chosen: Vec<String> = selections.iter().map(describe).collect();
            format!("ok: TideWM would share {}", chosen.join(", "))
        }
    })
}

fn describe(selection: &Selection) -> String {
    match selection {
        Selection::Monitor { output } => format!("monitor {output}"),
        Selection::Window { id } => format!("window {id}"),
        Selection::Virtual => "the virtual display".to_string(),
        Selection::Region {
            output,
            x,
            y,
            width,
            height,
        } => format!("region {width}x{height}+{x}+{y} of monitor {output}"),
    }
}

#[cfg(test)]
mod tests;
