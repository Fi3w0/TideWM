//! The live workspace overview: scaled, live rows of every workspace on an
//! output, a spring zoom between the desktop and the rows, and picking.
//!
//! Engine-neutral logic lives here. Engine specifics stay beside their
//! engine, and drawing stays in `visual`.

pub(crate) mod crop;
pub(crate) mod geometry;
pub(crate) mod model;
pub(crate) mod motion;
pub(crate) mod nav;
pub(crate) mod session;
pub(crate) mod spread;
pub(crate) mod title_cache;
