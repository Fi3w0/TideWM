//! TideWM's compositor core.
//!
//! These modules own configuration, state, input dispatch, layouts, IPC, and
//! the Waves parser. They are re-exported at the crate root so existing module
//! paths stay stable while the source tree remains grouped by responsibility.

pub(crate) mod classic_depth;
pub(crate) mod config;
pub(crate) mod ebb;
pub(crate) mod input;
pub(crate) mod ipc;
#[cfg(test)]
mod ipc_doc_tests;
pub(crate) mod layout;
pub(crate) mod media_activity;
pub(crate) mod ocean;
pub(crate) mod output_defaults;
pub(crate) mod output_layout;
pub(crate) mod perf_output;
pub(crate) mod placement;
pub(crate) mod redraw;
pub(crate) mod redraw_sources;
pub(crate) mod scroll;
pub(crate) mod snap;
pub(crate) mod state;
pub(crate) mod tools;
pub(crate) mod wave;
pub(crate) mod wave_fmt;
pub(crate) mod waves;
pub(crate) mod window_size;
pub(crate) mod window_space;
