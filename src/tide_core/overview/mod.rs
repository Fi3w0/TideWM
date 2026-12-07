//! The live workspace overview: scaled, live rows of every workspace on an
//! output, a spring zoom between the desktop and the rows, and picking.
//!
//! Engine-neutral logic lives here. Engine specifics stay beside their
//! engine, and drawing stays in `visual`.

pub(crate) mod motion;
