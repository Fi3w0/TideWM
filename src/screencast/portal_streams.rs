//! The streams of one portal ScreenCast session: what `SelectSources` asks
//! for, one PipeWire worker per chosen source at `Start`, and the `streams`
//! result describing them.
//!
//! Written against `org.freedesktop.impl.portal.ScreenCast` version 6 (the
//! xdg-desktop-portal `data/` XML; 1.20 ships the version 5 text):
//! `multiple` (`SelectSources`) returns one stream per chosen source;
//! each stream carries `position`, `size`, `source_type` (version 3),
//! `mapping_id` (version 5) and `pipewire-serial`, the node's never-reused
//! `object.serial` (version 6).

use std::collections::HashMap;

use smithay::reexports::calloop::channel::Sender;
use zbus::zvariant::{OwnedValue, Value};

use super::ipc::{ExitSlot, ScreencastRegistry, ScreencastSessionInfo};
use super::pipewire_thread::{self, StreamHandle};
use super::stream_rate::StreamRate;
use super::{CursorMode, ScreencastEvent, SourceChoice};

pub(super) const SOURCE_TYPE_MONITOR: u32 = 1;
pub(super) const SOURCE_TYPE_WINDOW: u32 = 2;
pub(super) const SOURCE_TYPE_VIRTUAL: u32 = 4;
pub(super) const SOURCE_TYPES: u32 = SOURCE_TYPE_MONITOR | SOURCE_TYPE_WINDOW | SOURCE_TYPE_VIRTUAL;

/// The `SelectSources` options that shape the pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SourceRequest {
    /// Supported source type bits the application allows.
    pub(super) types: u32,
    /// The application accepts several streams.
    pub(super) multiple: bool,
}

impl SourceRequest {
    /// `types` defaults to MONITOR and `multiple` to false, as the spec
    /// says. `None` when no requested type is supported.
    pub(super) fn from_options(options: &HashMap<String, OwnedValue>) -> Option<Self> {
        let types = options
            .get("types")
            .and_then(|value| u32::try_from(value).ok())
            .unwrap_or(SOURCE_TYPE_MONITOR)
            & SOURCE_TYPES;
        let multiple = options
            .get("multiple")
            .and_then(|value| bool::try_from(value).ok())
            .unwrap_or(false);
        (types != 0).then_some(Self { types, multiple })
    }
}

/// One running stream of a session.
pub(super) struct Started {
    pub(super) handle: StreamHandle,
    pub(super) node_id: u32,
    pub(super) choice: SourceChoice,
    rate: StreamRate,
    exit_slot: ExitSlot,
}

/// Starts a PipeWire stream for each choice, in order. On a failure the
/// streams already started are dropped, which stops them.
pub(super) async fn start_all(
    choices: Vec<SourceChoice>,
    cursor_mode: CursorMode,
    compositor: &Sender<ScreencastEvent>,
) -> Result<Vec<Started>, String> {
    let mut started = Vec::with_capacity(choices.len());
    for choice in choices {
        let source = choice.source.clone();
        let (width, height) = (choice.width, choice.height);
        let rate = StreamRate::for_refresh(choice.refresh_mhz);
        let exit_slot = ExitSlot::new();
        let exit_for_worker = exit_slot.clone();
        let compositor = compositor.clone();
        let (handle, node_id) = blocking::unblock(move || {
            pipewire_thread::start(
                source,
                width,
                height,
                cursor_mode,
                rate,
                compositor,
                exit_for_worker,
            )
        })
        .await?;
        started.push(Started {
            handle,
            node_id,
            choice,
            rate,
            exit_slot,
        });
    }
    Ok(started)
}

/// Lists a started stream in `tidectl screencasts`. `stop` ends it from IPC.
pub(super) fn track(
    registry: &std::sync::Arc<ScreencastRegistry>,
    started: &Started,
    client_app: Option<String>,
    cursor_mode: CursorMode,
    stop: Box<dyn FnOnce() + Send + 'static>,
) {
    let info = ScreencastSessionInfo {
        id: 0,
        source: started.choice.source.clone(),
        window_app_id: None,
        client_pid: None,
        client_app,
        started_at: super::ipc::now_unix_secs(),
        width: started.choice.width,
        height: started.choice.height,
        fps: Some(started.rate.offered_fps()),
        cursor_mode,
        node_id: Some(started.node_id),
    };
    let alive = started.handle.alive_flag();
    registry.track_live_stream(info, &alive, &started.exit_slot, stop);
}

/// The `streams` entry for a stream: its node id and properties.
pub(super) fn stream_entry(
    node_id: u32,
    serial: Option<u64>,
    choice: &SourceChoice,
) -> (u32, HashMap<String, OwnedValue>) {
    let pair = |a: i32, b: i32| {
        OwnedValue::try_from(Value::from((a, b))).expect("two i32s convert to OwnedValue")
    };
    let size = |edge: u32| i32::try_from(edge).unwrap_or(i32::MAX);
    let mut props = HashMap::from([
        ("position".to_string(), pair(0, 0)),
        (
            "size".to_string(),
            pair(size(choice.width), size(choice.height)),
        ),
        (
            "source_type".to_string(),
            OwnedValue::from(choice.source_type),
        ),
        (
            "mapping_id".to_string(),
            OwnedValue::try_from(Value::from(mapping_id(choice)))
                .expect("a String converts to OwnedValue"),
        ),
    ]);
    if let Some(serial) = serial {
        props.insert("pipewire-serial".to_string(), OwnedValue::from(serial));
    }
    (node_id, props)
}

/// Names what a stream shows, unique within a session since a session
/// never streams one source twice.
pub(super) fn mapping_id(choice: &SourceChoice) -> String {
    match choice.source_type {
        SOURCE_TYPE_VIRTUAL => "tidewm-virtual".to_string(),
        _ => format!("tidewm-{}", choice.source.tag()),
    }
}

#[cfg(test)]
#[path = "portal_streams_tests.rs"]
mod tests;
