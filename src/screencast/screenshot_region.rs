//! An interactive `Screenshot`: the `pick-region` drag is the consent.
//!
//! The compositor runs the drag through the IPC `pick-region` flow, with a
//! socket pair standing in for the client (`screenshot_pick::pick_reply`),
//! and the picked rectangle is the screenshot: one capture of that output,
//! cropped to the rectangle. Escape, another button, the timeout or a
//! closed request answer "cancelled" and take nothing. GNOME, COSMIC and
//! the wlroots portals treat their selection the same way.

use std::collections::HashMap;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use smithay::{
    reexports::calloop::channel::Sender,
    utils::{Logical, Rectangle},
};

use super::screenshot_compose::crop;
use super::screenshot_file::{save_png, screenshot_dir};
use super::screenshot_pick::pick_reply;
use super::screenshot_portal::{
    screenshot_results, wait_for_frames, Cancel, Results, RESPONSE_CANCELLED, RESPONSE_OTHER_ERROR,
};
use super::screenshot_request::ScreenshotRequest;
use super::ScreencastEvent;

/// Longest output name accepted from the reply. Connector names are short.
const MAX_OUTPUT_NAME: usize = 255;
/// Largest coordinate or size accepted from the reply, in logical pixels.
const MAX_EXTENT: i64 = 100_000;

/// How long an app that cancelled an interactive screenshot waits before it
/// may ask again. The drag takes the pointer and keyboard from the user, so
/// an app that opens and closes it over and over must not keep them.
const COOLDOWN: Duration = Duration::from_secs(5);
/// Apps remembered at once; the oldest goes first.
const MAX_COOLDOWN_APPS: usize = 64;
/// Longest app name shown on the overlay, in characters.
const MAX_CAPTION_NAME: usize = 48;

/// Apps that cancelled lately and until when they must wait. The empty
/// string is every host application.
#[derive(Default)]
pub(super) struct Cooldown {
    until: HashMap<String, Instant>,
}

impl Cooldown {
    pub(super) fn active(&mut self, app_id: &str, now: Instant) -> bool {
        self.until.retain(|_, until| *until > now);
        self.until.contains_key(app_id)
    }

    pub(super) fn start(&mut self, app_id: &str, now: Instant) {
        self.until.retain(|_, until| *until > now);
        if self.until.len() >= MAX_COOLDOWN_APPS && !self.until.contains_key(app_id) {
            if let Some(oldest) = self
                .until
                .iter()
                .min_by_key(|(_, until)| **until)
                .map(|(app, _)| app.clone())
            {
                self.until.remove(&oldest);
            }
        }
        self.until.insert(app_id.to_string(), now + COOLDOWN);
    }
}

/// The overlay line that says who asked: `Screenshot requested by Firefox`.
/// The name is the desktop entry's, else the app id, else "An app", with
/// control characters dropped and the length bounded.
fn requested_by(name: Option<&str>, app_id: &str) -> String {
    let clean = |text: &str| {
        let text: String = text
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_CAPTION_NAME)
            .collect();
        text.trim().to_string()
    };
    let who = [name.unwrap_or_default(), app_id]
        .into_iter()
        .map(clean)
        .find(|text| !text.is_empty())
        .unwrap_or_else(|| "An app".to_string());
    format!("Screenshot requested by {who}")
}

/// How the drag ended.
#[derive(Debug, PartialEq, Eq)]
enum Picked {
    Region {
        output: String,
        region: Rectangle<i32, Logical>,
    },
    /// Escape, another button, the timeout, a newer pick or a hangup.
    Cancelled,
    Failed(String),
}

pub(super) async fn interactive_screenshot(
    compositor: Sender<ScreencastEvent>,
    cancel: Arc<Cancel>,
    app_id: String,
) -> Results {
    let caption = blocking::unblock(move || {
        let name = super::app_info::AppDirectory::new(0).name_of(&app_id);
        requested_by(name.as_deref(), &app_id)
    })
    .await;
    let line = match pick_reply(compositor.clone(), &cancel, |stream| {
        ScreenshotRequest::PickRegion { stream, caption }
    })
    .await
    {
        Ok(line) => line,
        Err(early) => return early,
    };
    let picked = match line {
        Ok(line) => parse_picked(&line),
        Err(err) => Picked::Failed(err.to_string()),
    };
    if cancel.is_closed() {
        return (RESPONSE_CANCELLED, HashMap::new());
    }
    let (output, region) = match picked {
        Picked::Region { output, region } => (output, region),
        Picked::Cancelled => return (RESPONSE_CANCELLED, HashMap::new()),
        Picked::Failed(reason) => {
            tracing::debug!(reason, "Portal region pick did not complete");
            return (RESPONSE_OTHER_ERROR, HashMap::new());
        }
    };

    let (reply, answer) = mpsc::sync_channel(1);
    let request = ScreenshotRequest::CaptureRegion {
        output,
        region,
        reply,
    };
    if compositor
        .send(ScreencastEvent::Screenshot(request))
        .is_err()
    {
        return (RESPONSE_OTHER_ERROR, HashMap::new());
    }
    let outcome = blocking::unblock(move || {
        let shots = answer
            .recv()
            .map_err(|_| "the compositor dropped the request".to_string())?
            .map_err(str::to_string)?;
        let dir = screenshot_dir().ok_or("no cache directory for screenshots")?;
        let frames = wait_for_frames(shots, &cancel)?;
        if cancel.is_closed() {
            return Ok(None);
        }
        let (frame, _, region) = frames
            .into_iter()
            .next()
            .ok_or("no output could be captured")?;
        let canvas = crop(&frame, region.ok_or("the capture has no region")?)?;
        let path = save_png(&dir, &canvas).map_err(|err| format!("could not save it: {err}"))?;
        Ok::<_, String>(Some(path))
    })
    .await;
    screenshot_results(outcome)
}

/// Reads the `pick-region` reply line.
fn parse_picked(line: &str) -> Picked {
    let Ok(reply) = serde_json::from_str::<serde_json::Value>(line) else {
        return Picked::Failed("the pick reply is not JSON".into());
    };
    if reply["ok"] != serde_json::Value::Bool(true) {
        let reason = reply["error"].as_str().unwrap_or("pick failed");
        return match reason {
            "cancelled"
            | "timed out waiting for a region"
            | "replaced by a newer pick request"
            | "client disconnected" => Picked::Cancelled,
            other => Picked::Failed(other.to_string()),
        };
    }
    let data = &reply["data"];
    let number = |key: &str| {
        data[key]
            .as_i64()
            .filter(|value| (0..=MAX_EXTENT).contains(value))
            .map(|value| value as i32)
    };
    let output = data["output"]
        .as_str()
        .filter(|name| !name.is_empty() && name.len() <= MAX_OUTPUT_NAME);
    match (
        output,
        number("x"),
        number("y"),
        number("width"),
        number("height"),
    ) {
        (Some(output), Some(x), Some(y), Some(width), Some(height)) if width > 0 && height > 0 => {
            Picked::Region {
                output: output.to_string(),
                region: Rectangle::new((x, y).into(), (width, height).into()),
            }
        }
        _ => Picked::Failed("the pick reply has no usable region".into()),
    }
}

#[cfg(test)]
#[path = "screenshot_region_tests.rs"]
mod tests;
