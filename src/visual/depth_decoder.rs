//! The shared Depth artwork decoder thread. It is started lazily and reused
//! for every asset so its malloc arena is not rebuilt per decode.

use std::{
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
};

use smithay::reexports::calloop::ping::Ping;

use super::depth_background::{DecodedFrame, Source};

pub(super) type FrameResult = Result<DecodedFrame, String>;

pub(super) enum DecodeRequest {
    Open {
        path: PathBuf,
        results: mpsc::SyncSender<FrameResult>,
    },
    Next,
    Cancel,
}

/// A lazily started thread shared by every asset. The single `pending` slot
/// coalesces rapid reselections: a newer request replaces an unstarted one.
pub(super) struct Decoder {
    pub(super) pending: Arc<Mutex<Option<DecodeRequest>>>,
    notify: mpsc::SyncSender<()>,
}

impl Decoder {
    pub(super) fn spawn(wake: Ping) -> std::io::Result<Self> {
        let pending = Arc::new(Mutex::new(None));
        let commands = pending.clone();
        let (notify, notifications) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("depth-artwork".into())
            .spawn(move || {
                // Only an animated GIF stays here between frames. Stills are
                // dropped (file bytes included) once their frame is produced.
                let mut current: Option<(Source, mpsc::SyncSender<FrameResult>)> = None;
                while notifications.recv().is_ok() {
                    let request = commands
                        .lock()
                        .unwrap_or_else(|error| error.into_inner())
                        .take();
                    let (source, results) = match request {
                        Some(DecodeRequest::Open { path, results }) => {
                            current = None;
                            (Source::open(&path), results)
                        }
                        Some(DecodeRequest::Next) => match current.take() {
                            Some((source, results)) => (Ok(source), results),
                            None => continue,
                        },
                        Some(DecodeRequest::Cancel) => {
                            current = None;
                            continue;
                        }
                        None => continue,
                    };
                    let (next, frame) = match source {
                        Ok(mut source) => {
                            let frame = source.next();
                            let animated = frame.as_ref().is_ok_and(|frame| frame.delay.is_some());
                            (animated.then_some(source), frame)
                        }
                        Err(error) => (None, Err(error)),
                    };
                    // A closed receiver means the asset was reset meanwhile.
                    if results.try_send(frame).is_ok() {
                        current = next.map(|source| (source, results));
                        wake.ping();
                    }
                }
            })?;
        Ok(Self { pending, notify })
    }

    /// Returns false when the thread is gone.
    pub(super) fn submit(&self, request: DecodeRequest) -> bool {
        *self
            .pending
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(request);
        !matches!(
            self.notify.try_send(()),
            Err(mpsc::TrySendError::Disconnected(()))
        )
    }
}
