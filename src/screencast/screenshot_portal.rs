//! `org.freedesktop.impl.portal.Screenshot` backend (version 2), served
//! beside the ScreenCast and GlobalShortcuts backends at
//! `/org/freedesktop/portal/desktop` under the same
//! `org.freedesktop.impl.portal.desktop.tidewm` name.
//!
//! `Screenshot` captures every output through the compositor's capture core
//! and returns the `file://` URI of a PNG in the user's cache directory.
//! `PickColor` waits for a click through the `pick-color` flow and returns
//! the pixel under it. Both go through the shared capture path, so
//! `block_capture` content reads as black and a locked session is refused.
//! There is no dialog. An `interactive` screenshot is the `pick-region` drag
//! (`screenshot_region`): the rectangle is the consent and the picture, and
//! Escape cancels it. Any other screenshot is taken straight away, for host
//! apps and for apps the frontend asked the user about. A click on a mouse
//! button other than the left one cancels `PickColor`.

use std::collections::HashMap;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use smithay::reexports::calloop::channel::Sender;
use zbus::interface;
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use super::portal::sender_of;
use super::screenshot_compose::{compose, Placement};
use super::screenshot_file::{file_uri, save_png, screenshot_dir};
use super::screenshot_region::Cooldown;
use super::screenshot_request::{Crop, ScreenshotRequest, Shot};
use super::{ScreencastEvent, ScreencastFrame};
use crate::tide_core::global_shortcuts::valid_app_id;

pub(super) const RESPONSE_SUCCESS: u32 = 0;
pub(super) const RESPONSE_CANCELLED: u32 = 1;
pub(super) const RESPONSE_OTHER_ERROR: u32 = 2;

pub(super) type Results = (u32, HashMap<String, OwnedValue>);

/// Screenshots rendered or encoded at once. Each holds a few full frames.
const MAX_SCREENSHOTS: usize = 2;
/// How long the outputs get to render their frames.
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
const MAX_HANDLE_BYTES: usize = 255;

fn failed() -> zbus::fdo::Result<Results> {
    Ok((RESPONSE_OTHER_ERROR, HashMap::new()))
}

/// What `Request.Close` reaches: a flag the waiting call checks, and the
/// pick socket to shut so a click wait ends at once.
pub(super) struct Cancel {
    closed: AtomicBool,
    pub(super) pick: Mutex<Option<UnixStream>>,
    compositor: Sender<ScreencastEvent>,
}

impl Cancel {
    fn close(&self) {
        self.closed.store(true, Ordering::Release);
        let pick = self.pick.lock().unwrap().take();
        if let Some(stream) = pick {
            let _ = stream.shutdown(Shutdown::Both);
            let _ = self
                .compositor
                .send(ScreencastEvent::Screenshot(ScreenshotRequest::PickClosed));
        }
    }

    pub(super) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
}

/// `org.freedesktop.impl.portal.Request`, exported at the handle for the
/// length of one call so the frontend can cancel it.
struct RequestObject {
    owner: zbus::names::OwnedUniqueName,
    cancel: Arc<Cancel>,
}

#[interface(name = "org.freedesktop.impl.portal.Request")]
impl RequestObject {
    fn close(&self, #[zbus(header)] header: Header<'_>) -> zbus::fdo::Result<()> {
        if sender_of(&header)? != self.owner {
            return Err(zbus::fdo::Error::AccessDenied(
                "portal request belongs to another D-Bus client".into(),
            ));
        }
        self.cancel.close();
        Ok(())
    }
}

/// Serves the backend on `builder`'s connection.
pub(super) fn serve(
    builder: zbus::blocking::connection::Builder<'static>,
    compositor: Sender<ScreencastEvent>,
) -> zbus::Result<zbus::blocking::connection::Builder<'static>> {
    builder.serve_at(
        "/org/freedesktop/portal/desktop",
        ScreenshotPortal::new(compositor),
    )
}

struct ScreenshotPortal {
    compositor: Sender<ScreencastEvent>,
    running: Arc<AtomicUsize>,
    /// Apps that cancelled an interactive screenshot lately.
    cooldown: Arc<Mutex<Cooldown>>,
}

impl ScreenshotPortal {
    fn new(compositor: Sender<ScreencastEvent>) -> Self {
        Self {
            compositor,
            running: Arc::new(AtomicUsize::new(0)),
            cooldown: Arc::default(),
        }
    }

    /// Exports the request object, runs `call` and removes the object again.
    async fn request<F, Fut>(
        &self,
        handle: &OwnedObjectPath,
        app_id: &str,
        header: &Header<'_>,
        emitter: &SignalEmitter<'_>,
        call: F,
    ) -> zbus::fdo::Result<Results>
    where
        F: FnOnce(Arc<Cancel>) -> Fut,
        Fut: std::future::Future<Output = Results>,
    {
        if !valid_app_id(app_id) || handle.as_str().len() > MAX_HANDLE_BYTES {
            tracing::warn!("Refusing a portal request with an oversized handle or app id");
            return failed();
        }
        let cancel = Arc::new(Cancel {
            closed: AtomicBool::new(false),
            pick: Mutex::new(None),
            compositor: self.compositor.clone(),
        });
        let object = RequestObject {
            owner: sender_of(header)?,
            cancel: cancel.clone(),
        };
        let server = emitter.connection().object_server();
        match server.at(handle, object).await {
            Ok(true) => {}
            _ => return failed(),
        }
        let results = call(cancel).await;
        let _ = server.remove::<RequestObject, _>(handle).await;
        Ok(results)
    }
}

