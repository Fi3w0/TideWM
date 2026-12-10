//! `PickColor` for the Screenshot portal: waits for a click through the
//! `pick-color` flow and turns its reply into the portal's colour value.
//!
//! The flow answers over a socket, one JSON line, as it does for `tidectl
//! pick-color`. A socket pair stands in for the IPC client: the compositor
//! gets one end and this side reads the other. Shutting the pair (see
//! `Cancel::close`) ends the wait and shows the compositor a hangup.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

use smithay::reexports::calloop::channel::Sender;
use zbus::zvariant::{OwnedValue, Value};

use super::screenshot_portal::{
    Cancel, Results, RESPONSE_CANCELLED, RESPONSE_OTHER_ERROR, RESPONSE_SUCCESS,
};
use super::screenshot_request::ScreenshotRequest;
use super::ScreencastEvent;

/// A colour reply line is a few hundred bytes; anything longer is not ours.
const MAX_REPLY_BYTES: u64 = 4096;
/// Longer than the compositor's own pick timeout, so it ends first.
const PICK_READ_TIMEOUT: Duration = Duration::from_secs(150);

pub(super) async fn pick_color(
    compositor: Sender<ScreencastEvent>,
    cancel: Arc<Cancel>,
) -> Results {
    let line = match pick_reply(compositor, &cancel, |stream| ScreenshotRequest::PickColor {
        stream,
    })
    .await
    {
        Ok(line) => line,
        Err(early) => return early,
    };
    let outcome = line
        .map_err(|err| err.to_string())
        .and_then(|line| parse_color(&line));
    if cancel.is_closed() {
        return (RESPONSE_CANCELLED, HashMap::new());
    }
    match outcome {
        Ok(Some(rgb)) => {
            let mut results = HashMap::new();
            results.insert(
                "color".to_string(),
                OwnedValue::try_from(Value::from(rgb))
                    .expect("three f64 always convert to OwnedValue"),
            );
            (RESPONSE_SUCCESS, results)
        }
        // A click that cancelled, or the pick timing out.
        Ok(None) => (RESPONSE_CANCELLED, HashMap::new()),
        Err(reason) => {
            tracing::debug!(reason, "Portal colour pick did not complete");
            (RESPONSE_OTHER_ERROR, HashMap::new())
        }
    }
}

/// Starts the pick `request` builds from one end of a socket pair and waits
/// for its one reply line. `Err` is the portal answer when the request
/// ended before there was a line to read: it was closed already, or the
/// compositor is gone. Shutting the pair (`Cancel::close`) ends the wait.
pub(super) async fn pick_reply(
    compositor: Sender<ScreencastEvent>,
    cancel: &Cancel,
    request: impl FnOnce(UnixStream) -> ScreenshotRequest,
) -> Result<std::io::Result<String>, Results> {
    let Ok((ours, theirs)) = UnixStream::pair() else {
        return Err((RESPONSE_OTHER_ERROR, HashMap::new()));
    };
    let Ok(reader) = ours.try_clone() else {
        return Err((RESPONSE_OTHER_ERROR, HashMap::new()));
    };
    *cancel.pick.lock().unwrap() = Some(ours);
    if cancel.is_closed() {
        return Err((RESPONSE_CANCELLED, HashMap::new()));
    }
    if compositor
        .send(ScreencastEvent::Screenshot(request(theirs)))
        .is_err()
    {
        return Err((RESPONSE_OTHER_ERROR, HashMap::new()));
    }
    let line = blocking::unblock(move || read_reply(reader)).await;
    // The pick is over: nothing is left for `Close` to shut.
    cancel.pick.lock().unwrap().take();
    Ok(line)
}

/// The one reply line the pick flow writes, bounded in size and time.
fn read_reply(stream: UnixStream) -> std::io::Result<String> {
    stream.set_read_timeout(Some(PICK_READ_TIMEOUT))?;
    let mut line = String::new();
    let read = BufReader::new(stream.take(MAX_REPLY_BYTES)).read_line(&mut line)?;
    if read == 0 {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    Ok(line)
}

/// `Ok(Some(rgb))` for a picked pixel as portal values in `[0, 1]`,
/// `Ok(None)` when the pick ended without one, `Err` for an error reply.
fn parse_color(line: &str) -> Result<Option<(f64, f64, f64)>, String> {
    let reply: serde_json::Value = serde_json::from_str(line).map_err(|err| err.to_string())?;
    if reply["ok"] != serde_json::Value::Bool(true) {
        return Err(reply["error"].as_str().unwrap_or("pick failed").to_string());
    }
    let data = &reply["data"];
    if data.is_null() {
        return Ok(None);
    }
    let channel = |key: &str| {
        data[key]
            .as_u64()
            .filter(|&value| value <= 255)
            .map(|value| value as f64 / 255.0)
            .ok_or_else(|| format!("reply has no {key} channel"))
    };
    Ok(Some((channel("r")?, channel("g")?, channel("b")?)))
}

#[cfg(test)]
#[path = "screenshot_pick_tests.rs"]
mod tests;
