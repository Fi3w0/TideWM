//! TideWM's compositor core.
//!
//! These modules own configuration, state, input dispatch, layouts, IPC, and
//! the Waves parser. They are re-exported at the crate root so existing module
//! paths stay stable while the source tree remains grouped by responsibility.

mod accept_backoff;
mod actions;
pub(crate) mod classic_depth;
pub(crate) mod classic_depth_overview;
pub(crate) mod config;
#[cfg(all(test, any(feature = "screencast", feature = "accessibility")))]
pub(crate) mod dbus_introspection_test;
#[cfg(any(feature = "screencast", feature = "accessibility"))]
pub(crate) mod dbus_names;
pub(crate) mod ebb;
pub(crate) mod global_shortcuts;
pub(crate) mod input;
pub(crate) mod ipc;
mod ipc_action_targets;
pub(crate) mod ipc_binds;
pub(crate) mod ipc_devices;
#[cfg(test)]
mod ipc_doc_tests;
mod ipc_pick;
mod ipc_snapshots;
pub(crate) mod layout;
pub(crate) mod media_activity;
pub(crate) mod ocean;
pub(crate) mod ocean_edge_pan;
pub(crate) mod ocean_momentum;
pub(crate) mod ocean_overview;
mod ocean_view;
pub(crate) mod output_defaults;
pub(crate) mod output_layout;
pub(crate) mod overview;
pub(crate) mod perf_output;
pub(crate) mod placement;
pub(crate) mod redraw;
pub(crate) mod redraw_sources;
pub(crate) mod region_pick;
pub(crate) mod scroll;
pub(crate) mod shader_presets;
#[cfg(test)]
mod shader_presets_tests;
pub(crate) mod snap;
pub(crate) mod split_ratio;
pub(crate) mod state;
pub(crate) mod tools;
pub(crate) mod wave;
pub(crate) mod wave_fmt;
pub(crate) mod wave_lua;
pub(crate) mod wave_strings;
#[cfg(test)]
mod wave_strings_diff_tests;
#[cfg(test)]
mod wave_strings_tests;
pub(crate) mod wave_timers;
#[cfg(test)]
mod wave_timers_tests;
pub(crate) mod waves;
pub(crate) mod window_limits;
pub(crate) mod window_size;
pub(crate) mod window_space;
pub(crate) mod workspace_home;
#[cfg(test)]
mod workspace_home_tests;
