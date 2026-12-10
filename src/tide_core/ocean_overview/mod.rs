//! The Ocean overview: the camera zooms out to every window on an output and
//! a typed query finds one. Ocean only, and it owns no window or layout data:
//! the world stays where it is, the camera moves, and the windows are drawn
//! by the same placements as always.
//!
//! This module holds the pure parts: matching and ranking, the camera views,
//! and the session record. State and drawing live in `state` and `visual`.

pub(crate) mod find;
pub(crate) mod fit;
pub(crate) mod session;