/// Whether a screenshot that is not interactive may be taken without asking
/// the user. A host application has an empty `app_id`; a sandboxed one has
/// been allowed only when the frontend says it checked the permission
/// store. TideWM has no confirmation dialog of its own, so every other
/// request is refused. An interactive one asks through the region drag.
fn may_capture(app_id: &str, permission_store_checked: bool) -> bool {
    app_id.is_empty() || permission_store_checked
}

/// Holds one of the `MAX_SCREENSHOTS` slots until dropped.
struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn take(running: &Arc<AtomicUsize>) -> Option<Self> {
        let taken = running.fetch_add(1, Ordering::AcqRel);
        if taken >= MAX_SCREENSHOTS {
            running.fetch_sub(1, Ordering::AcqRel);
            return None;
        }
        Some(Self(running.clone()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[interface(name = "org.freedesktop.impl.portal.Screenshot")]
impl ScreenshotPortal {
    // Lowercase per the interface XML, as for the other backends.
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }

    async fn screenshot(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<Results> {
        let Some(slot) = Slot::take(&self.running) else {
            tracing::warn!("Refusing a screenshot while others are still running");
            return failed();
        };
        let flag = |key: &str| matches!(options.get(key).map(|v| &**v), Some(Value::Bool(true)));
        let interactive = flag("interactive");
        if !interactive && !may_capture(&app_id, flag("permission_store_checked")) {
            // `xdg-desktop-portal` only asks the user to allow a sandboxed
            // app when the request is not interactive, so this one was not
            // asked and there is no dialog to ask it with.
            tracing::debug!(
                app_id,
                "Refusing a screenshot: the frontend did not check this app's permission"
            );
            return failed();
        }
        if interactive
            && self
                .cooldown
                .lock()
                .unwrap()
                .active(&app_id, Instant::now())
        {
            tracing::debug!(
                app_id,
                "Refusing an interactive screenshot right after a cancel"
            );
            return failed();
        }
        let compositor = self.compositor.clone();
        let cooldown = self.cooldown.clone();
        self.request(
            &handle,
            &app_id.clone(),
            &header,
            &emitter,
            |cancel| async move {
                let _slot = slot;
                if interactive {
                    let results = super::screenshot_region::interactive_screenshot(
                        compositor,
                        cancel,
                        app_id.clone(),
                    )
                    .await;
                    if results.0 == RESPONSE_CANCELLED {
                        cooldown.lock().unwrap().start(&app_id, Instant::now());
                    }
                    results
                } else {
                    take_screenshot(compositor, cancel).await
                }
            },
        )
        .await
    }

    async fn pick_color(
        &self,
        handle: OwnedObjectPath,
        app_id: String,
        _parent_window: String,
        _options: HashMap<String, OwnedValue>,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<Results> {
        let compositor = self.compositor.clone();
        self.request(&handle, &app_id, &header, &emitter, |cancel| {
            super::screenshot_pick::pick_color(compositor, cancel)
        })
        .await
    }
}

async fn take_screenshot(compositor: Sender<ScreencastEvent>, cancel: Arc<Cancel>) -> Results {
    let (reply, answer) = mpsc::sync_channel(1);
    let request = ScreenshotRequest::Capture { reply };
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
        let frames = frames
            .into_iter()
            .map(|(frame, placement, _)| (frame, placement))
            .collect();
        let canvas = compose(frames)?;
        let path = save_png(&dir, &canvas).map_err(|err| format!("could not save it: {err}"))?;
        Ok::<_, String>(Some(path))
    })
    .await;
    screenshot_results(outcome)
}

/// The portal answer for a finished screenshot: its file, cancelled, or an
/// error.
pub(super) fn screenshot_results(outcome: Result<Option<std::path::PathBuf>, String>) -> Results {
    match outcome {
        Ok(Some(path)) => {
            let mut results = HashMap::new();
            results.insert(
                "uri".to_string(),
                OwnedValue::try_from(Value::from(file_uri(&path)))
                    .expect("a String always converts to OwnedValue"),
            );
            (RESPONSE_SUCCESS, results)
        }
        Ok(None) => (RESPONSE_CANCELLED, HashMap::new()),
        Err(reason) => {
            tracing::warn!(reason, "Portal screenshot failed");
            (RESPONSE_OTHER_ERROR, HashMap::new())
        }
    }
}

/// Waits until every output has delivered its frame, the caller cancels or
/// `CAPTURE_TIMEOUT` passes (the outputs that did not answer are closed).
pub(super) fn wait_for_frames(
    shots: Vec<Shot>,
    cancel: &Cancel,
) -> Result<Vec<(ScreencastFrame, Placement, Option<Crop>)>, String> {
    let deadline = Instant::now() + CAPTURE_TIMEOUT;
    while shots
        .iter()
        .any(|shot| shot.target.pending.load(Ordering::Acquire))
    {
        if cancel.is_closed() || Instant::now() >= deadline {
            for shot in &shots {
                shot.target.close();
            }
            return if cancel.is_closed() {
                Ok(Vec::new())
            } else {
                Err("an output did not render its frame in time".into())
            };
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    // An output that was switched off after the request, or whose capture
    // failed, has no frame: the picture is made from the others.
    let frames: Vec<_> = shots
        .into_iter()
        .filter_map(|shot| {
            let frame = shot.target.frame.lock().unwrap().take()?;
            let frame = Arc::try_unwrap(frame).unwrap_or_else(|shared| ScreencastFrame {
                pixels: shared.pixels.clone(),
                width: shared.width,
                height: shared.height,
                stride: shared.stride,
            });
            Some((frame, shot.placement, shot.crop))
        })
        .collect();
    if frames.is_empty() {
        return Err("no output could be captured".into());
    }
    Ok(frames)
}

#[cfg(test)]
#[path = "screenshot_portal_tests.rs"]
mod tests;
