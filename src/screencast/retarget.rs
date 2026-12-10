//! Changes of what a live stream captures, handed from the compositor
//! thread to the stream's PipeWire thread.
//!
//! The PipeWire thread owns the stream's node, buffers and format, so it
//! applies every change itself: the compositor only posts a request here and
//! the worker takes it between loop iterations (`stream_retarget`). Two kinds
//! exist. An explicit retarget (`screencast-target`) names a new source and
//! always applies. A resize says the current source now produces frames of
//! another size (a window was resized, an output changed mode); it applies
//! only while the stream still captures that source, so a late report about
//! the old source cannot undo a retarget.

use super::ScreencastSource;

/// What the stream should capture, and at what size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Retarget {
    pub(crate) source: ScreencastSource,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// The pending requests of one stream. A newer request of a kind replaces
/// an older one of the same kind.
#[derive(Debug, Default)]
pub(super) struct RetargetSlot {
    explicit: Option<Retarget>,
    resize: Option<Retarget>,
}

/// A request taken from the slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Retarget(Retarget),
    Resize(Retarget),
}

impl RetargetSlot {
    pub(super) fn post_retarget(&mut self, request: Retarget) {
        // A resize measured against the old source says nothing about the new.
        self.resize = None;
        self.explicit = Some(request);
    }

    pub(super) fn post_resize(&mut self, request: Retarget) {
        self.resize = Some(request);
    }

    /// The next request for a stream capturing `current`. A resize is left
    /// in the slot unless `allow_resize`, which lets the worker rate-limit
    /// them; a resize for any other source is dropped.
    pub(super) fn take(
        &mut self,
        current: &ScreencastSource,
        allow_resize: bool,
    ) -> Option<Change> {
        if let Some(request) = self.explicit.take() {
            self.resize = None;
            return Some(Change::Retarget(request));
        }
        if !allow_resize {
            return None;
        }
        let request = self.resize.take()?;
        (request.source == *current).then_some(Change::Resize(request))
    }
}

#[cfg(test)]
#[path = "retarget_tests.rs"]
mod tests;
